package ocr

import (
	"context"
	"image"
	"image/color"
	"image/draw"
	"os"
	"testing"
	"time"
)

// Opt in to using the selected application data model directory. "download" also exercises
// downloading and SHA256 verification against the configured asset sources.
func TestPPOCRv6Integration(t *testing.T) {
	mode := os.Getenv("PINPIX_OCR_INTEGRATION")
	if mode != "verify" && mode != "download" {
		t.Skip("set PINPIX_OCR_INTEGRATION=verify or download to use the installed engine")
	}
	dir := DefaultModelDir()
	if mode == "download" {
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Minute)
		defer cancel()
		lastStage := ""
		err := DownloadPPOCRv6(ctx, dir, func(p DownloadProgress) {
			if p.Stage != lastStage {
				t.Log(p.Stage)
				lastStage = p.Stage
			}
		})
		if err != nil {
			t.Fatal(err)
		}
	}
	if !Installed(dir) {
		t.Fatal("PP-OCRv6 runtime or models are missing")
	}
	engine := NewPPOCREngine(dir)
	defer engine.Release()
	// A short wide blank image runs detection and the single-line recognition
	// fallback, covering both model sessions and the embedded character table.
	img := image.NewRGBA(image.Rect(0, 0, 320, 80))
	draw.Draw(img, img.Bounds(), image.NewUniform(color.White), image.Point{}, draw.Src)
	if _, err := engine.Recognize(img); err != nil {
		t.Fatalf("installed engine inference failed: %v", err)
	}
	t.Log("Installed PP-OCRv6 detection and recognition inference succeeded")
}
