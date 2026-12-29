package winapi

import (
	"bytes"
	"encoding/json"
	"image"
	"os"
	"testing"
)

type desktopRect [4]int

func (r desktopRect) rect() image.Rectangle {
	return image.Rect(r[0], r[1], r[2], r[3])
}

type windowFixture struct {
	ID            uintptr
	Bounds, Frame desktopRect
	Panes         []desktopRect
	Children      []windowFixture
}

func (w windowFixture) info() WindowInfo {
	out := WindowInfo{Handle: w.ID, Bounds: w.Bounds.rect(), captureFrame: w.Frame.rect()}
	for _, p := range w.Panes {
		out.panes = append(out.panes, p.rect())
	}
	for _, child := range w.Children {
		out.Children = append(out.Children, child.info())
	}
	return out
}

func TestSnapLeafPaneAndNativeMinimum(t *testing.T) {
	var fixture struct {
		Roots []windowFixture
		Hits  []struct {
			Point [2]int
			ID    uintptr
			Rect  desktopRect
		}
	}
	data, err := os.ReadFile("../../testdata/behavior/window-tree.json")
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(data, &fixture); err != nil {
		t.Fatal(err)
	}
	if len(fixture.Hits) != 7 {
		t.Fatalf("expected seven hit tests, got %d", len(fixture.Hits))
	}
	var roots []WindowInfo
	for _, r := range fixture.Roots {
		roots = append(roots, r.info())
	}
	for _, hit := range fixture.Hits {
		got, ok := SnapRectAt(roots, hit.Point[0], hit.Point[1])
		if ok != (hit.ID != 0) || got.Handle != hit.ID || got.Bounds != hit.Rect.rect() {
			t.Errorf("at %v hit %d %v, want %d %v", hit.Point, got.Handle, got.Bounds, hit.ID, hit.Rect.rect())
		}
	}
}

func TestHDRWhiteLevelAndHighlightRollOff(t *testing.T) {
	// FP16 pixels (1, .5, -1, 0) and (2, 1, .5, 1). The second pixel
	// exceeds SDR white at 80 nits and must keep the channel ratios.
	samples := []uint16{0x3c00, 0x3800, 0xbc00, 0, 0x4000, 0x3c00, 0x3800, 0x3c00}
	for _, tc := range []struct {
		nits float32
		want []byte
	}{
		{80, []byte{255, 188, 0, 255, 255, 225, 165, 255}},
		{240, []byte{156, 113, 0, 255, 213, 156, 113, 255}},
		{79, []byte{156, 113, 0, 255, 213, 156, 113, 255}},
		{1001, []byte{156, 113, 0, 255, 213, 156, 113, 255}},
		{1000, []byte{80, 56, 0, 255, 111, 80, 56, 255}},
	} {
		got := ToneMapHDRToSDR(&HDRFrame{Width: 2, Height: 1, SDRWhiteNits: tc.nits, Float16: samples})
		if got == nil || got.Bounds() != image.Rect(0, 0, 2, 1) || !bytes.Equal(got.Pix, tc.want) {
			t.Errorf("SDR white %g nits: %v, want %v", tc.nits, got, tc.want)
		}
	}
	for _, bad := range []*HDRFrame{nil, {}, {Width: 1, Height: 1, Float16: samples[:3]}} {
		if ToneMapHDRToSDR(bad) != nil {
			t.Fatal("invalid HDR frame produced a capture")
		}
	}
}
