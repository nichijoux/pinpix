package app

import (
	"bytes"
	"context"
	"fmt"
	"image"
	"image/color"
	"image/draw"
	_ "image/jpeg"
	"image/png"
	"log/slog"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"runtime/debug"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/barcode"
	"pinpix/internal/canvas"
	"pinpix/internal/export"
	"pinpix/internal/i18n"
	"pinpix/internal/icons"
	"pinpix/internal/ocr"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

const (
	maxHistoryEntries = 18
	maxHistoryBytes   = 28 << 20 // 28 MiB compressed PNG cap
	maxClosedPins     = 12
)

// HistoryEntry keeps a compressed PNG + tiny thumbnail so memory stays minimal.
type HistoryEntry struct {
	ID         int
	Title      string
	CapturedAt time.Time
	PNG        []byte
	Thumb      *ui.Bitmap
	Width      int
	Height     int
}

// DecodeImage decodes the compressed history PNG back to *image.RGBA on demand.
func (h HistoryEntry) DecodeImage() *image.RGBA {
	img, _, err := image.Decode(bytes.NewReader(h.PNG))
	if err != nil {
		return nil
	}
	return toRGBA(img)
}

// ClosedPinSnapshot stores closed pin metadata for PixPin's Ctrl+3 restore-pin feature.
type ClosedPinSnapshot struct {
	Kind      PinKind
	PNG       []byte
	Text      string
	ColorHex  string
	FilePath  string
	X, Y      int
	Scale     float64
	Opacity   float64
	Rotation  int
	FlipH     bool
	Grayscale bool
}

// App coordinates PinPix's system tray, global shortcuts, capture overlays,
// floating pins, scroll stitching, screen recording, and compact control panel.
type App struct {
	mu sync.Mutex

	tray     *mygo.Tray
	panelWin *mygo.Window
	panelTab int // 0=快速开始, 1=常规与外观, 2=快捷键, 3=识别与AI
	quitting bool

	activeOverlay *overlaySession
	activeScroll  *scrollSession
	activeRecord  *recordSession
	pins          []*PinWindow
	closedPins    []ClosedPinSnapshot
	pinMenuWin    *mygo.Window
	pinMenuOwner  *PinWindow

	toastWin *mygo.Window
	toastMsg string
	toastSeq int

	delayWin      *mygo.Window
	delayRemain   int
	delayCancelCh chan struct{}

	settingsPath string
	settings     Settings
	systemDark   bool
	darkMode     bool

	history       []HistoryEntry
	nextHistoryID int
	trayTrimTimer *time.Timer

	// Offline PP-OCRv6 model manager & download state
	ocrDataDir      string
	ppocr           *ocr.PPOCREngine
	ocrDownloading  bool
	ocrDownloadPct  float64
	ocrDownloadMsg  string
	ocrDownloadErr  string
	ocrDownloadStop context.CancelFunc

	// Remote model lists are scoped to each AI profile and its credentials.
	aiModelLists map[string]*aiModelListState

	// Automatic update state
	updateState UpdateState

	// Interactive press-to-bind hotkey recorder state
	recordingHotkeyID string
	recordingTarget   *string
	recordingPreview  string
	recordingHint     string
}

// New creates a PinPix application instance with loaded settings.
func New() *App {
	return NewWithSettingsPath(defaultSettingsPath())
}

// NewWithSettingsPath creates a PinPix application instance backed by a custom settings file.
func NewWithSettingsPath(sp string) *App {
	st := LoadSettings(sp)
	ocrDir := ocr.DefaultModelDir()
	return &App{
		settingsPath: sp,
		settings:     st,
		ocrDataDir:   ocrDir,
		ppocr:        ocr.NewPPOCREngine(ocrDir),
	}
}

// RecognizeImage runs the user's preferred offline OCR engine (PP-OCRv6 when
// selected & installed, otherwise Windows native OCR with automatic fallback).
func (a *App) RecognizeImage(img *image.RGBA) (winapi.OCRResult, error) {
	a.mu.Lock()
	eng := ocr.NormalizeEngine(a.settings.OCREngine)
	dir := a.ocrDataDir
	pp := a.ppocr
	a.mu.Unlock()

	if eng == ocr.EnginePPOCRv6 && ocr.Installed(dir) && pp != nil {
		res, err := pp.Recognize(img)
		if err == nil {
			return res, nil
		}
		// Graceful fallback to Windows native OCR if ONNX runtime fails on host
		slog.Warn("offline OCR failed; falling back to Windows OCR", "error", err)
		if fallback, fbErr := winapi.RecognizeImage(img); fbErr == nil {
			return fallback, nil
		} else {
			slog.Error("Windows OCR fallback failed", "error", fbErr)
		}
		return winapi.OCRResult{}, err
	}
	res, err := winapi.RecognizeImage(img)
	if err != nil {
		slog.Error("Windows OCR failed", "error", err)
	}
	return res, err
}

// StartPPOCRDownload downloads & verifies PP-OCRv6 ONNX models and runtime DLLs.
func (a *App) StartPPOCRDownload() {
	a.mu.Lock()
	if a.ocrDownloading {
		a.mu.Unlock()
		return
	}
	ctx, cancel := context.WithCancel(context.Background())
	a.ocrDownloading = true
	a.ocrDownloadPct = 0
	a.ocrDownloadMsg = "正在连接 ModelScope 下载 PP-OCRv6 模型..."
	a.ocrDownloadErr = ""
	a.ocrDownloadStop = cancel
	dir := a.ocrDataDir
	a.mu.Unlock()
	a.invalidateAllWindows()

	slog.Info("OCR model installation started", "directory", dir)
	go func() {
		err := ocr.DownloadPPOCRv6(ctx, dir, func(p ocr.DownloadProgress) {
			a.mu.Lock()
			a.ocrDownloadPct = p.Percent
			a.ocrDownloadMsg = p.Stage
			a.mu.Unlock()
			mygo.RunOnMain(func() { a.invalidateAllWindows() })
		})
		if err != nil {
			slog.Warn("OCR model installation stopped", "error", err)
		} else {
			slog.Info("OCR model installation completed", "directory", dir)
		}
		a.mu.Lock()
		a.ocrDownloading = false
		a.ocrDownloadStop = nil
		if err != nil {
			if ctx.Err() != nil {
				a.ocrDownloadErr = "已取消下载"
			} else {
				a.ocrDownloadErr = err.Error()
			}
		} else {
			a.ocrDownloadPct = 100
			a.ocrDownloadMsg = "PP-OCRv6 离线引擎已就绪"
			a.settings.OCREngine = string(ocr.EnginePPOCRv6)
			a.saveSettings()
		}
		a.mu.Unlock()
		mygo.RunOnMain(func() {
			a.invalidateAllWindows()
			if err == nil {
				a.ShowToast("PP-OCRv6 中文离线引擎已安装并启用")
			}
		})
	}()
}

// CancelPPOCRDownload cancels an in-flight PP-OCRv6 download.
func (a *App) CancelPPOCRDownload() {
	a.mu.Lock()
	stop := a.ocrDownloadStop
	a.mu.Unlock()
	if stop != nil {
		stop()
	}
}

// UninstallPPOCR releases loaded ONNX sessions and removes downloaded models.
func (a *App) UninstallPPOCR() {
	a.mu.Lock()
	pp := a.ppocr
	dir := a.ocrDataDir
	a.mu.Unlock()
	if pp != nil {
		pp.Release()
	}
	if err := ocr.Uninstall(dir); err != nil {
		slog.Error("OCR uninstall failed", "directory", dir, "error", err)
		a.ShowToast("卸载 OCR 模型失败: " + err.Error())
		return
	}
	slog.Info("OCR models uninstalled", "directory", dir)
	a.mu.Lock()
	a.settings.OCREngine = string(ocr.EngineSystem)
	a.ocrDownloadMsg = ""
	a.ocrDownloadErr = ""
	a.saveSettings()
	a.mu.Unlock()
	a.invalidateAllWindows()
	a.ShowToast("已卸载 PP-OCRv6 模型并切回系统原生 OCR")
}

// Tokens returns the active Apple macOS HIG color & spacing tokens.
func (a *App) Tokens() theme.Tokens {
	return theme.For(a.darkMode)
}

// Locale returns the currently resolved UI locale ("zh-CN" or "en").
func (a *App) Locale() i18n.Locale {
	return i18n.Resolve(a.settings.Language)
}

// T resolves a localized UI string for the current language setting.
func (a *App) T(key string, args ...any) string {
	return i18n.T(a.Locale(), key, args...)
}

// SetThemeForTest forces Light or Dark mode in headless UI tests.
func (a *App) SetThemeForTest(mode ThemeMode) {
	a.settings.Theme = mode
	a.recomputeTheme()
}

// SetLanguageForTest switches the display language ("auto", "zh-CN", "en") in tests.
func (a *App) SetLanguageForTest(lang string) {
	a.settings.Language = string(i18n.Normalize(lang))
}

// Run starts MyGo's native Direct3D 11 event loop in the system tray without
// opening the control panel, and registers global hotkeys.
func (a *App) Run() error {
	mygo.App.SetName("PinPix")
	mygo.App.SetVersion("1.0.0")

	// Let the running instance handle repeated launches before creating any
	// windows, tray icons, or global shortcuts in this process.
	if !mygo.App.RequestSingleInstanceLock() {
		return nil
	}
	mygo.App.OnSecondInstance(func(_ []string, _ string) {
		slog.Info("second launch received; opening control panel")
		mygo.App.WhenReady(func() {
			a.ShowPanel(tabQuickStart)
		})
	})

	mygo.App.WhenReady(func() {
		a.systemDark = mygo.Theme.IsDark()
		a.recomputeTheme()

		mygo.Theme.OnUpdated(func() {
			a.mu.Lock()
			a.systemDark = mygo.Theme.IsDark()
			a.recomputeTheme()
			a.mu.Unlock()
			a.invalidateAllWindows()
		})

		a.setupTray()
		a.registerHotkeys()
		a.startAutoUpdateCheckLoop()
		slog.Info("application ready in system tray", "version", a.AppVersion(), "settings", a.settingsPath,
			"ocr_dir", a.ocrDataDir, "save_dir", a.settings.SaveDir)
	})

	// Stay resident in the Windows system tray when all windows are closed.
	mygo.App.OnWindowAllClosed(func() {
		a.scheduleMemoryTrim()
	})

	mygo.App.OnBeforeQuit(func(e *mygo.QuitEvent) {
		slog.Info("application quitting")
		a.mu.Lock()
		a.quitting = true
		a.mu.Unlock()
		mygo.GlobalShortcut.UnregisterAll()
		if a.tray != nil {
			a.tray.Destroy()
		}
	})

	return mygo.App.Run()
}

func (a *App) recomputeTheme() {
	switch a.settings.Theme {
	case ThemeLight:
		a.darkMode = false
	case ThemeDark:
		a.darkMode = true
	default:
		a.darkMode = a.systemDark
	}
}

func (a *App) invalidateAllWindows() {
	if a.panelWin != nil && !a.panelWin.IsDestroyed() {
		a.panelWin.Invalidate()
	}
	a.mu.Lock()
	pins := append([]*PinWindow(nil), a.pins...)
	menuWin := a.pinMenuWin
	a.mu.Unlock()
	for _, p := range pins {
		if p != nil && p.win != nil && !p.win.IsDestroyed() {
			p.win.Invalidate()
		}
	}
	if menuWin != nil && !menuWin.IsDestroyed() {
		menuWin.Invalidate()
	}
}

func (a *App) setupTray() {
	iconPNG := icons.AppIconPNG(64)
	t, err := mygo.NewTray(mygo.TrayOptions{
		Icon:    iconPNG,
		ToolTip: a.T("app.tooltip"),
	})
	if err != nil {
		slog.Error("cannot create system tray icon", "error", err)
		return
	}
	a.tray = t
	t.OnClick(func() {
		a.ShowPanel(0)
	})
	a.rebuildTrayMenu()
}

func (a *App) rebuildTrayMenu() {
	if a.tray == nil {
		return
	}
	hk := a.settings.Hotkeys
	m := mygo.NewMenu([]*mygo.MenuItem{
		{
			Label:       a.T("tray.capture"),
			Accelerator: hk.Capture,
			Click:       func(*mygo.MenuItem, *mygo.Window) { a.StartCapture(canvas.ShapeRect) },
		},
		{
			Label:       a.T("tray.scroll"),
			Accelerator: hk.Scroll,
			Click:       func(*mygo.MenuItem, *mygo.Window) { a.StartScrollCaptureFromOverlay() },
		},
		{
			Label:       a.T("tray.record"),
			Accelerator: hk.Record,
			Click:       func(*mygo.MenuItem, *mygo.Window) { a.StartRecordFromOverlay() },
		},
		{
			Label:       a.T("tray.fullscreen"),
			Accelerator: hk.Fullscreen,
			Click:       func(*mygo.MenuItem, *mygo.Window) { a.CaptureFullscreenNow() },
		},
		{
			Label:       a.T("tray.delay", a.settings.DelaySeconds),
			Accelerator: hk.DelayCapture,
			Click:       func(*mygo.MenuItem, *mygo.Window) { a.StartDelayCapture() },
		},
		mygo.Separator(),
		{
			Label:       a.T("tray.pin_clipboard"),
			Accelerator: hk.PinClipboard,
			Click:       func(*mygo.MenuItem, *mygo.Window) { a.PinFromClipboard() },
		},
		{
			Label:       a.T("tray.restore_pin"),
			Accelerator: hk.RestorePin,
			Click:       func(*mygo.MenuItem, *mygo.Window) { a.RestoreLastClosedPin() },
		},
		{
			Label: a.T("tray.qrcode"),
			Click: func(*mygo.MenuItem, *mygo.Window) { a.ShowBarcodeWindow(barcode.Result{}, true) },
		},
		mygo.Separator(),
		{
			Label: a.T("tray.open_panel"),
			Click: func(*mygo.MenuItem, *mygo.Window) { a.ShowPanel(0) },
		},
		{
			Label: a.T("tray.preferences"),
			Click: func(*mygo.MenuItem, *mygo.Window) { a.ShowPanel(1) },
		},
		{
			Label: ifStr(a.GetUpdateState().HasUpdate, a.T("tray.update_found", a.GetUpdateState().LatestVer), a.T("tray.check_updates")),
			Click: func(*mygo.MenuItem, *mygo.Window) {
				a.ShowPanel(tabAbout)
				a.CheckForUpdates(false)
			},
		},
		mygo.Separator(),
		{
			Label: a.T("tray.quit"),
			Click: func(*mygo.MenuItem, *mygo.Window) { mygo.App.Quit() },
		},
	})
	a.tray.SetMenu(m)
}

func (a *App) registerHotkeys() {
	if !mygo.App.IsReady() {
		return
	}
	mygo.GlobalShortcut.UnregisterAll()
	hk := a.settings.Hotkeys
	reg := func(acc string, fn func()) {
		acc = strings.TrimSpace(acc)
		if acc == "" {
			return
		}
		if err := mygo.GlobalShortcut.Register(acc, fn); err != nil {
			slog.Warn("cannot register global shortcut", "shortcut", acc, "error", err)
		}
	}
	reg(hk.Capture, func() { a.StartCapture(canvas.ShapeRect) })
	reg(hk.PinClipboard, func() { a.PinFromClipboard() })
	reg(hk.RestorePin, func() { a.RestoreLastClosedPin() })
	reg(hk.Scroll, func() { a.StartScrollCaptureFromOverlay() })
	reg(hk.Record, func() { a.StartRecordFromOverlay() })
	reg(hk.Fullscreen, func() { a.CaptureFullscreenNow() })
	reg(hk.DelayCapture, func() { a.StartDelayCapture() })
}

func (a *App) saveSettings() {
	if err := SaveSettings(a.settingsPath, a.settings); err != nil {
		slog.Error("cannot save settings", "path", a.settingsPath, "error", err)
	}
}

// ShowToast displays a minimal, non-intrusive floating Swiss toast confirmation.
func (a *App) ShowToast(msg string) {
	if strings.TrimSpace(msg) == "" || !mygo.App.IsReady() {
		return
	}
	mygo.RunOnMain(func() {
		a.mu.Lock()
		a.toastMsg = msg
		a.toastSeq++
		seq := a.toastSeq
		w := a.toastWin
		a.mu.Unlock()

		tw := max(180, min(420, len([]rune(msg))*14+44))
		th := 40
		mons := winapi.ListMonitors()
		px, py := 800, 960
		if len(mons) > 0 {
			m := mons[0]
			for _, mm := range mons {
				if mm.Primary {
					m = mm
					break
				}
			}
			sc := m.Scale
			if sc <= 0 {
				sc = 1
			}
			px = int(float64(m.Work.Min.X)/sc) + (int(float64(m.Work.Dx())/sc)-tw)/2
			py = int(float64(m.Work.Max.Y)/sc) - th - 36
		}

		if w == nil || w.IsDestroyed() {
			w = mygo.NewWindow(mygo.WindowOptions{
				Title:         "PinPix Toast",
				Width:         tw,
				Height:        th,
				X:             px,
				Y:             py,
				Frameless:     true,
				Transparent:   true,
				AlwaysOnTop:   true,
				SkipTaskbar:   true,
				DisableResize: true,
				DisableShadow: true,
				Hidden:        true,
				Content: ui.View(func(c *ui.Context) {
					tk := a.Tokens()
					c.SetTheme(tk.MyGoTheme())
					c.Root().Background(ui.Transparent)
					a.mu.Lock()
					txt := a.toastMsg
					a.mu.Unlock()
					ui.Row(c).
						Size(float32(tw), float32(th)).
						Justify(ui.Center).
						AlignItems(ui.Center).
						Background(tk.BadgeBg).
						Border(1, tk.BadgeBorder).
						Shadow(0, 6, 18, 0, tk.ToolbarShadow).
						Radius(20).
						PaddingX(16).
						Children(func() {
							ui.Text(c, txt).FontSize(12.5).FontWeight(500).TextColor(tk.BadgeText)
						})
				}),
			})
			w.SetIgnoreMouseEvents(true)
			w.SetContentProtection(true)
			a.mu.Lock()
			a.toastWin = w
			a.mu.Unlock()
		} else {
			w.SetBounds(mygo.Rectangle{X: px, Y: py, Width: tw, Height: th})
			w.Invalidate()
		}
		w.ShowInactive()

		time.AfterFunc(2200*time.Millisecond, func() {
			mygo.RunOnMain(func() {
				a.mu.Lock()
				still := a.toastSeq == seq
				win := a.toastWin
				a.mu.Unlock()
				if still && win != nil && !win.IsDestroyed() {
					win.Hide()
				}
			})
		})
	})
}

// RecordHistory compresses and stores a capture in session history.
func (a *App) RecordHistory(img *image.RGBA, title string) {
	if img == nil || img.Bounds().Empty() {
		return
	}
	var buf bytes.Buffer
	enc := png.Encoder{CompressionLevel: png.BestSpeed}
	if err := enc.Encode(&buf, img); err != nil {
		return
	}
	raw := buf.Bytes()
	thumbImg := makeThumbnail(img, 240, 140)
	thumbBmp := ui.NewBitmap(thumbImg)

	a.mu.Lock()
	a.nextHistoryID++
	entry := HistoryEntry{
		ID:         a.nextHistoryID,
		Title:      title,
		CapturedAt: time.Now(),
		PNG:        raw,
		Thumb:      thumbBmp,
		Width:      img.Bounds().Dx(),
		Height:     img.Bounds().Dy(),
	}
	a.history = append([]HistoryEntry{entry}, a.history...)
	if len(a.history) > maxHistoryEntries {
		a.history = a.history[:maxHistoryEntries]
	}
	total := 0
	for i := range a.history {
		total += len(a.history[i].PNG)
		if total > maxHistoryBytes && i > 0 {
			a.history = a.history[:i]
			break
		}
	}
	a.mu.Unlock()

	if a.panelWin != nil && !a.panelWin.IsDestroyed() {
		a.panelWin.Invalidate()
	}
}

// CopyImageToClipboard writes img as PNG to the Windows clipboard and records history.
func (a *App) CopyImageToClipboard(img *image.RGBA, title string) {
	if img == nil {
		return
	}
	var buf bytes.Buffer
	if err := png.Encode(&buf, img); err != nil {
		slog.Error("cannot encode clipboard image", "error", err)
		return
	}
	if err := mygo.Clipboard.WriteImage(buf.Bytes()); err != nil {
		slog.Error("cannot write image to clipboard", "error", err)
		a.ShowToast("复制失败: " + err.Error())
		return
	}
	a.RecordHistory(img, title)
	a.ShowToast(a.T("toast.copied"))
}

// SaveImageQuick saves img immediately to SaveDir or opens Save dialog if empty.
func (a *App) SaveImageQuick(img *image.RGBA, anns []canvas.Annotation) {
	if img == nil {
		return
	}
	style := canvas.ExportStyle{
		CornerRadius: a.settings.CornerRadius,
		ShadowSize:   a.settings.ShadowSize,
		Watermark:    a.settings.WatermarkText,
	}
	fmtName := export.ImageFormat(a.settings.DefaultFormat)
	res, err := export.EncodeImage(img, anns, style, fmtName, a.settings.JPEGQuality)
	if err != nil {
		slog.Error("cannot encode exported image", "format", fmtName, "error", err)
		a.ShowToast("导出失败: " + err.Error())
		return
	}
	ext := string(fmtName)
	if ext == "" {
		ext = "png"
	}
	name := fmt.Sprintf("PinPix_%s.%s", time.Now().Format("20060102_150405"), ext)
	defPath := name
	if a.settings.SaveDir != "" {
		_ = os.MkdirAll(a.settings.SaveDir, 0o755)
		defPath = filepath.Join(a.settings.SaveDir, name)
	}
	go func() {
		chosen, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
			Title:       "保存截图",
			DefaultPath: defPath,
			Filters: []mygo.FileFilter{
				{Name: "PNG 图片", Extensions: []string{"png"}},
				{Name: "JPEG 图片", Extensions: []string{"jpg", "jpeg"}},
				{Name: "WebP 图片", Extensions: []string{"webp"}},
				{Name: "PDF 文档", Extensions: []string{"pdf"}},
			},
		})
		if err != nil || chosen == "" {
			return
		}
		targetExt := strings.TrimPrefix(strings.ToLower(filepath.Ext(chosen)), ".")
		if targetExt == "jpeg" {
			targetExt = "jpg"
		}
		if targetExt != "" && export.ImageFormat(targetExt) != fmtName {
			if re, err := export.EncodeImage(img, anns, style, export.ImageFormat(targetExt), a.settings.JPEGQuality); err == nil {
				res = re
			}
		}
		if err := os.WriteFile(chosen, res.Data, 0o644); err != nil {
			slog.Error("cannot save exported image", "path", chosen, "error", err)
			a.ShowToast("保存失败: " + err.Error())
			return
		}
		a.RecordHistory(canvas.RenderFinal(img, anns, style), filepath.Base(chosen))
		a.ShowToast("已保存 " + filepath.Base(chosen) + " (" + res.SizeStr + ")")
	}()
}

// CaptureFullscreenNow captures the primary monitor, copies to clipboard, and records history.
func (a *App) CaptureFullscreenNow() {
	go func() {
		time.Sleep(120 * time.Millisecond)
		img, _, err := winapi.CapturePrimaryMonitor()
		if err != nil || img == nil {
			slog.Error("fullscreen capture failed", "error", err)
			a.ShowToast("全屏截图失败")
			return
		}
		a.CopyImageToClipboard(img, "全屏截图")
	}()
}

// StartDelayCapture shows a crisp Swiss countdown pill before triggering capture.
func (a *App) StartDelayCapture() {
	sec := a.settings.DelaySeconds
	if sec < 1 {
		sec = 3
	}
	a.mu.Lock()
	if a.delayCancelCh != nil {
		close(a.delayCancelCh)
	}
	cancel := make(chan struct{})
	a.delayCancelCh = cancel
	a.delayRemain = sec
	a.mu.Unlock()

	mygo.RunOnMain(func() {
		if a.delayWin != nil && !a.delayWin.IsDestroyed() {
			a.delayWin.Close()
		}
		a.delayWin = mygo.NewWindow(mygo.WindowOptions{
			Title:         "延时截图",
			Width:         160,
			Height:        52,
			Frameless:     true,
			Transparent:   true,
			AlwaysOnTop:   true,
			SkipTaskbar:   true,
			DisableResize: true,
			DisableShadow: true,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				c.Root().Background(ui.Transparent)
				a.mu.Lock()
				rem := a.delayRemain
				a.mu.Unlock()
				ui.Row(c).
					Size(160, 52).
					Justify(ui.Center).
					AlignItems(ui.Center).
					Gap(10).
					Background(tk.BadgeBg).
					Border(1.5, tk.Accent).
					Radius(26).
					Children(func() {
						ui.Icon(c, icons.CaptureDelay).Size(18, 18).TextColor(tk.Accent)
						ui.Textf(c, "%d 秒后截图", rem).FontSize(13.5).FontWeight(600).TextColor(tk.BadgeText)
					})
			}),
		})
		a.delayWin.SetContentProtection(true)
	})

	go func() {
		for r := sec; r > 0; r-- {
			a.mu.Lock()
			a.delayRemain = r
			w := a.delayWin
			a.mu.Unlock()
			if w != nil && !w.IsDestroyed() {
				w.Invalidate()
			}
			select {
			case <-cancel:
				mygo.RunOnMain(func() {
					if w != nil && !w.IsDestroyed() {
						w.Close()
					}
				})
				return
			case <-time.After(time.Second):
			}
		}
		mygo.RunOnMain(func() {
			a.mu.Lock()
			w := a.delayWin
			a.delayWin = nil
			a.mu.Unlock()
			if w != nil && !w.IsDestroyed() {
				w.Close()
			}
			a.StartCapture(canvas.ShapeRect)
		})
	}()
}

var hexColorRe = regexp.MustCompile(`^#?([0-9a-fA-F]{6})$`)

// PinFromClipboard implements PixPin's smart clipboard pinning:
// pins Image, Color (#RRGGBB), File card, or Text card directly to screen!
func (a *App) PinFromClipboard() {
	// 1. Check files
	if files, err := mygo.Clipboard.ReadFiles(); err == nil && len(files) > 0 {
		a.OpenFilePin(files[0])
		return
	}
	// 2. Check image
	if raw := mygo.Clipboard.ReadImage(); len(raw) > 0 {
		if img, _, err := image.Decode(bytes.NewReader(raw)); err == nil {
			a.OpenImagePin(toRGBA(img), 160, 120)
			return
		}
	}
	// 3. Check text / HEX color
	txt := strings.TrimSpace(mygo.Clipboard.ReadText())
	if txt != "" {
		if m := hexColorRe.FindStringSubmatch(txt); len(m) == 2 {
			r, _ := strconv.ParseUint(m[1][0:2], 16, 8)
			g, _ := strconv.ParseUint(m[1][2:4], 16, 8)
			b, _ := strconv.ParseUint(m[1][4:6], 16, 8)
			a.OpenColorPin(color.RGBA{R: uint8(r), G: uint8(g), B: uint8(b), A: 255})
			return
		}
		a.OpenTextPin(txt)
		return
	}
	a.ShowToast("剪贴板为空，可先复制图片、文字、色值或文件")
}

// RestoreLastClosedPin re-opens the most recently closed pin (Ctrl+3).
func (a *App) RestoreLastClosedPin() {
	a.mu.Lock()
	if len(a.closedPins) == 0 {
		a.mu.Unlock()
		a.ShowToast("暂无可恢复的历史贴图")
		return
	}
	snap := a.closedPins[len(a.closedPins)-1]
	a.closedPins = a.closedPins[:len(a.closedPins)-1]
	a.mu.Unlock()

	switch snap.Kind {
	case PinKindText:
		a.OpenTextPin(snap.Text)
	case PinKindFile:
		a.OpenFilePin(snap.FilePath)
	case PinKindColor:
		if m := hexColorRe.FindStringSubmatch(snap.ColorHex); len(m) == 2 {
			r, _ := strconv.ParseUint(m[1][0:2], 16, 8)
			g, _ := strconv.ParseUint(m[1][2:4], 16, 8)
			b, _ := strconv.ParseUint(m[1][4:6], 16, 8)
			a.OpenColorPin(color.RGBA{R: uint8(r), G: uint8(g), B: uint8(b), A: 255})
		}
	default:
		if img, _, err := image.Decode(bytes.NewReader(snap.PNG)); err == nil {
			p := a.OpenImagePin(toRGBA(img), snap.X, snap.Y)
			if p != nil {
				p.scale = snap.Scale
				p.opacity = snap.Opacity
				p.rotation = snap.Rotation
				p.flipH = snap.FlipH
				p.grayscale = snap.Grayscale
				p.applyWindowTransform()
			}
		}
	}
}

func (a *App) pushClosedPin(snap ClosedPinSnapshot) {
	a.mu.Lock()
	a.closedPins = append(a.closedPins, snap)
	if len(a.closedPins) > maxClosedPins {
		a.closedPins = a.closedPins[len(a.closedPins)-maxClosedPins:]
	}
	a.mu.Unlock()
}

func (a *App) scheduleMemoryTrim() {
	a.mu.Lock()
	if a.trayTrimTimer != nil {
		a.trayTrimTimer.Stop()
	}
	a.trayTrimTimer = time.AfterFunc(4*time.Second, func() {
		a.mu.Lock()
		idle := a.activeOverlay == nil && a.activeScroll == nil && a.activeRecord == nil && len(a.pins) == 0 && (a.panelWin == nil || a.panelWin.IsDestroyed() || !a.panelWin.IsVisible())
		a.mu.Unlock()
		if idle {
			runtime.GC()
			debug.FreeOSMemory()
			winapi.TrimWorkingSet()
		}
	})
	a.mu.Unlock()
}

func toRGBA(src image.Image) *image.RGBA {
	if r, ok := src.(*image.RGBA); ok && r.Bounds().Min == (image.Point{}) {
		return r
	}
	b := src.Bounds()
	dst := image.NewRGBA(image.Rect(0, 0, b.Dx(), b.Dy()))
	draw.Draw(dst, dst.Bounds(), src, b.Min, draw.Src)
	return dst
}

func makeThumbnail(src *image.RGBA, maxW, maxH int) *image.RGBA {
	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	if sw <= 0 || sh <= 0 {
		return image.NewRGBA(image.Rect(0, 0, 1, 1))
	}
	scale := min(float64(maxW)/float64(sw), float64(maxH)/float64(sh))
	if scale > 1 {
		scale = 1
	}
	dw := max(1, int(float64(sw)*scale+0.5))
	dh := max(1, int(float64(sh)*scale+0.5))
	dst := image.NewRGBA(image.Rect(0, 0, dw, dh))
	for y := 0; y < dh; y++ {
		sy := min(sh-1, int(float64(y)/scale))
		for x := 0; x < dw; x++ {
			sx := min(sw-1, int(float64(x)/scale))
			so := sy*src.Stride + sx*4
			do := y*dst.Stride + x*4
			copy(dst.Pix[do:do+4], src.Pix[so:so+4])
		}
	}
	return dst
}

// RunAITaskAsync launches one of PixPin's 4 AI Vision workflows and displays the result window.
func (a *App) RunAITaskAsync(img *image.RGBA, task ai.Task) {
	a.OpenAIWindow(img, task)
}
