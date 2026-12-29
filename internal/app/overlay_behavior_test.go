package app

import (
	"bytes"
	"image"
	"image/color"
	"image/draw"
	"slices"
	"testing"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/canvas"
	"pinpix/internal/winapi"
)

func TestLoupeUsesPhysicalPixelsAndPrimaryFallback(t *testing.T) {
	s := toolbarTestSession()
	s.hasSel, s.snapEnabled = false, true
	om := s.activeMonitor()
	om.capture.Monitor.Primary = true
	om.capture.Monitor.Scale = 1.5
	om.dipW, om.dipH = 640, 400
	left := image.Rect(-360, -300, 0, -100)
	s.monitors = append([]*overlayMonitor{{capture: winapi.MonitorCapture{
		Monitor: winapi.Monitor{Bounds: left}, Image: image.NewRGBA(left.Sub(left.Min)),
	}}}, om)
	s.initSnap(image.Pt(-10, -200))
	if s.activeMon != 0 || s.cursorX != 350 || s.cursorY != 100 || s.scaleOf(0) != 1 {
		t.Fatal("invalid monitor scale should fall back to one")
	}
	s.initSnap(image.Pt(-10, 25)) // Gap between the two displays.
	if s.activeMon != 1 || s.snapRect != om.capture.Image.Bounds() {
		t.Fatal("did not fall back to the full primary display")
	}
	img := om.capture.Image
	// Place distinct colors in all 121 cells. Inspect the middle of each
	// painted cell, away from the grid lines and center reticle.
	for y := range 11 {
		for x := range 11 {
			img.SetRGBA(147+x, 177+y, color.RGBA{R: byte(18*x + 5), G: byte(20*y + 4), B: 92, A: 255})
		}
	}
	s.handleCanvasInput(1, ui.InputEvent{Kind: ui.InputPointerMove, X: 101, Y: 121})
	tt := ui.NewTester(func(c *ui.Context) { s.renderMonitor(c, 1) }, 640, 400)
	preview := tt.Image()
	if s.hoverColor != img.RGBAAt(152, 182) {
		t.Fatalf("hover at half pixel did not round up: %v", s.hoverColor)
	}
	for y := range 11 {
		for x := range 11 {
			if c, want := preview.RGBAAt(130+11*x, 150+11*y), img.RGBAAt(147+x, 177+y); c != want {
				t.Fatalf("loupe cell %d,%d: got %v, want %v", x, y, c, want)
			}
		}
	}
	img.SetRGBA(959, 599, color.RGBA{R: 99, A: 255})
	s.handleCanvasInput(1, ui.InputEvent{Kind: ui.InputPointerMove, X: 639, Y: 399})
	tt.Frame()
	preview = tt.Image()
	// Near the lower right, the loupe moves up and left. The cell just
	// outside the capture has the dark fallback, not the next scan line.
	if s.hoverColor != img.RGBAAt(959, 599) || preview.RGBAAt(565, 264) != (color.RGBA{17, 18, 20, 255}) {
		t.Fatal("loupe did not reposition or clip the out-of-screen cell")
	}
}

func TestClickDragThresholdAndCancellation(t *testing.T) {
	snap := image.Rect(20, 25, 180, 150)
	for _, tc := range []struct {
		name            string
		x, y            float32
		cancel, disable bool
		want            image.Rectangle
	}{
		{"click within seven pixels", 87, 73, false, false, snap},
		{"exactly eight", 88, 72, false, false, image.Rect(80, 72, 88, 80)},
		{"thin drag", 100, 87, false, false, image.Rectangle{}},
		{"reverse and clip", -3, 12, false, false, image.Rect(0, 12, 80, 80)},
		{"cancelled", 130, 125, true, false, image.Rectangle{}},
		{"snap disabled", 80, 80, false, true, image.Rectangle{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			s := toolbarTestSession()
			s.hasSel, s.snapEnabled = false, !tc.disable
			s.windows = []winapi.WindowInfo{{Bounds: snap}}
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 80, Y: 80})
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerMove, X: 130, Y: 125})
			if !s.selecting || s.hasSel || s.selRect != image.Rect(80, 80, 130, 125) {
				t.Fatalf("live drag: %v", s.selRect)
			}
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerUp, X: tc.x, Y: tc.y, Canceled: tc.cancel})
			if s.selecting || s.hasSel != !tc.want.Empty() || s.selRect != tc.want || (tc.cancel && s.polyPts != nil) {
				t.Fatalf("got %v selected=%v, want %v", s.selRect, s.hasSel, tc.want)
			}
		})
	}
}

func TestSelectionResizeMoveAndMinimum(t *testing.T) {
	for _, tc := range []struct {
		from, to image.Point
		want     image.Rectangle
	}{
		{image.Pt(40, 40), image.Pt(-5, 20), image.Rect(0, 20, 140, 120)},
		{image.Pt(140, 40), image.Pt(130, 35), image.Rect(40, 35, 130, 120)},
		{image.Pt(40, 120), image.Pt(45, 130), image.Rect(45, 40, 140, 130)},
		{image.Pt(140, 120), image.Pt(56, 56), image.Rect(40, 40, 56, 56)},
		{image.Pt(140, 120), image.Pt(55, 56), image.Rect(40, 40, 140, 120)},
		{image.Pt(90, 80), image.Pt(65, 90), image.Rect(15, 50, 115, 130)},
	} {
		s := toolbarTestSession()
		s.selRect = image.Rect(40, 40, 140, 120)
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: float32(tc.from.X), Y: float32(tc.from.Y)})
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerMove, X: float32(tc.to.X), Y: float32(tc.to.Y)})
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerUp, X: float32(tc.to.X), Y: float32(tc.to.Y)})
		if s.dragHandle != -1 || s.selRect != tc.want {
			t.Errorf("drag %v -> %v: %v, want %v", tc.from, tc.to, s.selRect, tc.want)
		}
	}
}

func TestFreehandAndPolygonSelectionMasks(t *testing.T) {
	for _, shape := range []canvas.CaptureShape{canvas.ShapeFreehand, canvas.ShapePolygon} {
		s := toolbarTestSession()
		s.shape, s.hasSel = shape, false
		img := s.activeMonitor().capture.Image
		draw.Draw(img, img.Bounds(), image.White, image.Point{}, draw.Src)
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 20, Y: 30})
		if shape == canvas.ShapeFreehand {
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerMove, X: 40, Y: 30})
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerMove, X: 20, Y: 50})
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerUp, X: 20, Y: 50})
		} else {
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 40, Y: 30, Clicks: 2})
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 20, Y: 50})
			if s.hasSel || len(s.polyPts) != 3 {
				t.Fatal("polygon must wait for double click after three vertices")
			}
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 20, Y: 50, Clicks: 2})
		}
		got := s.renderSelectionFinal()
		if !s.hasSel || s.selRect != image.Rect(20, 30, 40, 50) || got.Bounds() != image.Rect(0, 0, 20, 20) ||
			got.RGBAAt(1, 1).A != 255 || got.RGBAAt(19, 19) != (color.RGBA{}) {
			t.Fatalf("selection %v: %v, mask %v", shape, s.selRect, got.Bounds())
		}
	}
}

func TestOverlayKeyboardCommands(t *testing.T) {
	s := toolbarTestSession()
	s.hasSel = false
	s.app.settings.Language = "en"
	tt := ui.NewTester(func(c *ui.Context) { s.renderMonitor(c, 0) }, 960, 600)
	for _, shape := range []canvas.CaptureShape{canvas.ShapeFreehand, canvas.ShapePolygon, canvas.ShapeRect} {
		s.polyPts = []canvas.Pt{{X: 50, Y: 50}}
		tt.Key(ui.Ctrl, ui.KeyTab)
		if s.shape != shape || len(s.polyPts) != 0 {
			t.Fatalf("Ctrl+Tab: shape=%v points=%v", s.shape, s.polyPts)
		}
	}
	tt.Key(0, ui.KeySpace)
	if !s.snapEnabled || s.snapRect != s.activeMonitor().capture.Image.Bounds() {
		t.Fatal("space did not enable snap")
	}
	tt.Key(0, ui.KeySpace)
	if s.snapEnabled || !s.snapRect.Empty() {
		t.Fatal("space did not clear snap")
	}
	s.hasSel = true
	for _, mode := range []canvas.ColorFormat{canvas.ColorRGB, canvas.ColorHSV, canvas.ColorHSL, canvas.ColorHEX} {
		tt.Key(ui.Shift, ui.KeyC)
		if s.colorMode != mode {
			t.Fatalf("Shift+C: got %v, want %v", s.colorMode, mode)
		}
	}
	for _, tc := range []struct {
		key  ui.Key
		tool canvas.Tool
	}{
		{ui.KeyR, canvas.ToolRect}, {ui.KeyO, canvas.ToolEllipse}, {ui.KeyA, canvas.ToolArrow},
		{ui.KeyP, canvas.ToolBrush}, {ui.KeyH, canvas.ToolHighlight}, {ui.KeyT, canvas.ToolText},
		{ui.KeyN, canvas.ToolStep}, {ui.KeyX, canvas.ToolMosaic}, {ui.KeyM, canvas.ToolRuler},
	} {
		tt.Key(0, tc.key)
		if s.tool != tc.tool {
			t.Fatalf("shortcut %v gave tool %v, want %v", tc.key, s.tool, tc.tool)
		}
		tt.Key(0, tc.key)
		if s.tool != canvas.ToolNone {
			t.Fatalf("shortcut %v did not toggle off", tc.key)
		}
	}
	start := s.selRect
	tt.Key(0, ui.KeyRight)
	tt.Key(0, ui.KeyUp)
	if s.selRect != start.Add(image.Pt(1, -1)) {
		t.Fatalf("arrow nudge: %v", s.selRect)
	}
	s.anns = []canvas.Annotation{{ID: 7, Tool: canvas.ToolRect}, {ID: 9, Tool: canvas.ToolEllipse}}
	s.selectedAnn = 0
	tt.Key(0, ui.KeyDelete)
	for _, mods := range []ui.Modifiers{ui.Ctrl, ui.Ctrl | ui.Shift} {
		if len(s.anns) != 1 || s.anns[0].ID != 9 || s.selectedAnn != -1 {
			t.Fatal("delete did not remove only the selected annotation")
		}
		tt.Key(ui.Ctrl, ui.KeyZ)
		if len(s.anns) != 2 || s.anns[0].ID != 7 {
			t.Fatal("undo did not restore the deleted annotation")
		}
		if mods == ui.Ctrl {
			tt.Key(mods, ui.KeyY)
		} else {
			tt.Key(mods, ui.KeyZ)
		}
	}
	if len(s.anns) != 1 || s.anns[0].ID != 9 {
		t.Fatal("redo failed")
	}
}

// The baseline shares nested points with its undo entry. This records the
// visible discrepancy so a deliberate fix in the new editor can be reviewed.
func TestLegacyPathMoveUndoAndRedo(t *testing.T) {
	for _, tool := range []canvas.Tool{canvas.ToolBrush, canvas.ToolPolyline} {
		s := toolbarTestSession()
		s.tool = tool
		s.selRect = image.Rect(40, 50, 140, 140)
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 50, Y: 60})
		if tool == canvas.ToolBrush {
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerMove, X: 80, Y: 80})
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerUp, X: 80, Y: 80})
		} else {
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 80, Y: 80})
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, Button: 1})
		}
		initial := []canvas.Pt{{X: 10, Y: 10}, {X: 40, Y: 30}}
		if !s.hasSel || s.drawing || len(s.anns) != 1 || !slices.Equal(s.anns[0].Points, initial) {
			t.Fatalf("path %v: %+v", tool, s.anns)
		}
		before := s.renderSelectionFinal()
		s.setTool(canvas.ToolSelect)
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 60, Y: 70})
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerMove, X: 72, Y: 75})
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerUp, X: 72, Y: 75})
		after := s.renderSelectionFinal()
		moved := []canvas.Pt{{X: 22, Y: 15}, {X: 52, Y: 35}}
		if !slices.Equal(s.anns[0].Points, moved) || bytes.Equal(before.Pix, after.Pix) {
			t.Fatalf("path %v was not moved: %+v", tool, s.anns)
		}
		s.undo()
		if len(s.anns) != 1 || !slices.Equal(s.anns[0].Points, moved) || !bytes.Equal(s.renderSelectionFinal().Pix, after.Pix) {
			t.Fatalf("unexpected change to legacy path undo: %+v", s.anns)
		}
		s.redo()
		if len(s.anns) != 1 || !slices.Equal(s.anns[0].Points, moved) || !bytes.Equal(s.renderSelectionFinal().Pix, after.Pix) {
			t.Fatalf("redo lost the moved path: %+v", s.anns)
		}
	}
}

func TestOverlayUndoLimitRulerAndText(t *testing.T) {
	s := toolbarTestSession()
	s.tool = canvas.ToolRuler
	s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 200, Y: 160})
	s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerMove, X: 230, Y: 200})
	s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerUp, X: 230, Y: 200})
	if s.drawing || len(s.anns) != 0 || len(s.undoStack) != 0 {
		t.Fatal("ruler committed to output")
	}
	s.tool = canvas.ToolStep
	s.stepCounter = 1
	for range 25 {
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 200, Y: 160})
	}
	if len(s.anns) != 25 || s.anns[24].StepNumber != 25 || len(s.undoStack) != 24 {
		t.Fatal("incorrect step or undo count")
	}
	for range 25 {
		s.undo()
	}
	if len(s.anns) != 1 || s.anns[0].StepNumber != 1 || len(s.redoStack) != 24 {
		t.Fatal("did not retain exactly 24 undo levels")
	}
	s.tool = canvas.ToolText
	for _, draft := range []string{"  ", "  中英 abc  "} {
		s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 210, Y: 165})
		s.textDraft = draft
		s.commitTextAnnotation()
	}
	s.redo()
	if s.textActive || s.textDraft != "" || len(s.anns) != 2 || s.anns[1].Text != "中英 abc" ||
		s.anns[1].Start != (canvas.Pt{X: 50, Y: 65}) || len(s.redoStack) != 0 || len(s.undoStack) != 1 {
		t.Fatalf("text commit or branch after undo: %+v", s.anns)
	}
}

func TestOverlayReselectAndCloseReleasesCapture(t *testing.T) {
	s := toolbarTestSession()
	s.app.activeOverlay = s
	s.app.settings.Language = "en"
	om := s.activeMonitor()
	om.capture.HDR = &winapi.HDRFrame{}
	om.bmp = ui.NewBitmap(om.capture.Image)
	s.anns = []canvas.Annotation{{Tool: canvas.ToolText}}
	s.textActive = true
	right := ui.InputEvent{Kind: ui.InputPointerDown, Button: 1}
	s.handleCanvasInput(0, right)
	if s.hasSel || s.closed || s.textActive || len(s.anns) != 0 {
		t.Fatal("right click should return to selection")
	}
	s.handleCanvasInput(0, right)
	s.closeAll()
	if timer := s.app.trayTrimTimer; timer != nil {
		timer.Stop()
	}
	if !s.closed || s.app.activeOverlay != nil || len(s.monitors) != 0 || om.capture.Image != nil ||
		om.capture.HDR != nil || om.bmp != nil || s.handleCanvasInput(0, right) {
		t.Fatal("closed overlay retained its capture or accepted input")
	}
}
