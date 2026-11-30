package updater

import (
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestDownloadAssetUsesSelectedDirectory(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte("installer payload"))
	}))
	defer server.Close()
	dir := filepath.Join(t.TempDir(), "data", "updates")
	rel := &ReleaseInfo{AssetName: "PinPix-setup.exe", DownloadURL: server.URL}
	path, err := downloadAssetTo(context.Background(), rel, dir, nil)
	if err != nil {
		t.Fatal(err)
	}
	if path != filepath.Join(dir, rel.AssetName) {
		t.Fatalf("download escaped selected directory: %s", path)
	}
	raw, err := os.ReadFile(path)
	if err != nil || string(raw) != "installer payload" {
		t.Fatalf("unexpected download: %q (%v)", raw, err)
	}
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) != 1 {
		t.Fatalf("partial file left behind: %v (%v)", entries, err)
	}
}

func TestDownloadAssetRejectsPathTraversal(t *testing.T) {
	for _, name := range []string{"../escape.exe", `..\escape.exe`, "C:escape.exe", "/escape.exe", ".", ".."} {
		t.Run(name, func(t *testing.T) {
			_, err := downloadAssetTo(context.Background(), &ReleaseInfo{
				AssetName: name, DownloadURL: "https://example.invalid",
			}, t.TempDir(), nil)
			if err == nil || !strings.Contains(err.Error(), "filename") {
				t.Fatalf("invalid asset filename was accepted: %v", err)
			}
		})
	}
}

func TestDownloadAssetCleansInterruptedTransfer(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", "1000")
		_, _ = w.Write([]byte("truncated"))
	}))
	defer server.Close()
	dir := t.TempDir()
	_, err := downloadAssetTo(context.Background(), &ReleaseInfo{
		AssetName: "PinPix.exe", DownloadURL: server.URL,
	}, dir, nil)
	if err == nil {
		t.Fatal("interrupted transfer unexpectedly succeeded")
	}
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) != 0 {
		t.Fatalf("failed download left temporary files: %v (%v)", entries, err)
	}
}
