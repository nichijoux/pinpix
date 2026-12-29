package record

import (
	"bytes"
	"image"
	"image/color"
	"image/draw"
	"testing"
)

// Inspect the painted hints on synthetic frames without polling the
// user's keyboard or cursor.
func TestInputHintDrawingAndClipping(t *testing.T) {
	white := func(w, h int) *image.RGBA {
		img := image.NewRGBA(image.Rect(0, 0, w, h))
		draw.Draw(img, img.Rect, image.White, image.Point{}, draw.Src)
		return img
	}
	for _, tc := range []struct {
		radius, width float64
		ink           color.NRGBA
		want          color.RGBA
	}{
		{16, 2.5, color.NRGBA{0, 122, 255, 210}, color.RGBA{45, 145, 255, 255}},
		{16, 2.5, color.NRGBA{234, 88, 12, 210}, color.RGBA{237, 117, 54, 255}},
		{4, 2, color.NRGBA{15, 23, 42, 220}, color.RGBA{47, 54, 71, 255}},
	} {
		img := white(24, 24)
		drawRing(img, 0, 0, tc.radius, tc.width, tc.ink)
		r := int(tc.radius)
		if img.RGBAAt(r, 0) != tc.want || img.RGBAAt(0, r) != tc.want ||
			img.RGBAAt(0, 0) != (color.RGBA{255, 255, 255, 255}) || img.RGBAAt(23, 23).R != 255 {
			t.Errorf("ring radius %d, got %v", r, img.RGBAAt(r, 0))
		}
	}
	const label = "Ctrl+1"
	for _, size := range []image.Point{image.Pt(77, 48), image.Pt(78, 47), image.Pt(78, 48)} {
		img := white(size.X, size.Y)
		before := bytes.Clone(img.Pix)
		drawKeyPill(img, label)
		if size == image.Pt(78, 48) {
			if img.RGBAAt(8, 10) != (color.RGBA{51, 57, 73, 255}) || img.RGBAAt(7, 10).R != 255 ||
				img.RGBAAt(8, 34).R != 255 || !bytes.Contains(img.Pix, []byte{248, 250, 252, 255}) {
				t.Fatal("key hint position, background or glyphs changed")
			}
		} else if !bytes.Equal(img.Pix, before) {
			t.Errorf("key hint did not fit %v but changed pixels", size)
		}
	}
}
