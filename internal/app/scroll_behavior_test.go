package app

import (
	"image"
	"testing"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/stitch"
)

func TestScrollControlBarResetsAndCancels(t *testing.T) {
	a := &App{settings: Settings{Language: "zh-CN"}}
	s := &scrollSession{app: a, stopCh: make(chan struct{}), autoCrop: true, stitcher: stitch.New(stitch.Vertical, true)}
	a.activeScroll = s
	s.stitcher.AddFrame(image.NewRGBA(image.Rect(0, 0, 400, 200)))
	s.refreshPreviewLocked()
	tt := ui.NewTester(s.renderBar, 520, 42)
	click := func(key string) {
		t.Helper()
		if err := tt.Click(a.T(key)); err != nil {
			t.Fatal(err)
		}
	}
	click("scroll.start_auto")
	if !s.autoScroll {
		t.Fatal("auto scroll did not start")
	}
	click("scroll.stop_auto")
	click("scroll.auto_crop")
	click("scroll.crop_top")
	click("scroll.crop_bottom")
	if s.autoScroll || s.autoCrop || s.previewBmp == nil || s.totalW != 400 || s.totalH != 152 || s.cropTop != 24 || s.cropBot != 24 {
		t.Fatalf("cropped preview: %dx%d", s.totalW, s.totalH)
	}
	click("scroll.vertical")
	if s.dir != stitch.Horizontal || s.stitcher.Result() != nil {
		t.Fatal("axis change kept old stitch")
	}
	click("scroll.horizontal")
	if s.dir != stitch.Vertical {
		t.Fatal("vertical mode did not return")
	}
	click("ov.cancel")
	s.close()
	if timer := a.trayTrimTimer; timer != nil {
		timer.Stop()
	}
	select {
	case <-s.stopCh:
	default:
		t.Fatal("cancel did not signal polling loop")
	}
	if !s.closed || a.activeScroll != nil || s.previewBmp != nil || s.stitcher != nil || len(a.history) != 0 {
		t.Fatal("cancel retained a scroll session or created history")
	}
}
