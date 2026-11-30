// Package logging provides bounded diagnostic files without logging user content.
package logging

import (
	"context"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"os"
	"path/filepath"
	"regexp"
	"runtime/debug"
	"sync"
)

const (
	maxLogBytes = 5 << 20
	logBackups  = 3
)

// Initialize captures slog and the standard log package in pinpix.log. Each file
// is at most 5 MiB, with three backups. Runtime panics from any goroutine go to
// crash.log, retained across normal launches and rotated at startup past 1 MiB.
func Initialize(dir string) (func(), error) {
	w, err := newWriter(filepath.Join(dir, "pinpix.log"), maxLogBytes, logBackups)
	if err != nil {
		return nil, err
	}
	crashPath := filepath.Join(dir, "crash.log")
	if info, err := os.Stat(crashPath); err == nil && info.Size() > 1<<20 {
		_ = os.Remove(crashPath + ".1")
		_ = os.Rename(crashPath, crashPath+".1")
	}
	crash, err := os.OpenFile(crashPath, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)
	if err != nil {
		w.Close()
		return nil, err
	}
	if err := debug.SetCrashOutput(crash, debug.CrashOptions{}); err != nil {
		crash.Close()
		w.Close()
		return nil, err
	}
	crash.Close() // SetCrashOutput keeps its own descriptor, including on panic.
	slog.SetDefault(slog.New(slog.NewTextHandler(w, &slog.HandlerOptions{AddSource: true})))
	return func() {
		_ = w.Close()
	}, nil
}

var httpStatus = regexp.MustCompile(`HTTP ([1-5][0-9]{2})`)

// RemoteError describes a failure without retaining URLs, keys, request content
// or a provider's error response (which may echo all of those).
func RemoteError(err error) string {
	switch {
	case err == nil:
		return ""
	case errors.Is(err, context.Canceled):
		return "request canceled"
	case errors.Is(err, context.DeadlineExceeded):
		return "request timed out"
	}
	if status := httpStatus.FindString(err.Error()); status != "" {
		return status
	}
	return fmt.Sprintf("remote request failed (%T); details shown only in UI", err)
}

type rotatingWriter struct {
	mu      sync.Mutex
	path    string
	limit   int64
	backups int
	file    *os.File
	size    int64
	closed  bool
}

func newWriter(path string, limit int64, backups int) (*rotatingWriter, error) {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return nil, err
	}
	w := &rotatingWriter{path: path, limit: limit, backups: backups}
	if err := w.open(); err != nil {
		return nil, err
	}
	return w, nil
}

func (w *rotatingWriter) open() error {
	f, err := os.OpenFile(w.path, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)
	if err != nil {
		return err
	}
	info, err := f.Stat()
	if err != nil {
		f.Close()
		return err
	}
	w.file, w.size = f, info.Size()
	return nil
}

func (w *rotatingWriter) rotate() error {
	f := w.file
	w.file = nil
	if err := f.Close(); err != nil {
		return err
	}
	for i := w.backups; i >= 1; i-- {
		dst := fmt.Sprintf("%s.%d", w.path, i)
		src := w.path
		if i > 1 {
			src = fmt.Sprintf("%s.%d", w.path, i-1)
		}
		if err := os.Remove(dst); err != nil && !os.IsNotExist(err) {
			return err
		}
		if err := os.Rename(src, dst); err != nil && !os.IsNotExist(err) {
			return err
		}
	}
	return w.open()
}

func (w *rotatingWriter) Write(p []byte) (int, error) {
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.closed {
		return 0, os.ErrClosed
	}
	if w.file == nil {
		// Rotation can fail temporarily (e.g. an editor holds a Windows log
		// backup open). Retry on later messages instead of disabling logging.
		if err := w.open(); err != nil {
			return 0, err
		}
	}
	original := len(p)
	// A huge error must not break the disk limit (nor store a whole response).
	if int64(len(p)) > w.limit {
		trimmed := make([]byte, int(w.limit))
		copy(trimmed, p)
		trimmed[len(trimmed)-1] = '\n'
		p = trimmed
	}
	if w.size+int64(len(p)) > w.limit {
		if err := w.rotate(); err != nil {
			return 0, err
		}
	}
	n, err := w.file.Write(p)
	w.size += int64(n)
	if err != nil {
		return n, err
	}
	if n != len(p) {
		return n, io.ErrShortWrite
	}
	return original, nil
}

func (w *rotatingWriter) Close() error {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.closed = true
	if w.file == nil {
		return nil
	}
	err := errors.Join(w.file.Sync(), w.file.Close())
	w.file = nil
	return err
}
