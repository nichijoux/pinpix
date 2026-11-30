package storage

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func writeTestFile(t *testing.T, path, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o600); err != nil {
		t.Fatal(err)
	}
}

func TestExecutableDirectoryAvoidsEphemeralGoRunData(t *testing.T) {
	root := t.TempDir()
	t.Setenv("GOTMPDIR", root)
	workingDir := filepath.Join(root, "project")
	for _, tc := range []struct {
		name string
		exe  string
		want string
	}{
		{"installed", filepath.Join(root, "PinPix", "PinPix.exe"), filepath.Join(root, "PinPix")},
		{"go run", filepath.Join(root, "go-build123", "b001", "exe", "pinpix.exe"), workingDir},
		{"go test", filepath.Join(root, "go-build123", "b001", "pinpix.test.exe"), filepath.Join(root, "go-build123", "b001")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := executableDir(tc.exe, workingDir); got != tc.want {
				t.Fatalf("directory = %s, want %s", got, tc.want)
			}
		})
	}
}

func TestResolvePrefersInstallDirectory(t *testing.T) {
	install, legacy := t.TempDir(), t.TempDir()
	p, err := resolve(install, legacy, "")
	if err != nil {
		t.Fatal(err)
	}
	if p.Root != filepath.Join(install, "data") || p.FallbackReason != nil {
		t.Fatalf("unexpected selection: %+v", p)
	}
	for _, path := range []string{p.Settings(), p.OCR(), p.Logs(), p.Updates(), p.Captures(), p.Cache(), p.Temp()} {
		rel, err := filepath.Rel(p.Root, path)
		if err != nil || strings.HasPrefix(rel, "..") {
			t.Fatalf("path is outside data directory: %s", path)
		}
	}
	entries, err := os.ReadDir(p.Root)
	if err != nil || len(entries) != 0 {
		t.Fatalf("write probe was not cleaned up: %v (%v)", entries, err)
	}
}

func TestResolveFallbackAndExplicitOverride(t *testing.T) {
	install, legacy := t.TempDir(), t.TempDir()
	writeTestFile(t, filepath.Join(install, "data"), "not a directory")
	p, err := resolve(install, legacy, "")
	if err != nil || p.Root != legacy || p.FallbackReason == nil {
		t.Fatalf("expected writable fallback with reason: %+v (%v)", p, err)
	}
	override := t.TempDir()
	p, err = resolve(install, legacy, override)
	if err != nil || p.Root != override || p.FallbackReason != nil {
		t.Fatalf("explicit override not respected: %+v (%v)", p, err)
	}
	if _, err := resolve(install, legacy, filepath.Join(install, "data")); err == nil {
		t.Fatal("invalid explicit override silently fell back")
	}
	if _, err := resolve(install, "", ""); err == nil {
		t.Fatal("unwritable install without fallback must fail")
	}
}

func TestMigrateLegacyMovesOnlyOwnedData(t *testing.T) {
	p := Paths{Root: t.TempDir(), Legacy: t.TempDir()}
	files := map[string]string{
		"settings.json":         `{"language":"en"}`,
		"ocr/detection.onnx":    "model data",
		"ocr/onnxruntime.dll":   "runtime data",
		"ocr/nested/model.onnx": "nested model data",
	}
	for name, content := range files {
		writeTestFile(t, filepath.Join(p.Legacy, name), content)
	}
	untouched := filepath.Join(p.Legacy, "unrelated.txt")
	writeTestFile(t, untouched, "leave this alone")
	if err := MigrateLegacy(p); err != nil {
		t.Fatal(err)
	}
	for name, want := range files {
		raw, err := os.ReadFile(filepath.Join(p.Root, name))
		if err != nil || string(raw) != want {
			t.Fatalf("migration corrupted %s: %q (%v)", name, raw, err)
		}
		if _, err := os.Stat(filepath.Join(p.Legacy, name)); !os.IsNotExist(err) {
			t.Fatalf("source remains after successful migration: %s (%v)", name, err)
		}
	}
	if _, err := os.Stat(untouched); err != nil {
		t.Fatalf("migration removed unrelated file: %v", err)
	}
	if err := MigrateLegacy(p); err != nil {
		t.Fatalf("migration was not idempotent: %v", err)
	}
}

func TestMigrateLegacyPreservesExistingDestination(t *testing.T) {
	p := Paths{Root: t.TempDir(), Legacy: t.TempDir()}
	writeTestFile(t, filepath.Join(p.Legacy, "settings.json"), "old settings")
	writeTestFile(t, p.Settings(), "new settings")
	if err := MigrateLegacy(p); err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(p.Settings())
	if err != nil || string(raw) != "new settings" {
		t.Fatalf("existing destination was replaced: %q (%v)", raw, err)
	}
	// The conflicting source must not be deleted either.
	if _, err := os.Stat(filepath.Join(p.Legacy, "settings.json")); err != nil {
		t.Fatal(err)
	}
}

func TestMigrationFailureRetainsSource(t *testing.T) {
	p := Paths{Root: filepath.Join(t.TempDir(), "blocked"), Legacy: t.TempDir()}
	writeTestFile(t, p.Root, "file blocking directory creation")
	src := filepath.Join(p.Legacy, "settings.json")
	writeTestFile(t, src, "original settings")
	if err := MigrateLegacy(p); err == nil {
		t.Fatal("expected migration to fail")
	}
	raw, err := os.ReadFile(src)
	if err != nil || string(raw) != "original settings" {
		t.Fatalf("source was damaged on migration failure: %q (%v)", raw, err)
	}
}

func TestCrossDriveCopyCommitsBeforeRemovingSource(t *testing.T) {
	src := filepath.Join(t.TempDir(), "model.onnx")
	dst := filepath.Join(t.TempDir(), "model.onnx")
	writeTestFile(t, src, "complete model")
	if err := copyAndRemove(src, dst, int64(len("complete model"))); err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(dst)
	if err != nil || string(raw) != "complete model" {
		t.Fatalf("copy corrupted data: %q (%v)", raw, err)
	}
	if _, err := os.Stat(src); !os.IsNotExist(err) {
		t.Fatalf("successful copy retained source: %v", err)
	}

	writeTestFile(t, src, "truncated")
	if err := copyAndRemove(src, dst, 1000); err == nil {
		t.Fatal("short migration copy unexpectedly succeeded")
	}
	raw, err = os.ReadFile(dst)
	if err != nil || string(raw) != "complete model" {
		t.Fatalf("short copy replaced valid destination: %q (%v)", raw, err)
	}
	if _, err := os.Stat(src); err != nil {
		t.Fatalf("short copy removed source: %v", err)
	}
}

func TestMigrationRejectsDestinationInsideSource(t *testing.T) {
	legacy := t.TempDir()
	p := Paths{Root: filepath.Join(legacy, "ocr", "data"), Legacy: legacy}
	if err := MigrateLegacy(p); err == nil {
		t.Fatal("recursive migration destination was accepted")
	}
}

func TestWriteFileReplacesAndCleansTemporaryFiles(t *testing.T) {
	path := filepath.Join(t.TempDir(), "settings.json")
	for _, content := range []string{"first settings", "updated settings"} {
		if err := WriteFile(path, []byte(content)); err != nil {
			t.Fatal(err)
		}
		raw, err := os.ReadFile(path)
		if err != nil || string(raw) != content {
			t.Fatalf("unexpected content: %q (%v)", raw, err)
		}
	}
	entries, err := os.ReadDir(filepath.Dir(path))
	if err != nil || len(entries) != 1 {
		t.Fatalf("temporary files leaked: %v (%v)", entries, err)
	}
}

func TestCleanupUpdatesPreservesRecentAndUnrelatedFiles(t *testing.T) {
	dir := t.TempDir()
	now := time.Now()
	for _, name := range []string{"expired.exe", "expired.part", "recent.exe", "keep.txt"} {
		path := filepath.Join(dir, name)
		writeTestFile(t, path, name)
		if name != "recent.exe" {
			old := now.Add(-8 * 24 * time.Hour)
			if err := os.Chtimes(path, old, old); err != nil {
				t.Fatal(err)
			}
		}
	}
	CleanupUpdates(dir, now)
	for _, name := range []string{"expired.exe", "expired.part"} {
		if _, err := os.Stat(filepath.Join(dir, name)); !os.IsNotExist(err) {
			t.Fatalf("expired update remains: %s (%v)", name, err)
		}
	}
	for _, name := range []string{"recent.exe", "keep.txt"} {
		if _, err := os.Stat(filepath.Join(dir, name)); err != nil {
			t.Fatalf("unrelated or recent file removed: %s (%v)", name, err)
		}
	}
}
