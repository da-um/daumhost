package main

import (
	"os"

	"github.com/daum110715/daumhost/server/internal/cli"
)

func main() {
	os.Exit(cli.Run(os.Args[0], os.Args[1:]))
}
