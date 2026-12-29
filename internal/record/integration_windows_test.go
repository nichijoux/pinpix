package record

import (
	"bytes"
	"os"
	"path/filepath"
	"testing"
)

// Opt in to the installed Media Foundation codecs and produce synthetic
// fixtures for independent frame-by-frame decoder checks.
func TestRecordingIntegration(t *testing.T) {
	dir := os.Getenv("PINPIX_RECORD_TEST_DIR")
	if dir == "" {
		t.Skip("set PINPIX_RECORD_TEST_DIR to an empty directory to export codec fixtures")
	}
	if err := os.MkdirAll(dir, 0700); err != nil {
		t.Fatal(err)
	}
	c := &Clip{Width: 160, Height: 96, FPS: 10}
	defer c.Close()
	writer := frameWriter{clip: c, dir: t.TempDir(), remaining: 0}
	for _, img := range animationFrames() {
		if err := writer.append(img); err != nil {
			t.Fatal(err)
		}
	}
	for _, format := range []Format{FormatGIF, FormatAPNG, FormatWebP, FormatMP4} {
		t.Run(string(format), func(t *testing.T) {
			path := filepath.Join(dir, "pinpix-synthetic."+string(format))
			if err := c.Export(path, format); err != nil {
				t.Fatal(err)
			}
			if format == FormatMP4 {
				raw, err := os.ReadFile(path)
				if err != nil {
					t.Fatal(err)
				}
				for _, box := range []string{"ftyp", "moov", "mdat", "avc1"} {
					if !bytes.Contains(raw, []byte(box)) {
						t.Fatalf("missing MP4 %s", box)
					}
				}
			}
		})
	}
}
