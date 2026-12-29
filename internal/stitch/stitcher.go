package stitch

import (
	"bytes"
	"image"
	"image/draw"
	"math"
)

// Direction controls whether the stitcher appends vertically or horizontally.
type Direction int

const (
	Vertical Direction = iota
	Horizontal
)

// StitchResult summarizes what happened when a new frame was fed into the stitcher.
type StitchResult struct {
	Appended    bool
	AutoCropped bool
	DeltaPx     int
	TotalW      int
	TotalH      int
}

// Stitcher incrementally merges scrolling screenshots while stripping sticky
// headers, footers, and scrollbars, and supporting reverse-scroll auto-crop.
type Stitcher struct {
	dir        Direction
	autoCrop   bool
	canvas     *image.RGBA
	prevFrame  *image.RGBA
	stickyTop  int
	stickyBot  int
	cropTopPx  int
	cropBotPx  int
	frameCount int
	maxDim     int
}

// New creates a new scrolling stitcher in Vertical or Horizontal mode.
func New(dir Direction, autoCropReverse bool) *Stitcher {
	return &Stitcher{
		dir:      dir,
		autoCrop: autoCropReverse,
		maxDim:   32000,
	}
}

// SetAutoCrop enables or disables PixPin's reverse-scroll automatic tail trimming.
func (s *Stitcher) SetAutoCrop(on bool) {
	s.autoCrop = on
}

// SetManualCrop sets explicit top and bottom crop amounts (in pixels) for the final image.
func (s *Stitcher) SetManualCrop(topPx, botPx int) {
	if topPx < 0 {
		topPx = 0
	}
	if botPx < 0 {
		botPx = 0
	}
	s.cropTopPx = topPx
	s.cropBotPx = botPx
}

// CropMargins returns current manual top and bottom crop offsets.
func (s *Stitcher) CropMargins() (int, int) {
	return s.cropTopPx, s.cropBotPx
}

// AddFrame analyzes a newly captured viewport frame and stitches it into the long canvas.
func (s *Stitcher) AddFrame(frame *image.RGBA) StitchResult {
	if frame == nil || frame.Bounds().Empty() {
		return StitchResult{}
	}
	w, h := frame.Bounds().Dx(), frame.Bounds().Dy()
	if s.canvas == nil {
		s.canvas = image.NewRGBA(image.Rect(0, 0, w, h))
		draw.Draw(s.canvas, s.canvas.Rect, frame, frame.Rect.Min, draw.Src)
		s.prevFrame = s.canvas
		s.frameCount = 1
		return StitchResult{Appended: true, TotalW: w, TotalH: h}
	}

	// Treat a subimage as a zero-based view. The caller may overwrite its
	// buffer after AddFrame returns, so only accepted frames are saved.
	if frame.Rect.Size() != s.prevFrame.Rect.Size() || samePixels(s.prevFrame, frame) {
		return StitchResult{TotalW: s.canvas.Rect.Dx(), TotalH: s.canvas.Rect.Dy()}
	}
	cur := *frame
	cur.Rect = image.Rect(0, 0, w, h)
	if s.dir == Horizontal {
		return s.addHorizontal(&cur)
	}
	return s.addVertical(&cur)
}

func samePixels(a, b *image.RGBA) bool {
	row, h := a.Rect.Dx()*4, a.Rect.Dy()
	if a.Stride == row && b.Stride == row {
		return bytes.Equal(a.Pix[:row*h], b.Pix[:row*h])
	}
	for y := range h {
		if !bytes.Equal(a.Pix[y*a.Stride:][:row], b.Pix[y*b.Stride:][:row]) {
			return false
		}
	}
	return true
}

func (s *Stitcher) remember(cur *image.RGBA) {
	if s.prevFrame == s.canvas {
		s.prevFrame = image.NewRGBA(cur.Rect)
	}
	draw.Draw(s.prevFrame, cur.Rect, cur, image.Point{}, draw.Src)
}

// Grow along the scroll axis. Horizontal capacity is the row stride, while
// vertical capacity is the number of rows. Shrink only on a large reversal.
func (s *Stitcher) resize(w, h int) {
	img := s.canvas
	capacity, needed := len(img.Pix)/img.Stride, h
	if s.dir == Horizontal {
		capacity, needed = img.Stride/4, w
	}
	if needed > capacity || needed < capacity/3 {
		reserve := needed
		if needed > capacity {
			reserve = min(s.maxDim, max(needed, capacity*2))
		}
		size := image.Rect(0, 0, w, reserve)
		if s.dir == Horizontal {
			size = image.Rect(0, 0, reserve, h)
		}
		next := image.NewRGBA(size)
		draw.Draw(next, image.Rect(0, 0, w, h), img, image.Point{}, draw.Src)
		s.canvas = next
	}
	s.canvas.Rect = image.Rect(0, 0, w, h)
}

func (s *Stitcher) addVertical(cur *image.RGBA) StitchResult {
	w, h := cur.Bounds().Dx(), cur.Bounds().Dy()
	prev := s.prevFrame

	// Ignore right-edge 22px scrollbar and 8px left border during correlation.
	x0 := min(8, w/8)
	x1 := min(w, max(x0+8, w-22))

	// Detect unchanged sticky header & footer bands between consecutive frames.
	topSticky := detectStickyTop(prev, cur, x0, x1)
	botSticky := detectStickyBottom(prev, cur, x0, x1)
	if topSticky > s.stickyTop && topSticky < h/3 {
		s.stickyTop = topSticky
	}
	if botSticky > s.stickyBot && botSticky < h/3 {
		s.stickyBot = botSticky
	}

	bodyTop := s.stickyTop
	bodyBot := h - s.stickyBot
	bodyH := bodyBot - bodyTop
	if bodyH < 32 {
		bodyTop, bodyBot, bodyH = 0, h, h
	}

	// Search forward scroll (dy > 0: content moved up in cur) and reverse scroll (dy < 0).
	bestDY, bestScore := findVerticalShift(prev, cur, x0, x1, bodyTop, bodyBot)
	if bestScore > 14.0 || bestDY == 0 {
		return StitchResult{TotalW: s.canvas.Bounds().Dx(), TotalH: s.canvas.Bounds().Dy()}
	}

	// Reverse scroll auto-crop: trim canvas height back by |bestDY|.
	if bestDY < 0 {
		if s.autoCrop {
			trim := -bestDY
			newH := max(h, s.canvas.Bounds().Dy()-trim)
			if newH < s.canvas.Bounds().Dy() {
				s.resize(w, newH)
				s.remember(cur)
				return StitchResult{AutoCropped: true, DeltaPx: bestDY, TotalW: w, TotalH: newH}
			}
		}
		s.remember(cur)
		return StitchResult{TotalW: s.canvas.Bounds().Dx(), TotalH: s.canvas.Bounds().Dy()}
	}

	// Forward scroll: append only the newly revealed strip [bodyBot - bestDY .. h] (replacing previous sticky footer).
	curH := s.canvas.Bounds().Dy()
	// Strip previous sticky footer from the canvas tail before appending new body + latest footer.
	keepH := max(h-s.stickyBot, curH-s.stickyBot)
	appendSrcY := max(bodyTop, bodyBot-bestDY)
	appendH := h - appendSrcY
	newH := keepH + appendH
	if newH > s.maxDim {
		return StitchResult{TotalW: w, TotalH: curH}
	}

	s.resize(w, newH)
	draw.Draw(s.canvas, image.Rect(0, keepH, w, newH), cur, image.Pt(0, appendSrcY), draw.Src)
	s.remember(cur)
	s.frameCount++
	return StitchResult{Appended: true, DeltaPx: bestDY, TotalW: w, TotalH: newH}
}

func (s *Stitcher) addHorizontal(cur *image.RGBA) StitchResult {
	w, h := cur.Bounds().Dx(), cur.Bounds().Dy()
	prev := s.prevFrame
	y0 := min(8, h/8)
	y1 := min(h, max(y0+8, h-20))
	bestDX, bestScore := findHorizontalShift(prev, cur, y0, y1)
	if bestScore > 14.0 || bestDX <= 0 {
		if bestDX < 0 && s.autoCrop {
			newW := max(w, s.canvas.Bounds().Dx()+bestDX)
			if newW < s.canvas.Bounds().Dx() {
				s.resize(newW, h)
				s.remember(cur)
				return StitchResult{AutoCropped: true, DeltaPx: bestDX, TotalW: newW, TotalH: h}
			}
		}
		return StitchResult{TotalW: s.canvas.Bounds().Dx(), TotalH: s.canvas.Bounds().Dy()}
	}
	curW := s.canvas.Bounds().Dx()
	newW := curW + bestDX
	if newW > s.maxDim {
		return StitchResult{TotalW: curW, TotalH: h}
	}
	s.resize(newW, h)
	draw.Draw(s.canvas, image.Rect(curW, 0, newW, h), cur, image.Pt(w-bestDX, 0), draw.Src)
	s.remember(cur)
	s.frameCount++
	return StitchResult{Appended: true, DeltaPx: bestDX, TotalW: newW, TotalH: h}
}

// View borrows the cropped pixels until the next stitch operation. Callers
// must not mutate or retain them. The UI samples only its tiny preview here.
func (s *Stitcher) View() *image.RGBA {
	if s.canvas == nil {
		return nil
	}
	w, h := s.Dimensions()
	top := min(s.cropTopPx, max(0, s.canvas.Rect.Dy()-32))
	stride := s.canvas.Stride
	start := top * stride
	end := start + (h-1)*stride + w*4
	return &image.RGBA{Pix: s.canvas.Pix[start:end:end], Stride: stride, Rect: image.Rect(0, 0, w, h)}
}

// Result detaches a tightly packed copy for pinning, editing or export.
func (s *Stitcher) Result() *image.RGBA {
	v := s.View()
	if v == nil {
		return nil
	}
	out := image.NewRGBA(v.Rect)
	draw.Draw(out, out.Rect, v, image.Point{}, draw.Src)
	return out
}

// Dimensions returns the current final stitched dimensions.
func (s *Stitcher) Dimensions() (int, int) {
	if s.canvas == nil {
		return 0, 0
	}
	b := s.canvas.Bounds()
	top := min(s.cropTopPx, max(0, b.Dy()-32))
	bot := min(s.cropBotPx, max(0, b.Dy()-top-32))
	return b.Dx(), max(1, b.Dy()-top-bot)
}

func detectStickyTop(a, b *image.RGBA, x0, x1 int) int {
	h := a.Bounds().Dy()
	limit := h / 3
	sticky := 0
	for y := 0; y < limit; y++ {
		if rowDiff(a, y, b, y, x0, x1, 4) < 1.5 {
			sticky = y + 1
		} else {
			break
		}
	}
	if sticky < 16 {
		return 0
	}
	return sticky
}

func detectStickyBottom(a, b *image.RGBA, x0, x1 int) int {
	h := a.Bounds().Dy()
	limit := h / 3
	sticky := 0
	for dy := 0; dy < limit; dy++ {
		y := h - 1 - dy
		if rowDiff(a, y, b, y, x0, x1, 4) < 1.5 {
			sticky = dy + 1
		} else {
			break
		}
	}
	if sticky < 16 {
		return 0
	}
	return sticky
}

func findVerticalShift(prev, cur *image.RGBA, x0, x1, bodyTop, bodyBot int) (int, float64) {
	bodyH := bodyBot - bodyTop
	maxShift := int(float64(bodyH) * 0.82)
	if maxShift < 8 || x1-x0 < 4 {
		return 0, 999
	}

	// Quick unchanged check
	if bandDiff(prev, cur, x0, x1, bodyTop, bodyBot, 0, 6, 4) < 1.2 {
		return 0, 0
	}

	// Build compact 4-band per-row RGB signatures for exact 1px candidate scoring.
	sigPrev := rowSignatures(prev, x0, x1, bodyTop, bodyBot)
	sigCur := rowSignatures(cur, x0, x1, bodyTop, bodyBot)

	type cand struct {
		dy    int
		score float64
	}
	var top [4]cand
	for i := range top {
		top[i].score = math.MaxFloat64
	}

	for dy := -maxShift / 2; dy <= maxShift; dy++ {
		if dy == 0 {
			continue
		}
		var sp, scIdx, ov int
		if dy > 0 {
			sp, scIdx, ov = dy, 0, bodyH-dy
		} else {
			sp, scIdx, ov = 0, -dy, bodyH+dy
		}
		if ov < 24 {
			continue
		}
		sum := 0
		cutoff := top[3].score * float64(ov*12)
		for i := 0; i < ov; i++ {
			a := sigPrev[sp+i]
			b := sigCur[scIdx+i]
			for k := 0; k < 12; k++ {
				sum += absInt(int(a[k]) - int(b[k]))
			}
			// All remaining distances are nonnegative. A rejected partial
			// score cannot displace any of the four full candidates.
			if i%16 == 15 && float64(sum) > cutoff+1 {
				break
			}
		}
		score := float64(sum) / float64(ov*12)
		if score < top[3].score {
			top[3] = cand{dy: dy, score: score}
			for j := 3; j > 0 && top[j].score < top[j-1].score; j-- {
				top[j], top[j-1] = top[j-1], top[j]
			}
		}
	}

	// Verify top 4 exact 1px candidates against full 2D pixels.
	bestDY := 0
	bestScore := math.MaxFloat64
	for _, c := range top {
		if c.dy == 0 {
			continue
		}
		sc := bandDiff(prev, cur, x0, x1, bodyTop, bodyBot, c.dy, 4, 2)
		if sc < bestScore {
			bestScore = sc
			bestDY = c.dy
		}
	}
	return bestDY, bestScore
}

func rowSignatures(img *image.RGBA, x0, x1, y0, y1 int) [][12]uint8 {
	h := y1 - y0
	sigs := make([][12]uint8, h)
	span := max(4, x1-x0)
	q := span / 4
	for y := 0; y < h; y++ {
		row := (y0 + y) * img.Stride
		for b := 0; b < 4; b++ {
			bx0 := x0 + b*q
			bx1 := bx0 + q
			if b == 3 {
				bx1 = x1
			}
			var sr, sg, sb, n int
			for x := bx0; x < bx1; x += 2 {
				o := row + x*4
				sr += int(img.Pix[o+0])
				sg += int(img.Pix[o+1])
				sb += int(img.Pix[o+2])
				n++
			}
			if n > 0 {
				sigs[y][b*3+0] = uint8(sr / n)
				sigs[y][b*3+1] = uint8(sg / n)
				sigs[y][b*3+2] = uint8(sb / n)
			}
		}
	}
	return sigs
}

func findHorizontalShift(prev, cur *image.RGBA, y0, y1 int) (int, float64) {
	w := prev.Bounds().Dx()
	maxShift := int(float64(w) * 0.8)
	if maxShift < 8 {
		return 0, 999
	}
	bestDX := 0
	bestScore := math.MaxFloat64
	for dx := -maxShift / 2; dx <= maxShift; dx += 4 {
		if dx == 0 {
			continue
		}
		sc := colBandDiff(prev, cur, y0, y1, dx, 6, 6)
		if sc < bestScore {
			bestScore = sc
			bestDX = dx
		}
	}
	for dx := max(-maxShift/2, bestDX-5); dx <= min(maxShift, bestDX+5); dx++ {
		if dx == 0 {
			continue
		}
		sc := colBandDiff(prev, cur, y0, y1, dx, 3, 3)
		if sc < bestScore {
			bestScore = sc
			bestDX = dx
		}
	}
	return bestDX, bestScore
}

func bandDiff(prev, cur *image.RGBA, x0, x1, bodyTop, bodyBot, dy, stepX, stepY int) float64 {
	var startPrev, startCur, overlap int
	if dy > 0 {
		startPrev = bodyTop + dy
		startCur = bodyTop
		overlap = bodyBot - startPrev
	} else {
		startPrev = bodyTop
		startCur = bodyTop - dy
		overlap = bodyBot - startCur
	}
	if overlap < 24 {
		return 999
	}
	var sum float64
	var n int
	for y := 0; y < overlap; y += stepY {
		pRow := (startPrev + y) * prev.Stride
		cRow := (startCur + y) * cur.Stride
		for x := x0; x < x1; x += stepX {
			po := pRow + x*4
			co := cRow + x*4
			dr := int(prev.Pix[po+0]) - int(cur.Pix[co+0])
			dg := int(prev.Pix[po+1]) - int(cur.Pix[co+1])
			db := int(prev.Pix[po+2]) - int(cur.Pix[co+2])
			if dr < 0 {
				dr = -dr
			}
			if dg < 0 {
				dg = -dg
			}
			if db < 0 {
				db = -db
			}
			sum += float64(dr+dg+db) / 3.0
			n++
		}
	}
	if n == 0 {
		return 999
	}
	return sum / float64(n)
}

func colBandDiff(prev, cur *image.RGBA, y0, y1, dx, stepX, stepY int) float64 {
	w := prev.Bounds().Dx()
	var startPrev, startCur, overlap int
	if dx > 0 {
		startPrev = dx
		startCur = 0
		overlap = w - dx
	} else {
		startPrev = 0
		startCur = -dx
		overlap = w + dx
	}
	if overlap < 24 {
		return 999
	}
	var sum float64
	var n int
	for y := y0; y < y1; y += stepY {
		pRow := y * prev.Stride
		cRow := y * cur.Stride
		for x := 0; x < overlap; x += stepX {
			po := pRow + (startPrev+x)*4
			co := cRow + (startCur+x)*4
			dr := absInt(int(prev.Pix[po+0]) - int(cur.Pix[co+0]))
			dg := absInt(int(prev.Pix[po+1]) - int(cur.Pix[co+1]))
			db := absInt(int(prev.Pix[po+2]) - int(cur.Pix[co+2]))
			sum += float64(dr+dg+db) / 3.0
			n++
		}
	}
	if n == 0 {
		return 999
	}
	return sum / float64(n)
}

func rowDiff(a *image.RGBA, ya int, b *image.RGBA, yb int, x0, x1, step int) float64 {
	aRow := ya * a.Stride
	bRow := yb * b.Stride
	var sum, n int
	for x := x0; x < x1; x += step {
		ao := aRow + x*4
		bo := bRow + x*4
		sum += absInt(int(a.Pix[ao+0])-int(b.Pix[bo+0])) +
			absInt(int(a.Pix[ao+1])-int(b.Pix[bo+1])) +
			absInt(int(a.Pix[ao+2])-int(b.Pix[bo+2]))
		n += 3
	}
	if n == 0 {
		return 999
	}
	return float64(sum) / float64(n)
}

func absInt(v int) int {
	if v < 0 {
		return -v
	}
	return v
}
