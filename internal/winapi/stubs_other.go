//go:build !windows

package winapi

import (
	"errors"
	"image"
)

type Monitor struct {
	Handle       uintptr
	DeviceName   string
	Bounds       image.Rectangle
	Work         image.Rectangle
	DPI          int
	Scale        float64
	Primary      bool
	HDREnabled   bool
	SDRWhiteNits float32
}

type MonitorCapture struct {
	Monitor Monitor
	Image   *image.RGBA
	HDR     *HDRFrame
}

type OCRWord struct {
	Text string
	Rect image.Rectangle
	Line int
}

type OCRResult struct {
	Text  string
	Lines []string
	Words []OCRWord
}

type InputSnapshot struct {
	CursorX, CursorY                int
	LeftDown, RightDown, MiddleDown bool
	ActiveCombo                     string
}

type ScreenGrabber struct{}

const WheelDelta = 120

var ErrOCRNoLanguage = errors.New("OCR requires Windows")

func ListMonitors() []Monitor               { return nil }
func VirtualDesktopBounds() image.Rectangle { return image.Rect(0, 0, 1920, 1080) }
func CaptureRect(r image.Rectangle) (*image.RGBA, error) {
	return image.NewRGBA(image.Rect(0, 0, max(1, r.Dx()), max(1, r.Dy()))), nil
}
func CaptureMonitor(m Monitor) (MonitorCapture, error) {
	return MonitorCapture{}, errors.New("unsupported")
}
func CaptureAllMonitors() ([]MonitorCapture, error) { return nil, errors.New("unsupported") }
func CapturePrimaryMonitor() (*image.RGBA, Monitor, error) {
	return nil, Monitor{}, errors.New("unsupported")
}
func TrimWorkingSet() {}
func ClampInt(v, lo, hi int) int {
	if v < lo {
		return lo
	}
	if v > hi {
		return hi
	}
	return v
}

func WindowClientPixelBounds(hwnd uintptr) image.Rectangle { return image.Rectangle{} }
func PlaceFramelessWindowPixels(hwnd uintptr, bounds image.Rectangle) (float64, bool) {
	return 0, true
}

func ListVisibleWindows() []WindowInfo                                 { return nil }
func RecognizeImage(src *image.RGBA) (OCRResult, error)                { return OCRResult{}, ErrOCRNoLanguage }
func NewScreenGrabber(r image.Rectangle) (*ScreenGrabber, error)       { return &ScreenGrabber{}, nil }
func (g *ScreenGrabber) GrabInto(dst *image.RGBA) (*image.RGBA, error) { return dst, nil }
func (g *ScreenGrabber) Close()                                        {}
func CursorPos() (int, int)                                            { return 0, 0 }
func ActivateWindowAt(x, y int)                                        {}
func ScrollWindowAt(x, y, d int, h, s bool) bool                       { return false }
func IsEscapeDown() bool                                               { return false }
func PollInputState() InputSnapshot                                    { return InputSnapshot{} }
func FormatMouseButton(l, r, m bool) string                            { return "" }
func EncodeMP4H264(p string, f []*image.RGBA, fps int) error           { return errors.New("unsupported") }
func EncodeMP4Frames(string, int, int, func(int) (*image.RGBA, error)) error {
	return errors.New("unsupported")
}
