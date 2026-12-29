//go:build windows

package winapi

import (
	"image"
	"image/color"
	"testing"
	"unsafe"
)

func TestGDIGrabberCopiesSyntheticDIBAndCloses(t *testing.T) {
	defer physicalPixels()()
	if _, err := CaptureRect(image.Rectangle{}); err == nil {
		t.Fatal("empty capture accepted")
	}
	if _, err := NewScreenGrabber(image.Rectangle{}); err == nil {
		t.Fatal("empty region accepted")
	}
	src, err := NewScreenGrabber(image.Rect(0, 0, 40, 28))
	if err != nil {
		t.Fatal(err)
	}
	defer src.Close()
	dst, err := NewScreenGrabber(image.Rect(3, 5, 20, 14))
	if err != nil {
		t.Fatal(err)
	}
	defer dst.Close()
	// Only blit from a synthetic, top-down memory DC. The original objects
	// keep ownership of their DCs. No pixels come from the user's display.
	reader := *dst
	reader.hdcScreen = src.hdcMem
	bits := unsafe.Slice((*byte)(src.bits), 40*28*4)
	for y := range 28 {
		for x := range 40 {
			o := (y*40 + x) * 4
			bits[o], bits[o+1], bits[o+2], bits[o+3] = byte(x), byte(y), byte(x+y), 0
		}
	}
	spare := image.NewRGBA(image.Rect(0, 0, 17, 9))
	got, err := reader.GrabInto(spare)
	if err != nil || got != spare {
		t.Fatalf("failed to reuse matching buffer: %v", err)
	}
	for y := range 9 {
		for x := range 17 {
			want := color.RGBA{R: byte(x + y + 8), G: byte(y + 5), B: byte(x + 3), A: 255}
			if c := got.RGBAAt(x, y); c != want {
				t.Fatalf("pixel %d,%d: %v, want %v", x, y, c, want)
			}
		}
	}
	off := image.NewRGBA(image.Rect(1, 1, 18, 10))
	if next, err := reader.GrabInto(off); err != nil || next == off || next.Rect != spare.Rect {
		t.Fatalf("did not replace offset buffer: %v", err)
	}
	for _, g := range []*ScreenGrabber{src, dst} {
		g.Close()
		g.Close()
		if g.hdcMem != 0 || g.hdcScreen != 0 || g.hBmp != 0 || g.bits != nil {
			t.Fatal("retained GDI resource")
		}
		if img, err := g.GrabInto(nil); err == nil || img != nil {
			t.Fatal("closed grabber returned pixels")
		}
	}
}
