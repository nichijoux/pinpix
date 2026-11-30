// Package storage keeps application-owned data beside the executable whenever
// possible. It never changes the process working directory or system TEMP.
package storage

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"log/slog"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

// Paths describes the selected data directory and any permission fallback.
type Paths struct {
	Root           string
	Legacy         string
	FallbackReason error
}

func (p Paths) Settings() string { return filepath.Join(p.Root, "settings.json") }
func (p Paths) OCR() string      { return filepath.Join(p.Root, "ocr") }
func (p Paths) Logs() string     { return filepath.Join(p.Root, "logs") }
func (p Paths) Updates() string  { return filepath.Join(p.Root, "updates") }
func (p Paths) Captures() string { return filepath.Join(p.Root, "captures") }
func (p Paths) Cache() string    { return filepath.Join(p.Root, "cache") }
func (p Paths) Temp() string     { return filepath.Join(p.Root, "temp") }

var initialize = sync.OnceValues(func() (Paths, error) {
	exe, err := os.Executable()
	if err != nil {
		return Paths{}, fmt.Errorf("locate executable: %w", err)
	}
	config, _ := os.UserConfigDir()
	legacy := ""
	if config != "" {
		legacy = filepath.Join(config, "PinPix")
	}
	workingDir, _ := os.Getwd()
	return resolve(executableDir(exe, workingDir), legacy, os.Getenv("PINPIX_DATA_DIR"))
})

// go run's executable is temporary and deleted on exit. Keep development data
// in the working directory instead; test binaries deliberately stay isolated.
func executableDir(exe, workingDir string) string {
	dir := filepath.Dir(exe)
	name := strings.TrimSuffix(strings.ToLower(filepath.Base(exe)), ".exe")
	if workingDir == "" || strings.HasSuffix(name, ".test") {
		return dir
	}
	temp := os.Getenv("GOTMPDIR")
	if temp == "" {
		temp = os.TempDir()
	}
	if rel, err := filepath.Rel(temp, dir); err != nil || !filepath.IsLocal(rel) {
		return dir
	}
	for parent := dir; ; parent = filepath.Dir(parent) {
		base := filepath.Base(parent)
		if suffix, ok := strings.CutPrefix(base, "go-build"); ok && suffix != "" &&
			strings.Trim(suffix, "0123456789") == "" {
			return workingDir
		}
		if filepath.Dir(parent) == parent {
			return dir
		}
	}
}

// Initialize chooses and verifies a writable data directory once per process.
// PINPIX_DATA_DIR overrides the default; an invalid override is an error rather
// than silently filling a different drive.
func Initialize() (Paths, error) { return initialize() }

// Default returns the same paths used at startup. Initialize exposes any error
// before the real application is constructed; constructors can use these paths.
func Default() Paths {
	p, _ := Initialize()
	return p
}

func resolve(install, legacy, override string) (Paths, error) {
	p := Paths{Root: filepath.Join(install, "data"), Legacy: legacy}
	if strings.TrimSpace(override) != "" {
		root, err := filepath.Abs(override)
		if err != nil {
			return p, err
		}
		p.Root = root
		return p, writable(p.Root)
	}
	if err := writable(p.Root); err != nil {
		p.FallbackReason = err
		if legacy == "" {
			return p, fmt.Errorf("installation data directory is not writable and no user directory is available: %w", err)
		}
		p.Root = legacy
		if err := writable(p.Root); err != nil {
			return p, fmt.Errorf("no writable data directory: %w", errors.Join(p.FallbackReason, err))
		}
	}
	return p, nil
}

func writable(dir string) error {
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return err
	}
	f, err := os.CreateTemp(dir, ".write-check-*")
	if err != nil {
		return err
	}
	closeErr := f.Close()
	return errors.Join(closeErr, os.Remove(f.Name()))
}

// WriteFile replaces a file only after a complete, synced write beside it.
// Settings contain credentials, so temporary and final files are private.
func WriteFile(path string, data []byte) error {
	return writeAtomic(path, func(w io.Writer) error {
		_, err := w.Write(data)
		return err
	})
}

func writeAtomic(path string, write func(io.Writer) error) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return err
	}
	f, err := os.CreateTemp(filepath.Dir(path), ".pinpix-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	if err := write(f); err != nil {
		f.Close()
		return err
	}
	if err := f.Sync(); err != nil {
		f.Close()
		return err
	}
	if err := f.Close(); err != nil {
		return err
	}
	return os.Rename(f.Name(), path)
}

// MigrateLegacy moves only PinPix's old configuration and model files, never
// user exports. Existing destination files win. A cross-drive move copies via
// a temporary file and removes the source only after the copy is committed.
func MigrateLegacy(p Paths) error {
	if p.Legacy == "" || filepath.Clean(p.Legacy) == filepath.Clean(p.Root) {
		return nil
	}
	oldOCR := filepath.Join(p.Legacy, "ocr")
	if rel, err := filepath.Rel(oldOCR, p.Root); err == nil && filepath.IsLocal(rel) {
		return fmt.Errorf("data directory cannot be inside the legacy OCR directory: %s", p.Root)
	}
	if err := migrateFile(filepath.Join(p.Legacy, "settings.json"), p.Settings()); err != nil {
		return err
	}
	err := filepath.WalkDir(oldOCR, func(path string, entry fs.DirEntry, err error) error {
		if os.IsNotExist(err) {
			return nil
		}
		if err != nil {
			return err
		}
		if entry.IsDir() {
			return nil
		}
		if !entry.Type().IsRegular() {
			return fmt.Errorf("refusing to migrate non-regular file: %s", path)
		}
		rel, err := filepath.Rel(oldOCR, path)
		if err != nil {
			return err
		}
		return migrateFile(path, filepath.Join(p.OCR(), rel))
	})
	// Remove only empty legacy directories, not unrelated files.
	_ = os.Remove(oldOCR)
	_ = os.Remove(p.Legacy)
	return err
}

func migrateFile(src, dst string) error {
	info, err := os.Lstat(src)
	if os.IsNotExist(err) {
		return nil
	}
	if err != nil {
		return err
	}
	if !info.Mode().IsRegular() {
		return fmt.Errorf("refusing to migrate non-regular file: %s", src)
	}
	if info, err := os.Stat(dst); err == nil {
		if !info.Mode().IsRegular() {
			return fmt.Errorf("migration destination is not a regular file: %s", dst)
		}
		return nil // never overwrite newer settings or installed models
	} else if !os.IsNotExist(err) {
		return err
	}
	if err := os.MkdirAll(filepath.Dir(dst), 0o700); err != nil {
		return err
	}
	if err := os.Rename(src, dst); err == nil {
		slog.Info("migrated application data", "source", src, "destination", dst)
		return nil
	}
	return copyAndRemove(src, dst, info.Size())
}

func copyAndRemove(src, dst string, expectedSize int64) error {
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer in.Close()
	if err := writeAtomic(dst, func(w io.Writer) error {
		n, err := io.Copy(w, in)
		if err == nil && n != expectedSize {
			err = io.ErrUnexpectedEOF
		}
		return err
	}); err != nil {
		return fmt.Errorf("migrate %s: %w", src, err)
	}
	if err := in.Close(); err != nil {
		return err
	}
	if err := os.Remove(src); err != nil {
		slog.Warn("data copied but legacy source could not be removed", "path", src, "error", err)
	}
	slog.Info("migrated application data", "source", src, "destination", dst)
	return nil
}

// CleanupUpdates removes only old update executables and interrupted downloads.
// It leaves recent installers alone because one may still be running.
func CleanupUpdates(dir string, now time.Time) {
	entries, err := os.ReadDir(dir)
	if err != nil && !os.IsNotExist(err) {
		slog.Warn("cannot inspect update cache", "path", dir, "error", err)
	}
	for _, entry := range entries {
		ext := strings.ToLower(filepath.Ext(entry.Name()))
		if !entry.Type().IsRegular() || (ext != ".exe" && ext != ".part") {
			continue
		}
		info, err := entry.Info()
		if err != nil || now.Sub(info.ModTime()) < 7*24*time.Hour {
			continue
		}
		path := filepath.Join(dir, entry.Name())
		if err := os.Remove(path); err != nil {
			slog.Warn("cannot remove expired update cache", "path", path, "error", err)
		} else {
			slog.Info("removed expired update cache", "path", path, "bytes", info.Size())
		}
	}
}
