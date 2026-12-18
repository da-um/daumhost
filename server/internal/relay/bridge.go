package relay

import (
	"crypto/subtle"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"strings"
	"sync"
	"time"
)

// UpgradeHandler allows registering additional upgrade protocols (e.g. `daumhost-relay` or future Daumsg streams)
// alongside the default `daumhost-ssh` bridge without modifying the core HTTP listener.
type UpgradeHandler func(w http.ResponseWriter, r *http.Request, conn net.Conn)

type BridgeConfig struct {
	Token              string
	ListenAddr         string
	SSHAddr            string
	PairToken          string
	AuthorizedKeysFile string
	AuthorizedKeys     []string
}

type BridgeServer struct {
	cfg      BridgeConfig
	wantPath []byte
	hub      *RelayHub
	mu       sync.RWMutex
	handlers map[string]UpgradeHandler
}

func NewBridgeServer(cfg BridgeConfig) (*BridgeServer, error) {
	if len(cfg.Token) < 24 {
		return nil, fmt.Errorf("BRIDGE_TOKEN: set it to a random string of 24 characters or more")
	}
	if cfg.ListenAddr == "" {
		cfg.ListenAddr = "127.0.0.1:7720"
	}
	if cfg.SSHAddr == "" {
		cfg.SSHAddr = "127.0.0.1:22"
	}
	hub := NewRelayHub(cfg.Token, cfg.PairToken, cfg.AuthorizedKeysFile, cfg.AuthorizedKeys)
	b := &BridgeServer{
		cfg:      cfg,
		wantPath: []byte("/" + cfg.Token),
		hub:      hub,
		handlers: make(map[string]UpgradeHandler),
	}
	b.RegisterUpgrade("daumhost-ssh", b.handleSSHUpgrade)
	b.RegisterUpgrade("daumhost-relay", hub.HandleRelayUpgrade)
	return b, nil
}

func (b *BridgeServer) Hub() *RelayHub {
	return b.hub
}

func (b *BridgeServer) RegisterUpgrade(proto string, h UpgradeHandler) {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.handlers[strings.ToLower(proto)] = h
}

func (b *BridgeServer) allowedPath(path string) bool {
	got := []byte(path)
	if len(got) != len(b.wantPath) {
		return false
	}
	return subtle.ConstantTimeCompare(got, b.wantPath) == 1
}

func (b *BridgeServer) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	if strings.HasPrefix(r.URL.Path, "/relay/") {
		b.hub.ServeRelayHTTP(w, r)
		return
	}

	from := r.Header.Get("X-Forwarded-For")
	if from == "" {
		from = r.RemoteAddr
	}
	upgrade := strings.ToLower(strings.TrimSpace(r.Header.Get("Upgrade")))
	if !b.allowedPath(r.URL.Path) || upgrade == "" {
		w.Header().Set("Content-Length", "0")
		w.WriteHeader(http.StatusNotFound)
		return
	}

	b.mu.RLock()
	handler, ok := b.handlers[upgrade]
	b.mu.RUnlock()
	if !ok {
		log.Printf("refused %s: Upgrade: %s", from, upgrade)
		w.Header().Set("Content-Length", "0")
		w.WriteHeader(http.StatusNotFound)
		return
	}

	hj, ok := w.(http.Hijacker)
	if !ok {
		w.WriteHeader(http.StatusInternalServerError)
		return
	}
	conn, _, err := hj.Hijack()
	if err != nil {
		return
	}
	handler(w, r, conn)
}

func (b *BridgeServer) handleSSHUpgrade(_ http.ResponseWriter, r *http.Request, clientConn net.Conn) {
	defer clientConn.Close()
	from := r.Header.Get("X-Forwarded-For")
	if from == "" {
		from = r.RemoteAddr
	}
	sshConn, err := net.DialTimeout("tcp", b.cfg.SSHAddr, 10*time.Second)
	if err != nil {
		_, _ = clientConn.Write([]byte("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"))
		return
	}
	defer sshConn.Close()

	if tc, ok := clientConn.(*net.TCPConn); ok {
		_ = tc.SetNoDelay(true)
	}
	if tc, ok := sshConn.(*net.TCPConn); ok {
		_ = tc.SetNoDelay(true)
	}

	_, err = clientConn.Write([]byte("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: daumhost-ssh\r\n\r\n"))
	if err != nil {
		return
	}

	t0 := time.Now()
	log.Printf("open %s", from)
	var up, down int64
	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		up, _ = io.Copy(sshConn, clientConn)
		if tc, ok := sshConn.(*net.TCPConn); ok {
			_ = tc.CloseWrite()
		}
	}()
	go func() {
		defer wg.Done()
		down, _ = io.Copy(clientConn, sshConn)
		if tc, ok := clientConn.(*net.TCPConn); ok {
			_ = tc.CloseWrite()
		}
	}()
	wg.Wait()
	log.Printf("closed %s after %.1fs, %d bytes in, %d out", from, time.Since(t0).Seconds(), up, down)
}

func (b *BridgeServer) ListenAndServe() error {
	ln, err := net.Listen("tcp", b.cfg.ListenAddr)
	if err != nil {
		return err
	}
	log.Printf("bridge+relay: %s (ssh -> %s, relay -> /relay/*)", b.cfg.ListenAddr, b.cfg.SSHAddr)
	return http.Serve(ln, b)
}
