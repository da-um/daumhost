package transport

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"strconv"
	"time"

	"github.com/daum110715/daumhost/server/internal/device"
	"github.com/daum110715/daumhost/server/internal/protocol"
)

// Client communicates with a Daumhost device over any HTTP-compatible transport endpoint
// (reverse SSH tunnel on 127.0.0.1:7700-7709, Go relay endpoint, or future Daumsg gateway).
type Client struct {
	Endpoint device.Endpoint
	HTTP     *http.Client
}

// Discover resolves an active Daumhost endpoint and returns its Hello handshake.
func Discover(ctx context.Context) (*Client, *protocol.HelloResponse, error) {
	if explicit := os.Getenv("DAUMHOST_ENDPOINT"); explicit != "" {
		c := &Client{
			Endpoint: device.Endpoint{BaseURL: explicit, Transport: "endpoint"},
			HTTP:     &http.Client{Timeout: 0},
		}
		hello, err := c.Hello(ctx)
		if err != nil {
			return nil, nil, err
		}
		return c, hello, nil
	}

	ports := protocol.DefaultPorts
	if pStr := os.Getenv("DAUMHOST_PORT"); pStr != "" {
		if p, err := strconv.Atoi(pStr); err == nil {
			ports = []int{p}
		}
	}

	for _, p := range ports {
		probeCtx, cancel := context.WithTimeout(ctx, 1500*time.Millisecond)
		c := &Client{
			Endpoint: device.Endpoint{
				BaseURL:   fmt.Sprintf("http://127.0.0.1:%d", p),
				Port:      p,
				Transport: "loopback-tunnel",
			},
			HTTP: &http.Client{Timeout: 0},
		}
		hello, err := c.Hello(probeCtx)
		cancel()
		if err == nil && hello != nil && hello.Service == "daumhost" {
			c.Endpoint.DeviceID = hello.DeviceID
			return c, hello, nil
		}
	}
	return nil, nil, fmt.Errorf("no worker reachable: daumhost on the device is not running, is paused, or has not connected yet")
}

func (c *Client) Hello(ctx context.Context) (*protocol.HelloResponse, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, c.Endpoint.BaseURL+"/hello", nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set(protocol.Header, strconv.Itoa(protocol.Version))
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("worker answered HTTP %d", resp.StatusCode)
	}
	var h protocol.HelloResponse
	if err := json.NewDecoder(resp.Body).Decode(&h); err != nil {
		return nil, err
	}
	return &h, nil
}

func (c *Client) PostJSON(ctx context.Context, path string, body []byte) (int, []byte, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.Endpoint.BaseURL+path, bytes.NewReader(body))
	if err != nil {
		return 0, nil, err
	}
	req.Header.Set(protocol.Header, strconv.Itoa(protocol.Version))
	req.Header.Set("Content-Type", "application/json")
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return 0, nil, err
	}
	defer resp.Body.Close()
	data, err := io.ReadAll(resp.Body)
	return resp.StatusCode, data, err
}

func (c *Client) PostStream(ctx context.Context, path string, body []byte, gzipped bool, onStep func(protocol.StreamEvent)) (int, json.RawMessage, []byte, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.Endpoint.BaseURL+path, bytes.NewReader(body))
	if err != nil {
		return 0, nil, nil, err
	}
	req.Header.Set(protocol.Header, strconv.Itoa(protocol.Version))
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Accept", "application/x-ndjson")
	if gzipped {
		req.Header.Set("Content-Encoding", "gzip")
	}
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return 0, nil, nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		raw, _ := io.ReadAll(resp.Body)
		return resp.StatusCode, nil, raw, nil
	}
	reply, err := protocol.ReadStream(resp, onStep)
	return resp.StatusCode, reply, nil, err
}
