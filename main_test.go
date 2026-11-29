package main

import (
	"archive/zip"
	"bytes"
	"image"
	"image/color"
	"image/png"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/app"
	"pinpix/internal/barcode"
	"pinpix/internal/canvas"
	"pinpix/internal/export"
	"pinpix/internal/i18n"
	"pinpix/internal/icons"
	"pinpix/internal/ocr"
	"pinpix/internal/record"
	"pinpix/internal/redact"
	"pinpix/internal/stitch"
	"pinpix/internal/updater"
	"pinpix/internal/winapi"
)

func makeSampleImage(w, h int) *image.RGBA {
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			img.SetRGBA(x, y, color.RGBA{
				R: uint8(230 - (x*40)/max(1, w)),
				G: uint8(242 - (y*30)/max(1, h)),
				B: uint8(246),
				A: 255,
			})
		}
	}
	// Draw a crisp card in the center
	for y := h / 5; y < h*4/5; y++ {
		for x := w / 5; x < w*4/5; x++ {
			img.SetRGBA(x, y, color.RGBA{R: 255, G: 255, B: 255, A: 255})
		}
	}
	return img
}

func TestCanvasAnnotationsAndColorFormats(t *testing.T) {
	base := makeSampleImage(320, 220)
	anns := []canvas.Annotation{
		{ID: 1, Tool: canvas.ToolRect, Color: color.NRGBA{R: 239, G: 68, B: 68, A: 255}, StrokeWidth: 3, Start: canvas.Pt{X: 20, Y: 20}, End: canvas.Pt{X: 110, Y: 80}},
		{ID: 2, Tool: canvas.ToolEllipse, Color: color.NRGBA{R: 37, G: 99, B: 235, A: 255}, StrokeWidth: 2, Start: canvas.Pt{X: 130, Y: 20}, End: canvas.Pt{X: 210, Y: 80}},
		{ID: 3, Tool: canvas.ToolArrow, Color: color.NRGBA{R: 37, G: 99, B: 235, A: 255}, StrokeWidth: 3, Start: canvas.Pt{X: 30, Y: 120}, End: canvas.Pt{X: 150, Y: 160}},
		{ID: 4, Tool: canvas.ToolStep, Color: color.NRGBA{R: 37, G: 99, B: 235, A: 255}, FontSize: 18, StepNumber: 1, Start: canvas.Pt{X: 180, Y: 140}},
		{ID: 5, Tool: canvas.ToolMosaic, BlockSize: 8, Start: canvas.Pt{X: 220, Y: 20}, End: canvas.Pt{X: 290, Y: 70}},
		{ID: 6, Tool: canvas.ToolBlur, BlockSize: 5, Start: canvas.Pt{X: 220, Y: 85}, End: canvas.Pt{X: 290, Y: 130}},
		{ID: 7, Tool: canvas.ToolSmartErase, StrokeWidth: 6, Start: canvas.Pt{X: 50, Y: 170}, End: canvas.Pt{X: 120, Y: 195}},
		{ID: 8, Tool: canvas.ToolMagnifier, Color: color.NRGBA{R: 37, G: 99, B: 235, A: 255}, ZoomFactor: 2, Start: canvas.Pt{X: 260, Y: 170}, End: canvas.Pt{X: 295, Y: 170}},
		{ID: 9, Tool: canvas.ToolWatermark, Color: color.NRGBA{R: 100, G: 116, B: 139, A: 80}, Opacity: 0.25, Text: "PinPix"},
	}

	out := canvas.RenderFinal(base, anns, canvas.ExportStyle{CornerRadius: 12, ShadowSize: 12})
	if out.Bounds().Dx() != 344 || out.Bounds().Dy() != 244 {
		t.Fatalf("unexpected rounded+shadow dimensions: %v", out.Bounds())
	}

	c := color.RGBA{R: 37, G: 99, B: 235, A: 255}
	if got := canvas.FormatColor(c, canvas.ColorHEX); got != "#2563EB" {
		t.Fatalf("expected #2563EB, got %s", got)
	}
	if got := canvas.FormatColor(c, canvas.ColorRGB); got != "rgb(37, 99, 235)" {
		t.Fatalf("unexpected rgb: %s", got)
	}
	if ocr.NormalizeEngine("ppocrv6") != ocr.EnginePPOCRv6 {
		t.Fatal("expected ppocrv6 engine normalization")
	}
	if updater.CompareSemver("v1.2.0", "1.0.0") <= 0 || updater.CompareSemver("1.2.0-beta.1", "1.2.0") >= 0 {
		t.Fatal("unexpected semver comparison result")
	}

	// Verify i18n translations & multi-AI profile persistence
	if i18n.T(i18n.LocaleZhCN, "nav.general") != "常规与外观" || i18n.T(i18n.LocaleEn, "nav.general") != "General" {
		t.Fatal("unexpected i18n lookup results")
	}
	cfgPath := filepath.Join(t.TempDir(), "settings.json")
	st := app.DefaultSettings()
	if len(st.AIProfiles) < 2 {
		t.Fatalf("expected >=2 starter AI profiles, got %d", len(st.AIProfiles))
	}
	added := st.AddAIProfile("DeepSeek VL")
	added.Model = "deepseek-vl2"
	if err := app.SaveSettings(cfgPath, st); err != nil {
		t.Fatalf("SaveSettings: %v", err)
	}
	reloaded := app.LoadSettings(cfgPath)
	if len(reloaded.AIProfiles) != len(st.AIProfiles) || reloaded.ActiveAIConfig().Model != "deepseek-vl2" {
		t.Fatalf("multi-AI profile persistence failed: %+v", reloaded.AIProfiles)
	}
	if !reloaded.DeleteAIProfile(added.ID) || len(reloaded.AIProfiles) != len(st.AIProfiles)-1 {
		t.Fatalf("DeleteAIProfile failed: %+v", reloaded.AIProfiles)
	}
}

func TestRedactSensitiveRegions(t *testing.T) {
	words := []winapi.OCRWord{
		{Text: "手机", Rect: image.Rect(10, 10, 40, 28), Line: 0},
		{Text: "13800138000", Rect: image.Rect(45, 10, 140, 28), Line: 0},
		{Text: "linxia@example.com", Rect: image.Rect(10, 40, 180, 58), Line: 1},
		{Text: "192.168.1.24", Rect: image.Rect(10, 70, 120, 88), Line: 2},
		{Text: "TopSecretProject", Rect: image.Rect(10, 100, 160, 118), Line: 3},
	}
	matches := redact.FindSensitiveRegions(words, "TopSecretProject")
	if len(matches) < 4 {
		t.Fatalf("expected >=4 redacted matches, got %d: %+v", len(matches), matches)
	}
}

func TestScrollStitcherForwardAndReverseAutoCrop(t *testing.T) {
	// Create a synthetic tall non-periodic textured page (200x400) and feed 200x160 sliding windows
	page := image.NewRGBA(image.Rect(0, 0, 200, 400))
	for y := 0; y < 400; y++ {
		for x := 0; x < 200; x++ {
			h := uint32(y*2654435761) ^ uint32(x*2246822519)
			h ^= h >> 13
			page.SetRGBA(x, y, color.RGBA{
				R: uint8(h & 0xFF),
				G: uint8((h >> 8) & 0xFF),
				B: uint8((h >> 16) & 0xFF),
				A: 255,
			})
		}
	}
	crop := func(top int) *image.RGBA {
		return canvas.CropRGBA(page, image.Rect(0, top, 200, top+160))
	}

	st := stitch.New(stitch.Vertical, true)
	st.AddFrame(crop(0))
	r1 := st.AddFrame(crop(60))
	if !r1.Appended || r1.TotalH != 220 {
		t.Fatalf("expected appended height 220, got %+v", r1)
	}
	// Reverse scroll back by 30px -> auto-crop trims tail to 190
	r2 := st.AddFrame(crop(30))
	if !r2.AutoCropped || r2.TotalH != 190 {
		t.Fatalf("expected reverse auto-crop to 190, got %+v", r2)
	}
}

func TestExportersAndBarcodeRoundTrip(t *testing.T) {
	img := makeSampleImage(120, 80)

	// PDF / PNG / JPEG / WebP
	for _, f := range []export.ImageFormat{export.FmtPNG, export.FmtJPEG, export.FmtWebP, export.FmtPDF} {
		res, err := export.EncodeImage(img, nil, canvas.ExportStyle{}, f, 88)
		if err != nil || len(res.Data) == 0 {
			t.Fatalf("export %s failed: %v", f, err)
		}
	}

	// GIF / APNG / Animated WebP
	frames := []*image.RGBA{img, makeSampleImage(120, 80)}
	if b, err := record.EncodeGIF(frames, 12); err != nil || len(b) < 64 {
		t.Fatalf("EncodeGIF failed: %v", err)
	}
	if b, err := record.EncodeAPNG(frames, 12); err != nil || !bytes.Contains(b, []byte("acTL")) {
		t.Fatalf("EncodeAPNG failed: %v", err)
	}
	if b, err := record.EncodeAnimatedWebP(frames, 12); err != nil || !bytes.HasPrefix(b, []byte("RIFF")) {
		t.Fatalf("EncodeAnimatedWebP failed: %v", err)
	}

	// DOCX valid zip
	docxBytes, err := export.EncodeDOCX("Title", "# Heading\nHello PinPix")
	if err != nil {
		t.Fatalf("EncodeDOCX: %v", err)
	}
	if _, err := zip.NewReader(bytes.NewReader(docxBytes), int64(len(docxBytes))); err != nil {
		t.Fatalf("invalid DOCX zip: %v", err)
	}

	// XLSX + CSV
	rows := export.ParseTableText("| Name | Qty |\n| --- | --- |\n| Celery | 1 Tray |")
	if len(rows) != 2 || rows[1][0] != "Celery" {
		t.Fatalf("unexpected parsed table: %+v", rows)
	}
	xlsxBytes, err := export.EncodeXLSX("Data", rows)
	if err != nil {
		t.Fatalf("EncodeXLSX: %v", err)
	}
	if _, err := zip.NewReader(bytes.NewReader(xlsxBytes), int64(len(xlsxBytes))); err != nil {
		t.Fatalf("invalid XLSX zip: %v", err)
	}

	// QR Generate + Decode round-trip
	qrImg, err := barcode.GenerateQR("https://pinpix.cn/test", 220)
	if err != nil {
		t.Fatalf("GenerateQR: %v", err)
	}
	decoded, err := barcode.Decode(qrImg)
	if err != nil || !strings.Contains(decoded.Text, "pinpix.cn/test") {
		t.Fatalf("QR Decode failed: %v, got %+v", err, decoded)
	}
}

func TestPinPixHeadlessUIAndGenerateIcon(t *testing.T) {
	// Ensure resources/icon.png exists for mygo build
	if err := os.MkdirAll("resources", 0o755); err == nil {
		if err := os.WriteFile(filepath.Join("resources", "icon.png"), icons.AppIconPNG(512), 0o644); err != nil {
			t.Fatalf("write icon.png: %v", err)
		}
	}

	previewDir := os.Getenv("PINPIX_PREVIEW_DIR")
	savePNG := func(name string, img *image.RGBA) {
		if previewDir == "" || img == nil {
			return
		}
		_ = os.MkdirAll(previewDir, 0o755)
		var buf bytes.Buffer
		_ = png.Encode(&buf, img)
		_ = os.WriteFile(filepath.Join(previewDir, name), buf.Bytes(), 0o644)
	}

	opts := ui.TesterOptions{
		Preferences: ui.Preferences{ReduceMotion: true, ReduceTransparency: true},
	}

	application := app.NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
	application.SetThemeForTest(app.ThemeLight)
	application.SetLanguageForTest("zh-CN")
	application.RecordHistory(makeSampleImage(480, 300), "示例截图")

	// 1. Test Apple macOS Control Panel (Light mode + Folder Picker + Multi-AI + i18n + Hotkey Recorder)
	tt := ui.NewTesterWith(application.RenderPanelForTest, 760, 520, opts)
	savePNG("panel_light_home.png", tt.Image())

	if err := tt.Click("常规与外观"); err != nil {
		t.Fatalf("failed to click 常规与外观 tab: %v", err)
	}
	if !tt.HasText("选择…") {
		t.Fatalf("expected folder picker button 选择… in General tab, texts=%v", tt.Texts())
	}
	savePNG("panel_light_general.png", tt.Image())

	// Verify live i18n switch to English and back to Simplified Chinese
	if err := tt.Click("English"); err != nil {
		t.Fatalf("failed to switch language to English: %v", err)
	}
	if !tt.HasText("Save Directory") || !tt.HasText("Browse…") {
		t.Fatalf("expected English UI labels after i18n switch, texts=%v", tt.Texts())
	}
	savePNG("panel_en_general.png", tt.Image())

	if err := tt.Click("OCR & AI"); err != nil {
		t.Fatalf("failed to click OCR & AI tab in English: %v", err)
	}
	if !tt.HasText("Active AI Profile") {
		t.Fatalf("expected multi-AI profile UI in English, texts=%v", tt.Texts())
	}
	savePNG("panel_en_ai.png", tt.Image())

	// Switch back to Simplified Chinese for Chinese previews
	if err := tt.Click("General"); err != nil {
		t.Fatalf("failed to return to General tab: %v", err)
	}
	if err := tt.Click("简体中文"); err != nil {
		t.Fatalf("failed to switch language back to 简体中文: %v", err)
	}

	if err := tt.Click("快捷键"); err != nil {
		t.Fatalf("failed to click 快捷键 tab: %v", err)
	}
	savePNG("panel_light_hotkeys.png", tt.Image())

	// Verify press-to-bind hotkey recorder captures real pressed chord (Ctrl+Alt+Q)
	if err := tt.Click("设置区域截图快捷键"); err != nil {
		t.Fatalf("failed to activate hotkey recorder: %v", err)
	}
	if !tt.HasText("请按下组合键…") {
		t.Fatalf("expected active hotkey recording prompt, texts=%v", tt.Texts())
	}
	savePNG("panel_light_hotkeys_recording.png", tt.Image())
	tt.Key(ui.Ctrl|ui.Alt, ui.KeyQ)
	if !tt.HasText("Alt") || !tt.HasText("Q") {
		t.Fatalf("expected recorded Ctrl+Alt+Q keycaps in UI, texts=%v", tt.Texts())
	}
	// Restore default hotkeys so settings remain clean
	_ = tt.Click("恢复默认快捷键")

	if err := tt.Click("识别与 AI"); err != nil {
		t.Fatalf("failed to click 识别与 AI tab: %v", err)
	}
	// Verify adding a new AI profile works live in the UI
	if err := tt.Click("新增配置"); err != nil {
		t.Fatalf("failed to click 新增配置 button: %v", err)
	}
	if !tt.HasText("已保存 3 套配置，可随时切换或在结果页即时选用") {
		t.Fatalf("expected 3 AI profiles after adding one, texts=%v", tt.Texts())
	}
	savePNG("panel_light_ai.png", tt.Image())

	if err := tt.Click("关于"); err != nil {
		t.Fatalf("failed to click 关于 tab: %v", err)
	}
	savePNG("panel_light_about.png", tt.Image())

	if err := tt.Click("切换深色模式"); err != nil {
		t.Fatalf("failed to click theme toggle: %v", err)
	}
	savePNG("panel_dark_about.png", tt.Image())

	if err := tt.Click("快速开始"); err != nil {
		t.Fatalf("failed to return to 快速开始 tab: %v", err)
	}
	savePNG("panel_dark_home.png", tt.Image())

	// 2. Test Capture Overlay Floating Toolbar in BOTH Light and Dark themes!
	application.SetThemeForTest(app.ThemeLight)
	ovViewLight := application.NewOverlaySessionForTest(makeSampleImage(960, 600))
	ttOvLight := ui.NewTesterWith(ovViewLight, 960, 600, opts)
	lightToolbarImg := ttOvLight.Image()
	savePNG("overlay_toolbar_light.png", lightToolbarImg)
	savePNG("overlay_toolbar.png", lightToolbarImg)

	application.SetThemeForTest(app.ThemeDark)
	ovViewDark := application.NewOverlaySessionForTest(makeSampleImage(960, 600))
	ttOvDark := ui.NewTesterWith(ovViewDark, 960, 600, opts)
	darkToolbarImg := ttOvDark.Image()
	savePNG("overlay_toolbar_dark.png", darkToolbarImg)

	// Verify toolbar pill background genuinely follows Light (bright) vs Dark (dark) theme
	// Toolbar pill sits at y ~ 490..530 (below selRect.Max.Y = 480)
	lightBarPx := lightToolbarImg.RGBAAt(460, 505)
	darkBarPx := darkToolbarImg.RGBAAt(460, 505)
	if lightBarPx.R <= darkBarPx.R+100 {
		t.Fatalf("expected light toolbar pill to be much brighter than dark toolbar pill: light=%v dark=%v", lightBarPx, darkBarPx)
	}
	application.SetThemeForTest(app.ThemeLight)

	// 3. Test Auto Window Snapping on hover + Live Drag Selection Box while dragging
	base := makeSampleImage(960, 600)
	// Fill background bright white so dim scrim vs bright cutout is unambiguously verifiable
	for i := 0; i < len(base.Pix); i += 4 {
		base.Pix[i], base.Pix[i+1], base.Pix[i+2], base.Pix[i+3] = 240, 244, 248, 255
	}
	wins := []winapi.WindowInfo{
		{Handle: 1, Title: "Visual Studio Code", Bounds: image.Rect(140, 90, 780, 500), Children: []winapi.WindowInfo{
			{Handle: 2, Title: "Explorer", Bounds: image.Rect(150, 130, 280, 475)},
		}},
	}
	interView := application.NewInteractiveOverlayForTest(base, wins)
	ttInter := ui.NewTesterWith(interView, 960, 600, opts)

	// Hover inside window without clicking -> should auto-snap and brighten inside (140..780, 90..500)
	ttInter.Move(360, 260)
	snapImg := ttInter.Image()
	savePNG("overlay_snap_hover.png", snapImg)
	insideSnap := snapImg.RGBAAt(400, 300)
	outsideSnap := snapImg.RGBAAt(40, 40)
	if insideSnap.R <= outsideSnap.R+40 {
		t.Fatalf("expected auto-snapped window interior to be un-dimmed vs scrim: inside=%v outside=%v", insideSnap, outsideSnap)
	}
	if edge := snapImg.RGBAAt(139, 350); edge != outsideSnap {
		t.Fatalf("snap outline extends beyond the crop: adjacent pixel=%v scrim=%v", edge, outsideSnap)
	}

	// Start dragging a custom region (200, 150) -> (540, 390) WITHOUT releasing -> drag box MUST be visible live!
	ttInter.Press(200, 150)
	ttInter.Move(540, 390)
	dragImg := ttInter.Image()
	savePNG("overlay_dragging.png", dragImg)
	insideDrag := dragImg.RGBAAt(350, 260)
	outsideDrag := dragImg.RGBAAt(650, 260) // was inside old snap window, now outside live drag box!
	if insideDrag.R <= outsideDrag.R+40 {
		t.Fatalf("expected live drag selection box to show bright cutout while dragging: inside=%v outside=%v", insideDrag, outsideDrag)
	}
	ttInter.Release(540, 390)

	// A click at an unhovered child pane must commit that pane, even if
	// the last preview highlighted the whole parent window.
	ttClick := ui.NewTesterWith(application.NewInteractiveOverlayForTest(base, wins), 960, 600, opts)
	ttClick.Move(400, 300)
	ttClick.Press(185, 250)
	ttClick.Release(185, 250)
	clickImg := ttClick.Image()
	if inside, outside := clickImg.RGBAAt(230, 290), clickImg.RGBAAt(400, 300); inside.R <= outside.R+40 {
		t.Fatalf("expected single click to select the child pane: inside=%v outside=%v", inside, outside)
	}
}
