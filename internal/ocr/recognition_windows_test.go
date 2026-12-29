//go:build windows

package ocr

import (
	"image"
	"image/draw"
	"image/png"
	"os"
	"strings"
	"testing"
	"testing/synctest"
	"time"

	"pinpix/internal/winapi"
)

// This image contains only the two printed lines below. Both polarities
// use the same coordinates. No screen, camera or clipboard is sampled.
func printedSample(t *testing.T, dark bool) *image.RGBA {
	t.Helper()
	f, err := os.Open("../../testdata/behavior/ocr-zh-en.png")
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	img, err := png.Decode(f)
	if err != nil {
		t.Fatal(err)
	}
	src := image.NewRGBA(img.Bounds())
	draw.Draw(src, src.Rect, img, image.Point{}, draw.Src)
	if dark {
		for i := range src.Pix {
			if i%4 != 3 {
				src.Pix[i] = 255 - src.Pix[i]
			}
		}
	}
	return src
}

func checkPrintedText(t *testing.T, got winapi.OCRResult, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
	if got.Text != "截图测试 2026\nPinPix 12345" || len(got.Lines) != 2 || strings.Join(got.Lines, "\n") != got.Text {
		t.Fatalf("unexpected printed lines: %q", got.Lines)
	}
	// WinRT may segment Chinese by character, PP-OCR groups it into a word.
	// Each output box must cover actual source text in the correct band.
	var words [2]string
	for _, w := range got.Words {
		if w.Line < 0 || w.Line > 1 || w.Rect.Empty() || !w.Rect.In(image.Rect(0, 0, 560, 200)) ||
			!w.Rect.Overlaps(image.Rect(35, 36+83*w.Line, 390, 90+83*w.Line)) {
			t.Fatalf("word outside its line in source coordinates: %+v", w)
		}
		words[w.Line] += w.Text
	}
	if words != [2]string{"截图测试2026", "PinPix12345"} {
		t.Fatalf("text not represented by boxes: %q", words)
	}
}

func TestWinRTPrintedText(t *testing.T) {
	if os.Getenv("PINPIX_WINRT_OCR_TEST") != "zh-CN" {
		t.Skip("opt in with PINPIX_WINRT_OCR_TEST=zh-CN on Windows with Chinese OCR")
	}
	for _, dark := range []bool{false, true} {
		got, err := winapi.RecognizeImage(printedSample(t, dark))
		checkPrintedText(t, got, err)
	}
}

func TestPPOCRPrintedTextAndIdleReload(t *testing.T) {
	if os.Getenv("PINPIX_OCR_INTEGRATION") != "verify" || os.Getenv("PINPIX_DATA_DIR") == "" {
		t.Skip("verify with an explicit PINPIX_DATA_DIR containing the test models")
	}
	dir := DefaultModelDir()
	light, dark := printedSample(t, false), printedSample(t, true)
	// Sessions and inference are real. Only the idle interval is simulated.
	synctest.Test(t, func(t *testing.T) {
		e := NewPPOCREngine(dir)
		defer e.Release()
		type resources struct {
			rt       *ortRuntime
			det, rec *ortSession
			dict     bool
			timer    bool
		}
		// Reading the handles must also synchronize with the timer callback.
		// Advancing the fake clock alone gives no happens-before guarantee.
		snapshot := func() resources {
			e.mu.Lock()
			defer e.mu.Unlock()
			return resources{e.rt, e.detSess, e.recSess, e.charList != nil, e.idleTimer != nil}
		}
		recognize := func(img *image.RGBA) {
			t.Helper()
			got, err := e.Recognize(img)
			checkPrintedText(t, got, err)
		}
		recognize(light)
		warm := snapshot()
		if warm.rt == nil || warm.det == nil || warm.rec == nil || !warm.dict || !warm.timer {
			t.Fatal("missing runtime, models, dictionary or idle timer")
		}
		time.Sleep(59 * time.Second)
		recognize(dark)
		time.Sleep(59 * time.Second)
		synctest.Wait()
		if snapshot() != warm {
			t.Fatal("warm recognition did not reuse and extend the sessions")
		}
		time.Sleep(time.Second)
		synctest.Wait()
		if snapshot() != (resources{}) {
			t.Fatal("idle unload kept a model resource")
		}
		recognize(light)
		e.Release()
		e.Release()
		if snapshot() != (resources{}) {
			t.Fatal("explicit release kept a model resource")
		}
	})
}
