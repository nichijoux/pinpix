package app

import (
	"bytes"
	"context"
	"crypto/sha256"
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
	"runtime/debug"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/canvas"
	"pinpix/internal/export"
	"pinpix/internal/i18n"
	"pinpix/internal/icons"
	"pinpix/internal/ocr"
	"pinpix/internal/storage"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

const (
	maxHistoryEntries = 18
	maxHistoryBytes   = 28 << 20 // 28 MiB compressed PNG cap
	maxClosedPins     = 12
	maxClosedPinBytes = 28 << 20
)

// HistoryEntry keeps a compressed PNG + tiny thumbnail so memory stays minimal.
type HistoryEntry struct {
	ID         int
	Title      string
	CapturedAt time.Time
	PNG        []byte
	Hash       [32]byte
	TempPath   string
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
	file      *os.File // oversized restore data, automatically deleted on close
	historyID int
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

	tray        *mygo.Tray
	trayMenuWin *mygo.Window
	panelWin    *mygo.Window
	panelTab    int // 0=工作台, 1=常规, 2=快捷键, 3=识别与AI, 4=关于
	panelTabDir int // +1 down, -1 up for directional page transitions
	quitting    bool

	activeOverlay *overlaySession
	activeScroll  *scrollSession
	activeRecord  *recordSession
	pins          []*PinWindow
	closedMu      sync.Mutex
	closedPins    []ClosedPinSnapshot
	pinMenuWin    *mygo.Window
	pinMenuOwner  *PinWindow

	toastWin         *mygo.Window
	toastMsg         string
	toastActionLabel string
	toastActionFn    func()
	toastSeq         int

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
	a.ocrDownloadMsg = a.T("ai.ppocr_connecting")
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
				a.ocrDownloadErr = a.T("ai.ppocr_canceled")
			} else {
				a.ocrDownloadErr = err.Error()
			}
		} else {
			a.ocrDownloadPct = 100
			a.ocrDownloadMsg = a.T("toast.ppocr_ready")
			a.settings.OCREngine = string(ocr.EnginePPOCRv6)
			a.saveSettings()
		}
		a.mu.Unlock()
		mygo.RunOnMain(func() {
			a.invalidateAllWindows()
			if err == nil {
				a.ShowToast(a.T("toast.ppocr_ready"))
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
		a.ShowToast(a.T("toast.ppocr_remove_failed", err.Error()))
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
	a.ShowToast(a.T("toast.ppocr_removed"))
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
	mygo.App.SetVersion("1.1.1")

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
		a.refreshLaunchAtStartup()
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
		active := a.activeRecord
		a.activeRecord = nil
		a.mu.Unlock()
		if active != nil {
			active.rec.Stop().Close()
		}
		a.clearClosedPins()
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
	a.mu.Lock()
	panelWin := a.panelWin
	pins := append([]*PinWindow(nil), a.pins...)
	menuWin := a.pinMenuWin
	trayMenu := a.trayMenuWin
	a.mu.Unlock()
	if panelWin != nil && !panelWin.IsDestroyed() {
		panelWin.Invalidate()
	}
	for _, p := range pins {
		if p != nil && p.win != nil && !p.win.IsDestroyed() {
			p.win.Invalidate()
		}
		if p != nil && p.selBarWin != nil && !p.selBarWin.IsDestroyed() {
			p.selBarWin.Invalidate()
		}
	}
	if menuWin != nil && !menuWin.IsDestroyed() {
		menuWin.Invalidate()
	}
	if trayMenu != nil && !trayMenu.IsDestroyed() {
		trayMenu.Invalidate()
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
		a.closeTrayContextMenu(nil)
		a.ShowPanel(tabQuickStart)
	})
	t.OnRightClick(func() {
		a.openTrayContextMenu()
	})
}

func (a *App) rebuildTrayMenu() {
	a.mu.Lock()
	w := a.trayMenuWin
	a.mu.Unlock()
	if w != nil && !w.IsDestroyed() {
		w.Invalidate()
	}
}

// ActivePinStats returns the number of currently open pins and how many have click-through enabled.
func (a *App) ActivePinStats() (total int, passthrough int) {
	a.mu.Lock()
	defer a.mu.Unlock()
	for _, p := range a.pins {
		if p == nil || (p.win != nil && p.win.IsDestroyed()) {
			continue
		}
		total++
		if p.clickThrough {
			passthrough++
		}
	}
	return total, passthrough
}

// DisableAllClickThrough restores normal mouse interaction on every click-through pin.
func (a *App) DisableAllClickThrough() {
	a.mu.Lock()
	pins := append([]*PinWindow(nil), a.pins...)
	a.mu.Unlock()

	changed := 0
	for _, p := range pins {
		if p == nil || !p.clickThrough {
			continue
		}
		p.clickThrough = false
		if p.win != nil && !p.win.IsDestroyed() {
			p.win.SetIgnoreMouseEvents(false)
			p.win.Invalidate()
		}
		changed++
	}
	a.rebuildTrayMenu()
	a.invalidateAllWindows()
	if changed > 0 {
		a.ShowToast(a.T("toast.passthrough_disabled", changed))
	}
}

// CloseAllPins disables click-through and closes every open pin window cleanly.
func (a *App) CloseAllPins() {
	a.mu.Lock()
	pins := append([]*PinWindow(nil), a.pins...)
	a.mu.Unlock()

	closed := 0
	for _, p := range pins {
		if p == nil {
			continue
		}
		p.clickThrough = false
		p.closeSelectionBar()
		if p.win != nil && !p.win.IsDestroyed() {
			p.win.SetIgnoreMouseEvents(false)
			p.win.Close()
			closed++
		} else {
			a.mu.Lock()
			for i, cur := range a.pins {
				if cur == p {
					a.pins = slices.Delete(a.pins, i, i+1)
					closed++
					break
				}
			}
			a.mu.Unlock()
		}
	}
	a.rebuildTrayMenu()
	a.invalidateAllWindows()
	if closed > 0 {
		a.ShowToast(a.T("toast.all_pins_closed"))
	}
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

// ShowToast displays a compact, non-intrusive floating toast confirmation.
func (a *App) ShowToast(msg string) {
	a.ShowToastWithAction(msg, "", nil)
}

// ShowFileSavedToast shows a compact confirmation toast with a one-click button
// that opens Windows Explorer and selects the saved file or directory.
func (a *App) ShowFileSavedToast(msg, targetPath string) {
	if strings.TrimSpace(targetPath) == "" {
		a.ShowToast(msg)
		return
	}
	a.ShowToastWithAction(msg, a.T("toast.open_folder"), func() {
		openPathInExplorer(targetPath)
	})
}

// ShowToastWithAction displays a compact floating toast with an optional clickable action pill.
func (a *App) ShowToastWithAction(msg, actionLabel string, onAction func()) {
	if strings.TrimSpace(msg) == "" || !mygo.App.IsReady() {
		return
	}
	hasAction := strings.TrimSpace(actionLabel) != "" && onAction != nil
	mygo.RunOnMain(func() {
		a.mu.Lock()
		a.toastMsg = msg
		if hasAction {
			a.toastActionLabel = actionLabel
			a.toastActionFn = onAction
		} else {
			a.toastActionLabel = ""
			a.toastActionFn = nil
		}
		a.toastSeq++
		seq := a.toastSeq
		w := a.toastWin
		a.mu.Unlock()

		tw := toastPillWidth(msg, ifStr(hasAction, actionLabel, ""))
		th := toastHeight
		windowWidth := tw + 2*toastShadowPadding
		windowHeight := th + 2*toastShadowPadding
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

		// Keep the pill's position stable while giving its shadow transparent room.
		px -= toastShadowPadding
		py -= toastShadowPadding
		if w == nil || w.IsDestroyed() {
			w = mygo.NewWindow(mygo.WindowOptions{
				Title:         "PinPix Toast",
				Width:         windowWidth,
				Height:        windowHeight,
				X:             px,
				Y:             py,
				Frameless:     true,
				Transparent:   true,
				AlwaysOnTop:   true,
				SkipTaskbar:   true,
				DisableResize: true,
				DisableShadow: true,
				Hidden:        true,
				Content:       ui.View(a.renderToast),
			})
			w.SetContentProtection(true)
			toastWin := w
			w.OnClose(func(_ *mygo.CloseEvent) {
				a.mu.Lock()
				if a.toastWin == toastWin {
					a.toastWin = nil
				}
				a.mu.Unlock()
				a.scheduleMemoryTrim()
			})
			a.mu.Lock()
			a.toastWin = w
			a.mu.Unlock()
		} else {
			w.SetBounds(mygo.Rectangle{X: px, Y: py, Width: windowWidth, Height: windowHeight})
			w.Invalidate()
		}
		w.SetIgnoreMouseEvents(!hasAction)
		w.ShowInactive()

		dismissAfter := 2200 * time.Millisecond
		if hasAction {
			dismissAfter = 4500 * time.Millisecond
		}
		time.AfterFunc(dismissAfter, func() {
			mygo.RunOnMain(func() {
				a.mu.Lock()
				still := a.toastSeq == seq
				win := a.toastWin
				if still {
					a.toastActionLabel = ""
					a.toastActionFn = nil
					a.toastWin = nil
				}
				a.mu.Unlock()
				if still && win != nil && !win.IsDestroyed() {
					win.Close()
					a.scheduleMemoryTrim()
				}
			})
		})
	})
}

// RecordHistory compresses and stores a capture in session history, deduplicating
// identical images so repeated copies never clutter recent captures.
func (a *App) RecordHistory(img *image.RGBA, title string) {
	a.recordCapture(img, title)
}

// All captures use the same encoding so hashes and restore snapshots can be shared.
func encodeCapturePNG(img *image.RGBA) ([]byte, error) {
	var buf bytes.Buffer
	enc := png.Encoder{CompressionLevel: png.BestSpeed}
	if err := enc.Encode(&buf, img); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

// A bytes.Buffer can be almost twice the size of the encoded image. Avoid
// retaining that spare capacity for the lifetime of a history or restore entry.
func compactPNG(raw []byte) []byte {
	if cap(raw)-len(raw) < 4096 {
		return raw
	}
	dst := make([]byte, len(raw))
	copy(dst, raw)
	return dst
}

func (a *App) recordCapture(img *image.RGBA, title string) int {
	if img == nil || img.Bounds().Empty() {
		return 0
	}
	raw, err := encodeCapturePNG(img)
	if err != nil {
		return 0
	}
	return a.recordPNG(img, title, raw)
}

func (a *App) recordPNG(img *image.RGBA, title string, raw []byte) int {
	sum := sha256.Sum256(raw)
	a.mu.Lock()
	id := a.promoteHistoryLocked(sum, title)
	if id == 0 {
		previousID := a.nextHistoryID
		a.mu.Unlock()
		// Do not copy a large PNG or recreate its thumbnail on a duplicate.
		entry := HistoryEntry{
			Title:  title,
			PNG:    compactPNG(raw),
			Hash:   sum,
			Thumb:  ui.NewBitmap(makeThumbnail(img, 240, 140)),
			Width:  img.Bounds().Dx(),
			Height: img.Bounds().Dy(),
		}
		a.mu.Lock()
		if previousID != a.nextHistoryID {
			// A concurrent capture may have inserted the same image.
			id = a.promoteHistoryLocked(sum, title)
		}
		if id == 0 {
			id = a.insertHistoryLocked(entry)
		}
	}
	panelWin := a.panelWin
	a.mu.Unlock()
	if panelWin != nil && !panelWin.IsDestroyed() {
		panelWin.Invalidate()
	}
	return id
}

func (a *App) promoteHistoryLocked(sum [32]byte, title string) int {
	for i, entry := range a.history {
		if entry.Hash != sum {
			continue
		}
		entry.CapturedAt = time.Now()
		if entry.Title == "" {
			entry.Title = title
		}
		copy(a.history[1:i+1], a.history[:i])
		a.history[0] = entry
		return entry.ID
	}
	return 0
}

func (a *App) insertHistoryLocked(entry HistoryEntry) int {
	a.nextHistoryID++
	entry.ID = a.nextHistoryID
	entry.CapturedAt = time.Now()
	// Keep the newest capture even when it alone exceeds the budget.
	total := cap(entry.PNG)
	for i, old := range a.history {
		total += cap(old.PNG)
		if i+1 >= maxHistoryEntries || total > maxHistoryBytes {
			a.history = slices.Delete(a.history, i, len(a.history))
			break
		}
	}
	a.history = slices.Insert(a.history, 0, entry)
	return entry.ID
}

// DeleteHistoryEntry removes a single capture from session history by ID.
func (a *App) DeleteHistoryEntry(id int) {
	a.mu.Lock()
	for i := range a.history {
		if a.history[i].ID == id {
			a.history = slices.Delete(a.history, i, i+1)
			break
		}
	}
	panelWin := a.panelWin
	a.mu.Unlock()
	if panelWin != nil && !panelWin.IsDestroyed() {
		panelWin.Invalidate()
	}
}

// EnsureHistoryTempFile materializes a history entry's PNG on disk for native
// drag-and-drop into external apps (Explorer, browsers, chat apps, editors).
func (a *App) EnsureHistoryTempFile(id int) (string, error) {
	a.mu.Lock()
	for _, item := range a.history {
		if item.ID == id {
			a.mu.Unlock()
			return a.materializeHistoryFile(item)
		}
	}
	a.mu.Unlock()
	return "", os.ErrNotExist
}

// A native drag can finish after its history entry has been evicted. Match
// the file representation to the immutable PNG offered at drag start.
func (a *App) materializeHistoryFile(item HistoryEntry) (string, error) {
	if item.TempPath != "" {
		if _, err := os.Stat(item.TempPath); err == nil {
			return item.TempPath, nil
		}
	}
	dir := filepath.Join(os.TempDir(), "PinPix-Drag")
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	ts := item.CapturedAt.Format("20060102_150405")
	path := filepath.Join(dir, fmt.Sprintf("PinPix_%s_%d.png", ts, item.ID))
	if err := os.WriteFile(path, item.PNG, 0o600); err != nil {
		return "", err
	}
	a.mu.Lock()
	for i := range a.history {
		if a.history[i].ID == item.ID {
			a.history[i].TempPath = path
			break
		}
	}
	a.mu.Unlock()
	return path, nil
}

// CopyPNGToClipboard writes an existing PNG byte slice to the clipboard without
// creating a new Recent Captures history entry.
func (a *App) CopyPNGToClipboard(raw []byte) {
	if len(raw) == 0 {
		return
	}
	if err := mygo.Clipboard.WriteImage(raw); err != nil {
		slog.Error("cannot write PNG to clipboard", "error", err)
		a.ShowToast(a.T("toast.copy_failed", err.Error()))
		return
	}
	a.ShowToast(a.T("toast.copied"))
}

// CopyImageToClipboardOnly writes img as PNG to the Windows clipboard without
// inserting a duplicate entry into session history.
func (a *App) CopyImageToClipboardOnly(img *image.RGBA) {
	if img == nil {
		return
	}
	raw, err := encodeCapturePNG(img)
	if err != nil {
		slog.Error("cannot encode clipboard image", "error", err)
		return
	}
	a.CopyPNGToClipboard(raw)
}

// CopyImageToClipboard writes img as PNG to the Windows clipboard and records history.
func (a *App) CopyImageToClipboard(img *image.RGBA, title string) {
	if img == nil {
		return
	}
	raw, err := encodeCapturePNG(img)
	if err != nil {
		slog.Error("cannot encode clipboard image", "error", err)
		return
	}
	if err := mygo.Clipboard.WriteImage(raw); err != nil {
		slog.Error("cannot write image to clipboard", "error", err)
		a.ShowToast(a.T("toast.copy_failed", err.Error()))
		return
	}
	a.recordPNG(img, title, raw)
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
	quality := a.settings.JPEGQuality
	anns = cloneAnnotations(anns)
	ext := a.settings.DefaultFormat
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
			Title:       a.T("export.save_title"),
			DefaultPath: defPath,
			Filters: []mygo.FileFilter{
				{Name: "PNG", Extensions: []string{"png"}},
				{Name: "JPEG", Extensions: []string{"jpg", "jpeg"}},
				{Name: "WebP", Extensions: []string{"webp"}},
				{Name: "PDF", Extensions: []string{"pdf"}},
			},
		})
		if err != nil || chosen == "" {
			return
		}
		targetExt := strings.TrimPrefix(strings.ToLower(filepath.Ext(chosen)), ".")
		if targetExt == "jpeg" {
			targetExt = "jpg"
		}
		if targetExt == "" {
			targetExt = ext
		}
		rendered := export.RenderImage(img, anns, style)
		res, err := export.EncodeRendered(rendered, export.ImageFormat(targetExt), quality)
		if err != nil {
			slog.Error("cannot encode exported image", "format", targetExt, "error", err)
			a.ShowToast(a.T("toast.export_failed", err.Error()))
			return
		}
		if err := os.WriteFile(chosen, res.Data, 0o644); err != nil {
			slog.Error("cannot save exported image", "path", chosen, "error", err)
			a.ShowToast(a.T("toast.save_failed", err.Error()))
			return
		}
		a.RecordHistory(rendered, filepath.Base(chosen))
		a.ShowFileSavedToast(a.T("toast.saved_file", filepath.Base(chosen), res.SizeStr), chosen)
	}()
}

// CaptureFullscreenNow captures the primary monitor, copies to clipboard, and records history.
func (a *App) CaptureFullscreenNow() {
	go func() {
		time.Sleep(120 * time.Millisecond)
		img, _, err := winapi.CapturePrimaryMonitor()
		if err != nil || img == nil {
			slog.Error("fullscreen capture failed", "error", err)
			a.ShowToast(a.T("toast.fullscreen_failed"))
			return
		}
		a.CopyImageToClipboard(img, a.T("home.fullscreen"))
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
			Title:         "PinPix",
			Width:         136,
			Height:        48,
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
					Size(136, 48).
					Justify(ui.Center).
					AlignItems(ui.Center).
					Gap(8).
					Background(tk.ToolbarBg).
					Border(1, tk.ToolbarBorder).
					InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
					Radius(24).
					Children(func() {
						ui.Icon(c, icons.CaptureDelay).Size(16, 16).TextColor(tk.Accent)
						ui.Text(c, a.T("delay.countdown", rem)).SingleLine().Font(theme.FontMono).FontSize(14).FontWeight(600).TextColor(tk.ToolbarText)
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
			a.openOwnedImagePin(toRGBA(img), 160, 120, 0)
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
	a.ShowToast(a.T("toast.clipboard_empty"))
}

// RestoreLastClosedPin re-opens the most recently closed pin (Ctrl+3).
func (a *App) RestoreLastClosedPin() {
	snap, ok := a.popClosedPin()
	if !ok {
		a.ShowToast(a.T("toast.no_closed_pin"))
		return
	}
	defer snap.close()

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
		if img, err := snap.decode(); err == nil {
			p := a.openOwnedImagePin(toRGBA(img), snap.X, snap.Y, snap.historyID)
			if p != nil {
				p.scale = snap.Scale
				p.opacity = snap.Opacity
				p.rotation = snap.Rotation
				p.flipH = snap.FlipH
				p.grayscale = snap.Grayscale
				if p.rotation != 0 || p.flipH || p.grayscale {
					p.rebuildBitmap()
				}
				p.applyWindowTransform()
			}
		}
	}
}

func (snap ClosedPinSnapshot) decode() (image.Image, error) {
	if snap.file != nil {
		return png.Decode(snap.file)
	}
	return png.Decode(bytes.NewReader(snap.PNG))
}

func (snap ClosedPinSnapshot) close() {
	if snap.file != nil {
		snap.file.Close()
	}
}

func (snap *ClosedPinSnapshot) spill(dir string) error {
	f, err := storage.OpenScratch(dir)
	if err != nil {
		return err
	}
	if _, err = f.Write(snap.PNG); err == nil {
		_, err = f.Seek(0, 0)
	}
	if err != nil {
		f.Close()
		return err
	}
	snap.file, snap.PNG = f, nil
	return nil
}

func (a *App) pushClosedPin(snap ClosedPinSnapshot) {
	a.closedMu.Lock()
	defer a.closedMu.Unlock()
	if len(a.closedPins) == maxClosedPins {
		a.closedPins[0].close()
		a.closedPins = slices.Delete(a.closedPins, 0, 1)
	}
	a.closedPins = append(a.closedPins, snap)
	// Keep the newest snapshots in RAM and preserve all 12 restore slots.
	remaining := maxClosedPinBytes
	held := make(map[*byte]bool)
	for i := len(a.closedPins) - 1; i >= 0; i-- {
		old := &a.closedPins[i]
		// Several pins opened from one history item share its backing array.
		if len(old.PNG) == 0 || held[&old.PNG[0]] {
			continue
		}
		if cap(old.PNG) > remaining {
			if err := old.spill(storage.Default().Temp()); err != nil {
				// A full or unavailable volume must not lose a user's snapshot.
				slog.Warn("cannot move restore snapshot to temporary storage", "error", err)
				break
			}
			continue
		}
		held[&old.PNG[0]] = true
		remaining -= cap(old.PNG)
	}
}

func (a *App) popClosedPin() (ClosedPinSnapshot, bool) {
	a.closedMu.Lock()
	defer a.closedMu.Unlock()
	last := len(a.closedPins) - 1
	if last < 0 {
		return ClosedPinSnapshot{}, false
	}
	snap := a.closedPins[last]
	a.closedPins = slices.Delete(a.closedPins, last, last+1)
	return snap, true
}

func (a *App) clearClosedPins() {
	a.closedMu.Lock()
	defer a.closedMu.Unlock()
	for _, snap := range a.closedPins {
		snap.close()
	}
	a.closedPins = nil
}

func (a *App) scheduleMemoryTrim() {
	a.mu.Lock()
	if a.trayTrimTimer != nil {
		a.trayTrimTimer.Stop()
	}
	var timer *time.Timer
	timer = time.AfterFunc(4*time.Second, func() {
		a.mu.Lock()
		idle := a.trayTrimTimer == timer && !a.quitting && a.activeOverlay == nil &&
			a.activeScroll == nil && a.activeRecord == nil && len(a.pins) == 0
		a.mu.Unlock()
		// Include trim, preview and OCR windows. Do not dispatch an IsVisible
		// call to the UI thread while holding the application mutex.
		if idle && len(mygo.Windows()) == 0 {
			debug.FreeOSMemory()
			winapi.TrimWorkingSet()
		}
	})
	a.trayTrimTimer = timer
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
