package relay

import (
	"crypto/ed25519"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

const maxFrameBytes = 16 * 1024 * 1024

type Frame struct {
	Type            string            `json:"type"`
	ID              string            `json:"id,omitempty"`
	Nonce           string            `json:"nonce,omitempty"`
	RelayID         string            `json:"relay_id,omitempty"`
	DeviceID        string            `json:"device_id,omitempty"`
	TargetDevice    string            `json:"target_device,omitempty"`
	Name            string            `json:"name,omitempty"`
	Platform        string            `json:"platform,omitempty"`
	Role            string            `json:"role,omitempty"`
	PubKey          string            `json:"pubkey,omitempty"`
	Signature       string            `json:"signature,omitempty"`
	PairToken       string            `json:"pair_token,omitempty"`
	SessionID       string            `json:"session_id,omitempty"`
	AuthorizedCount int               `json:"authorized_count,omitempty"`
	ReqID           string            `json:"req_id,omitempty"`
	Method          string            `json:"method,omitempty"`
	Path            string            `json:"path,omitempty"`
	Headers         map[string]string `json:"headers,omitempty"`
	BodyB64         string            `json:"body_b64,omitempty"`
	Status          int               `json:"status,omitempty"`
	DataB64         string            `json:"data_b64,omitempty"`
	Error           string            `json:"error,omitempty"`
	At              int64             `json:"at,omitempty"`
	Devices         []PeerSummary     `json:"devices,omitempty"`
}

type PeerSummary struct {
	DeviceID    string `json:"device_id"`
	Name        string `json:"name"`
	Platform    string `json:"platform"`
	Role        string `json:"role"`
	PubKey      string `json:"pubkey"`
	Fingerprint string `json:"fingerprint"`
	Online      bool   `json:"online"`
	ConnectedAt int64  `json:"connected_at"`
}

type pendingStream struct {
	headCh  chan Frame
	chunkCh chan Frame
}

type DeviceSession struct {
	info    PeerSummary
	conn    net.Conn
	writeMu sync.Mutex
	pendMu  sync.Mutex
	pending map[string]*pendingStream
	closed  chan struct{}
	once    sync.Once
}

func (s *DeviceSession) Send(f Frame) error {
	s.writeMu.Lock()
	defer s.writeMu.Unlock()
	return WriteFrame(s.conn, f)
}

func (s *DeviceSession) Close() {
	s.once.Do(func() {
		close(s.closed)
		_ = s.conn.Close()
		s.pendMu.Lock()
		for id := range s.pending {
			delete(s.pending, id)
		}
		s.pendMu.Unlock()
	})
}

func WriteFrame(w io.Writer, f Frame) error {
	data, err := json.Marshal(f)
	if err != nil {
		return err
	}
	if len(data) > maxFrameBytes {
		return fmt.Errorf("frame too large: %d", len(data))
	}
	var hdr [4]byte
	binary.BigEndian.PutUint32(hdr[:], uint32(len(data)))
	if _, err := w.Write(hdr[:]); err != nil {
		return err
	}
	_, err = w.Write(data)
	return err
}

func ReadFrame(r io.Reader) (Frame, error) {
	var hdr [4]byte
	if _, err := io.ReadFull(r, hdr[:]); err != nil {
		return Frame{}, err
	}
	n := binary.BigEndian.Uint32(hdr[:])
	if n == 0 || n > maxFrameBytes {
		return Frame{}, fmt.Errorf("invalid frame size: %d", n)
	}
	buf := make([]byte, n)
	if _, err := io.ReadFull(r, buf); err != nil {
		return Frame{}, err
	}
	var f Frame
	if err := json.Unmarshal(buf, &f); err != nil {
		return Frame{}, err
	}
	return f, nil
}

type RelayHub struct {
	relayID            string
	bridgeToken        string
	pairToken          string
	authorizedKeysFile string

	mu             sync.RWMutex
	authorizedKeys map[string]bool
	sessions       map[string]*DeviceSession
}

func NewRelayHub(bridgeToken, pairToken, authorizedKeysFile string, initialKeys []string) *RelayHub {
	h := &RelayHub{
		relayID:            randomHex(8),
		bridgeToken:        bridgeToken,
		pairToken:          strings.TrimSpace(pairToken),
		authorizedKeysFile: strings.TrimSpace(authorizedKeysFile),
		authorizedKeys:     make(map[string]bool),
		sessions:           make(map[string]*DeviceSession),
	}
	for _, k := range initialKeys {
		k = strings.ToLower(strings.TrimSpace(k))
		if len(k) == 64 {
			h.authorizedKeys[k] = true
		}
	}
	if h.authorizedKeysFile != "" {
		if raw, err := os.ReadFile(h.authorizedKeysFile); err == nil {
			for _, line := range strings.Split(string(raw), "\n") {
				k := strings.ToLower(strings.TrimSpace(line))
				if len(k) == 64 && !strings.HasPrefix(k, "#") {
					h.authorizedKeys[k] = true
				}
			}
		}
	}
	return h
}

func (h *RelayHub) saveAuthorizedLocked() {
	if h.authorizedKeysFile == "" {
		return
	}
	_ = os.MkdirAll(filepath.Dir(h.authorizedKeysFile), 0o700)
	var lines []string
	for k := range h.authorizedKeys {
		lines = append(lines, k)
	}
	_ = os.WriteFile(h.authorizedKeysFile, []byte(strings.Join(lines, "\n")+"\n"), 0o600)
}

func (h *RelayHub) AuthorizeKey(pubkeyHex string) error {
	k := strings.ToLower(strings.TrimSpace(pubkeyHex))
	if _, err := hex.DecodeString(k); err != nil || len(k) != 64 {
		return fmt.Errorf("invalid Ed25519 pubkey hex")
	}
	h.mu.Lock()
	h.authorizedKeys[k] = true
	h.saveAuthorizedLocked()
	h.mu.Unlock()
	return nil
}

func (h *RelayHub) RevokeKey(pubkeyHex string) {
	k := strings.ToLower(strings.TrimSpace(pubkeyHex))
	h.mu.Lock()
	delete(h.authorizedKeys, k)
	h.saveAuthorizedLocked()
	var toClose []*DeviceSession
	for id, sess := range h.sessions {
		if sess.info.PubKey == k {
			toClose = append(toClose, sess)
			delete(h.sessions, id)
		}
	}
	h.mu.Unlock()
	for _, s := range toClose {
		s.Close()
	}
}

func (h *RelayHub) ListDevices() []PeerSummary {
	h.mu.RLock()
	defer h.mu.RUnlock()
	out := make([]PeerSummary, 0, len(h.sessions))
	for _, s := range h.sessions {
		out = append(out, s.info)
	}
	return out
}

func (h *RelayHub) getSession(deviceID string) *DeviceSession {
	h.mu.RLock()
	defer h.mu.RUnlock()
	return h.sessions[deviceID]
}

func (h *RelayHub) HandleRelayUpgrade(_ http.ResponseWriter, r *http.Request, conn net.Conn) {
	defer conn.Close()
	if tc, ok := conn.(*net.TCPConn); ok {
		_ = tc.SetNoDelay(true)
	}
	_, err := conn.Write([]byte("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: daumhost-relay\r\n\r\n"))
	if err != nil {
		return
	}

	nonce := randomHex(32)
	_ = conn.SetDeadline(time.Now().Add(15 * time.Second))
	if err := WriteFrame(conn, Frame{
		Type:    "challenge",
		Nonce:   nonce,
		RelayID: h.relayID,
	}); err != nil {
		return
	}

	authFrame, err := ReadFrame(conn)
	if err != nil || authFrame.Type != "auth" {
		_ = WriteFrame(conn, Frame{Type: "auth_err", Error: "expected auth frame"})
		return
	}
	_ = conn.SetDeadline(time.Time{})

	pubKeyHex := strings.ToLower(strings.TrimSpace(authFrame.PubKey))
	pubBytes, err := hex.DecodeString(pubKeyHex)
	if err != nil || len(pubBytes) != ed25519.PublicKeySize {
		_ = WriteFrame(conn, Frame{Type: "auth_err", Error: "invalid Ed25519 public key"})
		return
	}
	sigBytes, err := hex.DecodeString(strings.TrimSpace(authFrame.Signature))
	if err != nil || len(sigBytes) != ed25519.SignatureSize {
		_ = WriteFrame(conn, Frame{Type: "auth_err", Error: "invalid Ed25519 signature"})
		return
	}
	msg := []byte(fmt.Sprintf("daumhost-relay-v1:%s:%s", authFrame.DeviceID, nonce))
	if !ed25519.Verify(ed25519.PublicKey(pubBytes), msg, sigBytes) {
		_ = WriteFrame(conn, Frame{Type: "auth_err", Error: "Ed25519 signature verification failed"})
		return
	}

	// Authorization check: allowlist or pair_token enrollment
	h.mu.Lock()
	enforceAllowlist := len(h.authorizedKeys) > 0 || h.pairToken != "" || h.authorizedKeysFile != ""
	authorized := !enforceAllowlist || h.authorizedKeys[pubKeyHex]
	if !authorized && h.pairToken != "" && authFrame.PairToken != "" {
		if len(authFrame.PairToken) == len(h.pairToken) &&
			subtle.ConstantTimeCompare([]byte(authFrame.PairToken), []byte(h.pairToken)) == 1 {
			h.authorizedKeys[pubKeyHex] = true
			h.saveAuthorizedLocked()
			authorized = true
			log.Printf("relay: paired and authorized new device %s (%s)", authFrame.DeviceID, pubKeyHex[:12])
		}
	}
	authCount := len(h.authorizedKeys)
	h.mu.Unlock()

	if !authorized {
		log.Printf("relay: rejected unauthorized device %s (%s)", authFrame.DeviceID, pubKeyHex[:12])
		_ = WriteFrame(conn, Frame{Type: "auth_err", Error: "device public key not authorized"})
		return
	}

	fp := sha256.Sum256(pubBytes)
	devID := strings.TrimSpace(authFrame.DeviceID)
	if devID == "" {
		devID = hex.EncodeToString(fp[:8])
	}
	role := authFrame.Role
	if role == "" {
		role = "peer"
	}

	sess := &DeviceSession{
		info: PeerSummary{
			DeviceID:    devID,
			Name:        authFrame.Name,
			Platform:    authFrame.Platform,
			Role:        role,
			PubKey:      pubKeyHex,
			Fingerprint: hex.EncodeToString(fp[:8]),
			Online:      true,
			ConnectedAt: time.Now().UnixMilli(),
		},
		conn:    conn,
		pending: make(map[string]*pendingStream),
		closed:  make(chan struct{}),
	}

	if err := sess.Send(Frame{
		Type:            "auth_ok",
		SessionID:       randomHex(12),
		DeviceID:        devID,
		AuthorizedCount: authCount,
	}); err != nil {
		return
	}

	h.mu.Lock()
	if prev, ok := h.sessions[devID]; ok {
		prev.Close()
	}
	h.sessions[devID] = sess
	h.mu.Unlock()
	log.Printf("relay: connected %s (%s/%s, fp=%s) from %s", devID, authFrame.Name, authFrame.Platform, sess.info.Fingerprint, r.RemoteAddr)

	defer func() {
		h.mu.Lock()
		if cur, ok := h.sessions[devID]; ok && cur == sess {
			delete(h.sessions, devID)
		}
		h.mu.Unlock()
		sess.Close()
		log.Printf("relay: disconnected %s", devID)
	}()

	for {
		f, err := ReadFrame(conn)
		if err != nil {
			return
		}
		switch f.Type {
		case "ping":
			_ = sess.Send(Frame{Type: "pong", ID: f.ID, At: time.Now().UnixMilli()})
		case "list_devices":
			_ = sess.Send(Frame{Type: "devices", ID: f.ID, Devices: h.ListDevices()})
		case "http_resp_head":
			sess.pendMu.Lock()
			ps := sess.pending[f.ReqID]
			sess.pendMu.Unlock()
			if ps != nil {
				select {
				case ps.headCh <- f:
				default:
				}
			}
		case "http_resp_chunk", "http_resp_end":
			sess.pendMu.Lock()
			ps := sess.pending[f.ReqID]
			sess.pendMu.Unlock()
			if ps != nil {
				select {
				case ps.chunkCh <- f:
				case <-sess.closed:
				case <-time.After(10 * time.Second):
				}
			}
		case "http_req":
			// Bidirectional Device -> Peer forwarding through the cloud relay
			go h.forwardPeerRequest(sess, f)
		}
	}
}

func (h *RelayHub) forwardPeerRequest(origin *DeviceSession, req Frame) {
	target := h.getSession(req.TargetDevice)
	if target == nil {
		_ = origin.Send(Frame{Type: "http_resp_head", ReqID: req.ReqID, Status: http.StatusNotFound})
		_ = origin.Send(Frame{Type: "http_resp_end", ReqID: req.ReqID, Error: "target device offline"})
		return
	}
	relayReqID := randomHex(12)
	ps := &pendingStream{
		headCh:  make(chan Frame, 1),
		chunkCh: make(chan Frame, 64),
	}
	target.pendMu.Lock()
	target.pending[relayReqID] = ps
	target.pendMu.Unlock()
	defer func() {
		target.pendMu.Lock()
		delete(target.pending, relayReqID)
		target.pendMu.Unlock()
	}()

	fwd := req
	fwd.ReqID = relayReqID
	if err := target.Send(fwd); err != nil {
		_ = origin.Send(Frame{Type: "http_resp_head", ReqID: req.ReqID, Status: http.StatusBadGateway})
		_ = origin.Send(Frame{Type: "http_resp_end", ReqID: req.ReqID, Error: err.Error()})
		return
	}

	select {
	case head := <-ps.headCh:
		head.ReqID = req.ReqID
		_ = origin.Send(head)
	case <-target.closed:
		_ = origin.Send(Frame{Type: "http_resp_head", ReqID: req.ReqID, Status: http.StatusBadGateway})
		_ = origin.Send(Frame{Type: "http_resp_end", ReqID: req.ReqID, Error: "target disconnected"})
		return
	case <-time.After(30 * time.Second):
		_ = origin.Send(Frame{Type: "http_resp_head", ReqID: req.ReqID, Status: http.StatusGatewayTimeout})
		_ = origin.Send(Frame{Type: "http_resp_end", ReqID: req.ReqID, Error: "peer response timeout"})
		return
	}

	for {
		select {
		case ev := <-ps.chunkCh:
			ev.ReqID = req.ReqID
			_ = origin.Send(ev)
			if ev.Type == "http_resp_end" {
				return
			}
		case <-target.closed:
			_ = origin.Send(Frame{Type: "http_resp_end", ReqID: req.ReqID, Error: "target disconnected"})
			return
		case <-origin.closed:
			return
		}
	}
}

func (h *RelayHub) checkToken(r *http.Request) bool {
	tok := strings.TrimSpace(r.Header.Get("X-Relay-Token"))
	if tok == "" {
		auth := strings.TrimSpace(r.Header.Get("Authorization"))
		if strings.HasPrefix(auth, "Bearer ") {
			tok = strings.TrimSpace(strings.TrimPrefix(auth, "Bearer "))
		}
	}
	if len(tok) != len(h.bridgeToken) {
		return false
	}
	return subtle.ConstantTimeCompare([]byte(tok), []byte(h.bridgeToken)) == 1
}

// ServeRelayHTTP handles `/relay/*` management and device-proxy HTTP endpoints.
func (h *RelayHub) ServeRelayHTTP(w http.ResponseWriter, r *http.Request) {
	if !h.checkToken(r) {
		w.WriteHeader(http.StatusUnauthorized)
		_, _ = w.Write([]byte(`{"error":"unauthorized relay token"}`))
		return
	}

	path := r.URL.Path
	switch {
	case path == "/relay/devices" && r.Method == http.MethodGet:
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{
			"relay_id": h.relayID,
			"devices":  h.ListDevices(),
		})
		return

	case path == "/relay/authorize" && r.Method == http.MethodPost:
		var body struct {
			PubKey string `json:"pubkey"`
		}
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			http.Error(w, `{"error":"invalid JSON"}`, http.StatusBadRequest)
			return
		}
		if err := h.AuthorizeKey(body.PubKey); err != nil {
			http.Error(w, fmt.Sprintf(`{"error":%q}`, err.Error()), http.StatusBadRequest)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"ok":true}`))
		return

	case path == "/relay/revoke" && r.Method == http.MethodPost:
		var body struct {
			PubKey string `json:"pubkey"`
		}
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			http.Error(w, `{"error":"invalid JSON"}`, http.StatusBadRequest)
			return
		}
		h.RevokeKey(body.PubKey)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"ok":true}`))
		return

	case strings.HasPrefix(path, "/relay/device/"):
		h.proxyDeviceHTTP(w, r)
		return
	}

	http.NotFound(w, r)
}

func (h *RelayHub) proxyDeviceHTTP(w http.ResponseWriter, r *http.Request) {
	trimmed := strings.TrimPrefix(r.URL.Path, "/relay/device/")
	slash := strings.IndexByte(trimmed, '/')
	if slash <= 0 {
		http.Error(w, `{"error":"missing device id or path"}`, http.StatusBadRequest)
		return
	}
	deviceID := trimmed[:slash]
	subPath := trimmed[slash:]
	if r.URL.RawQuery != "" {
		subPath += "?" + r.URL.RawQuery
	}

	sess := h.getSession(deviceID)
	if sess == nil {
		http.Error(w, `{"error":"device not connected"}`, http.StatusBadGateway)
		return
	}

	const maxProxyBody = 12 * 1024 * 1024
	bodyBytes, err := io.ReadAll(io.LimitReader(r.Body, maxProxyBody+1))
	if err != nil {
		http.Error(w, `{"error":"failed reading request body"}`, http.StatusBadRequest)
		return
	}
	if len(bodyBytes) > maxProxyBody {
		http.Error(w, `{"error":"request body exceeds 12 MiB relay frame limit"}`, http.StatusRequestEntityTooLarge)
		return
	}

	hdrs := make(map[string]string)
	for k, vals := range r.Header {
		lk := strings.ToLower(k)
		if lk == "authorization" || lk == "x-relay-token" || lk == "host" || lk == "content-length" {
			continue
		}
		if len(vals) > 0 {
			hdrs[lk] = vals[0]
		}
	}

	reqID := randomHex(12)
	ps := &pendingStream{
		headCh:  make(chan Frame, 1),
		chunkCh: make(chan Frame, 64),
	}
	sess.pendMu.Lock()
	sess.pending[reqID] = ps
	sess.pendMu.Unlock()
	defer func() {
		sess.pendMu.Lock()
		delete(sess.pending, reqID)
		sess.pendMu.Unlock()
	}()

	if err := sess.Send(Frame{
		Type:    "http_req",
		ReqID:   reqID,
		Method:  r.Method,
		Path:    subPath,
		Headers: hdrs,
		BodyB64: base64.StdEncoding.EncodeToString(bodyBytes),
	}); err != nil {
		http.Error(w, `{"error":"failed sending frame to device"}`, http.StatusBadGateway)
		return
	}

	var head Frame
	select {
	case head = <-ps.headCh:
	case <-sess.closed:
		http.Error(w, `{"error":"device disconnected"}`, http.StatusBadGateway)
		return
	case <-r.Context().Done():
		return
	}

	for k, v := range head.Headers {
		lk := strings.ToLower(k)
		if lk == "transfer-encoding" || lk == "connection" || lk == "content-length" {
			continue
		}
		w.Header().Set(k, v)
	}
	status := head.Status
	if status == 0 {
		status = http.StatusOK
	}
	w.WriteHeader(status)
	flusher, canFlush := w.(http.Flusher)
	if canFlush {
		flusher.Flush()
	}

	for {
		select {
		case ev, ok := <-ps.chunkCh:
			if !ok {
				return
			}
			if ev.Type == "http_resp_chunk" && ev.DataB64 != "" {
				if chunk, err := base64.StdEncoding.DecodeString(ev.DataB64); err == nil {
					_, _ = w.Write(chunk)
					if canFlush {
						flusher.Flush()
					}
				}
			} else if ev.Type == "http_resp_end" {
				return
			}
		case <-sess.closed:
			return
		case <-r.Context().Done():
			return
		}
	}
}

func randomHex(nBytes int) string {
	b := make([]byte, nBytes)
	_, _ = rand.Read(b)
	return hex.EncodeToString(b)
}
