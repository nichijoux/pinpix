package ocr

import (
	"archive/zip"
	"image"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestOfflineEngineMissingAndInvalidInput(t *testing.T) {
	if NormalizeEngine("  PPOCRv6 ") != EnginePPOCRv6 || NormalizeEngine("other") != EngineSystem {
		t.Fatal("unexpected engine normalization")
	}
	e := NewPPOCREngine(t.TempDir())
	defer e.Release()
	for _, bad := range []*image.RGBA{nil, image.NewRGBA(image.Rect(0, 0, 1, 30))} {
		if _, err := e.Recognize(bad); err == nil || !strings.Contains(err.Error(), "尺寸过小") {
			t.Fatalf("invalid input: %v", err)
		}
	}
	if _, err := e.Recognize(image.NewRGBA(image.Rect(0, 0, 30, 30))); err == nil || !strings.Contains(err.Error(), "尚未下载") {
		t.Fatalf("missing models: %v", err)
	}
	if e.rt != nil || e.detSess != nil || e.recSess != nil || e.idleTimer != nil {
		t.Fatal("failed recognition retained engine resources")
	}
}

func TestModelFilesAndRuntimeExtraction(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "ocr")
	if err := os.Mkdir(dir, 0700); err != nil {
		t.Fatal(err)
	}
	wheel := func(names ...string) string {
		t.Helper()
		path := filepath.Join(t.TempDir(), "runtime.whl")
		f, err := os.Create(path)
		if err != nil {
			t.Fatal(err)
		}
		defer f.Close()
		z := zip.NewWriter(f)
		for _, name := range names {
			w, err := z.Create(name)
			if err != nil {
				t.Fatal(err)
			}
			if _, err = w.Write(make([]byte, 1024)); err != nil {
				t.Fatal(err)
			}
		}
		if err := z.Close(); err != nil {
			t.Fatal(err)
		}
		return path
	}
	const dll = "onnxruntime/capi/onnxruntime.dll"
	if err := extractORTFromWhl(wheel("foreign/onnxruntime.dll"), dir); err == nil {
		t.Fatal("accepted a wheel without the expected DLL")
	}
	if err := extractORTFromWhl(wheel(dll, "../ignore.dll", "onnxruntime/capi/extra.dll"), dir); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(root, "ignore.dll")); !os.IsNotExist(err) {
		t.Fatal("unexpected file outside model dir")
	}
	if entries, err := os.ReadDir(dir); err != nil || len(entries) != 1 || entries[0].Name() != ortDLLFile {
		t.Fatalf("unexpected extracted files: %v %v", entries, err)
	}
	write := func(name string, n int) {
		t.Helper()
		if err := os.WriteFile(filepath.Join(dir, name), make([]byte, n), 0600); err != nil {
			t.Fatal(err)
		}
	}
	write(detModelFile, 1024)
	write(recModelFile, 1023)
	if Installed(dir) {
		t.Fatal("accepted truncated recognition model")
	}
	write(recModelFile, 1024)
	if !Installed(dir) || DiskUsageBytes(dir) != 3*1024 {
		t.Fatal("provider DLL should be optional")
	}
	if err := extractORTFromWhl(wheel(dll, "onnxruntime/capi/onnxruntime_providers_shared.dll"), dir); err != nil {
		t.Fatal(err)
	}
	write("keep.txt", 15)
	if DiskUsageBytes(dir) != 4*1024 {
		t.Fatal("usage included unrelated files or omitted optional DLL")
	}
	for range 2 {
		if err := Uninstall(dir); err != nil {
			t.Fatal(err)
		}
		if Installed(dir) || DiskUsageBytes(dir) != 0 {
			t.Fatal("uninstall did not release model files")
		}
	}
	if data, err := os.ReadFile(filepath.Join(dir, "keep.txt")); err != nil || len(data) != 15 {
		t.Fatalf("unrelated file lost: %v", err)
	}
}
