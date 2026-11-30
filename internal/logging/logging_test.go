package logging

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"log"
	"log/slog"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
)

func TestRotatingWriterBoundsAndReopen(t *testing.T) {
	path := filepath.Join(t.TempDir(), "pinpix.log")
	w, err := newWriter(path, 64, 3)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 10; i++ {
		if _, err := fmt.Fprintf(w, "%02d: %s\n", i, strings.Repeat("x", 40)); err != nil {
			t.Fatal(err)
		}
	}
	if err := w.Close(); err != nil {
		t.Fatal(err)
	}
	files, err := filepath.Glob(path + "*")
	if err != nil || len(files) != 4 {
		t.Fatalf("expected active log plus three backups: %v (%v)", files, err)
	}
	for _, file := range files {
		info, err := os.Stat(file)
		if err != nil || info.Size() > 64 {
			t.Fatalf("log exceeds its limit: %s (%v)", file, err)
		}
	}
	raw, err := os.ReadFile(path)
	if err != nil || !strings.HasPrefix(string(raw), "09:") {
		t.Fatalf("active log did not retain the latest message: %q (%v)", raw, err)
	}
	w, err = newWriter(path, 64, 3)
	if err != nil {
		t.Fatal(err)
	}
	defer w.Close()
	if _, err := w.Write(bytes.Repeat([]byte("y"), 200)); err != nil {
		t.Fatal(err)
	}
	if info, err := os.Stat(path); err != nil || info.Size() > 64 {
		t.Fatalf("oversized entry exceeded limit: %v (%v)", info, err)
	}
}

func TestRotatingWriterRecoversAfterRotationFailure(t *testing.T) {
	path := filepath.Join(t.TempDir(), "pinpix.log")
	w, err := newWriter(path, 16, 1)
	if err != nil {
		t.Fatal(err)
	}
	defer w.Close()
	if _, err := w.Write([]byte("first log line\n")); err != nil {
		t.Fatal(err)
	}
	blocker := filepath.Join(path+".1", "keep")
	if err := os.MkdirAll(filepath.Dir(blocker), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(blocker, []byte("block rotation"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := w.Write([]byte("next log line\n")); err == nil {
		t.Fatal("expected blocked rotation to fail")
	}
	if err := os.RemoveAll(path + ".1"); err != nil {
		t.Fatal(err)
	}
	if _, err := w.Write([]byte("recovered\n")); err != nil {
		t.Fatalf("logging stayed disabled after rotation failure: %v", err)
	}
	if err := w.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := w.Write([]byte("after close")); !errors.Is(err, os.ErrClosed) {
		t.Fatalf("closed writer unexpectedly reopened: %v", err)
	}
}

func TestRotatingWriterConcurrent(t *testing.T) {
	path := filepath.Join(t.TempDir(), "pinpix.log")
	w, err := newWriter(path, 1024, 3)
	if err != nil {
		t.Fatal(err)
	}
	defer w.Close()
	var wg sync.WaitGroup
	for i := 0; i < 12; i++ {
		wg.Go(func() {
			for j := 0; j < 20; j++ {
				if _, err := fmt.Fprintln(w, "concurrent message"); err != nil {
					t.Error(err)
				}
			}
		})
	}
	wg.Wait()
}

func TestRemoteErrorDoesNotExposeProviderContent(t *testing.T) {
	for _, tc := range []struct {
		err  error
		want string
	}{
		{errors.New("HTTP 401: secret-key screenshot-body"), "HTTP 401"},
		{errors.New("Post https://host/?key=secret-key: screenshot-body"), "remote request failed"},
		{fmt.Errorf("timeout: %w", context.DeadlineExceeded), "request timed out"},
		{context.Canceled, "request canceled"},
	} {
		got := RemoteError(tc.err)
		if !strings.HasPrefix(got, tc.want) || strings.Contains(got, "secret-key") || strings.Contains(got, "screenshot-body") {
			t.Fatalf("unsafe error details: %q", got)
		}
	}
}

func TestLoggingCapturesDiagnosticsAndRuntimePanic(t *testing.T) {
	dir := t.TempDir()
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestLoggingPanicHelper$")
	cmd.Env = append(os.Environ(), "PINPIX_TEST_LOGGING_DIR="+dir)
	if output, err := cmd.CombinedOutput(); err == nil {
		t.Fatalf("panic helper unexpectedly succeeded: %s", output)
	}
	raw, err := os.ReadFile(filepath.Join(dir, "pinpix.log"))
	if err != nil || !strings.Contains(string(raw), "standard logger marker") ||
		!strings.Contains(string(raw), "structured logger marker") {
		t.Fatalf("diagnostic logs not captured: %q (%v)", raw, err)
	}
	raw, err = os.ReadFile(filepath.Join(dir, "crash.log"))
	if err != nil || !strings.Contains(string(raw), "panic: crash capture marker") ||
		!strings.Contains(string(raw), "TestLoggingPanicHelper") {
		t.Fatalf("panic stack not captured: %q (%v)", raw, err)
	}
}

func TestLoggingPanicHelper(t *testing.T) {
	dir := os.Getenv("PINPIX_TEST_LOGGING_DIR")
	if dir == "" {
		return
	}
	closeLog, err := Initialize(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer closeLog()
	log.Print("standard logger marker")
	slog.Info("structured logger marker")
	go func() { panic("crash capture marker") }()
	select {}
}
