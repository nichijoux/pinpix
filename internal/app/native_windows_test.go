//go:build windows && pinpix_native

package app

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/json"
	"errors"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"testing"
	"time"
	"unsafe"

	"github.com/egoist/mygo"
	"golang.org/x/sys/windows"

	"pinpix/internal/canvas"
	"pinpix/internal/stitch"
)

const windowTestArg = "--pinpix-test-window-host"

func inWindowHost() bool {
	return len(os.Args) == 4 && os.Args[2] == "--" && os.Args[3] == windowTestArg
}

// MyGo's event loop requires the process main thread. Only the dedicated
// child runs it. A private desktop isolates windows, NOT the clipboard.
// Never touch the clipboard, hotkeys, tray, input or desktop pixels here.
func TestMain(m *testing.M) {
	if !inWindowHost() {
		os.Exit(m.Run())
	}
	if err := runWindowHost(m); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	os.Exit(0)
}

func launchWindowTest(t *testing.T, root string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(t.Context(), 45*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^"+t.Name()+"$", "--", windowTestArg)
	cmd.Dir = root
	cmd.Env = append(os.Environ(), "PINPIX_DATA_DIR="+root, "APPDATA="+root, "LOCALAPPDATA="+root,
		"USERPROFILE="+root, "HOME="+root, "TMP="+root, "TEMP="+root, "XDG_RUNTIME_DIR="+root, "MYGO_GENERATE=")
	// Keep real HWNDs but avoid depending on a D3D device for lifecycle
	// assertions. Set MYGO_GPU=1 explicitly for a separate GPU run.
	if os.Getenv("MYGO_GPU") == "" {
		cmd.Env = append(cmd.Env, "MYGO_GPU=0")
	}
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("native window test: %v\n%s", err, out)
	}
}

func TestIsolatedNativeWindowLifecycle(t *testing.T) {
	if inWindowHost() {
		var err error
		mygo.RunOnMain(func() { err = exerciseNativeWindows(os.Getenv("PINPIX_DATA_DIR")) })
		if err != nil {
			t.Fatal(err)
		}
		return
	}
	root := t.TempDir()
	launchWindowTest(t, root)
	raw, err := os.ReadFile(filepath.Join(root, "window-state.json"))
	if err != nil {
		t.Fatal(err)
	}
	var state map[string]mygo.WindowState
	if err := json.Unmarshal(raw, &state); err != nil {
		t.Fatal(err)
	}
	panel, ok := state["pinpix.main.panel"]
	if !ok || panel.Width <= 0 || panel.Height <= 0 {
		t.Fatalf("missing panel geometry: %+v", state)
	}
}

func TestNativeAutoMosaicAndUndo(t *testing.T) {
	if os.Getenv("PINPIX_WINRT_OCR_TEST") != "zh-CN" {
		t.Skip("enable PINPIX_WINRT_OCR_TEST=zh-CN with Chinese OCR installed")
	}
	if inWindowHost() {
		done := make(chan error, 1)
		mygo.RunOnMain(func() {
			exerciseNativeMosaic(os.Getenv("PINPIX_DATA_DIR"), func(err error) { done <- err })
		})
		if err := <-done; err != nil {
			t.Fatal(err)
		}
		return
	}
	root := t.TempDir()
	sample, err := os.ReadFile("../../testdata/behavior/ocr-zh-en.png")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "input.png"), sample, 0600); err != nil {
		t.Fatal(err)
	}
	launchWindowTest(t, root)
}

func runWindowHost(m *testing.M) error {
	runtime.LockOSThread()
	root, err := os.Getwd()
	if err != nil {
		return err
	}
	for _, key := range []string{"PINPIX_DATA_DIR", "APPDATA", "LOCALAPPDATA", "USERPROFILE", "TEMP"} {
		if os.Getenv(key) != root {
			return errors.New("window test requires a private working directory")
		}
	}
	user32 := windows.NewLazySystemDLL("user32.dll")
	name, err := windows.UTF16PtrFromString("PinPix-Test-" + rand.Text())
	if err != nil {
		return err
	}
	original, _, _ := user32.NewProc("GetThreadDesktop").Call(uintptr(windows.GetCurrentThreadId()))
	desk, _, err := user32.NewProc("CreateDesktopW").Call(uintptr(unsafe.Pointer(name)), 0, 0, 0, 0x01ff, 0)
	if desk == 0 {
		return fmt.Errorf("create private desktop: %w", err)
	}
	defer user32.NewProc("CloseDesktop").Call(desk)
	setDesktop := user32.NewProc("SetThreadDesktop")
	if ok, _, err := setDesktop.Call(desk); ok == 0 {
		return fmt.Errorf("attach private desktop: %w", err)
	}
	defer setDesktop.Call(original)
	mygo.App.SetName("PinPix Window Test")
	mygo.App.SetPath(mygo.PathUserData, root)
	mygo.App.OnWindowAllClosed(func() {})
	result := errors.New("event loop exited before ready")
	// Wait for the test goroutine to finish posting Quit before the
	// backend destroys the HWND used for waking the main thread.
	finished := make(chan int, 1)
	mygo.App.OnQuit(func() {
		result = nil
		if status := <-finished; status != 0 {
			result = fmt.Errorf("window test exited with %d", status)
		}
	})
	mygo.App.WhenReady(func() {
		go func() {
			status := m.Run()
			mygo.App.Quit()
			finished <- status
		}()
	})
	if err := mygo.App.Run(); err != nil {
		return err
	}
	return result
}

// A solid annotation covers both lines. Only OCR on the original crop can
// find the two keywords. Poll on the UI thread, where the result is applied.
func exerciseNativeMosaic(root string, done func(error)) {
	f, err := os.Open(filepath.Join(root, "input.png"))
	if err != nil {
		done(err)
		return
	}
	defer f.Close()
	src, err := png.Decode(f)
	if err != nil {
		done(err)
		return
	}
	s := toolbarTestSession()
	s.app.settings.Language = "en"
	s.app.settings.RedactKeywords = "2026;12345"
	s.app.settings.OCREngine = "ppocrv6"
	s.app.ocrDataDir = filepath.Join(root, "no-models")
	s.activeMonitor().capture.Image = toRGBA(src)
	s.selRect = src.Bounds()
	s.anns = []canvas.Annotation{{ID: 1, Tool: canvas.ToolRect, Filled: true, Color: color.NRGBA{A: 255}, End: canvas.Pt{X: 560, Y: 200}}}
	s.nextAnnID = 1
	s.runAutoMosaic()
	deadline := time.Now().Add(20 * time.Second)
	var poll func()
	poll = func() {
		if len(s.anns) == 1 && time.Now().Before(deadline) {
			time.AfterFunc(25*time.Millisecond, func() { mygo.RunOnMain(poll) })
			return
		}
		if len(s.anns) != 3 || len(s.undoStack) != 1 {
			done(fmt.Errorf("expected two mosaics in one edit, got %d annotations (%s)", len(s.anns), s.app.toastMsg))
			return
		}
		for i, pt := range []image.Point{image.Pt(324, 61), image.Pt(297, 143)} {
			m := s.anns[i+1]
			box := image.Rect(int(m.Start.X), int(m.Start.Y), int(m.End.X), int(m.End.Y))
			if m.Tool != canvas.ToolMosaic || m.BlockSize != 10 || !pt.In(box) {
				done(fmt.Errorf("keyword %v missed by %+v", pt, m))
				return
			}
		}
		s.undo()
		if len(s.anns) != 1 || s.anns[0].ID != 1 {
			done(errors.New("one undo must remove both mosaics and retain the original annotation"))
			return
		}
		s.redo()
		if len(s.anns) != 3 {
			done(errors.New("redo did not restore the batch"))
			return
		}
		s.closeAll()
		s.app.hideToastNow()
		done(nil)
	}
	poll()
}

func exerciseNativeWindows(root string) error {
	a := NewWithSettingsPath(filepath.Join(root, "settings.json"))
	a.settings.Language = "en"
	a.ShowPanel(tabGeneral)
	w := a.panelWin
	if w == nil || w.NativeHandle() == 0 || !w.IsVisible() {
		return errors.New("no native panel")
	}
	a.ShowPanel(tabHotkeys)
	if a.panelWin != w || a.panelTab != tabHotkeys {
		return errors.New("panel was not reused")
	}
	w.Close()
	if !w.IsDestroyed() || a.panelWin != nil || len(mygo.Windows()) != 0 {
		return errors.New("panel survived close")
	}
	a.ShowPanel(tabQuickStart)
	if a.panelWin == nil || a.panelWin == w || !a.panelWin.IsVisible() {
		return errors.New("panel did not reopen after last window closed")
	}
	a.panelWin.Close()

	// Occupy both background slots. Closing a queued pin must cancel its
	// request without starting the installed OCR engine.
	if cap(pinOCRSlots) != 2 {
		return errors.New("expected two background OCR slots")
	}
	pinOCRSlots <- struct{}{}
	pinOCRSlots <- struct{}{}
	defer func() { <-pinOCRSlots; <-pinOCRSlots }()
	a.OpenTextPin("示例\nPinPix")
	a.OpenColorPin(color.RGBA{R: 17, G: 255, B: 2, A: 255})
	path := filepath.Join(root, "附件.txt")
	if err := os.WriteFile(path, []byte("abc"), 0600); err != nil {
		return err
	}
	a.OpenFilePin(path)
	a.CloseAllPins()
	if len(a.pins) != 0 || len(a.closedPins) != 3 {
		return errors.New("close-all lost card snapshots")
	}
	for _, kind := range []PinKind{PinKindFile, PinKindColor, PinKindText} {
		a.RestoreLastClosedPin()
		if len(a.pins) == 0 {
			return fmt.Errorf("card %d did not reopen", kind)
		}
		p := a.pins[len(a.pins)-1]
		if p.kind != kind || (kind == PinKindFile && (p.filePath != path || p.fileSize != "3 B")) ||
			(kind == PinKindColor && p.colorValue != (color.RGBA{17, 255, 2, 255})) || (kind == PinKindText && p.textContent != "示例\nPinPix") {
			return fmt.Errorf("incorrect restored card %d", kind)
		}
	}
	a.CloseAllPins()
	a.clearClosedPins()

	s := toolbarTestSession()
	s.app = a
	s.selRect = image.Rect(123, 91, 251, 187)
	s.activeMonitor().capture.Image.SetRGBA(124, 92, color.RGBA{R: 77, A: 255})
	a.activeOverlay = s
	s.finishPin()
	if len(a.pins) != 1 || len(a.history) != 1 || !s.closed || a.activeOverlay != nil {
		return errors.New("overlay did not transfer a single history item and pin")
	}
	p := a.pins[0]
	if p.position != image.Pt(123, 91) || p.historyID != a.history[0].ID || !p.ocrLoading {
		return errors.New("capture pin origin, history or queued OCR wrong")
	}
	p.scale, p.opacity = 1.25, .68
	p.rotate90()
	p.toggleFlipH()
	p.toggleGrayscale()
	p.toggleClickThrough()
	p.anns = []canvas.Annotation{{Tool: canvas.ToolStep, StepNumber: 7}}
	src := bytes.Clone(p.img.Pix)
	cancelled := p.ocrCancel
	p.win.Close()
	select {
	case <-cancelled:
	default:
		return errors.New("window close did not cancel pending OCR")
	}
	if p.img != nil || p.bmp != nil || len(a.pins) != 0 || len(a.closedPins) != 1 {
		return errors.New("closed pin still owns display data")
	}
	a.DeleteHistoryEntry(a.history[0].ID)
	a.RestoreLastClosedPin()
	if len(a.pins) != 1 || len(a.history) != 0 || len(a.closedPins) != 0 {
		return errors.New("restore after history deletion duplicated or lost pin")
	}
	restored := a.pins[0]
	if !bytes.Equal(restored.img.Pix, src) || restored.rotation != 90 || !restored.flipH || !restored.grayscale ||
		restored.scale != 1.25 || restored.opacity != .68 || restored.clickThrough || restored.thumbnail || len(restored.anns) != 0 {
		return errors.New("Ctrl+3 did not restore exactly the original and display metadata")
	}
	sc := &scrollSession{app: a, scale: 1, region: image.Rect(-900, 30, -500, 230), stopCh: make(chan struct{}), stitcher: stitch.New(stitch.Vertical, true)}
	a.activeScroll = sc
	sc.stitcher.AddFrame(image.NewRGBA(image.Rect(0, 0, 400, 200)))
	sc.openHUDWindows()
	sc.finish(true)
	if !sc.frameWin.IsDestroyed() || !sc.barWin.IsDestroyed() || !sc.previewWin.IsDestroyed() || a.activeScroll != nil ||
		len(a.pins) != 2 || len(a.history) != 1 || a.pins[1].historyID != a.history[0].ID {
		return errors.New("scroll finish left HUDs or lost the pinned result")
	}
	a.quitting = true
	a.CloseAllPins()
	if len(a.closedPins) != 0 || len(a.pins) != 0 {
		return errors.New("quit populated the restore stack")
	}
	return nil
}
