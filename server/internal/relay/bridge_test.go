package relay

import (
	"bufio"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestBridgeRejectsBadTokenAndUpgradesValid(t *testing.T) {
	// Mock SSH echo backend
	backend, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer backend.Close()
	go func() {
		for {
			c, err := backend.Accept()
			if err != nil {
				return
			}
			go func(conn net.Conn) {
				defer conn.Close()
				_, _ = io.Copy(conn, conn)
			}(c)
		}
	}()

	token := strings.Repeat("a", 32)
	bridge, err := NewBridgeServer(BridgeConfig{
		Token:   token,
		SSHAddr: backend.Addr().String(),
	})
	if err != nil {
		t.Fatal(err)
	}
	ts := httptest.NewServer(bridge)
	defer ts.Close()

	// Wrong token -> 404
	resp, err := http.Get(ts.URL + "/wrong")
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	if resp.StatusCode != http.StatusNotFound {
		t.Fatalf("expected 404, got %d", resp.StatusCode)
	}

	// Valid upgrade -> 101 + echo
	conn, err := net.Dial("tcp", strings.TrimPrefix(ts.URL, "http://"))
	if err != nil {
		t.Fatal(err)
	}
	defer conn.Close()
	_, _ = conn.Write([]byte("GET /" + token + " HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: daumhost-ssh\r\n\r\n"))
	br := bufio.NewReader(conn)
	line, err := br.ReadString('\n')
	if err != nil || !strings.HasPrefix(line, "HTTP/1.1 101") {
		t.Fatalf("expected 101, got %q (%v)", line, err)
	}
	for {
		h, _ := br.ReadString('\n')
		if h == "\r\n" || h == "" {
			break
		}
	}
	_, _ = conn.Write([]byte("SSH-2.0-test\n"))
	echoed, err := br.ReadString('\n')
	if err != nil || echoed != "SSH-2.0-test\n" {
		t.Fatalf("expected echo, got %q (%v)", echoed, err)
	}
}
