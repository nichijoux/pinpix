//go:build windows

package winapi

import (
	"fmt"
	"image"
	"unsafe"
)

var (
	procWindowFromPoint      = user32.NewProc("WindowFromPoint")
	procGetAncestor          = user32.NewProc("GetAncestor")
	procSetForegroundWindow  = user32.NewProc("SetForegroundWindow")
	procPostMessageW         = user32.NewProc("PostMessageW")
	procSendInput            = user32.NewProc("SendInput")
	procGetCursorPos         = user32.NewProc("GetCursorPos")
	procGetPhysicalCursorPos = user32.NewProc("GetPhysicalCursorPos")
	procSetCursorPos         = user32.NewProc("SetCursorPos")
	procGetAsyncKeyState     = user32.NewProc("GetAsyncKeyState")
)

const (
	wmMouseWheel     = 0x020A
	wmMouseHWheel    = 0x020E
	inputMouseType   = 0
	mouseEventWheel  = 0x0800
	mouseEventHWheel = 0x01000
	vkEscape         = 0x1B
	gaRoot           = 2
	WheelDelta       = 120
)

type winPoint struct {
	X, Y int32
}

type mouseInput struct {
	dx          int32
	dy          int32
	mouseData   uint32
	dwFlags     uint32
	time        uint32
	dwExtraInfo uintptr
}

type sendMouseInput struct {
	typ uint32
	pad uint32
	mi  mouseInput
}

// ScreenGrabber caches a GDI DC + top-down DIBSection for high-FPS zero-alloc
// capture of a fixed physical rectangle during scrolling screenshots and screen recording.
type ScreenGrabber struct {
	rect      image.Rectangle
	w, h      int
	hdcScreen uintptr
	hdcMem    uintptr
	hBmp      uintptr
	oldObj    uintptr
	bits      unsafe.Pointer
	closed    bool
}

// NewScreenGrabber allocates reusable GDI capture resources for rect.
func NewScreenGrabber(rect image.Rectangle) (*ScreenGrabber, error) {
	rect = rect.Canon()
	w, h := rect.Dx(), rect.Dy()
	if w <= 0 || h <= 0 {
		return nil, fmt.Errorf("winapi: invalid grabber rect %v", rect)
	}
	hdcScreen, _, err := procGetDC.Call(0)
	if hdcScreen == 0 {
		return nil, fmt.Errorf("winapi: GetDC failed: %w", err)
	}
	hdcMem, _, err := procCreateCompatibleDC.Call(hdcScreen)
	if hdcMem == 0 {
		procReleaseDC.Call(0, hdcScreen)
		return nil, fmt.Errorf("winapi: CreateCompatibleDC failed: %w", err)
	}
	var bi bitmapInfo
	bi.BmiHeader = bitmapInfoHeader{
		BiSize:        uint32(unsafe.Sizeof(bi.BmiHeader)),
		BiWidth:       int32(w),
		BiHeight:      -int32(h),
		BiPlanes:      1,
		BiBitCount:    32,
		BiCompression: biRGB,
	}
	var bits unsafe.Pointer
	hBmp, _, err := procCreateDIBSection.Call(hdcMem, uintptr(unsafe.Pointer(&bi)), dibRGBColors, uintptr(unsafe.Pointer(&bits)), 0, 0)
	if hBmp == 0 || bits == nil {
		procDeleteDC.Call(hdcMem)
		procReleaseDC.Call(0, hdcScreen)
		return nil, fmt.Errorf("winapi: CreateDIBSection failed: %w", err)
	}
	oldObj, _, _ := procSelectObject.Call(hdcMem, hBmp)
	return &ScreenGrabber{
		rect:      rect,
		w:         w,
		h:         h,
		hdcScreen: hdcScreen,
		hdcMem:    hdcMem,
		hBmp:      hBmp,
		oldObj:    oldObj,
		bits:      bits,
	}, nil
}

// GrabInto captures current desktop pixels into dst (reusing buffer when sized).
func (g *ScreenGrabber) GrabInto(dst *image.RGBA) (*image.RGBA, error) {
	if g == nil || g.closed {
		return nil, fmt.Errorf("winapi: ScreenGrabber is closed")
	}
	ret, _, err := procBitBlt.Call(
		g.hdcMem,
		0, 0,
		uintptr(g.w), uintptr(g.h),
		g.hdcScreen,
		uintptr(g.rect.Min.X), uintptr(g.rect.Min.Y),
		srccopy|captureBlt,
	)
	if ret == 0 {
		return nil, fmt.Errorf("winapi: BitBlt failed: %w", err)
	}
	if dst == nil || dst.Bounds().Dx() != g.w || dst.Bounds().Dy() != g.h || dst.Bounds().Min != (image.Point{}) {
		dst = image.NewRGBA(image.Rect(0, 0, g.w, g.h))
	}
	byteLen := g.w * g.h * 4
	src := unsafe.Slice((*byte)(g.bits), byteLen)
	pix := dst.Pix
	for i := 0; i < byteLen; i += 4 {
		pix[i+0] = src[i+2]
		pix[i+1] = src[i+1]
		pix[i+2] = src[i+0]
		pix[i+3] = 255
	}
	return dst, nil
}

// Close releases all GDI handles held by the grabber.
func (g *ScreenGrabber) Close() {
	if g == nil || g.closed {
		return
	}
	g.closed = true
	if g.hdcMem != 0 && g.oldObj != 0 {
		procSelectObject.Call(g.hdcMem, g.oldObj)
	}
	if g.hBmp != 0 {
		procDeleteObject.Call(g.hBmp)
		g.hBmp = 0
	}
	if g.hdcMem != 0 {
		procDeleteDC.Call(g.hdcMem)
		g.hdcMem = 0
	}
	if g.hdcScreen != 0 {
		procReleaseDC.Call(0, g.hdcScreen)
		g.hdcScreen = 0
	}
	g.bits = nil
}

// CursorPos returns the current physical cursor position.
func CursorPos() (int, int) {
	var pt winPoint
	procGetPhysicalCursorPos.Call(uintptr(unsafe.Pointer(&pt)))
	return int(pt.X), int(pt.Y)
}

// ActivateWindowAt brings the desktop window under (x, y) to the foreground.
func ActivateWindowAt(x, y int) {
	packed := uintptr(uint32(int32(x))) | (uintptr(uint32(int32(y))) << 32)
	hwnd, _, _ := procWindowFromPoint.Call(packed)
	if hwnd == 0 {
		return
	}
	root, _, _ := procGetAncestor.Call(hwnd, gaRoot)
	if root != 0 {
		hwnd = root
	}
	procSetForegroundWindow.Call(hwnd)
}

// ScrollWindowAt injects a vertical (horizontal=false) or horizontal (horizontal=true)
// mouse-wheel scroll into the window at physical coordinates (x, y).
func ScrollWindowAt(x, y, wheelDelta int, horizontal, useSendInput bool) bool {
	if !useSendInput {
		packed := uintptr(uint32(int32(x))) | (uintptr(uint32(int32(y))) << 32)
		hwnd, _, _ := procWindowFromPoint.Call(packed)
		if hwnd == 0 {
			return false
		}
		wParam := uintptr(uint32(int16(wheelDelta)) << 16)
		lParam := uintptr(uint32(int16(x))&0xFFFF) | (uintptr(uint32(int16(y))&0xFFFF) << 16)
		msg := uintptr(wmMouseWheel)
		if horizontal {
			msg = wmMouseHWheel
		}
		r, _, _ := procPostMessageW.Call(hwnd, msg, wParam, lParam)
		return r != 0
	}

	var prev winPoint
	procGetCursorPos.Call(uintptr(unsafe.Pointer(&prev)))
	procSetCursorPos.Call(uintptr(int32(x)), uintptr(int32(y)))
	flags := uint32(mouseEventWheel)
	if horizontal {
		flags = mouseEventHWheel
	}
	in := sendMouseInput{
		typ: inputMouseType,
		mi: mouseInput{
			mouseData: uint32(int32(wheelDelta)),
			dwFlags:   flags,
		},
	}
	n, _, _ := procSendInput.Call(1, uintptr(unsafe.Pointer(&in)), unsafe.Sizeof(in))
	procSetCursorPos.Call(uintptr(prev.X), uintptr(prev.Y))
	return n == 1
}

// IsEscapeDown reports whether Escape is currently pressed.
func IsEscapeDown() bool {
	s, _, _ := procGetAsyncKeyState.Call(vkEscape)
	return (uint16(s) & 0x8000) != 0
}
