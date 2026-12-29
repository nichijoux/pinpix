package ocr

import (
	"image"
	"image/color"
	"image/draw"
	"math"
	"slices"
	"testing"

	"pinpix/internal/winapi"
)

func TestCTCRepeatsBlanksAndScores(t *testing.T) {
	dict := parseCharacterList("中\r\nA\r\n\r\n")
	if !slices.Equal(dict, []string{"", "中", "A", " "}) {
		t.Fatalf("dictionary %q", dict)
	}
	// Repeats extend a span without contributing to the average score.
	// A blank permits the same glyph to start a second span.
	const classes = 5
	best := []int{1, 1, 0, 1, 3, 2, 2, 4}
	prob := make([]float32, len(best)*classes)
	for i, p := range []float32{.8, .99, 1, .6, .7, .9, .99, 1} {
		prob[i*classes+best[i]] = p
	}
	text, score, spans := decodeCTCWithSpans(prob, len(best), classes, dict)
	want := []ctcChar{{"中", 0, 2}, {"中", 3, 4}, {" ", 4, 5}, {"A", 5, 7}}
	if text != "中中 A" || math.Abs(float64(score)-.75) > 1e-6 || !slices.Equal(spans, want) {
		t.Fatalf("decoded %q score %g spans %v", text, score, spans)
	}
	for _, invalid := range [][]float32{nil, prob[:len(prob)-1], make([]float32, len(prob))} {
		if text, score, spans := decodeCTCWithSpans(invalid, len(best), classes, dict); text != "" || score != 0 || spans != nil {
			t.Fatal("empty or truncated tensor produced text")
		}
	}
}

func TestAlignmentPaddingGapsAndLineOrder(t *testing.T) {
	chars := []ctcChar{{"A", 0, 1}, {"B", 1, 2}, {" ", 2, 3}, {"中", 3, 5}, {"文", 7, 8}}
	got := ctcSpansToWords(textBox{X0: 16, Y0: 13, X1: 96, Y1: 36}, 16, 80, 22, 80, 160, 16, chars, 3)
	want := []winapi.OCRWord{
		{Text: "AB", Line: 3, Rect: image.Rect(0, 0, 21, 20)},
		{Text: "中", Line: 3, Rect: image.Rect(30, 0, 50, 20)},
		{Text: "文", Line: 3, Rect: image.Rect(65, 0, 80, 20)},
	}
	if !slices.Equal(got, want) {
		t.Fatalf("boxes %v, want %v", got, want)
	}
	items := []struct {
		box  textBox
		text string
	}{
		{textBox{X0: 34, Y0: 40, X1: 60, Y1: 60}, "B"},
		{textBox{X0: 49, Y0: 1, X1: 64, Y1: 21}, "字"},
		{textBox{X0: 18, Y0: 4, X1: 34, Y1: 24}, "文"},
		{textBox{X0: 4, Y0: 40, X1: 33, Y1: 60}, "A"},
		{textBox{X0: 0, Y0: 1, X1: 16, Y1: 21}, "中"},
	}
	if got := assembleReadingLines(items); !slices.Equal(got, []string{"中文 字", "A B"}) {
		t.Fatalf("lines %q", got)
	}
}

func TestDetectionExpansionAndInputChannels(t *testing.T) {
	mask := make([]float32, 40*20)
	for y := 5; y < 13; y++ {
		for x := 4; x < 14; x++ {
			mask[y*40+x] = 1
		}
	}
	mask[18*40+35] = 1 // A lone hot pixel must not become a word.
	boxes := extractTextBoxes(mask, 40, 20, 80, 40)
	if len(boxes) != 1 || boxes[0] != (textBox{X0: 0, Y0: 0, X1: 38, Y1: 36, Score: 2.0 / 3}) {
		t.Fatalf("detector boxes: %+v", boxes)
	}
	if len(extractTextBoxes(mask[:600], 40, 20, 80, 40)) != 0 {
		t.Fatal("truncated mask accepted")
	}
	src := image.NewRGBA(image.Rect(0, 0, 80, 32))
	draw.Draw(src, src.Rect, image.NewUniform(color.RGBA{R: 255, G: 0, B: 51, A: 255}), image.Point{}, draw.Src)
	out, w, h := preprocessDet(src)
	if w != 160 || h != 64 || len(out) != 3*w*h || out[0] != -.6 || out[w*h] != -1 || out[2*w*h] != 1 {
		t.Fatalf("BGR detector layout %dx%d", w, h)
	}
	row := make([]float32, 3*4)
	fillRecCropBGR(src, row, 2, 4, 1)
	if !slices.Equal(row, []float32{-.6, -.6, 0, 0, -1, -1, 0, 0, 1, 1, 0, 0}) {
		t.Fatalf("recognition padding %v", row)
	}
}
