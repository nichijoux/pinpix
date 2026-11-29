//go:build windows

package winapi

import (
	"image"
	"path/filepath"
	"strings"
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	procEnumWindows     = user32.NewProc("EnumWindows")
	enumWindowsCallback = syscall.NewCallback(func(hwnd uintptr, handles *[]uintptr) uintptr {
		*handles = append(*handles, hwnd)
		return 1
	})
	procGetTopWindow               = user32.NewProc("GetTopWindow")
	procGetWindow                  = user32.NewProc("GetWindow")
	procIsWindowVisible            = user32.NewProc("IsWindowVisible")
	procIsIconic                   = user32.NewProc("IsIconic")
	procGetWindowRect              = user32.NewProc("GetWindowRect")
	procGetClientRect              = user32.NewProc("GetClientRect")
	procMapWindowPoints            = user32.NewProc("MapWindowPoints")
	procGetWindowLongW             = user32.NewProc("GetWindowLongW")
	procGetWindowTextW             = user32.NewProc("GetWindowTextW")
	procGetClassNameW              = user32.NewProc("GetClassNameW")
	procGetWindowThreadProcess     = user32.NewProc("GetWindowThreadProcessId")
	procGetLayeredWindowAttributes = user32.NewProc("GetLayeredWindowAttributes")
	procGetWindowRgn               = user32.NewProc("GetWindowRgn")
	procCreateRectRgn              = gdi32.NewProc("CreateRectRgn")
	procGetRegionData              = gdi32.NewProc("GetRegionData")
	procSetWindowPos               = user32.NewProc("SetWindowPos")
	procGetDPIForWindow            = user32.NewProc("GetDpiForWindow")
)

const (
	gwHWNDNext               = 2
	gaParent                 = 1
	gwlExStyle               = -20
	wsExTransparent          = 0x20
	wsExLayered              = 0x80000
	wsExLayoutRTL            = 0x400000
	lwaAlpha                 = 0x02
	dwmwaExtendedFrameBounds = 9
	dwmwaCloaked             = 14
	dwmwaVisibleFrameBorder  = 37
)

// ListVisibleWindows snapshots the desktop before any capture overlay is shown.
// Call it on the GUI thread so GetWindowText can read this application's windows.
func ListVisibleWindows() []WindowInfo {
	roots := listNativeWindows()
	x, y := CursorPos()
	snapshotAutomation(roots, image.Pt(x, y))
	return roots
}

func listNativeWindows() []WindowInfo {
	defer physicalPixels()()
	names := make(map[uint32]string)
	return snapshotSiblings(0, VirtualDesktopBounds(), names, 0)
}

func siblingHandles(parent uintptr) []uintptr {
	var handles []uintptr
	if parent == 0 {
		// EnumWindows collects the top-level Z-order without walking a series
		// of handles that can disappear while the desktop is changing.
		if ok, _, _ := procEnumWindows.Call(enumWindowsCallback, uintptr(unsafe.Pointer(&handles))); ok != 0 {
			return handles
		}
		handles = nil
	}
	// GetTopWindow and GW_HWNDNEXT preserve direct child Z-order.
	seen := make(map[uintptr]bool)
	hwnd, _, _ := procGetTopWindow.Call(parent)
	for hwnd != 0 && len(handles) < 4096 && !seen[hwnd] {
		seen[hwnd] = true
		handles = append(handles, hwnd)
		hwnd, _, _ = procGetWindow.Call(hwnd, gwHWNDNext)
	}
	return handles
}

func snapshotSiblings(parent uintptr, clip image.Rectangle, names map[uint32]string, depth int) []WindowInfo {
	if clip.Empty() || depth >= 32 {
		return nil
	}
	var results []WindowInfo
	for _, hwnd := range siblingHandles(parent) {
		if parent != 0 {
			actualParent, _, _ := procGetAncestor.Call(hwnd, gaParent)
			if actualParent != parent {
				continue
			}
		}
		w, pid, class, ok := snapshotWindow(hwnd, parent == 0, clip)
		if !ok {
			continue
		}
		w.Children = snapshotSiblings(hwnd, windowClientBounds(hwnd).Intersect(w.Bounds), names, depth+1)
		if w.Title == "" {
			if parent == 0 {
				if class == "ApplicationFrameWindow" {
					// A UWP frame can be owned by ApplicationFrameHost.exe
					// while the app itself owns a CoreWindow child.
					for _, child := range w.Children {
						if windowClass(child.Handle) == "Windows.UI.Core.CoreWindow" {
							pid = windowPID(child.Handle)
							break
						}
					}
				}
				if _, cached := names[pid]; !cached {
					names[pid] = windowProcessName(pid)
				}
				w.Title = names[pid]
			}
			if w.Title == "" {
				w.Title = class
			}
		}
		results = append(results, w)
	}
	return results
}

func snapshotWindow(hwnd uintptr, top bool, clip image.Rectangle) (WindowInfo, uint32, string, bool) {
	if visible, _, _ := procIsWindowVisible.Call(hwnd); visible == 0 {
		return WindowInfo{}, 0, "", false
	}
	pid := windowPID(hwnd)
	if pid == 0 {
		return WindowInfo{}, 0, "", false
	}
	var cloaked uint32
	if hr, _, _ := procDwmGetWindowAttribute.Call(hwnd, dwmwaCloaked, uintptr(unsafe.Pointer(&cloaked)), unsafe.Sizeof(cloaked)); hr == 0 && cloaked != 0 {
		return WindowInfo{}, 0, "", false
	}
	if top {
		if minimized, _, _ := procIsIconic.Call(hwnd); minimized != 0 {
			return WindowInfo{}, 0, "", false
		}
	}
	idx := int32(gwlExStyle)
	exStyle, _, _ := procGetWindowLongW.Call(hwnd, uintptr(idx))
	if exStyle&wsExLayered != 0 {
		var alpha byte
		var flags uint32
		known, _, _ := procGetLayeredWindowAttributes.Call(hwnd, 0, uintptr(unsafe.Pointer(&alpha)), uintptr(unsafe.Pointer(&flags)))
		if exStyle&wsExTransparent != 0 || (known != 0 && flags&lwaAlpha != 0 && alpha == 0) {
			return WindowInfo{}, 0, "", false
		}
	}

	outer := windowOuterBounds(hwnd)
	bounds := outer
	var visibleFrame image.Rectangle
	if top {
		var r winRect
		if hr, _, _ := procDwmGetWindowAttribute.Call(hwnd, dwmwaExtendedFrameBounds, uintptr(unsafe.Pointer(&r)), unsafe.Sizeof(r)); hr == 0 {
			if frame := r.rectangle(); !frame.Empty() && (outer.Empty() || frame.Overlaps(outer)) {
				bounds = frame
				visibleFrame = frame
			}
		}
	}
	bounds = bounds.Intersect(clip)
	if bounds.Empty() {
		return WindowInfo{}, 0, "", false
	}
	class := windowClass(hwnd)
	if top && (class == "Progman" || class == "WorkerW") {
		return WindowInfo{}, 0, "", false
	}
	region := windowRegion(hwnd, outer, bounds, exStyle&wsExLayoutRTL != 0)
	var captureFrame image.Rectangle
	if region != nil {
		bounds = image.Rectangle{}
		for _, r := range region {
			bounds = bounds.Union(r)
		}
		if bounds.Empty() {
			return WindowInfo{}, 0, "", false
		}
	} else if !visibleFrame.Empty() {
		captureFrame = windowCaptureFrame(hwnd, visibleFrame).Intersect(bounds)
	}
	var title [513]uint16
	procGetWindowTextW.Call(hwnd, uintptr(unsafe.Pointer(&title[0])), uintptr(len(title)))
	return WindowInfo{
		Handle:       hwnd,
		Title:        strings.TrimSpace(windows.UTF16ToString(title[:])),
		Bounds:       bounds,
		region:       region,
		captureFrame: captureFrame,
	}, pid, class, true
}

func windowCaptureFrame(hwnd uintptr, frame image.Rectangle) image.Rectangle {
	client := windowClientBounds(hwnd).Intersect(frame)
	if client.Empty() || client == frame {
		return image.Rectangle{}
	}
	var border uint32
	if hr, _, _ := procDwmGetWindowAttribute.Call(hwnd, dwmwaVisibleFrameBorder, uintptr(unsafe.Pointer(&border)), unsafe.Sizeof(border)); hr != 0 || border == 0 {
		return image.Rectangle{}
	}
	inset := frame.Inset(int(border))
	if inset.Empty() {
		return image.Rectangle{}
	}
	// Trim the outer system border by its physical width and retain every
	// visible client pixel, including on sides where the client reaches the edge.
	return inset.Union(client)
}

func windowPID(hwnd uintptr) uint32 {
	var pid uint32
	procGetWindowThreadProcess.Call(hwnd, uintptr(unsafe.Pointer(&pid)))
	return pid
}

func windowClass(hwnd uintptr) string {
	var class [256]uint16
	procGetClassNameW.Call(hwnd, uintptr(unsafe.Pointer(&class[0])), uintptr(len(class)))
	return windows.UTF16ToString(class[:])
}

func windowProcessName(pid uint32) string {
	h, err := windows.OpenProcess(windows.PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
	if err != nil {
		return ""
	}
	defer windows.CloseHandle(h)
	var path [1024]uint16
	n := uint32(len(path))
	if windows.QueryFullProcessImageName(h, 0, &path[0], &n) != nil {
		return ""
	}
	base := filepath.Base(windows.UTF16ToString(path[:n]))
	return strings.TrimSuffix(base, filepath.Ext(base))
}

func windowOuterBounds(hwnd uintptr) image.Rectangle {
	var r winRect
	if ok, _, _ := procGetWindowRect.Call(hwnd, uintptr(unsafe.Pointer(&r))); ok == 0 {
		return image.Rectangle{}
	}
	return r.rectangle()
}

func windowClientBounds(hwnd uintptr) image.Rectangle {
	var r winRect
	if ok, _, _ := procGetClientRect.Call(hwnd, uintptr(unsafe.Pointer(&r))); ok == 0 {
		return image.Rectangle{}
	}
	// Passing both corners as a RECT also handles mirrored windows.
	procMapWindowPoints.Call(hwnd, 0, uintptr(unsafe.Pointer(&r)), 2)
	return r.rectangle()
}

// GetWindowRgn is relative to the outer frame, even when snap bounds use DWM.
// Preserve the region's holes so an underlying window can win there.
func windowRegion(hwnd uintptr, outer, clip image.Rectangle, rtl bool) []image.Rectangle {
	if outer.Empty() {
		return nil
	}
	hrgn, _, _ := procCreateRectRgn.Call(0, 0, 0, 0)
	if hrgn == 0 {
		return nil
	}
	defer procDeleteObject.Call(hrgn)
	kind, _, _ := procGetWindowRgn.Call(hwnd, hrgn)
	if kind == 0 {
		return nil // no explicit window region
	}
	if kind == 1 {
		return []image.Rectangle{} // explicit empty region
	}
	const headerSize = 32 // RGNDATAHEADER
	size, _, _ := procGetRegionData.Call(hrgn, 0, 0)
	if size < headerSize || size > 64*1024 {
		return nil
	}
	data := make([]uint32, (size+3)/4)
	if n, _, _ := procGetRegionData.Call(hrgn, size, uintptr(unsafe.Pointer(&data[0]))); n != size {
		return nil
	}
	count := uintptr(data[2])
	if count > (size-headerSize)/unsafe.Sizeof(winRect{}) {
		return nil
	}
	rects := unsafe.Slice((*winRect)(unsafe.Pointer(&data[headerSize/4])), count)
	region := make([]image.Rectangle, 0, len(rects))
	for _, rect := range rects {
		r := rect.rectangle().Add(outer.Min)
		if rtl {
			r.Min.X, r.Max.X = outer.Max.X-int(rect.Right), outer.Max.X-int(rect.Left)
		}
		if r = r.Intersect(clip); !r.Empty() {
			region = append(region, r)
		}
	}
	return region
}

// WindowClientPixelBounds returns the client area in physical desktop pixels.
func WindowClientPixelBounds(hwnd uintptr) image.Rectangle {
	defer physicalPixels()()
	return windowClientBounds(hwnd)
}

// PlaceFramelessWindowPixels fits a frameless, non-resizable window to a
// physical desktop rectangle and returns its DPI scale.
func PlaceFramelessWindowPixels(hwnd uintptr, bounds image.Rectangle) (float64, bool) {
	defer physicalPixels()()
	const noZOrder, noActivate, noSendChanging = 0x0004, 0x0010, 0x0400
	for attempt := 0; attempt <= 2; attempt++ {
		if windowClientBounds(hwnd) == bounds {
			if procGetDPIForWindow.Find() == nil {
				if dpi, _, _ := procGetDPIForWindow.Call(hwnd); dpi != 0 {
					return float64(dpi) / 96, true
				}
			}
			return 0, true
		}
		if attempt == 2 {
			break
		}
		// A cross-monitor move can apply a suggested WM_DPICHANGED rectangle.
		// Reapply once on the destination monitor if its client area differs.
		// Skip WM_WINDOWPOSCHANGING to keep small windows below the system minimum.
		procSetWindowPos.Call(hwnd, 0, uintptr(bounds.Min.X), uintptr(bounds.Min.Y), uintptr(bounds.Dx()), uintptr(bounds.Dy()), noZOrder|noActivate|noSendChanging)
	}
	return 0, false
}
