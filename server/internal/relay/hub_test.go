package relay

import (
	"bufio"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/hex"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

type bufferedConn struct {
	net.Conn
	r *bufio.Reader
}

func (b *bufferedConn) Read(p []byte) (int, error) {
	return b.r.Read(p)
}

func dialRelayUpgrade(t *testing.T, addr, token string) net.Conn {
	t.Helper()
	conn, err := net.Dial("tcp", addr)
	if err != nil {
		t.Fatalf("dial relay: %v", err)
	}
	req := fmt.Sprintf("GET /%s HTTP/1.1\r\nHost: %s\r\nConnection: Upgrade\r\nUpgrade: daumhost-relay\r\n\r\n", token, addr)
	if _, err := conn.Write([]byte(req)); err != nil {
		t.Fatalf("write upgrade: %v", err)
	}
	br := bufio.NewReader(conn)
	statusLine, err := br.ReadString('\n')
	if err != nil || !strings.Contains(statusLine, "101") {
		t.Fatalf("expected 101 Switching Protocols, got %q (err=%v)", statusLine, err)
	}
	for {
		line, err := br.ReadString('\n')
		if err != nil {
			t.Fatalf("read headers: %v", err)
		}
		if line == "\r\n" {
			break
		}
	}
	return &bufferedConn{Conn: conn, r: br}
}

func TestRelayEd25519AuthPairingAndBidirectionalProxy(t *testing.T) {
	token := "abcdefghijklmnopqrstuvwxyz123456"
	pairToken := "pair-secret-9999"

	srv, err := NewBridgeServer(BridgeConfig{
		Token:     token,
		PairToken: pairToken,
	})
	if err != nil {
		t.Fatal(err)
	}
	ts := httptest.NewServer(srv)
	defer ts.Close()
	addr := strings.TrimPrefix(ts.URL, "http://")

	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	pubHex := hex.EncodeToString(pub)

	// 1. Unauthorized device without pair_token must be rejected
	c1 := dialRelayUpgrade(t, addr, token)
	ch1, err := ReadFrame(c1)
	if err != nil || ch1.Type != "challenge" {
		t.Fatalf("expected challenge, got %+v err=%v", ch1, err)
	}
	sig1 := ed25519.Sign(priv, []byte(fmt.Sprintf("daumhost-relay-v1:win-dev-1:%s", ch1.Nonce)))
	_ = WriteFrame(c1, Frame{
		Type:      "auth",
		DeviceID:  "win-dev-1",
		Name:      "my-windows",
		Platform:  "windows",
		PubKey:    pubHex,
		Signature: hex.EncodeToString(sig1),
	})
	resp1, err := ReadFrame(c1)
	if err != nil || resp1.Type != "auth_err" {
		t.Fatalf("expected auth_err for unpaired device, got %+v err=%v", resp1, err)
	}
	c1.Close()

	// 2. Pair with valid pair_token -> authorized & enrolled
	c2 := dialRelayUpgrade(t, addr, token)
	defer c2.Close()
	ch2, err := ReadFrame(c2)
	if err != nil || ch2.Type != "challenge" {
		t.Fatalf("expected challenge, got %+v err=%v", ch2, err)
	}
	sig2 := ed25519.Sign(priv, []byte(fmt.Sprintf("daumhost-relay-v1:win-dev-1:%s", ch2.Nonce)))
	_ = WriteFrame(c2, Frame{
		Type:      "auth",
		DeviceID:  "win-dev-1",
		Name:      "my-windows",
		Platform:  "windows",
		PubKey:    pubHex,
		Signature: hex.EncodeToString(sig2),
		PairToken: pairToken,
	})
	resp2, err := ReadFrame(c2)
	if err != nil || resp2.Type != "auth_ok" {
		t.Fatalf("expected auth_ok, got %+v err=%v", resp2, err)
	}

	// 3. Device -> Cloud bidirectional ping + list_devices
	_ = WriteFrame(c2, Frame{Type: "ping", ID: "p1"})
	pong, err := ReadFrame(c2)
	if err != nil || pong.Type != "pong" || pong.ID != "p1" {
		t.Fatalf("expected pong p1, got %+v err=%v", pong, err)
	}
	_ = WriteFrame(c2, Frame{Type: "list_devices", ID: "l1"})
	devs, err := ReadFrame(c2)
	if err != nil || devs.Type != "devices" || len(devs.Devices) != 1 {
		t.Fatalf("expected 1 device, got %+v err=%v", devs, err)
	}

	// 4. Cloud -> Device HTTP proxy over the same persistent tunnel
	go func() {
		reqFrame, err := ReadFrame(c2)
		if err != nil || reqFrame.Type != "http_req" {
			return
		}
		_ = WriteFrame(c2, Frame{
			Type:    "http_resp_head",
			ReqID:   reqFrame.ReqID,
			Status:  200,
			Headers: map[string]string{"content-type": "application/json"},
		})
		_ = WriteFrame(c2, Frame{
			Type:    "http_resp_chunk",
			ReqID:   reqFrame.ReqID,
			DataB64: base64.StdEncoding.EncodeToString([]byte(`{"service":"daumhost","from":"win-dev-1"}`)),
		})
		_ = WriteFrame(c2, Frame{Type: "http_resp_end", ReqID: reqFrame.ReqID})
	}()

	httpReq, _ := http.NewRequest(http.MethodGet, ts.URL+"/relay/device/win-dev-1/hello", nil)
	httpReq.Header.Set("X-Relay-Token", token)
	httpResp, err := http.DefaultClient.Do(httpReq)
	if err != nil {
		t.Fatalf("proxy HTTP failed: %v", err)
	}
	defer httpResp.Body.Close()
	body, _ := io.ReadAll(httpResp.Body)
	if httpResp.StatusCode != 200 || !strings.Contains(string(body), "win-dev-1") {
		t.Fatalf("unexpected proxy response: %d %s", httpResp.StatusCode, string(body))
	}
}
