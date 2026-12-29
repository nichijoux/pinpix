package logging

import (
	"bytes"
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"
)

func TestCrashLogRotationBoundary(t *testing.T) {
	// Reuse the existing child so crash redirection and the process-wide
	// logger never target a file in the parent test process.
	for _, size := range []int{1 << 20, 1<<20 + 1} {
		dir := t.TempDir()
		path := filepath.Join(dir, "crash.log")
		old := bytes.Repeat([]byte("a"), size)
		if err := os.WriteFile(path, old, 0600); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path+".1", []byte("older"), 0600); err != nil {
			t.Fatal(err)
		}
		ctx, cancel := context.WithTimeout(t.Context(), 15*time.Second)
		cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestLoggingPanicHelper$")
		cmd.Env = append(os.Environ(), "PINPIX_TEST_LOGGING_DIR="+dir)
		err := cmd.Run()
		cancel()
		if err == nil {
			t.Fatal("expected panic in child")
		}
		active, err := os.ReadFile(path)
		if err != nil || !bytes.Contains(active, []byte("panic: crash capture marker")) {
			t.Fatalf("panic not appended: %v", err)
		}
		prev, err := os.ReadFile(path + ".1")
		if err != nil {
			t.Fatal(err)
		}
		if size == 1<<20 {
			if !bytes.HasPrefix(active, old) || string(prev) != "older" {
				t.Fatal("rotated at exactly 1 MiB")
			}
		} else if !bytes.Equal(prev, old) || bytes.HasPrefix(active, old) {
			t.Fatal("oversized crash log was not moved to the one backup")
		}
	}
}
