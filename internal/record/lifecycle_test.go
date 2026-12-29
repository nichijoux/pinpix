package record

import (
	"bytes"
	"errors"
	"image"
	"io"
	"math/rand/v2"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestDefaultCacheSpillsWithoutDroppingFrames(t *testing.T) {
	// Use the noisy 1080p benchmark input with the production budget.
	// No adjustment of remaining to force an early switch to disk.
	if frameCacheBytes != 32<<20 || diskReserve != 512<<20 {
		t.Fatalf("cache=%d reserve=%d", frameCacheBytes, diskReserve)
	}
	clip := &Clip{Width: 1920, Height: 1080, FPS: 15}
	defer clip.Close()
	w := frameWriter{clip: clip, dir: t.TempDir(), remaining: frameCacheBytes}
	img := image.NewRGBA(image.Rect(0, 0, clip.Width, clip.Height))
	_, _ = rand.NewChaCha8([32]byte{1}).Read(img.Pix)
	for off := 3; off < len(img.Pix); off += 4 {
		img.Pix[off] = 255
	}
	var used int
	for i := range 5 {
		img.Pix[0] = byte(i)
		if err := w.append(img); err != nil {
			t.Fatal(err)
		}
		block := clip.blocks[i]
		used += len(block.data)
		if used+w.remaining != frameCacheBytes || w.remaining < 0 || (i < 4) != (block.data != nil) {
			t.Fatalf("frame %d: cache=%d remaining=%d", i, used, w.remaining)
		}
	}
	offset := w.offset
	if err := w.append(img); err != nil {
		t.Fatal(err)
	}
	if offset <= 0 || offset != w.offset || clip.Len() != 6 || clip.Duration() != 400*time.Millisecond {
		t.Fatalf("last duplicate: disk %d to %d, duration %v", offset, w.offset, clip.Duration())
	}
	for _, i := range []int{5, 0, 4, 3, 1, 2} {
		frame, err := clip.Frame(i)
		img.Pix[0] = byte(min(i, 4))
		if err != nil || !bytes.Equal(frame.Pix, img.Pix) {
			t.Fatalf("frame %d did not survive reuse and spill: %v", i, err)
		}
	}
}

func TestPreviewAndExportOutliveOriginal(t *testing.T) {
	clip := &Clip{Width: 64, Height: 35, FPS: 10}
	defer clip.Close()
	w := frameWriter{clip: clip, dir: t.TempDir()}
	frames := []*image.RGBA{sample(64, 35, 1), sample(64, 35, 2), sample(64, 35, 2), sample(64, 35, 3)}
	for _, img := range frames {
		if err := w.append(img); err != nil {
			t.Fatal(err)
		}
	}
	file := clip.file
	preview := clip.Trim(0, 99)
	defer preview.Close()
	export := clip.Trim(2, 3)
	defer export.Close()
	one := preview.Trim(3, -1)
	defer one.Close()
	read := preview.NewPreviewReader()
	clip.Close()
	clip.Close()
	if clip.Len() != 0 || preview.Len() != 4 || one.Len() != 1 || export.Duration() != 200*time.Millisecond {
		t.Fatal("inclusive or reversed trim changed after parent close")
	}
	if _, err := clip.Frame(0); err == nil {
		t.Fatal("closed parent still serves frames")
	}
	if _, err := read(-1, nil); err == nil {
		t.Fatal("negative seek accepted")
	}
	first, err := read(3, nil)
	if err != nil || !bytes.Equal(first.Pix, frames[3].Pix) {
		t.Fatalf("seek 3: %v", err)
	}
	wrong := image.NewRGBA(image.Rect(0, 0, 65, 35)).SubImage(image.Rect(0, 0, 64, 35)).(*image.RGBA)
	got, err := read(1, wrong)
	if err != nil || got == wrong || !bytes.Equal(got.Pix, frames[1].Pix) || !bytes.Equal(first.Pix, frames[3].Pix) {
		t.Fatalf("preview overwrote live data or reused an invalid stride: %v", err)
	}
	if reused, err := read(0, first); err != nil || reused != first || !bytes.Equal(first.Pix, frames[0].Pix) {
		t.Fatalf("preview did not reuse the returned frame: %v", err)
	}
	preview.Close()
	if _, err := read(0, nil); err == nil {
		t.Fatal("closed preview accepted seek")
	}
	if frame, err := one.Frame(0); err != nil || !bytes.Equal(frame.Pix, frames[3].Pix) {
		t.Fatalf("nested trim: %v", err)
	}
	one.Close()
	if _, err := file.Stat(); err != nil {
		t.Fatalf("file closed before export: %v", err)
	}
	path := filepath.Join(t.TempDir(), "裁剪.apng")
	if err := export.Export(path, FormatAPNG); err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	checkAPNG(t, raw, frames[2:])
	export.Close()
	if file.Fd() != ^uintptr(0) {
		t.Fatal("last export retained the scratch handle")
	}
	if _, err := os.Stat(file.Name()); !os.IsNotExist(err) {
		t.Fatalf("last export left a file: %v", err)
	}
}

type interruptedSource struct {
	attempts, closed int
	badLayout        bool
}

func (g *interruptedSource) GrabInto(_ *image.RGBA) (*image.RGBA, error) {
	g.attempts++
	switch {
	case g.attempts == 1:
		return nil, errors.New("temporary grab failure")
	case g.attempts == 3 && g.badLayout:
		return sample(17, 16, 9), nil
	default:
		return sample(16, 16, g.attempts), nil
	}
}
func (g *interruptedSource) Close() { g.closed++ }

func TestRecorderSkipsMissesAndPreservesPrefix(t *testing.T) {
	for _, bad := range []bool{false, true} {
		g := &interruptedSource{badLayout: bad}
		r, err := start(Options{Region: image.Rect(-40, 30, -24, 46), FPS: 60, MaxFrames: 2}, func() (grabber, error) { return g, nil })
		if err != nil {
			t.Fatal(err)
		}
		defer func() { r.Stop().Close() }()
		select {
		case <-r.Done():
		case <-time.After(5 * time.Second):
			t.Fatal("capture never finished")
		}
		clip := r.Stop()
		defer clip.Close()
		n := 2
		if bad {
			n = 1
		}
		_, count, elapsed := r.Status()
		if g.attempts != 3 || g.closed != 1 || clip.Len() != n || clip.FPS != 30 || count != n ||
			elapsed != time.Duration(n)*time.Second/30 || clip.Duration() != elapsed || r.Stop() != nil {
			t.Fatalf("bad=%v: source=%+v frames=%d count=%d duration=%v", bad, g, clip.Len(), count, elapsed)
		}
		if (r.Err() != nil) != bad || (bad && !strings.Contains(r.Err().Error(), "unexpected captured frame layout")) {
			t.Fatalf("bad=%v: %v", bad, r.Err())
		}
		for i := range n {
			got, err := clip.Frame(i)
			if err != nil || !bytes.Equal(got.Pix, sample(16, 16, i+2).Pix) {
				t.Fatalf("frame %d: %v", i, err)
			}
		}
	}
}

func TestRecorderLimitsBeforeCapture(t *testing.T) {
	for _, r := range []image.Rectangle{{}, image.Rect(0, 0, 0, 200), image.Rect(0, 0, 1<<20, 1<<20)} {
		opened := false
		rec, err := start(Options{Region: r}, func() (grabber, error) { opened = true; return nil, errors.New("must not open") })
		if rec != nil || err == nil || opened {
			t.Fatalf("invalid region opened a grabber: %v %v", r, err)
		}
	}
	for _, fps := range []int{0, 7, 80} {
		g := &testGrabber{}
		r, err := start(Options{Region: image.Rect(0, 0, 16, 16), FPS: fps}, func() (grabber, error) { return g, nil })
		if err != nil {
			t.Fatal(err)
		}
		clip := r.Stop()
		defer clip.Close()
		want := map[int]int{0: 15, 7: 7, 80: 30}[fps]
		if clip.FPS != want || r.opts.MaxFrames != want*120 || !g.closed {
			t.Fatalf("fps %d produced %+v", fps, r.opts)
		}
	}
}

// Return a nil error on a deliberately short write. Later writes must not
// obscure io.ErrShortWrite or allow a partial animation to look complete.
type shortSink struct{ calls int }

func (w *shortSink) Write(p []byte) (int, error) { w.calls++; return len(p) - 1, nil }

func TestAnimationShortWriteAndFailedReplace(t *testing.T) {
	clip := rawClip([]*image.RGBA{sample(30, 20, 1), sample(30, 20, 2)}, 15)
	defer clip.Close()
	for _, format := range []Format{FormatGIF, FormatAPNG, FormatWebP} {
		t.Run(string(format), func(t *testing.T) {
			sink := &shortSink{}
			var err error
			switch format {
			case FormatGIF:
				err = writeGIF(sink, clip)
			case FormatAPNG:
				err = writeAPNG(sink, clip)
			case FormatWebP:
				_, err = writeWebP(sink, clip)
			}
			if !errors.Is(err, io.ErrShortWrite) || sink.calls != 1 {
				t.Fatalf("writes=%d error=%v", sink.calls, err)
			}
			dir := t.TempDir()
			target := filepath.Join(dir, "existing."+string(format))
			if err := os.Mkdir(target, 0700); err != nil {
				t.Fatal(err)
			}
			sentinel := filepath.Join(target, "keep")
			if err := os.WriteFile(sentinel, []byte("kept"), 0600); err != nil {
				t.Fatal(err)
			}
			if err := clip.Export(target, format); err == nil {
				t.Fatal("replaced directory with animation")
			}
			if raw, err := os.ReadFile(sentinel); err != nil || string(raw) != "kept" {
				t.Fatalf("destination changed: %v", err)
			}
			if entries, err := os.ReadDir(dir); err != nil || len(entries) != 1 {
				t.Fatalf("temporary output left: %v %v", entries, err)
			}
		})
	}
}

func TestEmptyAndInvalidFrameExports(t *testing.T) {
	dir := t.TempDir()
	valid := sample(30, 20, 1)
	for _, frames := range [][]*image.RGBA{nil, {nil}, {valid, nil}, {valid, sample(30, 21, 2)}} {
		c := rawClip(frames, 10)
		for _, format := range []Format{FormatGIF, FormatAPNG, FormatWebP} {
			if err := c.Export(filepath.Join(dir, "bad."+string(format)), format); err == nil {
				t.Errorf("accepted invalid %s clip with %d frames", format, len(frames))
			}
		}
		c.Close()
	}
	if entries, err := os.ReadDir(dir); err != nil || len(entries) != 0 {
		t.Fatalf("unexpected files %v %v", entries, err)
	}
	if b, err := EncodeGIF(nil, 10); err == nil || b != nil {
		t.Fatal("empty GIF accepted")
	}
	for _, encode := range []func([]*image.RGBA, int) ([]byte, error){EncodeAPNG, EncodeAnimatedWebP} {
		if b, err := encode(nil, 10); err != nil || b != nil {
			t.Fatal("empty encoder must return nil, nil")
		}
	}
}
