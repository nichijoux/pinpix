package stitch

import (
	"bytes"
	"image"
	"image/draw"
	"math/rand/v2"
	"testing"
)

func texturedPage(w, h int) *image.RGBA {
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	_, _ = rand.NewChaCha8([32]byte{42}).Read(img.Pix)
	for i := 3; i < len(img.Pix); i += 4 {
		img.Pix[i] = 255
	}
	return img
}

func TestCanvasResizeAndCroppedPreview(t *testing.T) {
	for _, dir := range []Direction{Vertical, Horizontal} {
		s := New(dir, true)
		page := texturedPage(980, 980)
		viewport := image.Rect(0, 0, 200, 160)
		orig := image.Pt(9, 7)
		// An offset subimage has a nonzero origin and a larger row stride.
		var retained *image.RGBA
		var saved []byte
		for i, shift := range []int{0, 60, 120, 180, 240, 300, 360, 420, 480, 540, 600, 540, 480, 420, 360, 300, 240, 180, 120, 60, 0, 60, 120} {
			d := image.Pt(0, shift)
			if dir == Horizontal {
				d = image.Pt(shift, 0)
			}
			frame := page.SubImage(viewport.Add(orig).Add(d)).(*image.RGBA)
			got := s.AddFrame(frame)
			if got.TotalW != viewport.Dx()+d.X || got.TotalH != viewport.Dy()+d.Y {
				t.Fatalf("direction %d step %d: %+v", dir, i, got)
			}
			if same := s.AddFrame(frame); same.Appended || same.AutoCropped {
				t.Fatal("appended a duplicate")
			}
			s.SetManualCrop(12, 8)
			result := s.Result()
			view := s.View()
			expected := image.NewRGBA(image.Rect(0, 0, got.TotalW, got.TotalH-20))
			draw.Draw(expected, expected.Rect, page, orig.Add(image.Pt(0, 12)), draw.Src)
			if !bytes.Equal(result.Pix, expected.Pix) || view.Rect != result.Rect || !samePixels(result, view) {
				t.Fatalf("direction %d step %d changed content", dir, i)
			}
			if i == 2 {
				retained = result
				saved = bytes.Clone(result.Pix)
			}
		}
		if !bytes.Equal(saved, retained.Pix) {
			t.Fatal("Result aliases the growing canvas")
		}
	}
}

func TestStickyBandsAndReusedGrabBuffer(t *testing.T) {
	s := New(Vertical, true)
	page := texturedPage(240, 600)
	frame := image.NewRGBA(image.Rect(0, 0, 240, 160))
	for step := range 6 {
		top := step * 60
		draw.Draw(frame, frame.Rect, page, image.Pt(0, top), draw.Src)
		clear(frame.Pix[:20*frame.Stride])
		clear(frame.Pix[140*frame.Stride:])
		if got := s.AddFrame(frame); got.TotalH != 160+top {
			t.Fatalf("step %d got %+v", step, got)
		}
		clear(frame.Pix)
		want := image.NewRGBA(image.Rect(0, 0, 240, 160+top))
		draw.Draw(want, image.Rect(0, 20, 240, 140+top), page, image.Pt(0, 20), draw.Src)
		if got := s.Result(); !bytes.Equal(got.Pix, want.Pix) {
			t.Fatalf("sticky content mismatch at %d", step)
		}
	}
}

func TestUnchangedFrameDoesNotAllocate(t *testing.T) {
	frame := texturedPage(320, 180)
	s := New(Vertical, true)
	s.AddFrame(frame)
	if n := testing.AllocsPerRun(20, func() { s.AddFrame(frame) }); n != 0 {
		t.Fatalf("unchanged frame allocs: %v", n)
	}
}

func BenchmarkStitchPreview20(b *testing.B) {
	const w, h, step = 1280, 720, 240
	page := texturedPage(w, h+step*20)
	b.ReportAllocs()
	for b.Loop() {
		s := New(Vertical, true)
		for i := 0; i <= 20; i++ {
			f := page.SubImage(image.Rect(0, i*step, w, i*step+h)).(*image.RGBA)
			if got := s.AddFrame(f); !got.Appended || got.TotalH != h+step*i {
				b.Fatal(got)
			}
			_ = s.View()
		}
	}
}
