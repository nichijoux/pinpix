package app

import (
	"bytes"
	"image"
	"image/color"
	"image/draw"
	"image/png"
	"os"
	"path/filepath"
	"testing"

	"github.com/egoist/mygo/ui"
)

func TestImagePinDisplaySize(t *testing.T) {
	for _, tc := range []struct {
		name      string
		original  image.Point
		scale     float64
		rotation  int
		thumbnail bool
		want      image.Point
	}{
		{"large screenshot", image.Pt(2560, 1440), 1, 0, false, image.Pt(2560, 1440)},
		{"small screenshot", image.Pt(37, 23), 1, 0, false, image.Pt(37, 23)},
		{"rotated and zoomed", image.Pt(160, 90), 0.5, 90, false, image.Pt(45, 80)},
		{"minimum pixel size", image.Pt(1, 1), 0.25, 0, false, image.Pt(1, 1)},
		{"thumbnail", image.Pt(2560, 1440), 1, 0, true, image.Pt(76, 76)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			p := PinWindow{
				baseW:     tc.original.X,
				baseH:     tc.original.Y,
				scale:     tc.scale,
				rotation:  tc.rotation,
				thumbnail: tc.thumbnail,
			}
			if got := p.imageDisplaySize(); got != tc.want {
				t.Fatalf("display size = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestPlacePinMenuRect(t *testing.T) {
	work := image.Rect(0, 0, 1920, 1080)
	got := placePinMenuRect(image.Pt(400, 300), work, 1.5, 200, 300, 10)
	// Card is 300x450 px, outer shadow pad is 15 px on each side.
	want := image.Rect(385, 285, 715, 765)
	if got != want {
		t.Fatalf("normal 150%% placement = %v, want %v", got, want)
	}

	// Near bottom-right corner flips cleanly inside the monitor work area.
	flipped := placePinMenuRect(image.Pt(1900, 1050), work, 1.0, 200, 300, 10)
	wantFlipped := image.Rect(1690, 740, 1910, 1060)
	if flipped != wantFlipped {
		t.Fatalf("bottom-right flipped placement = %v, want %v", flipped, wantFlipped)
	}

	// Negative coordinates on a secondary left monitor stay within that monitor.
	leftMon := image.Rect(-1920, 0, 0, 1080)
	neg := placePinMenuRect(image.Pt(-100, 900), leftMon, 1.0, 200, 300, 10)
	if neg.Min.X+10 < leftMon.Min.X || neg.Max.X-10 > leftMon.Max.X || neg.Min.Y+10 < leftMon.Min.Y || neg.Max.Y-10 > leftMon.Max.Y {
		t.Fatalf("left-monitor card overflowed work area: rect=%v work=%v", neg, leftMon)
	}
}

func TestPinRightClickOpensContextMenu(t *testing.T) {
	for _, kind := range []PinKind{PinKindImage, PinKindText, PinKindColor, PinKindFile} {
		t.Run(string(rune('0'+kind)), func(t *testing.T) {
			p := selectableTestPin()
			p.kind = kind
			p.textContent = "Pinned note"
			p.colorValue = color.RGBA{R: 0, G: 122, B: 255, A: 255}
			p.filePath = `C:\tmp\demo.png`
			if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, Button: 1, X: 20, Y: 20}, 240, 180) {
				t.Fatal("right press was not accepted")
			}
			if p.contextMenuRequests != 0 {
				t.Fatal("context menu opened before release")
			}
			if !p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerUp, Button: 1, X: 20, Y: 20}, 240, 180) {
				t.Fatal("right release was not accepted")
			}
			if p.contextMenuRequests != 1 {
				t.Fatalf("contextMenuRequests = %d, want 1", p.contextMenuRequests)
			}

			// Canceled right click must not open the menu.
			p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerDown, Button: 1, X: 20, Y: 20}, 240, 180)
			p.handlePinInput(ui.InputEvent{Kind: ui.InputPointerUp, Button: 1, X: 20, Y: 20, Canceled: true}, 240, 180)
			if p.contextMenuRequests != 1 {
				t.Fatalf("canceled right click opened menu: requests=%d", p.contextMenuRequests)
			}
		})
	}
}

func TestPinContextMenuUnifiedThemeAndActions(t *testing.T) {
	p := selectableTestPin()
	p.app.SetLanguageForTest("zh-CN")

	// Render in Light and Dark themes to verify theme parity with PinPix's floating toolbars.
	opts := ui.TesterOptions{
		Preferences: ui.Preferences{ReduceMotion: true, ReduceTransparency: true},
	}

	p.app.SetThemeForTest(ThemeLight)
	lightRender, mw, mh := p.NewPinContextMenuForTest()
	ttLight := ui.NewTesterWith(lightRender, mw, mh, opts)
	lightImg := ttLight.Image()

	p.app.SetThemeForTest(ThemeDark)
	darkRender, _, _ := p.NewPinContextMenuForTest()
	ttDark := ui.NewTesterWith(darkRender, mw, mh, opts)
	darkImg := ttDark.Image()

	if dir := os.Getenv("PINPIX_PREVIEW_DIR"); dir != "" {
		_ = os.MkdirAll(dir, 0o755)
		for name, img := range map[string]*image.RGBA{
			"pin_context_menu_light.png": lightImg,
			"pin_context_menu_dark.png":  darkImg,
		} {
			var buf bytes.Buffer
			_ = png.Encode(&buf, img)
			_ = os.WriteFile(filepath.Join(dir, name), buf.Bytes(), 0o644)
		}
	}

	lightPx := lightImg.RGBAAt(mw/2, int(pinMenuOuterPad)+10)
	darkPx := darkImg.RGBAAt(mw/2, int(pinMenuOuterPad)+10)
	if lightPx.R <= darkPx.R+100 {
		t.Fatalf("expected light context menu to be much brighter than dark context menu: light=%v dark=%v", lightPx, darkPx)
	}

	// Verify menu actions mutate pin state cleanly.
	if err := ttLight.Click(p.app.T("pin.menu_rotate")); err != nil {
		t.Fatal(err)
	}
	if p.rotation != 90 {
		t.Fatalf("rotation = %d, want 90", p.rotation)
	}
	if err := ttLight.Click(p.app.T("pin.menu_flip_h")); err != nil {
		t.Fatal(err)
	}
	if !p.flipH {
		t.Fatal("flipH did not toggle")
	}
	if err := ttLight.Click(p.app.T("pin.menu_grayscale")); err != nil {
		t.Fatal(err)
	}
	if !p.grayscale {
		t.Fatal("grayscale did not toggle")
	}

	// When OCR text is selected, context menu surfaces text actions at the top.
	p.selectedWord = map[int]bool{0: true, 1: true}
	selRender, smw, smh := p.NewPinContextMenuForTest()
	ttSel := ui.NewTesterWith(selRender, smw, smh, opts)
	if !ttSel.HasText(p.app.T("pin.menu_copy_text")) || !ttSel.HasText(p.app.T("pin.mark_highlight")) {
		t.Fatalf("selected-text context menu missing text actions: %v", ttSel.Texts())
	}
	if err := ttSel.Click(p.app.T("pin.mark_highlight")); err != nil {
		t.Fatal(err)
	}
	if len(p.textMarks) != 2 || len(p.selectedWord) != 0 {
		t.Fatalf("context menu mark_highlight failed: marks=%d words=%v", len(p.textMarks), p.selectedWord)
	}
}

func TestClickThroughPinCanBeRecoveredAndClosed(t *testing.T) {
	a := NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
	a.SetLanguageForTest("zh-CN")

	p := &PinWindow{app: a, kind: PinKindImage}
	a.pins = append(a.pins, p)
	p.toggleClickThrough()

	total, passthrough := a.ActivePinStats()
	if total != 1 || passthrough != 1 {
		t.Fatalf("ActivePinStats = (%d, %d), want (1, 1)", total, passthrough)
	}

	opts := ui.TesterOptions{
		Preferences: ui.Preferences{ReduceMotion: true, ReduceTransparency: true},
	}
	tt := ui.NewTesterWith(a.RenderPanelForTest, 760, 520, opts)
	if !tt.HasText(a.T("home.disable_passthrough")) || !tt.HasText(a.T("home.close_all_pins")) {
		t.Fatalf("main panel missing click-through recovery controls: %v", tt.Texts())
	}

	if err := tt.Click(a.T("home.disable_passthrough")); err != nil {
		t.Fatal(err)
	}
	if p.clickThrough {
		t.Fatal("DisableAllClickThrough did not turn off click-through")
	}

	// Re-enable click-through and verify Close All closes even passthrough pins cleanly.
	p.toggleClickThrough()
	tt.Frame()
	if err := tt.Click(a.T("home.close_all_pins")); err != nil {
		t.Fatal(err)
	}
	total, passthrough = a.ActivePinStats()
	if total != 0 || passthrough != 0 {
		t.Fatalf("CloseAllPins left active pins: (%d, %d)", total, passthrough)
	}
}

func TestRecentCapturesCopyNoDuplicateAndActions(t *testing.T) {
	a := NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
	a.SetLanguageForTest("zh-CN")

	img1 := image.NewRGBA(image.Rect(0, 0, 120, 80))
	draw.Draw(img1, img1.Bounds(), image.NewUniform(color.RGBA{R: 40, G: 120, B: 220, A: 255}), image.Point{}, draw.Src)
	img2 := image.NewRGBA(image.Rect(0, 0, 120, 80))
	draw.Draw(img2, img2.Bounds(), image.NewUniform(color.RGBA{R: 220, G: 80, B: 40, A: 255}), image.Point{}, draw.Src)

	a.RecordHistory(img1, "截图1")
	// Recording identical pixels again must deduplicate instead of adding a duplicate card.
	a.RecordHistory(img1, "截图1")
	if len(a.history) != 1 {
		t.Fatalf("duplicate history entry created: got %d, want 1", len(a.history))
	}

	a.RecordHistory(img2, "截图2")
	if len(a.history) != 2 {
		t.Fatalf("expected 2 distinct history entries, got %d", len(a.history))
	}

	// Ensure native drag temp file materializes valid PNG bytes on disk.
	tmpPath, err := a.EnsureHistoryTempFile(a.history[0].ID)
	if err != nil {
		t.Fatalf("EnsureHistoryTempFile failed: %v", err)
	}
	if st, err := os.Stat(tmpPath); err != nil || st.Size() == 0 {
		t.Fatalf("temp drag PNG missing or empty: path=%s err=%v", tmpPath, err)
	}
	_ = os.Remove(tmpPath)

	// Deleting a single entry removes only that item.
	delID := a.history[0].ID
	a.DeleteHistoryEntry(delID)
	if len(a.history) != 1 || a.history[0].Title != "截图1" {
		t.Fatalf("DeleteHistoryEntry did not remove expected entry: %+v", a.history)
	}

	// Render panel and verify direct-use actions (Pin / Copy / Save / OCR / Delete) are present.
	opts := ui.TesterOptions{
		Preferences: ui.Preferences{ReduceMotion: true, ReduceTransparency: true},
	}
	tt := ui.NewTesterWith(a.RenderPanelForTest, 760, 520, opts)
	for _, key := range []string{"home.pin", "home.copy", "home.export_preview", "home.ocr", "home.delete_item"} {
		if _, ok := tt.Find(a.T(key)); !ok {
			t.Fatalf("recent capture card missing action %q", key)
		}
	}
}
