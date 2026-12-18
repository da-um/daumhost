package main

import (
	"fmt"
	"log"
	"os"

	"github.com/daum110715/daumhost/server/internal/relay"
)

func main() {
	port := os.Getenv("BRIDGE_PORT")
	if port == "" {
		port = "7720"
	}
	sshPort := os.Getenv("SSH_PORT")
	if sshPort == "" {
		sshPort = "22"
	}
	srv, err := relay.NewBridgeServer(relay.BridgeConfig{
		Token:      os.Getenv("BRIDGE_TOKEN"),
		ListenAddr: fmt.Sprintf("127.0.0.1:%s", port),
		SSHAddr:    fmt.Sprintf("127.0.0.1:%s", sshPort),
	})
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	if err := srv.ListenAndServe(); err != nil {
		log.Fatal(err)
	}
}
