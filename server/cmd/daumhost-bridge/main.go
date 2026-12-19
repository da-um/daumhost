package main

import (
	"fmt"
	"os"
	"strings"

	"github.com/daum110715/daumhost/server/internal/relay"
)

func main() {
	token := strings.TrimSpace(os.Getenv("BRIDGE_TOKEN"))
	listenPort := strings.TrimSpace(os.Getenv("BRIDGE_PORT"))
	if listenPort == "" {
		listenPort = "7720"
	}
	listenHost := strings.TrimSpace(os.Getenv("BRIDGE_HOST"))
	if listenHost == "" {
		listenHost = "127.0.0.1"
	}
	sshPort := strings.TrimSpace(os.Getenv("SSH_PORT"))
	if sshPort == "" {
		sshPort = "22"
	}
	var initialKeys []string
	if raw := strings.TrimSpace(os.Getenv("RELAY_AUTHORIZED_KEYS")); raw != "" {
		for _, k := range strings.Split(raw, ",") {
			if k = strings.TrimSpace(k); k != "" {
				initialKeys = append(initialKeys, k)
			}
		}
	}

	srv, err := relay.NewBridgeServer(relay.BridgeConfig{
		Token:              token,
		ListenAddr:         fmt.Sprintf("%s:%s", listenHost, listenPort),
		SSHAddr:            fmt.Sprintf("127.0.0.1:%s", sshPort),
		PairToken:          strings.TrimSpace(os.Getenv("RELAY_PAIR_TOKEN")),
		AuthorizedKeysFile: strings.TrimSpace(os.Getenv("RELAY_AUTHORIZED_KEYS_FILE")),
		AuthorizedKeys:     initialKeys,
	})
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	if err := srv.ListenAndServe(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
