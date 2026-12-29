package storage

import (
	"errors"
	"io"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestDataPathsAndAtomicFailure(t *testing.T) {
	root := t.TempDir()
	t.Chdir(root)
	p, err := resolve("install", "legacy", "测试 data")
	if err != nil || p.Root != filepath.Join(root, "测试 data") {
		t.Fatalf("relative override: %+v %v", p, err)
	}
	for name, path := range map[string]string{
		"settings.json": p.Settings(), "captures": p.Captures(), "logs": p.Logs(), "temp": p.Temp(),
		"updates": p.Updates(), "cache": p.Cache(), "ocr": p.OCR(),
	} {
		if path != filepath.Join(p.Root, name) {
			t.Errorf("%s path = %s", name, path)
		}
	}
	writeTestFile(t, p.Settings(), "previous")
	err = writeAtomic(p.Settings(), func(w io.Writer) error {
		if _, err := io.WriteString(w, "partial"); err != nil {
			return err
		}
		return io.ErrShortWrite
	})
	if !errors.Is(err, io.ErrShortWrite) {
		t.Fatalf("write error lost: %v", err)
	}
	if got, err := os.ReadFile(p.Settings()); err != nil || string(got) != "previous" {
		t.Fatalf("damaged previous settings: %v", err)
	}
	if entries, err := os.ReadDir(p.Root); err != nil || len(entries) != 1 {
		t.Fatalf("temporary settings left: %v %v", entries, err)
	}
}

func TestCleanupExactAgeRegularFilesOnly(t *testing.T) {
	now := time.Date(2025, 1, 10, 0, 0, 0, 0, time.UTC)
	expired := now.Add(-7 * 24 * time.Hour)
	dir := t.TempDir()
	for _, tc := range []struct {
		name   string
		stamp  time.Time
		remove bool
	}{
		{"exact.EXE", expired, true}, {"exact.PaRt", expired, true}, {"new.exe", expired.Add(time.Second), false},
		{"future.part", now.Add(time.Hour), false}, {"not.exe.txt", expired, false}, {"folder.exe/keep.exe", expired, false},
	} {
		path := filepath.Join(dir, tc.name)
		writeTestFile(t, path, "fixture")
		if err := os.Chtimes(path, tc.stamp, tc.stamp); err != nil {
			t.Fatal(err)
		}
		CleanupUpdates(dir, now)
		_, err := os.Stat(path)
		if (tc.remove && !os.IsNotExist(err)) || (!tc.remove && err != nil) {
			t.Errorf("cleanup %q: %v", tc.name, err)
		}
	}
}
