//go:build windows && pinpix_native

package app

import (
	"image"
	"testing"
	"testing/synctest"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/record"
	"pinpix/internal/stitch"
)

// The controls use Recorder.Status. Give them a real, stopped recorder
// with a valid FPS. Its first tick cannot occur before Stop on this clock.
func stoppedRecorder(t *testing.T) *record.Recorder {
	t.Helper()
	var rec *record.Recorder
	synctest.Test(t, func(t *testing.T) {
		const outside = 1 << 26
		var err error
		rec, err = record.Start(record.Options{Region: image.Rect(outside, outside, outside+16, outside+16), FPS: 1})
		if err != nil {
			t.Fatal(err)
		}
		clip := rec.Stop()
		defer clip.Close()
		if clip.Len() != 0 || rec.Err() != nil {
			t.Fatalf("expected zero ticks, got %d frames, %v", clip.Len(), rec.Err())
		}
	})
	return rec
}

func TestNativeCaptureControlPositions(t *testing.T) {
	if !inWindowHost() {
		launchWindowTest(t, t.TempDir())
		return
	}
	rec := stoppedRecorder(t)
	// Physical regions and scales are synthetic. The legacy bars clamp X
	// to 12 DIP even on a monitor to the left. The preview flips at 1880,
	// regardless of a narrower work area. Record these as review points.
	for _, tc := range []struct {
		name                        string
		region                      image.Rectangle
		scale                       float64
		frame, preview, scroll, bar image.Point
	}{
		{"left", image.Rect(-900, 30, -500, 230), 1, image.Pt(-902, 28), image.Pt(-486, 30), image.Pt(12, 242), image.Pt(12, 242)},
		{"above", image.Rect(150, -600, 750, -300), 1.5, image.Pt(98, -402), image.Pt(514, -400), image.Pt(40, -188), image.Pt(134, -188)},
		{"narrow", image.Rect(80, 80, 880, 400), 1.25, image.Pt(62, 62), image.Pt(718, 64), image.Pt(124, 332), image.Pt(218, 332)},
		{"right", image.Rect(3000, 500, 3800, 900), 2, image.Pt(1498, 248), image.Pt(1274, 250), image.Pt(1440, 462), image.Pt(1534, 196)},
	} {
		mygo.RunOnMain(func() {
			a := &App{settings: Settings{Language: "en"}}
			s := &scrollSession{app: a, region: tc.region, scale: tc.scale, stopCh: make(chan struct{}), stitcher: stitch.New(stitch.Vertical, true)}
			r := &recordSession{app: a, region: tc.region, scale: tc.scale, rec: rec}
			s.openHUDWindows()
			r.openHUD()
			check := func(w *mygo.Window, want image.Point) {
				got := image.Pt(w.Position())
				if !w.IsVisible() || got != want {
					t.Errorf("%s %s position %v, want %v, visible=%v", tc.name, w.Title(), got, want, w.IsVisible())
				}
			}
			check(s.frameWin, tc.frame)
			check(s.previewWin, tc.preview)
			check(s.barWin, tc.scroll)
			check(r.frameWin, tc.frame)
			check(r.barWin, tc.bar)
			s.close()
			r.frameWin.Close()
			r.barWin.Close()
			if len(mygo.Windows()) != 0 {
				t.Error("capture controls survived close")
			}
		})
	}
}

func TestNativePanelDelayAndCancellation(t *testing.T) {
	if !inWindowHost() {
		launchWindowTest(t, t.TempDir())
		return
	}
	a := &App{settings: Settings{Language: "en"}}
	ready := make(chan time.Duration, 1)
	mygo.RunOnMain(func() {
		a.ShowPanel(tabQuickStart)
		start := time.Now()
		a.hidePanelAnd(func() { ready <- time.Since(start) })
		if a.panelWin != nil {
			t.Error("action kept the panel open")
		}
	})
	select {
	case elapsed := <-ready:
		if elapsed < 110*time.Millisecond {
			t.Fatalf("panel action ran before the 120 ms delay: %s", elapsed)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("panel action never ran")
	}
	var countdown *mygo.Window
	var cancel chan struct{}
	closed := make(chan struct{})
	mygo.RunOnMain(func() {
		immediate := false
		a.hidePanelAnd(func() { immediate = true })
		if !immediate {
			t.Error("action without a panel was deferred")
		}
		// Never let this test enter the screen capture path, even if
		// cancellation is delayed. Replace an existing countdown.
		a.activeOverlay = &overlaySession{app: a}
		old := make(chan struct{})
		previous := mygo.NewWindow(mygo.WindowOptions{Hidden: true, Content: ui.View(func(*ui.Context) {})})
		a.delayWin, a.delayCancelCh = previous, old
		a.StartDelayCapture()
		a.mu.Lock()
		countdown, cancel = a.delayWin, a.delayCancelCh
		remaining := a.delayRemain
		a.mu.Unlock()
		select {
		case <-old:
		default:
			t.Error("previous countdown remained active")
		}
		if !previous.IsDestroyed() || countdown == nil || countdown == previous || countdown.IsDestroyed() ||
			remaining != 3 || cancel == nil || cancel == old {
			t.Errorf("countdown replacement failed, remaining=%d", remaining)
			return
		}
		countdown.OnClosed(func() { close(closed) })
	})
	if t.Failed() {
		return
	}
	// Wait for a real tick. Cancel from outside the UI callback that
	// created the window and wait for the close notification, not just
	// the destroyed bit at the start of teardown.
	started := time.Now()
	for {
		a.mu.Lock()
		remaining := a.delayRemain
		a.mu.Unlock()
		if remaining == 2 {
			break
		}
		if remaining != 3 || time.Since(started) > 5*time.Second {
			t.Fatalf("expected countdown from 3 to 2, remaining=%d", remaining)
		}
		time.Sleep(10 * time.Millisecond)
	}
	close(cancel)
	select {
	case <-closed:
	case <-time.After(5 * time.Second):
		t.Fatal("countdown did not close after cancellation")
	}
	mygo.RunOnMain(func() {
		if !countdown.IsDestroyed() || len(a.history) != 0 || len(mygo.Windows()) != 0 {
			t.Error("cancel did not close only the countdown")
		}
	})
}

func TestNativeTrimmerClosePreservesExport(t *testing.T) {
	if !inWindowHost() {
		launchWindowTest(t, t.TempDir())
		return
	}
	a := &App{settings: Settings{Language: "en"}}
	frame := image.NewRGBA(image.Rect(0, 0, 120, 64))
	frame.Pix[0], frame.Pix[3] = 172, 255
	clip := &record.Clip{FPS: 10, Width: 120, Height: 64, Frames: []*image.RGBA{frame, frame}}
	defer clip.Close()
	export := clip.Trim(1, 1)
	defer export.Close()
	mygo.RunOnMain(func() {
		a.OpenRecordTrimWindow(&record.Clip{})
		if len(mygo.Windows()) != 0 {
			t.Error("empty clip opened a trimmer")
		}
		a.OpenRecordTrimWindow(clip)
		wins := mygo.Windows()
		if len(wins) != 1 || wins[0].Title() != "PinPix · "+a.T("record.trim_title") {
			t.Errorf("unexpected windows for synthetic clip: %d", len(wins))
			return
		}
		// Close while the initial preview request is still queued.
		wins[0].Close()
		if !wins[0].IsDestroyed() || clip.Len() != 0 || len(mygo.Windows()) != 0 {
			t.Error("trimmer did not release its clip")
		}
	})
	got, err := export.Frame(0)
	if err != nil || export.Len() != 1 || got.Pix[0] != 172 {
		t.Fatalf("trimmer close damaged pending export: %v", err)
	}
}
