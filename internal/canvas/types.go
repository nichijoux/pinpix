package canvas

import (
	"fmt"
	"image"
	"image/color"
	"math"

	"github.com/egoist/mygo/ui"
)

// Tool identifies an active annotation or utility tool.
type Tool int

const (
	ToolNone Tool = iota
	ToolSelect
	ToolRect
	ToolEllipse
	ToolSpotlight
	ToolArrow
	ToolPolyline
	ToolBrush
	ToolHighlight
	ToolMagnifier
	ToolText
	ToolWatermark
	ToolStep
	ToolMosaic
	ToolBlur
	ToolSmartErase
	ToolRuler
)

// CaptureShape defines PixPin's capture selection modes.
type CaptureShape int

const (
	ShapeRect CaptureShape = iota
	ShapeFreehand
	ShapePolygon
)

// ColorFormat defines color picker output formatting.
type ColorFormat int

const (
	ColorHEX ColorFormat = iota
	ColorRGB
	ColorHSV
	ColorHSL
)

// Pt is a floating-point image-space coordinate.
type Pt struct {
	X, Y float64
}

// Annotation is a single editable markup object stored in image pixel coordinates.
type Annotation struct {
	ID          int
	Tool        Tool
	Color       color.NRGBA
	StrokeWidth float64
	Filled      bool
	FontSize    float64
	BlockSize   int     // mosaic pixel size or blur radius
	ZoomFactor  float64 // magnifier zoom (default 2.0)
	Opacity     float64 // watermark / highlight opacity
	StepNumber  int
	Text        string

	Start  Pt
	End    Pt
	Points []Pt // brush, highlight, polyline, smart erase path
}

// Bounds returns an axis-aligned bounding box around the annotation for hit-testing.
func (a Annotation) Bounds() image.Rectangle {
	switch a.Tool {
	case ToolBrush, ToolHighlight, ToolPolyline, ToolSmartErase:
		if len(a.Points) == 0 {
			return image.Rect(int(a.Start.X), int(a.Start.Y), int(a.End.X), int(a.End.Y)).Canon()
		}
		minX, minY := a.Points[0].X, a.Points[0].Y
		maxX, maxY := minX, minY
		for _, p := range a.Points[1:] {
			if p.X < minX {
				minX = p.X
			}
			if p.Y < minY {
				minY = p.Y
			}
			if p.X > maxX {
				maxX = p.X
			}
			if p.Y > maxY {
				maxY = p.Y
			}
		}
		pad := int(math.Ceil(a.StrokeWidth)) + 6
		return image.Rect(int(minX)-pad, int(minY)-pad, int(maxX)+pad, int(maxY)+pad)
	case ToolStep:
		r := int(math.Max(14, a.FontSize*0.85))
		return image.Rect(int(a.Start.X)-r, int(a.Start.Y)-r, int(a.Start.X)+r, int(a.Start.Y)+r)
	case ToolText:
		w := max(48, len([]rune(a.Text))*int(a.FontSize*0.75)+16)
		h := max(24, int(a.FontSize*1.5)+8)
		return image.Rect(int(a.Start.X)-4, int(a.Start.Y)-4, int(a.Start.X)+w, int(a.Start.Y)+h)
	case ToolMagnifier:
		r := math.Hypot(a.End.X-a.Start.X, a.End.Y-a.Start.Y)
		if r < 24 {
			r = 48
		}
		return image.Rect(int(a.Start.X-r), int(a.Start.Y-r), int(a.Start.X+r), int(a.Start.Y+r))
	default:
		r := image.Rect(int(a.Start.X), int(a.Start.Y), int(a.End.X), int(a.End.Y)).Canon()
		pad := int(math.Ceil(a.StrokeWidth)) + 6
		return image.Rect(r.Min.X-pad, r.Min.Y-pad, r.Max.X+pad, r.Max.Y+pad)
	}
}

// Translate moves an annotation by (dx, dy) in image space.
func (a *Annotation) Translate(dx, dy float64) {
	a.Start.X += dx
	a.Start.Y += dy
	a.End.X += dx
	a.End.Y += dy
	for i := range a.Points {
		a.Points[i].X += dx
		a.Points[i].Y += dy
	}
}

// HitTest finds the top-most annotation whose bounds contain (x, y).
func HitTest(list []Annotation, x, y float64) int {
	pt := image.Pt(int(x), int(y))
	for i := len(list) - 1; i >= 0; i-- {
		if list[i].Tool == ToolWatermark {
			continue
		}
		if pt.In(list[i].Bounds()) {
			return i
		}
	}
	return -1
}

// ExportStyle configures PixPin-style rounded corners & drop shadow export effects.
type ExportStyle struct {
	CornerRadius int
	ShadowSize   int
	ShadowAlpha  uint8
	Watermark    string
}

// FormatColor formats an RGB color in HEX, RGB, HSV, or HSL notation.
func FormatColor(c color.RGBA, mode ColorFormat) string {
	switch mode {
	case ColorRGB:
		return fmt.Sprintf("rgb(%d, %d, %d)", c.R, c.G, c.B)
	case ColorHSV:
		h, s, v := rgbToHSV(c.R, c.G, c.B)
		return fmt.Sprintf("hsv(%d, %d%%, %d%%)", h, s, v)
	case ColorHSL:
		h, s, l := rgbToHSL(c.R, c.G, c.B)
		return fmt.Sprintf("hsl(%d, %d%%, %d%%)", h, s, l)
	default:
		return fmt.Sprintf("#%02X%02X%02X", c.R, c.G, c.B)
	}
}

// ColorDetails returns all four color representations for PinPix color cards.
func ColorDetails(c color.RGBA) [4][2]string {
	return [4][2]string{
		{"HEX", FormatColor(c, ColorHEX)},
		{"RGB", FormatColor(c, ColorRGB)},
		{"HSV", FormatColor(c, ColorHSV)},
		{"HSL", FormatColor(c, ColorHSL)},
	}
}

func rgbToHSV(r8, g8, b8 uint8) (h, s, v int) {
	r, g, b := float64(r8)/255, float64(g8)/255, float64(b8)/255
	mx := math.Max(r, math.Max(g, b))
	mn := math.Min(r, math.Min(g, b))
	d := mx - mn
	var hf float64
	if d > 0 {
		switch mx {
		case r:
			hf = math.Mod((g-b)/d, 6)
		case g:
			hf = (b-r)/d + 2
		case b:
			hf = (r-g)/d + 4
		}
		hf *= 60
		if hf < 0 {
			hf += 360
		}
	}
	var sf float64
	if mx > 0 {
		sf = d / mx
	}
	return int(math.Round(hf)), int(math.Round(sf * 100)), int(math.Round(mx * 100))
}

func rgbToHSL(r8, g8, b8 uint8) (h, s, l int) {
	r, g, b := float64(r8)/255, float64(g8)/255, float64(b8)/255
	mx := math.Max(r, math.Max(g, b))
	mn := math.Min(r, math.Min(g, b))
	d := mx - mn
	lf := (mx + mn) / 2
	var hf, sf float64
	if d > 0 {
		sf = d / (1 - math.Abs(2*lf-1))
		switch mx {
		case r:
			hf = math.Mod((g-b)/d, 6)
		case g:
			hf = (b-r)/d + 2
		case b:
			hf = (r-g)/d + 4
		}
		hf *= 60
		if hf < 0 {
			hf += 360
		}
	}
	return int(math.Round(hf)), int(math.Round(sf * 100)), int(math.Round(lf * 100))
}

// UIToNRGBA converts ui.Color to color.NRGBA.
func UIToNRGBA(c ui.Color) color.NRGBA {
	return color.NRGBA{R: c.R, G: c.G, B: c.B, A: c.A}
}

// NRGBAToUI converts color.NRGBA to ui.Color.
func NRGBAToUI(c color.NRGBA) ui.Color {
	return ui.RGBA(c.R, c.G, c.B, float32(c.A)/255.0)
}
