package canvas

import (
	"bytes"
	"hash/crc32"
	"image"
	"testing"
)

func effectSample(w, h int) *image.RGBA {
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	for i := range img.Pix {
		img.Pix[i] = byte((i * 1451) ^ (i >> 8))
	}
	return img
}

func TestSlidingBlurMatchesDirectSum(t *testing.T) {
	for _, r := range []image.Rectangle{
		image.Rect(0, 0, 1, 1), image.Rect(1, 2, 2, 54), image.Rect(3, 5, 67, 6),
		image.Rect(0, 0, 99, 82), image.Rect(24, 21, 75, 68), image.Rect(-4, 65, 20, 99),
	} {
		for _, radius := range []int{2, 4, 10, 24} {
			img := effectSample(99, 82)
			want := CloneRGBA(img)
			area := r.Intersect(img.Bounds())
			// Reference both passes separately to preserve the per-pass truncation.
			for _, d := range []image.Point{{X: 1}, {Y: 1}} {
				src := CloneRGBA(want)
				for y := area.Min.Y; y < area.Max.Y; y++ {
					for x := area.Min.X; x < area.Max.X; x++ {
						for ch := range 3 {
							sum := 0
							for k := -radius; k <= radius; k++ {
								xx := min(area.Max.X-1, max(area.Min.X, x+k*d.X))
								yy := min(area.Max.Y-1, max(area.Min.Y, y+k*d.Y))
								sum += int(src.Pix[src.PixOffset(xx, yy)+ch])
							}
							want.Pix[want.PixOffset(x, y)+ch] = byte(sum / (radius*2 + 1))
						}
					}
				}
			}
			applyBoxBlur(img, r, radius)
			if !bytes.Equal(want.Pix, img.Pix) {
				t.Fatalf("different pixels for %v radius %d", r, radius)
			}
		}
	}
}

func TestSparseErasePreservesDiffusion(t *testing.T) {
	// Reference checksums from the original dense float64 implementation.
	for _, tc := range []struct {
		points []Pt
		want   uint32
	}{
		{[]Pt{{1, 1}, {123, 78}}, 0xc856d1d0},
		{[]Pt{{40, 20}, {45, 25}, {46, 90}, {8, 89}}, 0x37175092},
		{[]Pt{{-12, 80}, {105, 10}, {140, 40}}, 0x1c560fd7},
	} {
		img := effectSample(128, 96)
		applySmartErase(img, Annotation{Tool: ToolSmartErase, StrokeWidth: 4, Points: tc.points})
		if got := crc32.ChecksumIEEE(img.Pix); got != tc.want {
			t.Fatalf("stroke %v got %08x want %08x", tc.points, got, tc.want)
		}
	}
}

func BenchmarkBlur(b *testing.B) {
	img := effectSample(1920, 1080)
	b.ReportAllocs()
	for b.Loop() {
		applyBoxBlur(img, image.Rect(80, 100, 1040, 640), 10)
	}
}

func BenchmarkSmartEraseDiagonal(b *testing.B) {
	img := effectSample(1920, 1080)
	a := Annotation{Tool: ToolSmartErase, StrokeWidth: 5, Points: []Pt{{1, 1}, {1919, 1079}}}
	b.ReportAllocs()
	for b.Loop() {
		_ = RenderFinal(img, []Annotation{a}, ExportStyle{})
	}
}
