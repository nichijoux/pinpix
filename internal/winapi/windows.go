package winapi

import "image"

// WindowInfo describes a window and its native child windows in physical desktop
// pixels. Both top-level windows and siblings are ordered front to back.
type WindowInfo struct {
	Handle   uintptr
	Title    string
	Bounds   image.Rectangle
	Children []WindowInfo

	region       []image.Rectangle // nil for a rectangular window
	panes        []image.Rectangle // windowless UI Automation regions with this native owner
	captureFrame image.Rectangle   // optional inset applied after hit testing
}

func (w *WindowInfo) contains(pt image.Point) bool {
	if !pt.In(w.Bounds) {
		return false
	}
	if w.region == nil {
		return true
	}
	for _, r := range w.region {
		if pt.In(r) {
			return true
		}
	}
	return false
}

// SnapRectAt resolves occlusion at each level before descending into child
// windows. Geometry alone cannot establish which window owns a child.
func SnapRectAt(windows []WindowInfo, x, y int) (WindowInfo, bool) {
	pt := image.Pt(x, y)
	var match WindowInfo
	var leaf *WindowInfo
	for {
		var front *WindowInfo
		for i := range windows {
			if windows[i].contains(pt) {
				front = &windows[i]
				break
			}
		}
		if front == nil {
			break
		}
		if match.Bounds.Empty() || (front.Bounds != match.Bounds && snapPaneSize(front.Bounds)) {
			match = *front
		}
		leaf = front
		windows = front.Children
	}
	if leaf == nil {
		return WindowInfo{}, false
	}
	// UI Automation can refine the winning native branch. Panes attached
	// to covered siblings or ancestors cannot override a foreground HWND.
	for _, r := range leaf.panes {
		if pt.In(r) && rectArea(r) < rectArea(match.Bounds) {
			match = WindowInfo{Handle: leaf.Handle, Title: match.Title, Bounds: r}
		}
	}
	if !match.captureFrame.Empty() {
		match.Bounds = match.captureFrame
	}
	return match, true
}

func rectArea(r image.Rectangle) int64 {
	return int64(r.Dx()) * int64(r.Dy())
}

func snapPaneSize(r image.Rectangle) bool {
	return r.Dx() >= 16 && r.Dy() >= 16
}
