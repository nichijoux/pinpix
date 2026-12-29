//go:build windows

package winapi

import (
	"errors"
	"image"
	"image/color"
	"image/draw"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestWindowsOCRPreparationAndSpacing(t *testing.T) {
	for _, tc := range []struct {
		w, h, maxDim       int
		background, border color.RGBA
		scale              float64
		size               image.Point
	}{
		{100, 40, 0, color.RGBA{10, 20, 30, 255}, color.RGBA{245, 235, 225, 255}, 2.5, image.Pt(298, 148)},
		{160, 64, 4096, color.RGBA{224, 211, 203, 255}, color.RGBA{224, 211, 203, 255}, 2, image.Pt(368, 176)},
		{416, 120, 256, color.RGBA{255, 255, 255, 255}, color.RGBA{255, 255, 255, 255}, 0.5, image.Pt(256, 108)},
	} {
		img := image.NewRGBA(image.Rect(0, 0, tc.w, tc.h))
		draw.Draw(img, img.Rect, image.NewUniform(tc.background), image.Point{}, draw.Src)
		ink := color.RGBA{32, 80, 240, 255}
		draw.Draw(img, img.Rect.Inset(8), image.NewUniform(ink), image.Point{}, draw.Src)
		got, scale, pad := prepareOCRImage(img, tc.maxDim)
		if pad != 24 || scale != tc.scale || got.Rect.Size() != tc.size || got.RGBAAt(0, 0) != tc.border || got.RGBAAt(24, 24) != tc.border {
			t.Fatalf("%dx%d: scale=%v pad=%v bounds=%v background=%v", tc.w, tc.h, scale, pad, got.Rect, got.RGBAAt(0, 0))
		}
		if tc.background != tc.border {
			ink = color.RGBA{223, 175, 15, 255}
		}
		if c := got.RGBAAt(tc.size.X/2, tc.size.Y/2); c != ink {
			t.Fatalf("ink=%v want %v", c, ink)
		}
	}
	for text, want := range map[string]string{
		"  中 文 ， 日 本 語 。 \n": "中文，日本語。",
		"A B 1 中 文 test":     "A B 1 中文 test",
		"字  字\t符":            "字  字\t符",
		"カ タ カ ナ":            "カタカナ",
		"\t ":                "",
	} {
		if got := CleanOCRLine(text); got != want {
			t.Errorf("CleanOCRLine(%q)=%q want %q", text, got, want)
		}
	}
	for _, bad := range []*image.RGBA{nil, image.NewRGBA(image.Rectangle{})} {
		if _, err := RecognizeImage(bad); err == nil || !strings.Contains(err.Error(), "empty image") {
			t.Fatalf("empty OCR input: %v", err)
		}
	}
}

func TestMP4InputChecksBeforeOpeningOutput(t *testing.T) {
	path := filepath.Join(t.TempDir(), "原始.mp4")
	fail := errors.New("synthetic read failure")
	for _, tc := range []struct {
		count, w, h int
		readErr     error
		want        string
	}{
		{0, 0, 0, nil, "no frames"},
		{1, 0, 0, fail, fail.Error()},
		{1, 0, 0, nil, "empty first frame"},
		{2, 15, 64, nil, "frame too small (15x64)"},
		{2, 64, 15, nil, "frame too small (64x15)"},
	} {
		calls := 0
		err := EncodeMP4Frames(path, tc.count, 0, func(idx int) (*image.RGBA, error) {
			calls++
			if idx != 0 || tc.w == 0 {
				return nil, tc.readErr
			}
			return image.NewRGBA(image.Rect(0, 0, tc.w, tc.h)), nil
		})
		if err == nil || !strings.Contains(err.Error(), tc.want) || calls != min(tc.count, 1) || (tc.readErr != nil && !errors.Is(err, fail)) {
			t.Errorf("input %+v read %d frames, error %v", tc, calls, err)
		}
		if _, err := os.Stat(path); !os.IsNotExist(err) {
			t.Fatalf("invalid input created %q: %v", path, err)
		}
	}
}
