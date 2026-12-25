package app

import (
	"fmt"
	"image"
	"image/color"
	"image/draw"
	"math"
	"testing"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/canvas"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

func selectableTestPin() *PinWindow {
	img := image.NewRGBA(image.Rect(0, 0, 600, 240))
	draw.Draw(img, img.Bounds(), image.NewUniform(color.White), image.Point{}, draw.Src)
	return &PinWindow{
		app:      &App{settings: DefaultSettings()},
		kind:     PinKindImage,
		img:      img,
		bmp:      ui.NewBitmap(img),
		baseW:    600,
		baseH:    240,
		scale:    1,
		opacity:  1,
		inkColor: theme.AnnotationSwatches[0],
		ocrReady: true,
		ocrWords: []winapi.OCRWord{
			{Text: "Hello", Rect: image.Rect(50, 100, 120, 125), Line: 0},
			{Text: "world", Rect: image.Rect(150, 100, 220, 125), Line: 0},
			{Text: "Next", Rect: image.Rect(50, 150, 120, 175), Line: 1},
			{Text: "Top", Rect: image.Rect(20, 10, 80, 30), Line: 2},
		},
	}
}

func TestPinNoDefaultHoverToolbar(t *testing.T) {
	p := selectableTestPin()
	tester := ui.NewTester(p.render, 600, 240)
	tester.Move(300, 120)
	for _, key := range []string{"pin.select_text", "pin.annotate", "pin.rotate", "pin.flip_h", "home.copy", "pin.close_tip"} {
		if _, ok := tester.Find(p.app.T(key)); ok {
			t.Fatalf("pin unexpectedly rendered default hover toolbar item %q", key)
		}
	}
}

func TestPinCanSelectPartOfOneRecognizedLine(t *testing.T) {
	p := selectableTestPin()
	p.ocrWords = makeSelectableOCRWords([]winapi.OCRWord{
		{Text: "Hello world", Rect: image.Rect(50, 100, 220, 125), Line: 0},
	})
	if len(p.ocrWords) != 10 {
		t.Fatalf("line was not split into selectable characters: %d", len(p.ocrWords))
	}
	// Select only the first two character boxes directly, without any mode button.
	if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: 52, Y: 110}, 600, 240) {
		t.Fatal("character press was not accepted by default")
	}
	p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerMove, X: 78, Y: 110}, 600, 240)
	p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerUp, X: 78, Y: 110}, 600, 240)
	if len(p.selectedWord) != 2 || !p.selectedWord[0] || !p.selectedWord[1] {
		t.Fatalf("partial line selection selected the wrong range: %v", p.selectedWord)
	}
}

func TestSelectableOCRWordsPreserveWordAndLineGaps(t *testing.T) {
	words := makeSelectableOCRWords([]winapi.OCRWord{
		{Text: "Hello", Rect: image.Rect(10, 10, 60, 25), Line: 3},
		{Text: "world", Rect: image.Rect(75, 10, 125, 25), Line: 3},
		{Text: "Next", Rect: image.Rect(10, 40, 50, 55), Line: 4},
	})
	if len(words) != 14 {
		t.Fatalf("unexpected selectable character count: %d", len(words))
	}
	if got := selectionTextSeparator(words[4], words[5]); got != " " {
		t.Fatalf("word gap separator = %q, want a space", got)
	}
	if got := selectionTextSeparator(words[9], words[10]); got != "\n" {
		t.Fatalf("line separator = %q, want newline", got)
	}
}

func TestPinSelectsTextDirectlyByDefault(t *testing.T) {
	p := selectableTestPin()
	tester := ui.NewTester(p.render, 600, 240)
	tester.Press(60, 110)
	tester.Move(210, 110)
	tester.Release(210, 110)
	if p.selDragging || len(p.selectedWord) != 2 || !p.selectedWord[0] || !p.selectedWord[1] {
		t.Fatalf("default text selection failed: dragging=%v words=%v", p.selDragging, p.selectedWord)
	}
	if !tester.HasText(p.app.T("pin.copy_text")) {
		t.Fatal("direct selection did not expose text actions")
	}
	if err := tester.Click(p.app.T("pin.mark_highlight")); err != nil {
		t.Fatal(err)
	}
	if len(p.textMarks) != 2 || len(p.selectedWord) != 0 || p.selDragging || len(p.anns) != 0 {
		t.Fatalf("selection action was intercepted by the image: marks=%v words=%v", p.textMarks, p.selectedWord)
	}
}

func TestPinHoverTracksOCRText(t *testing.T) {
	p := selectableTestPin()
	if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerMove, X: 60, Y: 110}, 600, 240) || !p.textHovered {
		t.Fatal("hovering recognized text did not enable text hover state")
	}
	if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerMove, X: 300, Y: 180}, 600, 240) || p.textHovered {
		t.Fatal("moving off recognized text did not clear text hover state")
	}
}

func TestPinDoubleClickTextSelectsLine(t *testing.T) {
	p := selectableTestPin()
	if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: 60, Y: 110, Clicks: 2}, 600, 240) {
		t.Fatal("double-click on text was not accepted")
	}
	if p.selDragging || len(p.selectedWord) != 2 || !p.selectedWord[0] || !p.selectedWord[1] {
		t.Fatalf("double-click on text did not select the OCR line: %v", p.selectedWord)
	}
}

func TestPinCanSelectTextNearTop(t *testing.T) {
	p := selectableTestPin()
	tester := ui.NewTester(p.render, 600, 240)
	if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: 30, Y: 20}, 600, 240) {
		t.Fatal("text near the top of the image was not selectable")
	}
	p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerUp, X: 30, Y: 20}, 600, 240)
	tester.Frame()
	if !p.selectedWord[3] || len(p.selectedWord) != 1 {
		t.Fatalf("top word selection = %v", p.selectedWord)
	}
}

func TestPinBlankAreasAndAltLeaveWindowDragging(t *testing.T) {
	for _, tc := range []struct {
		name string
		x, y float32
		mods ui.Modifiers
	}{
		{"blank area", 300, 180, 0},
		{"Alt over text", 60, 110, ui.Alt},
	} {
		t.Run(tc.name, func(t *testing.T) {
			p := selectableTestPin()
			p.selectedWord = map[int]bool{0: true}
			if p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: tc.x, Y: tc.y, Mods: tc.mods}, 600, 240) || p.selDragging {
				t.Fatal("image selection consumed a window-drag press")
			}
			if tc.mods == 0 && len(p.selectedWord) != 0 {
				t.Fatal("clicking a blank area did not clear prior text selection")
			}
		})
	}
	p := selectableTestPin()
	p.thumbnail = true
	if p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: 10, Y: 35}, 76, 76) {
		t.Fatal("thumbnail mode consumed a window-drag press")
	}
}

func TestPinAnnotationViaContextMenuDoesNotSelectText(t *testing.T) {
	p := selectableTestPin()
	p.selectedWord = map[int]bool{0: true}

	menuRender, mw, mh := p.NewPinContextMenuForTest()
	menuTester := ui.NewTester(menuRender, mw, mh)
	if err := menuTester.Click(p.app.T("pin.menu_annotate")); err != nil {
		t.Fatal(err)
	}
	if !p.annotateMode || len(p.selectedWord) != 0 {
		t.Fatalf("context menu did not enter annotation mode cleanly: annotate=%v words=%v", p.annotateMode, p.selectedWord)
	}

	tester := ui.NewTester(p.render, 600, 240)
	// Annotation now also works near the top edge since there is no top-right hover bar.
	tester.Press(60, 12)
	tester.Move(210, 110)
	tester.Release(210, 110)
	if !p.annotateMode || len(p.anns) != 1 || p.drawing || len(p.selectedWord) != 0 {
		t.Fatalf("annotation conflicted with direct selection: annotations=%d words=%v", len(p.anns), p.selectedWord)
	}
	if err := tester.Click(p.app.T("pin.annotate_done")); err != nil {
		t.Fatal(err)
	}
	if p.annotateMode {
		t.Fatal("clicking Done did not exit annotation mode")
	}
}

func TestPinSelectionCoordinatesFollowTransform(t *testing.T) {
	for _, rotation := range []int{0, 90, 180, 270} {
		for _, flip := range []bool{false, true} {
			for _, scale := range []float32{0.5, 1, 1.5} {
				t.Run(fmt.Sprintf("rotation=%d/flip=%v/scale=%g", rotation, flip, scale), func(t *testing.T) {
					p := selectableTestPin()
					p.rotation, p.flipH = rotation, flip
					w, h := float32(p.baseW)*scale, float32(p.baseH)*scale
					if rotation%180 != 0 {
						w, h = h, w
					}
					want := canvas.Pt{X: 60, Y: 110}
					shown := p.imagePointToView(want, w, h)
					got := p.viewPointToImage(float32(shown.X), float32(shown.Y), w, h)
					if math.Abs(got.X-want.X) > 0.001 || math.Abs(got.Y-want.Y) > 0.001 {
						t.Fatalf("coordinate round trip: got=%v want=%v", got, want)
					}
					if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: float32(shown.X), Y: float32(shown.Y)}, w, h) || !p.selectedWord[0] {
						t.Fatalf("transformed text was not selectable: %v", p.selectedWord)
					}
					r := p.imageRectToView(p.ocrWords[0].Rect, w, h)
					if shown.X < float64(r.X) || shown.X > float64(r.X+r.W) || shown.Y < float64(r.Y) || shown.Y > float64(r.Y+r.H) {
						t.Fatalf("highlight does not cover selected text: %v, %v", shown, r)
					}
				})
			}
		}
	}
}

func TestPinDoesNotSelectBeforeOCRIsReady(t *testing.T) {
	p := selectableTestPin()
	p.ocrReady = false
	if p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: 60, Y: 110}, 600, 240) || p.selDragging {
		t.Fatal("pin blocked window dragging before OCR was ready")
	}
}

func TestPinSelectionBarNeverOccludesSmallPinText(t *testing.T) {
	// 1. External floating toolbar placement must always stay strictly outside the pin rect.
	work := image.Rect(0, 0, 1920, 1040)
	smallPin := image.Rect(200, 200, 560, 300)
	below := placePinSelectionBarRect(smallPin, work, 1.0, 316, pinSelBarH, pinSelBarGap, pinSelBarOuterPad)
	belowCard := below.Inset(int(pinSelBarOuterPad))
	if !belowCard.Intersect(smallPin).Empty() {
		t.Fatalf("external selection bar overlapped small pin below: bar=%v pin=%v", belowCard, smallPin)
	}
	if belowCard.Min.Y < smallPin.Max.Y {
		t.Fatalf("expected external bar below pin: bar=%v pin=%v", belowCard, smallPin)
	}

	// Near bottom edge of monitor -> flips cleanly above the pin without overlapping.
	bottomPin := image.Rect(200, 960, 560, 1030)
	above := placePinSelectionBarRect(bottomPin, work, 1.0, 316, pinSelBarH, pinSelBarGap, pinSelBarOuterPad)
	aboveCard := above.Inset(int(pinSelBarOuterPad))
	if !aboveCard.Intersect(bottomPin).Empty() {
		t.Fatalf("external selection bar overlapped bottom pin: bar=%v pin=%v", aboveCard, bottomPin)
	}
	if aboveCard.Max.Y > bottomPin.Min.Y {
		t.Fatalf("expected external bar flipped above bottom pin: bar=%v pin=%v", aboveCard, bottomPin)
	}

	// 2. On a compact pin (380x104, like a 3-line text snippet), double-clicking
	// selects the line without drawing an inline toolbar on top of the text.
	img := image.NewRGBA(image.Rect(0, 0, 380, 104))
	draw.Draw(img, img.Bounds(), image.NewUniform(color.White), image.Point{}, draw.Src)
	p := &PinWindow{
		app:      &App{settings: DefaultSettings()},
		kind:     PinKindImage,
		img:      img,
		bmp:      ui.NewBitmap(img),
		baseW:    380,
		baseH:    104,
		scale:    1,
		opacity:  1,
		inkColor: theme.AnnotationSwatches[0],
		ocrReady: true,
		ocrWords: []winapi.OCRWord{
			{Text: "Line1", Rect: image.Rect(10, 16, 360, 36), Line: 0},
			{Text: "Line2", Rect: image.Rect(10, 48, 360, 68), Line: 1},
			{Text: "Line3", Rect: image.Rect(10, 78, 360, 98), Line: 2},
		},
	}
	if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, X: 40, Y: 24, Clicks: 2}, 380, 104) {
		t.Fatal("double-click on small pin line failed")
	}
	if !p.selectedWord[0] {
		t.Fatalf("expected line 0 selected, got %v", p.selectedWord)
	}
	tester := ui.NewTester(p.render, 380, 104)
	if tester.HasText(p.app.T("pin.copy_text")) {
		t.Fatal("inline selection toolbar should not render over text on a small pin")
	}
}
