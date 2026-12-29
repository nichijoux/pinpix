package stitch

import (
	"bytes"
	"encoding/json"
	"image"
	"image/color"
	"os"
	"testing"
)

func TestRejectedFramesAndReversePolicy(t *testing.T) {
	s := New(Vertical, false)
	if s.View() != nil || s.Result() != nil || s.AddFrame(nil) != (StitchResult{}) ||
		s.AddFrame(image.NewRGBA(image.Rectangle{})) != (StitchResult{}) {
		t.Fatal("empty frame started a stitch")
	}
	// Same synthetic RGBA pattern as record.sample with seed zero.
	page := image.NewRGBA(image.Rect(0, 0, 200, 320))
	for y := range 320 {
		for x := range 200 {
			page.SetRGBA(x, y, color.RGBA{R: byte(x), G: byte(3 * y), B: byte(x * y), A: 255})
		}
	}
	data, err := os.ReadFile("../../testdata/behavior/scroll.json")
	if err != nil {
		t.Fatal(err)
	}
	var seq []struct {
		Y                       int
		Narrow, Blank, AutoCrop bool
		Expected                StitchResult
	}
	if err := json.Unmarshal(data, &seq); err != nil || len(seq) != 7 {
		t.Fatalf("scroll sequence: %v (%d frames)", err, len(seq))
	}
	for i, step := range seq {
		b := image.Rect(0, step.Y, 200, step.Y+160)
		if step.Narrow {
			b.Max.X--
		}
		frame := page.SubImage(b).(*image.RGBA)
		if step.Blank {
			frame = image.NewRGBA(b)
		}
		// Even with trimming off the stitcher remembers a reverse scroll.
		s.SetAutoCrop(step.AutoCrop)
		got := s.AddFrame(frame)
		if got != step.Expected {
			t.Fatalf("frame %d: got %+v, want %+v", i, got, step.Expected)
		}
		if !bytes.Equal(s.Result().Pix, page.Pix[:got.TotalH*page.Stride]) {
			t.Fatalf("frame %d changed the page contents", i)
		}
	}
}

func TestManualCropKeepsLast32Rows(t *testing.T) {
	for _, tc := range []struct{ h, top, bottom, first, rows int }{
		{100, -2, -9, 0, 100}, {100, 24, 24, 24, 52}, {100, 24, 240, 24, 32}, {100, 240, 24, 68, 32}, {17, 30, 42, 0, 17},
	} {
		s := New(Vertical, true)
		page := texturedPage(80, tc.h)
		s.AddFrame(page)
		s.SetManualCrop(tc.top, tc.bottom)
		top, bot := s.CropMargins()
		got := s.Result()
		want := page.Pix[tc.first*page.Stride : (tc.first+tc.rows)*page.Stride]
		if top != max(0, tc.top) || bot != max(0, tc.bottom) || got.Rect.Dy() != tc.rows || !bytes.Equal(got.Pix, want) {
			t.Fatalf("crop %+v reported (%d,%d), bounds %v", tc, top, bot, got.Rect)
		}
	}
}

func TestStitchLimitAndRecovery(t *testing.T) {
	// Reach the real 32,000 px limit with a narrow texture. An over-limit
	// frame is rejected in full and cannot become the next reference.
	for _, dir := range []Direction{Vertical, Horizontal} {
		size := func(n int) image.Point {
			if dir == Vertical {
				return image.Pt(64, n)
			}
			return image.Pt(n, 64)
		}
		dims := size(32160)
		page := texturedPage(dims.X, dims.Y)
		window := func(end int) *image.RGBA {
			return page.SubImage(image.Rectangle{Min: size(end).Sub(size(320)), Max: size(end)}).(*image.RGBA)
		}
		s := New(dir, true)
		for end := 320; end <= 32000; end += 160 {
			got := s.AddFrame(window(end))
			if !got.Appended || image.Pt(got.TotalW, got.TotalH) != size(end) {
				t.Fatalf("axis %d end %d: %+v", dir, end, got)
			}
		}
		got := s.AddFrame(window(32160))
		if got.Appended || got.AutoCropped || image.Pt(got.TotalW, got.TotalH) != size(32000) {
			t.Fatalf("overflow: %+v", got)
		}
		got = s.AddFrame(window(31920))
		if !got.AutoCropped || got.DeltaPx != -80 || image.Pt(got.TotalW, got.TotalH) != size(31920) {
			t.Fatalf("reverse at limit: %+v", got)
		}
		want := page.SubImage(image.Rectangle{Max: size(31920)}).(*image.RGBA)
		out := s.Result()
		for y := range out.Rect.Dy() {
			if !bytes.Equal(out.Pix[y*out.Stride:(y+1)*out.Stride], want.Pix[y*want.Stride:][:out.Stride]) {
				t.Fatalf("axis %d mismatch at row %d", dir, y)
			}
		}
	}
}
