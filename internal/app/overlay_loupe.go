package app

import (
	"fmt"
	"image/color"
	"math"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/canvas"
	"pinpix/internal/theme"
)

func (s *overlaySession) drawMagnifierLoupe(p *ui.Painter, om *overlayMonitor, tk theme.Tokens, sc float32) {
	px := int(math.Round(float64(s.cursorX * sc)))
	py := int(math.Round(float64(s.cursorY * sc)))
	img := om.capture.Image
	if px < 0 || py < 0 || px >= img.Bounds().Dx() || py >= img.Bounds().Dy() {
		return
	}
	off := py*img.Stride + px*4
	s.hoverColor = color.RGBA{R: img.Pix[off+0], G: img.Pix[off+1], B: img.Pix[off+2], A: 255}

	const gridN = 11
	const cell = float32(11)
	gridSize := float32(gridN) * cell
	const pad = float32(4)
	loupeW := gridSize + pad*2
	loupeH := gridSize + pad + 54

	lx := s.cursorX + 20
	ly := s.cursorY + 20
	if lx+loupeW > om.dipW-12 {
		lx = s.cursorX - loupeW - 20
	}
	if ly+loupeH > om.dipH-12 {
		ly = s.cursorY - loupeH - 20
	}

	card := ui.Rect{X: lx, Y: ly, W: loupeW, H: loupeH}
	p.Fill(card, tk.BadgeBg, 10)
	p.Stroke(card, tk.BadgeBorder, 10, 1)

	gridRect := ui.Rect{X: lx + pad, Y: ly + pad, W: gridSize, H: gridSize}
	half := gridN / 2
	p.Clip(gridRect, 7, func() {
		for gy := 0; gy < gridN; gy++ {
			for gx := 0; gx < gridN; gx++ {
				sx := px + gx - half
				sy := py + gy - half
				c := ui.Hex("#111214")
				if sx >= 0 && sy >= 0 && sx < img.Bounds().Dx() && sy < img.Bounds().Dy() {
					o := sy*img.Stride + sx*4
					c = ui.RGB(img.Pix[o+0], img.Pix[o+1], img.Pix[o+2])
				}
				p.Fill(ui.Rect{X: gridRect.X + float32(gx)*cell, Y: gridRect.Y + float32(gy)*cell, W: cell, H: cell}, c, 0)
			}
		}
		// Subtle pixel grid lines for precision alignment
		gridLine := ui.RGBA(255, 255, 255, 0.14)
		for i := 1; i < gridN; i++ {
			offset := float32(i) * cell
			p.Line(gridRect.X+offset, gridRect.Y, gridRect.X+offset, gridRect.Y+gridSize, 0.5, gridLine)
			p.Line(gridRect.X, gridRect.Y+offset, gridRect.X+gridSize, gridRect.Y+offset, 0.5, gridLine)
		}
	})
	p.Stroke(gridRect, tk.Border, 7, 1)

	// Center pixel reticle (dual-contrast stroke so it reads on any color)
	centerCell := ui.Rect{
		X: gridRect.X + float32(half)*cell,
		Y: gridRect.Y + float32(half)*cell,
		W: cell,
		H: cell,
	}
	p.Stroke(centerCell, ui.RGBA(255, 255, 255, 0.9), 2, 2)
	p.Stroke(centerCell, tk.Accent, 2, 1.2)

	// Color swatch + value + coordinates & shortcut hint
	infoY := gridRect.Y + gridSize + 7
	swatch := ui.Rect{X: lx + 8, Y: infoY + 1, W: 12, H: 12}
	p.Fill(swatch, ui.RGB(s.hoverColor.R, s.hoverColor.G, s.hoverColor.B), 3)
	p.Stroke(swatch, tk.BorderStrong, 3, 1)

	colorStr := canvas.FormatColor(s.hoverColor, s.colorMode)
	p.Text(lx+25, infoY, colorStr, 11, tk.BadgeText)
	p.Text(lx+8, infoY+17, fmt.Sprintf("%d, %d", px, py), 10, tk.BadgeText.Alpha(0.70))
	p.Text(lx+8, infoY+31, s.app.T("ov.loupe_copy"), 9.5, tk.BadgeText.Alpha(0.56))
}
