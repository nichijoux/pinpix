package canvas

import (
	"image"
	"image/color"
	"image/draw"
	"math"
	"strconv"

	"golang.org/x/image/font"
	"golang.org/x/image/font/basicfont"
	"golang.org/x/image/math/fixed"
)

// CloneRGBA creates a tight 0,0-based deep copy of src.
func CloneRGBA(src *image.RGBA) *image.RGBA {
	if src == nil {
		return nil
	}
	b := src.Bounds()
	dst := image.NewRGBA(image.Rect(0, 0, b.Dx(), b.Dy()))
	draw.Draw(dst, dst.Bounds(), src, b.Min, draw.Src)
	return dst
}

// CropRGBA extracts sub-rectangle r (in src local coordinates) into a fresh RGBA.
func CropRGBA(src *image.RGBA, r image.Rectangle) *image.RGBA {
	if src == nil {
		return nil
	}
	r = r.Canon().Intersect(src.Bounds())
	if r.Empty() {
		return image.NewRGBA(image.Rect(0, 0, 1, 1))
	}
	dst := image.NewRGBA(image.Rect(0, 0, r.Dx(), r.Dy()))
	draw.Draw(dst, dst.Bounds(), src, r.Min, draw.Src)
	return dst
}

// CropPolygon masks src to pixels inside poly (in src coordinates) and crops to its bounding box.
func CropPolygon(src *image.RGBA, poly []Pt) *image.RGBA {
	if src == nil || len(poly) < 3 {
		return CloneRGBA(src)
	}
	minX, minY := poly[0].X, poly[0].Y
	maxX, maxY := minX, minY
	for _, p := range poly[1:] {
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
	rect := image.Rect(int(math.Floor(minX)), int(math.Floor(minY)), int(math.Ceil(maxX)), int(math.Ceil(maxY))).Intersect(src.Bounds())
	if rect.Empty() {
		return image.NewRGBA(image.Rect(0, 0, 1, 1))
	}
	dst := image.NewRGBA(image.Rect(0, 0, rect.Dx(), rect.Dy()))
	for y := rect.Min.Y; y < rect.Max.Y; y++ {
		for x := rect.Min.X; x < rect.Max.X; x++ {
			if pointInPoly(float64(x)+0.5, float64(y)+0.5, poly) {
				so := (y-src.Bounds().Min.Y)*src.Stride + (x-src.Bounds().Min.X)*4
				do := (y-rect.Min.Y)*dst.Stride + (x-rect.Min.X)*4
				copy(dst.Pix[do:do+4], src.Pix[so:so+4])
			}
		}
	}
	return dst
}

func pointInPoly(x, y float64, poly []Pt) bool {
	inside := false
	j := len(poly) - 1
	for i := 0; i < len(poly); i++ {
		xi, yi := poly[i].X, poly[i].Y
		xj, yj := poly[j].X, poly[j].Y
		if ((yi > y) != (yj > y)) && (x < (xj-xi)*(y-yi)/(yj-yi+1e-9)+xi) {
			inside = !inside
		}
		j = i
	}
	return inside
}

// RenderFinal bakes all annotations and optional rounded-corner / drop-shadow styling
// onto a cloned image for clipboard copy, pin creation, or disk export.
func RenderFinal(base *image.RGBA, anns []Annotation, style ExportStyle) *image.RGBA {
	if base == nil {
		return nil
	}
	dst := CloneRGBA(base)

	// 1. Pixel-mutating effects first (mosaic, blur, smart erase, magnifier)
	for _, a := range anns {
		switch a.Tool {
		case ToolMosaic:
			applyMosaic(dst, rectFromPts(a.Start, a.End), max(6, a.BlockSize))
		case ToolBlur:
			applyBoxBlur(dst, rectFromPts(a.Start, a.End), max(4, a.BlockSize))
		case ToolSmartErase:
			applySmartErase(dst, a)
		case ToolMagnifier:
			applyMagnifier(dst, base, a)
		}
	}

	// 2. Spotlight dimming layer (dims everything outside all spotlight regions)
	var spotlights []image.Rectangle
	for _, a := range anns {
		if a.Tool == ToolSpotlight {
			spotlights = append(spotlights, rectFromPts(a.Start, a.End))
		}
	}
	if len(spotlights) > 0 {
		applySpotlights(dst, spotlights)
	}

	// 3. Vector & text annotations
	for _, a := range anns {
		switch a.Tool {
		case ToolRect:
			drawRect(dst, rectFromPts(a.Start, a.End), a.Color, a.StrokeWidth, a.Filled)
		case ToolEllipse:
			drawEllipse(dst, rectFromPts(a.Start, a.End), a.Color, a.StrokeWidth, a.Filled)
		case ToolArrow:
			drawArrow(dst, a.Start, a.End, a.Color, a.StrokeWidth)
		case ToolPolyline:
			for i := 1; i < len(a.Points); i++ {
				drawThickLine(dst, a.Points[i-1], a.Points[i], a.Color, a.StrokeWidth)
			}
		case ToolBrush:
			for i := 1; i < len(a.Points); i++ {
				drawThickLine(dst, a.Points[i-1], a.Points[i], a.Color, a.StrokeWidth)
			}
		case ToolHighlight:
			c := a.Color
			c.A = 96
			w := math.Max(14, a.StrokeWidth*3.5)
			for i := 1; i < len(a.Points); i++ {
				drawThickLine(dst, a.Points[i-1], a.Points[i], c, w)
			}
		case ToolStep:
			drawStepBadge(dst, a.Start, a.StepNumber, a.Color, math.Max(14, a.FontSize*0.75))
		case ToolText:
			drawSimpleText(dst, int(a.Start.X), int(a.Start.Y), a.Text, a.Color)
		case ToolWatermark:
			text := a.Text
			if text == "" {
				text = style.Watermark
			}
			if text != "" {
				drawWatermark(dst, text, a.Color, a.Opacity)
			}
		}
	}

	if style.Watermark != "" {
		hasWM := false
		for _, a := range anns {
			if a.Tool == ToolWatermark {
				hasWM = true
				break
			}
		}
		if !hasWM {
			drawWatermark(dst, style.Watermark, color.NRGBA{R: 120, G: 130, B: 145, A: 72}, 0.28)
		}
	}

	if style.CornerRadius > 0 || style.ShadowSize > 0 {
		dst = applyCornerAndShadow(dst, style.CornerRadius, style.ShadowSize, style.ShadowAlpha)
	}
	return dst
}

func rectFromPts(a, b Pt) image.Rectangle {
	return image.Rect(int(math.Round(a.X)), int(math.Round(a.Y)), int(math.Round(b.X)), int(math.Round(b.Y))).Canon()
}

func blendPixel(img *image.RGBA, x, y int, c color.NRGBA) {
	if !image.Pt(x, y).In(img.Bounds()) || c.A == 0 {
		return
	}
	off := (y-img.Bounds().Min.Y)*img.Stride + (x-img.Bounds().Min.X)*4
	if c.A == 255 {
		img.Pix[off+0] = c.R
		img.Pix[off+1] = c.G
		img.Pix[off+2] = c.B
		img.Pix[off+3] = 255
		return
	}
	a := float64(c.A) / 255.0
	inv := 1.0 - a
	img.Pix[off+0] = uint8(float64(c.R)*a + float64(img.Pix[off+0])*inv + 0.5)
	img.Pix[off+1] = uint8(float64(c.G)*a + float64(img.Pix[off+1])*inv + 0.5)
	img.Pix[off+2] = uint8(float64(c.B)*a + float64(img.Pix[off+2])*inv + 0.5)
	na := a + (float64(img.Pix[off+3])/255.0)*inv
	img.Pix[off+3] = uint8(math.Min(255, na*255+0.5))
}

func drawDisc(img *image.RGBA, cx, cy, r float64, c color.NRGBA) {
	minX := int(math.Floor(cx - r - 1))
	maxX := int(math.Ceil(cx + r + 1))
	minY := int(math.Floor(cy - r - 1))
	maxY := int(math.Ceil(cy + r + 1))
	for y := minY; y <= maxY; y++ {
		for x := minX; x <= maxX; x++ {
			d := math.Hypot(float64(x)-cx, float64(y)-cy)
			if d <= r+0.5 {
				cov := math.Max(0, math.Min(1, r+0.5-d))
				cc := c
				cc.A = uint8(float64(c.A)*cov + 0.5)
				blendPixel(img, x, y, cc)
			}
		}
	}
}

func drawThickLine(img *image.RGBA, a, b Pt, c color.NRGBA, width float64) {
	if width < 1 {
		width = 1
	}
	dist := math.Hypot(b.X-a.X, b.Y-a.Y)
	steps := max(1, int(math.Ceil(dist*1.5)))
	r := width / 2.0
	for i := 0; i <= steps; i++ {
		t := float64(i) / float64(steps)
		drawDisc(img, a.X+(b.X-a.X)*t, a.Y+(b.Y-a.Y)*t, r, c)
	}
}

func drawRect(img *image.RGBA, r image.Rectangle, c color.NRGBA, stroke float64, filled bool) {
	r = r.Canon().Intersect(img.Bounds())
	if r.Empty() {
		return
	}
	if filled {
		for y := r.Min.Y; y < r.Max.Y; y++ {
			for x := r.Min.X; x < r.Max.X; x++ {
				blendPixel(img, x, y, c)
			}
		}
		return
	}
	sw := max(1, int(math.Round(stroke)))
	for y := r.Min.Y; y < r.Max.Y; y++ {
		for x := r.Min.X; x < r.Max.X; x++ {
			if x-r.Min.X < sw || r.Max.X-1-x < sw || y-r.Min.Y < sw || r.Max.Y-1-y < sw {
				blendPixel(img, x, y, c)
			}
		}
	}
}

func drawEllipse(img *image.RGBA, r image.Rectangle, c color.NRGBA, stroke float64, filled bool) {
	r = r.Canon()
	rx := float64(r.Dx()) / 2.0
	ry := float64(r.Dy()) / 2.0
	if rx < 1 || ry < 1 {
		return
	}
	cx := float64(r.Min.X) + rx
	cy := float64(r.Min.Y) + ry
	sw := math.Max(1.5, stroke)
	for y := r.Min.Y - int(sw); y <= r.Max.Y+int(sw); y++ {
		for x := r.Min.X - int(sw); x <= r.Max.X+int(sw); x++ {
			nx := (float64(x) - cx) / rx
			ny := (float64(y) - cy) / ry
			d := math.Hypot(nx, ny)
			if filled {
				if d <= 1.0 {
					blendPixel(img, x, y, c)
				}
			} else {
				pxDist := math.Abs(d-1.0) * math.Min(rx, ry)
				if pxDist <= sw/2.0+0.5 {
					cov := math.Max(0, math.Min(1, sw/2.0+0.5-pxDist))
					cc := c
					cc.A = uint8(float64(c.A)*cov + 0.5)
					blendPixel(img, x, y, cc)
				}
			}
		}
	}
}

func drawArrow(img *image.RGBA, a, b Pt, c color.NRGBA, stroke float64) {
	dx, dy := b.X-a.X, b.Y-a.Y
	dist := math.Hypot(dx, dy)
	if dist < 2 {
		return
	}
	headLen := math.Min(dist*0.45, math.Max(14, stroke*4.5))
	headW := headLen * 0.62
	ux, uy := dx/dist, dy/dist
	px, py := -uy, ux

	shaftEnd := Pt{X: b.X - ux*headLen*0.72, Y: b.Y - uy*headLen*0.72}
	drawThickLine(img, a, shaftEnd, c, stroke)

	p1 := b
	p2 := Pt{X: b.X - ux*headLen + px*headW*0.5, Y: b.Y - uy*headLen + py*headW*0.5}
	p3 := Pt{X: b.X - ux*headLen - px*headW*0.5, Y: b.Y - uy*headLen - py*headW*0.5}
	fillTriangle(img, p1, p2, p3, c)
}

func fillTriangle(img *image.RGBA, a, b, c Pt, col color.NRGBA) {
	minX := int(math.Floor(math.Min(a.X, math.Min(b.X, c.X))))
	maxX := int(math.Ceil(math.Max(a.X, math.Max(b.X, c.X))))
	minY := int(math.Floor(math.Min(a.Y, math.Min(b.Y, c.Y))))
	maxY := int(math.Ceil(math.Max(a.Y, math.Max(b.Y, c.Y))))
	edge := func(p0, p1, p Pt) float64 {
		return (p.X-p0.X)*(p1.Y-p0.Y) - (p.Y-p0.Y)*(p1.X-p0.X)
	}
	area := edge(a, b, c)
	if math.Abs(area) < 1e-6 {
		return
	}
	for y := minY; y <= maxY; y++ {
		for x := minX; x <= maxX; x++ {
			p := Pt{X: float64(x) + 0.5, Y: float64(y) + 0.5}
			w0, w1, w2 := edge(b, c, p), edge(c, a, p), edge(a, b, p)
			if (area > 0 && w0 >= 0 && w1 >= 0 && w2 >= 0) || (area < 0 && w0 <= 0 && w1 <= 0 && w2 <= 0) {
				blendPixel(img, x, y, col)
			}
		}
	}
}

func drawStepBadge(img *image.RGBA, center Pt, num int, c color.NRGBA, r float64) {
	drawDisc(img, center.X, center.Y, r+1.5, color.NRGBA{R: 255, G: 255, B: 255, A: 245})
	drawDisc(img, center.X, center.Y, r, c)
	label := strconv.Itoa(num)
	tw := len(label) * 7
	drawSimpleText(img, int(center.X)-tw/2, int(center.Y)-6, label, color.NRGBA{R: 255, G: 255, B: 255, A: 255})
}

func drawSimpleText(img *image.RGBA, x, y int, text string, c color.NRGBA) {
	if text == "" {
		return
	}
	d := &font.Drawer{
		Dst:  img,
		Src:  image.NewUniform(c),
		Face: basicfont.Face7x13,
		Dot:  fixed.P(x, y+12),
	}
	d.DrawString(text)
}

func drawWatermark(img *image.RGBA, text string, c color.NRGBA, opacity float64) {
	if text == "" {
		return
	}
	if opacity <= 0 {
		opacity = 0.25
	}
	wm := c
	wm.A = uint8(math.Min(255, opacity*255))
	b := img.Bounds()
	stepX := max(140, len([]rune(text))*12+60)
	stepY := 90
	rowIdx := 0
	for y := 24; y < b.Dy(); y += stepY {
		offsetX := 0
		if rowIdx%2 == 1 {
			offsetX = stepX / 2
		}
		for x := 16 + offsetX; x < b.Dx(); x += stepX {
			drawSimpleText(img, x, y, text, wm)
		}
		rowIdx++
	}
}

func applyMosaic(img *image.RGBA, r image.Rectangle, block int) {
	r = r.Canon().Intersect(img.Bounds())
	if r.Empty() {
		return
	}
	if block < 4 {
		block = 8
	}
	for by := r.Min.Y; by < r.Max.Y; by += block {
		for bx := r.Min.X; bx < r.Max.X; bx += block {
			ey := min(r.Max.Y, by+block)
			ex := min(r.Max.X, bx+block)
			var sr, sg, sb, n int
			for y := by; y < ey; y++ {
				for x := bx; x < ex; x++ {
					off := (y-img.Bounds().Min.Y)*img.Stride + (x-img.Bounds().Min.X)*4
					sr += int(img.Pix[off+0])
					sg += int(img.Pix[off+1])
					sb += int(img.Pix[off+2])
					n++
				}
			}
			if n == 0 {
				continue
			}
			ar, ag, ab := uint8(sr/n), uint8(sg/n), uint8(sb/n)
			for y := by; y < ey; y++ {
				for x := bx; x < ex; x++ {
					off := (y-img.Bounds().Min.Y)*img.Stride + (x-img.Bounds().Min.X)*4
					img.Pix[off+0] = ar
					img.Pix[off+1] = ag
					img.Pix[off+2] = ab
				}
			}
		}
	}
}

func applyBoxBlur(img *image.RGBA, r image.Rectangle, radius int) {
	r = r.Canon().Intersect(img.Bounds())
	if r.Empty() {
		return
	}
	if radius < 2 {
		radius = 6
	}
	if radius > 24 {
		radius = 24
	}
	// Both passes use the same edge replication and integer rounding as
	// the direct box filter. Keep only the horizontal rows in the window.
	w, h := r.Dx(), r.Dy()
	window := 2*radius + 1
	width := 3 * w
	height := min(h, window)
	buf := make([]byte, width*height)
	sums := make([]int, width)
	row := func(y int) []byte {
		start := (y % height) * width
		return buf[start : start+width]
	}
	pix := img.Pix[img.PixOffset(r.Min.X, r.Min.Y):]
	horizontal := func(y int) {
		src := pix[y*img.Stride:][:w*4]
		dst := row(y)
		var red, green, blue int
		for k := -radius; k <= radius; k++ {
			i := min(w-1, max(0, k)) * 4
			red += int(src[i])
			green += int(src[i+1])
			blue += int(src[i+2])
		}
		for x := range w {
			i := x * 3
			dst[i], dst[i+1], dst[i+2] = byte(red/window), byte(green/window), byte(blue/window)
			out, in := max(0, x-radius)*4, min(w-1, x+radius+1)*4
			red += int(src[in]) - int(src[out])
			green += int(src[in+1]) - int(src[out+1])
			blue += int(src[in+2]) - int(src[out+2])
		}
	}
	for y := 0; y <= min(h-1, radius); y++ {
		horizontal(y)
	}
	for k := -radius; k <= radius; k++ {
		initial := row(min(h-1, max(0, k)))
		for i, v := range initial {
			sums[i] += int(v)
		}
	}
	for y := range h {
		dst := pix[y*img.Stride:][:w*4]
		for x := range w {
			i, j := x*3, x*4
			dst[j], dst[j+1], dst[j+2] = byte(sums[i]/window), byte(sums[i+1]/window), byte(sums[i+2]/window)
		}
		if y == h-1 {
			break
		}
		// Subtract before overwriting the oldest ring slot.
		for i, v := range row(max(0, y-radius)) {
			sums[i] -= int(v)
		}
		in := y + radius + 1
		if in < h {
			horizontal(in)
		}
		for i, v := range row(min(h-1, in)) {
			sums[i] += int(v)
		}
	}
}

// applySmartErase performs boundary-interpolated background inpainting along the
// brush stroke or rectangle to cleanly erase clutter/sensitive text while matching surroundings.
func applySmartErase(img *image.RGBA, a Annotation) {
	b := a.Bounds().Intersect(img.Bounds())
	if b.Empty() {
		return
	}
	// Build mask of pixels to erase.
	w, h := b.Dx(), b.Dy()
	mask := make([]bool, w*h)
	r := math.Max(8, a.StrokeWidth*1.4)
	if len(a.Points) > 1 {
		for i := 1; i < len(a.Points); i++ {
			p0, p1 := a.Points[i-1], a.Points[i]
			steps := max(1, int(math.Ceil(math.Hypot(p1.X-p0.X, p1.Y-p0.Y))))
			for s := 0; s <= steps; s++ {
				t := float64(s) / float64(steps)
				cx := p0.X + (p1.X-p0.X)*t
				cy := p0.Y + (p1.Y-p0.Y)*t
				for y := max(b.Min.Y, int(cy-r)); y < min(b.Max.Y, int(cy+r+1)); y++ {
					for x := max(b.Min.X, int(cx-r)); x < min(b.Max.X, int(cx+r+1)); x++ {
						if math.Hypot(float64(x)-cx, float64(y)-cy) <= r {
							mask[(y-b.Min.Y)*w+(x-b.Min.X)] = true
						}
					}
				}
			}
		}
	} else {
		rect := rectFromPts(a.Start, a.End).Intersect(b)
		for y := rect.Min.Y; y < rect.Max.Y; y++ {
			for x := rect.Min.X; x < rect.Max.X; x++ {
				mask[(y-b.Min.Y)*w+(x-b.Min.X)] = true
			}
		}
	}

	// Reserve only the span touched on each row and its four-neighbor
	// border. A diagonal stroke can otherwise require three full-size grids.
	type span struct{ left, right, offset int }
	rows := make([]span, h)
	var sr, sg, sb, sn int
	for y := range h {
		rows[y].left = w
		for x := range w {
			if mask[y*w+x] {
				rows[y].left = min(rows[y].left, x)
				rows[y].right = x + 1
				continue
			}
			off := img.PixOffset(b.Min.X+x, b.Min.Y+y)
			sr += int(img.Pix[off])
			sg += int(img.Pix[off+1])
			sb += int(img.Pix[off+2])
			sn++
		}
	}
	if sn == 0 {
		return
	}
	type rgb [3]float64
	fill := rgb{float64(sr) / float64(sn), float64(sg) / float64(sn), float64(sb) / float64(sn)}
	cells := 0
	for y := range rows {
		above, cur, below := rows[max(0, y-1)], rows[y], rows[min(h-1, y+1)]
		left := max(0, min(cur.left-1, above.left, below.left))
		right := min(w, max(cur.right+1, above.right, below.right))
		rows[y].offset = cells - left
		cells += max(0, right-left)
	}
	grid := make([]rgb, cells)
	// Seed each masked pixel and the unmasked neighbors used by diffusion.
	// Each grid position is independent of the source until the final pass.
	for y, r := range rows {
		for x := r.left; x < r.right; x++ {
			if !mask[y*w+x] {
				continue
			}
			grid[r.offset+x] = fill
			for _, d := range [...]image.Point{{X: -1}, {X: 1}, {Y: -1}, {Y: 1}} {
				nx, ny := x+d.X, y+d.Y
				if nx < 0 || nx >= w || ny < 0 || ny >= h || mask[ny*w+nx] {
					continue
				}
				off := img.PixOffset(b.Min.X+nx, b.Min.Y+ny)
				grid[rows[ny].offset+nx] = rgb{float64(img.Pix[off]), float64(img.Pix[off+1]), float64(img.Pix[off+2])}
			}
		}
	}

	// Preserve the original 18 in-place passes and order of evaluation.
	for range 18 {
		for y := 1; y < h-1; y++ {
			r := rows[y]
			for x := max(1, r.left); x < min(w-1, r.right); x++ {
				if !mask[y*w+x] {
					continue
				}
				i := r.offset + x
				up, down := rows[y-1].offset+x, rows[y+1].offset+x
				for ch := range 3 {
					grid[i][ch] = 0.25 * (grid[i-1][ch] + grid[i+1][ch] + grid[up][ch] + grid[down][ch])
				}
			}
		}
	}
	for y, r := range rows {
		for x := r.left; x < r.right; x++ {
			if !mask[y*w+x] {
				continue
			}
			off := img.PixOffset(b.Min.X+x, b.Min.Y+y)
			for ch, v := range grid[r.offset+x] {
				img.Pix[off+ch] = uint8(math.Max(0, math.Min(255, v+0.5)))
			}
		}
	}
}

func applyMagnifier(dst, src *image.RGBA, a Annotation) {
	r := math.Hypot(a.End.X-a.Start.X, a.End.Y-a.Start.Y)
	if r < 24 {
		r = 52
	}
	zoom := a.ZoomFactor
	if zoom < 1.5 {
		zoom = 2.2
	}
	cx, cy := a.Start.X, a.Start.Y
	minX := max(0, int(cx-r-3))
	maxX := min(dst.Bounds().Dx()-1, int(cx+r+3))
	minY := max(0, int(cy-r-3))
	maxY := min(dst.Bounds().Dy()-1, int(cy+r+3))
	for y := minY; y <= maxY; y++ {
		for x := minX; x <= maxX; x++ {
			d := math.Hypot(float64(x)-cx, float64(y)-cy)
			if d <= r {
				sx := int(math.Round(cx + (float64(x)-cx)/zoom))
				sy := int(math.Round(cy + (float64(y)-cy)/zoom))
				if image.Pt(sx, sy).In(src.Bounds()) {
					so := (sy-src.Bounds().Min.Y)*src.Stride + (sx-src.Bounds().Min.X)*4
					do := (y-dst.Bounds().Min.Y)*dst.Stride + (x-dst.Bounds().Min.X)*4
					copy(dst.Pix[do:do+4], src.Pix[so:so+4])
				}
			} else if d <= r+2.5 {
				blendPixel(dst, x, y, a.Color)
			}
		}
	}
}

func applySpotlights(img *image.RGBA, spots []image.Rectangle) {
	b := img.Bounds()
	for y := b.Min.Y; y < b.Max.Y; y++ {
		for x := b.Min.X; x < b.Max.X; x++ {
			inAny := false
			pt := image.Pt(x, y)
			for _, sp := range spots {
				if pt.In(sp) {
					inAny = true
					break
				}
			}
			if !inAny {
				blendPixel(img, x, y, color.NRGBA{R: 15, G: 23, B: 42, A: 135})
			}
		}
	}
}

func applyCornerAndShadow(src *image.RGBA, radius, shadow int, shadowAlpha uint8) *image.RGBA {
	w, h := src.Bounds().Dx(), src.Bounds().Dy()
	pad := shadow
	if pad < 0 {
		pad = 0
	}
	if shadowAlpha == 0 {
		shadowAlpha = 72
	}
	out := image.NewRGBA(image.Rect(0, 0, w+pad*2, h+pad*2))

	// Draw soft rounded drop shadow
	if pad > 0 {
		cx, cy := float64(w+pad*2)/2.0, float64(h+pad*2)/2.0+float64(pad)*0.18
		bx, by := float64(w)/2.0, float64(h)/2.0
		fr := float64(radius)
		for y := 0; y < h+pad*2; y++ {
			for x := 0; x < w+pad*2; x++ {
				qx := math.Abs(float64(x)-cx) - bx + fr
				qy := math.Abs(float64(y)-cy) - by + fr
				d := math.Hypot(math.Max(qx, 0), math.Max(qy, 0)) + math.Min(math.Max(qx, qy), 0) - fr
				if d <= float64(pad) {
					t := 1.0 - math.Max(0, d)/float64(pad)
					a := uint8(float64(shadowAlpha) * t * t)
					blendPixel(out, x, y, color.NRGBA{R: 15, G: 23, B: 42, A: a})
				}
			}
		}
	}

	// Copy rounded source image on top
	fr := float64(radius)
	bx, by := float64(w)/2.0, float64(h)/2.0
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			alpha := 1.0
			if radius > 0 {
				qx := math.Abs(float64(x)+0.5-bx) - bx + fr
				qy := math.Abs(float64(y)+0.5-by) - by + fr
				d := math.Hypot(math.Max(qx, 0), math.Max(qy, 0)) + math.Min(math.Max(qx, qy), 0) - fr
				if d > 0.5 {
					continue
				}
				if d > -0.5 {
					alpha = 0.5 - d
				}
			}
			so := y*src.Stride + x*4
			c := color.NRGBA{
				R: src.Pix[so+0],
				G: src.Pix[so+1],
				B: src.Pix[so+2],
				A: uint8(float64(src.Pix[so+3])*alpha + 0.5),
			}
			blendPixel(out, x+pad, y+pad, c)
		}
	}
	return out
}
