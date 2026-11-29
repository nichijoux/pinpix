package app

import (
	"image"
	"math"
	"strings"
	"unicode"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/canvas"
	"pinpix/internal/winapi"
)

// OCR coordinates belong to the original image, before horizontal flip and
// rotation. Keep hit testing and selection highlights in the same space.
func (p *PinWindow) imagePointToView(pt canvas.Pt, w, h float32) canvas.Pt {
	bw, bh := float64(p.baseW), float64(p.baseH)
	x, y := pt.X, pt.Y
	if p.flipH {
		x = bw - x
	}
	switch p.rotation % 360 {
	case 90:
		x, y, bw, bh = bh-y, x, bh, bw
	case 180:
		x, y = bw-x, bh-y
	case 270:
		x, y, bw, bh = y, bw-x, bh, bw
	}
	return canvas.Pt{X: x * float64(w) / math.Max(1, bw), Y: y * float64(h) / math.Max(1, bh)}
}

func (p *PinWindow) viewPointToImage(x, y, w, h float32) canvas.Pt {
	bw, bh := float64(p.baseW), float64(p.baseH)
	dw, dh := bw, bh
	if p.rotation%180 != 0 {
		dw, dh = dh, dw
	}
	ix := float64(x) * dw / math.Max(1, float64(w))
	iy := float64(y) * dh / math.Max(1, float64(h))
	switch p.rotation % 360 {
	case 90:
		ix, iy = iy, bh-ix
	case 180:
		ix, iy = bw-ix, bh-iy
	case 270:
		ix, iy = bw-iy, ix
	}
	if p.flipH {
		ix = bw - ix
	}
	return canvas.Pt{X: ix, Y: iy}
}

func (p *PinWindow) imageRectToView(rect image.Rectangle, w, h float32) ui.Rect {
	a := p.imagePointToView(canvas.Pt{X: float64(rect.Min.X), Y: float64(rect.Min.Y)}, w, h)
	b := p.imagePointToView(canvas.Pt{X: float64(rect.Max.X), Y: float64(rect.Max.Y)}, w, h)
	return ui.Rect{
		X: float32(math.Min(a.X, b.X)),
		Y: float32(math.Min(a.Y, b.Y)),
		W: float32(math.Abs(a.X - b.X)),
		H: float32(math.Abs(a.Y - b.Y)),
	}
}

func (p *PinWindow) wordAtPoint(pt canvas.Pt) int {
	for i, word := range p.ocrWords {
		r := word.Rect
		if pt.X >= float64(r.Min.X) && pt.X < float64(r.Max.X) &&
			pt.Y >= float64(r.Min.Y) && pt.Y < float64(r.Max.Y) {
			return i
		}
	}
	return -1
}

// makeSelectableOCRWords turns OCR's word/line boxes into character-sized
// boxes for the pin window only. OCR consumers such as automatic redaction
// still receive the original word boxes, while pin selection can stop inside
// a recognized line rather than snapping to the whole OCR word.
func makeSelectableOCRWords(words []winapi.OCRWord) []winapi.OCRWord {
	var out []winapi.OCRWord
	for _, word := range words {
		runes := []rune(strings.TrimSpace(word.Text))
		if len(runes) == 0 || word.Rect.Empty() {
			continue
		}
		visible := 0
		for _, r := range runes {
			if !unicode.IsSpace(r) {
				visible++
			}
		}
		if visible == 0 {
			continue
		}
		// Slots include spaces so a source box such as "Hello world" keeps
		// the visual gap between the two words when it is split.
		n := len(runes)
		for i, r := range runes {
			if unicode.IsSpace(r) {
				continue
			}
			x0 := word.Rect.Min.X + word.Rect.Dx()*i/n
			x1 := word.Rect.Min.X + word.Rect.Dx()*(i+1)/n
			if x1 <= x0 {
				x1 = x0 + 1
			}
			out = append(out, winapi.OCRWord{
				Text: string(r),
				Rect: image.Rect(x0, word.Rect.Min.Y, x1, word.Rect.Max.Y),
				Line: word.Line,
			})
		}
	}
	return out
}

func selectionTextSeparator(previous, current winapi.OCRWord) string {
	if previous.Line != current.Line {
		return "\n"
	}
	gap := current.Rect.Min.X - previous.Rect.Max.X
	minHeight := previous.Rect.Dy()
	if current.Rect.Dy() > 0 && (minHeight <= 0 || current.Rect.Dy() < minHeight) {
		minHeight = current.Rect.Dy()
	}
	if gap > max(2, minHeight/3) {
		return " "
	}
	return ""
}
