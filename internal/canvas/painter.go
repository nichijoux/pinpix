package canvas

import (
	"math"
	"strconv"

	"github.com/egoist/mygo/ui"
)

// PaintAnnotations renders live editable annotations directly onto MyGo's GPU ui.Painter.
// ox, oy is the image origin in DIPs and scale converts image pixels to DIPs.
func PaintAnnotations(p *ui.Painter, anns []Annotation, selectedIdx int, ox, oy, scale float32) {
	if scale <= 0 {
		scale = 1
	}
	toX := func(x float64) float32 { return ox + float32(x)*scale }
	toY := func(y float64) float32 { return oy + float32(y)*scale }

	for idx, a := range anns {
		col := NRGBAToUI(a.Color)
		sw := float32(math.Max(1.5, a.StrokeWidth)) * scale

		switch a.Tool {
		case ToolRect:
			r := dipRect(toX(a.Start.X), toY(a.Start.Y), toX(a.End.X), toY(a.End.Y))
			if a.Filled {
				p.Fill(r, col, 2)
			} else {
				p.Stroke(r, col, 2, sw)
			}
		case ToolEllipse:
			r := dipRect(toX(a.Start.X), toY(a.Start.Y), toX(a.End.X), toY(a.End.Y))
			rad := float32(math.Min(float64(r.W), float64(r.H))) / 2
			if a.Filled {
				p.Fill(r, col, rad)
			} else {
				p.Stroke(r, col, rad, sw)
			}
		case ToolSpotlight:
			r := dipRect(toX(a.Start.X), toY(a.Start.Y), toX(a.End.X), toY(a.End.Y))
			p.StrokeDashed(r, ui.RGBA(255, 255, 255, 0.9), 4, 1.5)
		case ToolMosaic:
			r := dipRect(toX(a.Start.X), toY(a.Start.Y), toX(a.End.X), toY(a.End.Y))
			p.Fill(r, ui.RGBA(15, 23, 42, 0.48), 2)
			p.StrokeDashed(r, ui.RGBA(255, 255, 255, 0.65), 2, 1)
		case ToolBlur:
			r := dipRect(toX(a.Start.X), toY(a.Start.Y), toX(a.End.X), toY(a.End.Y))
			p.Fill(r, ui.RGBA(148, 163, 184, 0.42), 4)
			p.StrokeDashed(r, ui.RGBA(255, 255, 255, 0.65), 4, 1)
		case ToolSmartErase:
			if len(a.Points) > 1 {
				pts := make([][2]float32, len(a.Points))
				for i, pt := range a.Points {
					pts[i] = [2]float32{toX(pt.X), toY(pt.Y)}
				}
				p.StrokePolyline(pts, float32(math.Max(10, a.StrokeWidth*2.4))*scale, ui.RGBA(59, 130, 246, 0.36))
			} else {
				r := dipRect(toX(a.Start.X), toY(a.Start.Y), toX(a.End.X), toY(a.End.Y))
				p.Fill(r, ui.RGBA(59, 130, 246, 0.24), 3)
				p.StrokeDashed(r, ui.Hex("#3B82F6"), 3, 1.5)
			}
		case ToolArrow:
			x0, y0 := toX(a.Start.X), toY(a.Start.Y)
			x1, y1 := toX(a.End.X), toY(a.End.Y)
			dx, dy := float64(x1-x0), float64(y1-y0)
			dist := math.Hypot(dx, dy)
			if dist >= 2 {
				headLen := math.Min(dist*0.45, math.Max(12, float64(sw)*4.2))
				headW := headLen * 0.62
				ux, uy := dx/dist, dy/dist
				px, py := -uy, ux
				p.Line(x0, y0, x1-float32(ux*headLen*0.65), y1-float32(uy*headLen*0.65), sw, col)
				p.Line(x1, y1, x1-float32(ux*headLen-px*headW*0.5), y1-float32(uy*headLen-py*headW*0.5), sw, col)
				p.Line(x1, y1, x1-float32(ux*headLen+px*headW*0.5), y1-float32(uy*headLen+py*headW*0.5), sw, col)
			}
		case ToolPolyline, ToolBrush:
			if len(a.Points) > 1 {
				pts := make([][2]float32, len(a.Points))
				for i, pt := range a.Points {
					pts[i] = [2]float32{toX(pt.X), toY(pt.Y)}
				}
				p.StrokePolyline(pts, sw, col)
			}
		case ToolHighlight:
			if len(a.Points) > 1 {
				pts := make([][2]float32, len(a.Points))
				for i, pt := range a.Points {
					pts[i] = [2]float32{toX(pt.X), toY(pt.Y)}
				}
				p.StrokePolyline(pts, float32(math.Max(12, a.StrokeWidth*3.2))*scale, col.Alpha(0.38))
			}
		case ToolMagnifier:
			r := float32(math.Max(24, math.Hypot(a.End.X-a.Start.X, a.End.Y-a.Start.Y))) * scale
			cx, cy := toX(a.Start.X), toY(a.Start.Y)
			box := ui.Rect{X: cx - r, Y: cy - r, W: r * 2, H: r * 2}
			p.Fill(box, ui.RGBA(255, 255, 255, 0.14), r)
			p.Stroke(box, col, r, 2.5)
		case ToolStep:
			rad := float32(math.Max(12, a.FontSize*0.72)) * scale
			cx, cy := toX(a.Start.X), toY(a.Start.Y)
			box := ui.Rect{X: cx - rad, Y: cy - rad, W: rad * 2, H: rad * 2}
			p.Fill(box, col, rad)
			p.Stroke(box, ui.Hex("#FFFFFF"), rad, 1.5)
			lbl := strconv.Itoa(a.StepNumber)
			p.Text(cx-float32(len(lbl))*3.8, cy-6.5, lbl, 12, ui.Hex("#FFFFFF"))
		case ToolText:
			fs := float32(math.Max(13, a.FontSize)) * scale
			p.Text(toX(a.Start.X), toY(a.Start.Y), a.Text, fs, col)
		case ToolWatermark:
			if a.Text != "" {
				c := col.Alpha(float32(math.Max(0.18, a.Opacity)))
				p.Text(toX(a.Start.X), toY(a.Start.Y), a.Text, 14, c)
			}
		}

		// Draw crisp selection frame when an annotation is selected for editing/moving.
		if idx == selectedIdx {
			b := a.Bounds()
			sr := ui.Rect{
				X: toX(float64(b.Min.X)),
				Y: toY(float64(b.Min.Y)),
				W: float32(b.Dx()) * scale,
				H: float32(b.Dy()) * scale,
			}
			p.StrokeDashed(sr, ui.Hex("#007AFF"), 3, 1.5)
		}
	}
}

func dipRect(x0, y0, x1, y1 float32) ui.Rect {
	if x1 < x0 {
		x0, x1 = x1, x0
	}
	if y1 < y0 {
		y0, y1 = y1, y0
	}
	return ui.Rect{X: x0, Y: y0, W: x1 - x0, H: y1 - y0}
}
