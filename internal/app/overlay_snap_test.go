package app

import (
	"image"
	"testing"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/winapi"
)

func TestOverlaySnapPhysicalCoordinates(t *testing.T) {
	for _, tc := range []struct {
		name  string
		scale float64
		edge  int
	}{
		{"125 percent", 1.25, 102},
		{"150 percent", 1.5, 103},
		{"200 percent", 2, 103},
	} {
		t.Run(tc.name, func(t *testing.T) {
			left := image.Rect(-1000, -200, 0, 600)
			right := image.Rect(0, 0, 1200, 900)
			s := &overlaySession{
				app: &App{}, snapEnabled: true, dragHandle: -1,
				monitors: []*overlayMonitor{
					{capture: winapi.MonitorCapture{Monitor: winapi.Monitor{Bounds: right, Scale: 1, Primary: true}, Image: image.NewRGBA(right)}},
					{capture: winapi.MonitorCapture{Monitor: winapi.Monitor{Bounds: left, Scale: tc.scale}, Image: image.NewRGBA(left.Sub(left.Min))}},
				},
				windows: []winapi.WindowInfo{
					{Title: "Cross-monitor", Bounds: image.Rect(left.Min.X+tc.edge, 30, 300, 350)},
				},
			}
			edge := image.Pt(left.Min.X+tc.edge, 100)
			want := image.Rect(tc.edge, 230, 1000, 550)
			s.initSnap(edge)
			if s.activeMon != 1 || s.snapRect != want {
				t.Fatalf("initial snap monitor %d bounds %v, want monitor 1 bounds %v", s.activeMon, s.snapRect, want)
			}

			x, y := s.cursorX, s.cursorY
			s.handleCanvasInput(1, ui.InputEvent{Kind: ui.InputPointerMove, X: x, Y: y})
			if s.snapRect != want || s.snapTitle != "Cross-monitor" {
				t.Fatalf("hover at the exact left edge snapped to %v (%q)", s.snapRect, s.snapTitle)
			}
			s.handleCanvasInput(1, ui.InputEvent{Kind: ui.InputPointerMove, X: float32(float64(tc.edge-1) / tc.scale), Y: y})
			if s.snapRect != s.monitors[1].capture.Image.Bounds() {
				t.Fatalf("one pixel outside the window snapped to %v", s.snapRect)
			}
			// Click on another display without a prior movement event there.
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, X: 100, Y: 100})
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerUp, X: 100, Y: 100})
			want = image.Rect(0, 30, 300, 350)
			if !s.hasSel || s.activeMon != 0 || s.selRect != want {
				t.Fatalf("click selected monitor %d bounds %v, want monitor 0 bounds %v", s.activeMon, s.selRect, want)
			}
			s.handleCanvasInput(1, ui.InputEvent{Kind: ui.InputPointerMove, X: x, Y: y})
			if s.activeMon != 0 || s.selRect != want {
				t.Fatalf("moving to another monitor displaced the selection: monitor %d bounds %v", s.activeMon, s.selRect)
			}
			s.handleCanvasInput(0, ui.InputEvent{Kind: ui.InputPointerDown, Button: 1, X: 500, Y: 500})
			if s.hasSel || s.snapRect != right {
				t.Fatalf("clearing selection at an empty point kept stale snap bounds %v", s.snapRect)
			}
		})
	}
}
