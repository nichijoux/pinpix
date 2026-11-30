package main

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"
)

func TestGenerateDoesNotInitializeRuntimeData(t *testing.T) {
	dir := t.TempDir()
	blocker := filepath.Join(dir, "not-a-directory")
	if err := os.WriteFile(blocker, []byte("do not touch"), 0o600); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestGenerateStartupHelper$")
	cmd.Env = append(os.Environ(),
		"PINPIX_TEST_GENERATE=1",
		"MYGO_GENERATE="+filepath.Join(dir, "client.ts"),
		"PINPIX_DATA_DIR="+filepath.Join(blocker, "data"),
	)
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("client generation touched runtime storage: %v\n%s", err, output)
	}
}

func TestGenerateStartupHelper(t *testing.T) {
	if os.Getenv("PINPIX_TEST_GENERATE") != "1" {
		return
	}
	if err := run(); err != nil {
		t.Fatal(err)
	}
}
