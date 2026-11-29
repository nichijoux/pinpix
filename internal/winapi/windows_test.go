package winapi

import (
	"image"
	"testing"
)

func TestSnapRectAt(t *testing.T) {
	windows := []WindowInfo{
		{Handle: 1, Title: "Taskbar", Bounds: image.Rect(-900, 600, 0, 630)},
		{
			Handle: 2, Title: "Owned popup", Bounds: image.Rect(-500, 80, -320, 210),
			region: []image.Rectangle{image.Rect(-500, 80, -320, 130), image.Rect(-490, 130, -320, 210)},
		},
		{Handle: 3, Title: "Window", Bounds: image.Rect(-810, 30, 200, 560), captureFrame: image.Rect(-808, 32, 198, 558), Children: []WindowInfo{
			{Handle: 4, Bounds: image.Rect(-550, 60, -200, 350), Children: []WindowInfo{
				{Handle: 5, Bounds: image.Rect(-530, 150, -455, 200)},
			}},
			{Handle: 6, Bounds: image.Rect(-660, 55, -400, 360), Children: []WindowInfo{
				{Handle: 7, Bounds: image.Rect(-500, 170, -455, 190)},
			}, panes: []image.Rectangle{image.Rect(-630, 140, -520, 240)}},
		}},
		{Handle: 8, Bounds: image.Rect(-1000, 10, 300, 595), Children: []WindowInfo{
			{Handle: 9, Bounds: image.Rect(-340, 100, -290, 150)},
		}},
	}
	for _, tc := range []struct {
		name   string
		pt     image.Point
		handle uintptr
		bounds image.Rectangle
	}{
		{"untitled taskbar", image.Pt(-5, 629), 1, windows[0].Bounds},
		{"owned popup in front of deeper controls", image.Pt(-480, 175), 2, windows[1].Bounds},
		{"outer frame still hits the window but is omitted from the crop", image.Pt(-810, 80), 3, windows[2].captureFrame},
		{"popup region cutout reveals the correct deep control", image.Pt(-495, 175), 5, image.Rect(-530, 150, -455, 200)},
		{"front sibling beats smaller covered sibling", image.Pt(-465, 250), 4, image.Rect(-550, 60, -200, 350)},
		{"windowless pane on exposed sibling", image.Pt(-590, 180), 6, image.Rect(-630, 140, -520, 240)},
		{"covered root child cannot steal the hit", image.Pt(-330, 145), 2, windows[1].Bounds},
		{"right and bottom edges are exclusive", image.Pt(-5, 630), 0, image.Rectangle{}},
		{"empty desktop", image.Pt(500, 500), 0, image.Rectangle{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, ok := SnapRectAt(windows, tc.pt.X, tc.pt.Y)
			if ok != (tc.handle != 0) || got.Handle != tc.handle || got.Bounds != tc.bounds {
				t.Fatalf("SnapRectAt(%v) = handle %d bounds %v hit %v, want handle %d bounds %v", tc.pt, got.Handle, got.Bounds, ok, tc.handle, tc.bounds)
			}
		})
	}
}

func BenchmarkSnapRectAt(b *testing.B) {
	windows := make([]WindowInfo, 100)
	for i := range windows {
		windows[i].Bounds = image.Rect(i*40, 0, i*40+40, 300)
		windows[i].Children = []WindowInfo{{Bounds: image.Rect(i*40, 30, i*40+40, 250)}}
	}
	b.ReportAllocs()
	for b.Loop() {
		SnapRectAt(windows, 3975, 100)
	}
}
