//go:build windows

package winapi

import (
	"image"
	"strings"
	"sync"
	"syscall"
	"unsafe"
)

// WindowInfo describes a visible desktop window or child UI element in physical pixels.
type WindowInfo struct {
	Handle uintptr
	Title  string
	Bounds image.Rectangle
	Child  bool
}

var (
	enumWindowsOnce    sync.Once
	enumWindowsCB      uintptr
	enumChildCB        uintptr
	enumWindowsMu      sync.Mutex
	enumWindowsSelfPID uintptr
	enumWindowsOut     *[]WindowInfo
	enumChildParent    image.Rectangle
	enumChildOut       *[]WindowInfo
)

func initEnumWindowsCB() {
	enumWindowsOnce.Do(func() {
		enumWindowsCB = syscall.NewCallback(func(hwnd, lParam uintptr) uintptr {
			out := enumWindowsOut
			if out == nil {
				return 1
			}
			vis, _, _ := procIsWindowVisible.Call(hwnd)
			if vis == 0 {
				return 1
			}
			iconic, _, _ := procIsIconic.Call(hwnd)
			if iconic != 0 {
				return 1
			}
			var pid uint32
			procGetWindowThreadProcess.Call(hwnd, uintptr(unsafe.Pointer(&pid)))
			if uintptr(pid) == enumWindowsSelfPID {
				return 1
			}
			var cloaked uint32
			r, _, _ := procDwmGetWindowAttribute.Call(hwnd, dwmwaCloaked, uintptr(unsafe.Pointer(&cloaked)), unsafe.Sizeof(cloaked))
			if r == 0 && cloaked != 0 {
				return 1
			}
			exIdx := int32(gwlExStyle)
			exStyle, _, _ := procGetWindowLongPtrW.Call(hwnd, uintptr(exIdx))
			if (exStyle&wsExToolWindow) != 0 && (exStyle&wsExNoActivate) != 0 {
				return 1
			}
			var wr winRect
			r2, _, _ := procDwmGetWindowAttribute.Call(hwnd, dwmwaExtendedFrameBounds, uintptr(unsafe.Pointer(&wr)), unsafe.Sizeof(wr))
			if r2 != 0 {
				procGetWindowRect.Call(hwnd, uintptr(unsafe.Pointer(&wr)))
			}
			bounds := image.Rect(int(wr.Left), int(wr.Top), int(wr.Right), int(wr.Bottom))
			if bounds.Dx() < 24 || bounds.Dy() < 24 {
				return 1
			}
			title := windowTitle(hwnd)
			if title == "" || title == "Program Manager" || title == "Windows Input Experience" {
				return 1
			}
			*out = append(*out, WindowInfo{
				Handle: hwnd,
				Title:  title,
				Bounds: bounds,
			})
			return 1
		})

		enumChildCB = syscall.NewCallback(func(hwnd, lParam uintptr) uintptr {
			out := enumChildOut
			if out == nil || len(*out) >= 64 {
				return 0
			}
			vis, _, _ := procIsWindowVisible.Call(hwnd)
			if vis == 0 {
				return 1
			}
			var wr winRect
			if ret, _, _ := procGetWindowRect.Call(hwnd, uintptr(unsafe.Pointer(&wr))); ret == 0 {
				return 1
			}
			b := image.Rect(int(wr.Left), int(wr.Top), int(wr.Right), int(wr.Bottom)).Intersect(enumChildParent)
			if b.Dx() < 20 || b.Dy() < 20 || b == enumChildParent {
				return 1
			}
			*out = append(*out, WindowInfo{
				Handle: hwnd,
				Title:  windowTitle(hwnd),
				Bounds: b,
				Child:  true,
			})
			return 1
		})
	})
}

// ListVisibleWindows returns visible top-level windows (front-to-back) plus
// child UI panes of the foremost windows for PixPin-style smart element snapping.
func ListVisibleWindows() []WindowInfo {
	initEnumWindowsCB()
	selfPID, _, _ := procGetCurrentProcessId.Call()
	enumWindowsMu.Lock()
	var top []WindowInfo
	enumWindowsSelfPID = selfPID
	enumWindowsOut = &top
	procEnumWindows.Call(enumWindowsCB, 0)
	enumWindowsOut = nil

	// Also enumerate visible child UI controls for the top 4 windows for finer snapping.
	results := make([]WindowInfo, 0, len(top)+32)
	for i, w := range top {
		results = append(results, w)
		if i < 4 {
			var children []WindowInfo
			enumChildParent = w.Bounds
			enumChildOut = &children
			procEnumChildWindows.Call(w.Handle, enumChildCB, 0)
			enumChildOut = nil
			results = append(results, children...)
		}
	}
	enumWindowsMu.Unlock()
	return results
}

// SnapRectAt finds the smallest child element or front-most top-level window
// containing physical point (x, y).
func SnapRectAt(windows []WindowInfo, x, y int) (WindowInfo, bool) {
	pt := image.Pt(x, y)
	var topMatch *WindowInfo
	var bestChild *WindowInfo
	bestChildArea := 1 << 30
	for i := range windows {
		w := &windows[i]
		if !pt.In(w.Bounds) {
			continue
		}
		if !w.Child {
			if topMatch == nil {
				topMatch = w
			}
			continue
		}
		// Only snap child panes belonging to the front-most matching window region.
		if topMatch != nil && w.Bounds.In(topMatch.Bounds) {
			area := w.Bounds.Dx() * w.Bounds.Dy()
			if area < bestChildArea {
				bestChildArea = area
				bestChild = w
			}
		}
	}
	if bestChild != nil {
		return *bestChild, true
	}
	if topMatch != nil {
		return *topMatch, true
	}
	return WindowInfo{}, false
}

func windowTitle(hwnd uintptr) string {
	n, _, _ := procGetWindowTextLengthW.Call(hwnd)
	if n == 0 || n > 512 {
		return ""
	}
	buf := make([]uint16, n+1)
	procGetWindowTextW.Call(hwnd, uintptr(unsafe.Pointer(&buf[0])), n+1)
	return strings.TrimSpace(syscall.UTF16ToString(buf))
}
