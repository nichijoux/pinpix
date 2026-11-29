//go:build windows

package winapi

import (
	"image"
	"slices"
	"testing"
	"unsafe"

	"golang.org/x/sys/windows"
)

func TestNativeWindowSnapshot(t *testing.T) {
	defer physicalPixels()()
	b := VirtualDesktopBounds()
	origin := b.Min.Add(image.Pt(50, 50))
	const (
		overlapped  = 0x00CF0000 // WS_OVERLAPPEDWINDOW
		popup       = 0x80000000
		child       = 0x40000000
		tool        = 0x08000088 // no-activate, tool window, topmost
		swatchAlpha = 0x02
	)
	create := user32.NewProc("CreateWindowExW")
	show := user32.NewProc("ShowWindow")
	destroy := user32.NewProc("DestroyWindow")
	class, _ := windows.UTF16PtrFromString("STATIC")
	newWindow := func(style, ex, parent uintptr, rect image.Rectangle, visible bool) uintptr {
		t.Helper()
		hwnd, _, err := create.Call(ex, uintptr(unsafe.Pointer(class)), 0, style,
			uintptr(rect.Min.X), uintptr(rect.Min.Y), uintptr(rect.Dx()), uintptr(rect.Dy()), parent, 0, 0, 0)
		if hwnd == 0 {
			t.Fatalf("CreateWindowExW: %v", err)
		}
		// Destroy on the owning OS thread before restoring its DPI context.
		if visible {
			show.Call(hwnd, 4) // SW_SHOWNOACTIVATE
		}
		return hwnd
	}
	root := newWindow(popup, tool, 0, image.Rect(0, 0, 180, 140).Add(origin), true)
	defer destroy.Call(root)
	framed := newWindow(overlapped, tool, 0, image.Rect(200, 0, 440, 180).Add(origin), true)
	defer destroy.Call(framed)
	parent := newWindow(child, 0, root, image.Rect(10, 10, 100, 130), true)
	nested := newWindow(child, 0, parent, image.Rect(50, 25, 160, 100), true)
	hidden := newWindow(child, 0, root, image.Rect(40, 40, 80, 80), false)
	ownedBounds := image.Rect(80, 42, 160, 125).Add(origin)
	owned := newWindow(popup, tool, root, ownedBounds, true)
	defer destroy.Call(owned)
	transparent := newWindow(popup, tool|wsExLayered, root, ownedBounds, true)
	defer destroy.Call(transparent)
	setAlpha := user32.NewProc("SetLayeredWindowAttributes")
	if ok, _, err := setAlpha.Call(transparent, 0, 0, swatchAlpha); ok == 0 {
		t.Fatalf("SetLayeredWindowAttributes: %v", err)
	}
	// Give the owned popup a real window region with a hole in its middle.
	left, _, _ := procCreateRectRgn.Call(0, 0, 18, 83)
	right, _, _ := procCreateRectRgn.Call(42, 0, 80, 83)
	defer procDeleteObject.Call(right)
	gdi32.NewProc("CombineRgn").Call(left, left, right, 2) // RGN_OR
	if ok, _, err := user32.NewProc("SetWindowRgn").Call(owned, left, 1); ok == 0 {
		procDeleteObject.Call(left)
		t.Fatalf("SetWindowRgn: %v", err)
	}

	roots := ListVisibleWindows()
	frameIndex := slices.IndexFunc(roots, func(w WindowInfo) bool { return w.Handle == framed })
	if frameIndex < 0 {
		t.Fatal("framed window missing from snapshot")
	}
	frame := roots[frameIndex]
	var border uint32
	if hr, _, _ := procDwmGetWindowAttribute.Call(framed, dwmwaVisibleFrameBorder, uintptr(unsafe.Pointer(&border)), unsafe.Sizeof(border)); hr == 0 && border != 0 {
		client := windowClientBounds(framed).Intersect(frame.Bounds)
		want := frame.Bounds.Inset(int(border)).Union(client)
		if want == frame.Bounds || frame.captureFrame != want {
			t.Fatalf("framed window bounds %v client %v capture %v, want tighter bounds %v", frame.Bounds, client, frame.captureFrame, want)
		}
	}
	for _, w := range roots {
		if w.Handle == transparent {
			t.Fatal("fully transparent layered window should be omitted")
		}
	}
	fixtures := slices.DeleteFunc(roots, func(w WindowInfo) bool { return w.Handle != root && w.Handle != owned })
	if len(fixtures) != 2 || fixtures[0].Handle != owned || fixtures[1].Handle != root {
		t.Fatalf("expected owned tool popup in front of its owner, got %+v", fixtures)
	}
	if fixtures[1].Title == "" || len(fixtures[1].Children) != 1 || fixtures[1].Children[0].Handle != parent {
		t.Fatalf("untitled window label or visible children missing, hidden handle %x: %+v", hidden, fixtures[1])
	}
	if want := image.Rect(60, 35, 100, 110).Add(origin); len(fixtures[1].Children[0].Children) != 1 ||
		fixtures[1].Children[0].Children[0].Handle != nested || fixtures[1].Children[0].Children[0].Bounds != want {
		t.Fatalf("grandchild should be clipped to its parent's client bounds %v: %+v", want, fixtures[1].Children[0].Children)
	}
	pt := origin.Add(image.Pt(90, 70))
	if w, ok := SnapRectAt(fixtures, pt.X, pt.Y); !ok || w.Handle != owned {
		t.Fatalf("owned popup should win at %v, got %+v", pt, w)
	}
	pt = origin.Add(image.Pt(110, 70))
	if w, ok := SnapRectAt(fixtures, pt.X, pt.Y); !ok || w.Handle != root {
		t.Fatalf("region cutout should reveal the owner at %v, got %+v", pt, w)
	}
}
