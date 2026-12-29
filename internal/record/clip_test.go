package record

import (
	"bytes"
	"errors"
	"image"
	"image/color"
	"image/draw"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"
)

func sample(w, h, seed int) *image.RGBA {
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	for y := range h {
		for x := range w {
			img.SetRGBA(x, y, color.RGBA{R: byte(x + seed), G: byte(y * 3), B: byte(y*x + seed), A: 255})
		}
	}
	return img
}

func TestClipSpillSeekTrimAndClose(t *testing.T) {
	clip := &Clip{Width: 80, Height: 55, FPS: 10}
	defer clip.Close()
	writer := frameWriter{clip: clip, dir: t.TempDir(), remaining: frameCacheBytes}
	first := sample(80, 55, 0)
	for range 2 {
		if err := writer.append(first); err != nil {
			t.Fatal(err)
		}
	}
	if &clip.blocks[0].data[0] != &clip.blocks[1].data[0] {
		t.Fatal("duplicate blocks allocated twice")
	}
	writer.remaining = 0
	for i := 2; i < 6; i++ {
		if err := writer.append(sample(80, 55, i)); err != nil {
			t.Fatal(err)
		}
	}
	if clip.Len() != 6 || clip.Duration() != 600*time.Millisecond || clip.file == nil {
		t.Fatal("missing frames")
	}
	path := clip.file.Name()
	for _, idx := range []int{5, 0, 3, 2, 1, 4} {
		got, err := clip.Frame(idx)
		seed := idx
		if seed == 1 {
			seed = 0
		}
		if err != nil || !bytes.Equal(got.Pix, sample(80, 55, seed).Pix) {
			t.Fatalf("seek %d: %v", idx, err)
		}
	}
	if _, err := clip.Frame(6); err == nil {
		t.Fatal("invalid seek accepted")
	}
	ram := clip.Trim(-1, 1)
	defer ram.Close()
	if ram.file != nil || ram.Len() != 2 {
		t.Fatal("RAM-only trim held a disk handle")
	}
	a, b := clip.Trim(2, 4), clip.Trim(99, 100)
	clip.Close()
	var wg sync.WaitGroup
	for i, c := range []*Clip{a, b} {
		wg.Go(func() {
			defer c.Close()
			for k := range c.Len() {
				got, err := c.Frame(k)
				if err != nil || !bytes.Equal(got.Pix, sample(80, 55, 2+3*i+k).Pix) {
					t.Errorf("trim %d frame %d: %v", i, k, err)
				}
			}
		})
	}
	wg.Wait()
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatalf("scratch file not removed: %v", err)
	}
	if got, err := ram.Frame(1); err != nil || !bytes.Equal(got.Pix, first.Pix) {
		t.Fatal("closing file broke RAM trim")
	}
}

func TestClipRawTrimKeepsOnlySelectedReferences(t *testing.T) {
	c := rawClip([]*image.RGBA{sample(20, 20, 0), sample(20, 20, 1), sample(20, 20, 2)}, 15)
	part := c.Trim(1, 1)
	if len(part.Frames) != 1 || &part.Frames[0] == &c.Frames[1] {
		t.Fatal("trim retained parent slice")
	}
	c.Close()
	if _, err := part.Frame(0); err != nil {
		t.Fatal(err)
	}
	part.Close()
}

func TestFrameWriteFailurePreservesPrefixAndOutput(t *testing.T) {
	dir := t.TempDir()
	target := filepath.Join(dir, "already.gif")
	if err := os.WriteFile(target, []byte("existing"), 0600); err != nil {
		t.Fatal(err)
	}
	clip := &Clip{Width: 50, Height: 40, FPS: 15}
	defer clip.Close()
	writer := frameWriter{clip: clip, dir: target, remaining: frameCacheBytes}
	if err := writer.append(sample(50, 40, 1)); err != nil {
		t.Fatal(err)
	}
	writer.remaining = 0
	if err := writer.append(sample(50, 40, 2)); err == nil {
		t.Fatal("expected non-directory failure")
	}
	if got, err := clip.Frame(0); clip.Len() != 1 || err != nil || !bytes.Equal(got.Pix, sample(50, 40, 1).Pix) {
		t.Fatal("write failure lost prefix")
	}
	clip.blocks = append(clip.blocks, frameBlock{data: []byte{1, 2, 3}})
	for _, format := range []Format{FormatGIF, FormatAPNG, FormatWebP} {
		if err := clip.Export(target, format); err == nil {
			t.Fatalf("corrupt %s frame accepted", format)
		}
		raw, err := os.ReadFile(target)
		if err != nil || string(raw) != "existing" {
			t.Fatal("overwrote original output")
		}
	}
	if files, err := os.ReadDir(dir); err != nil || len(files) != 1 {
		t.Fatalf("incomplete output left behind: %v %v", files, err)
	}
}

type testGrabber struct {
	count  int
	closed bool
}

func (g *testGrabber) GrabInto(dst *image.RGBA) (*image.RGBA, error) {
	if dst == nil {
		dst = image.NewRGBA(image.Rect(0, 0, 16, 16))
	}
	g.count++
	draw.Draw(dst, dst.Rect, image.NewUniform(color.RGBA{R: byte(g.count), A: 255}), image.Point{}, draw.Src)
	return dst, nil
}
func (g *testGrabber) Close() { g.closed = true }

type gatedGrabber struct {
	testGrabber
	entered chan struct{}
	finish  chan struct{}
}

func (g *gatedGrabber) GrabInto(dst *image.RGBA) (*image.RGBA, error) {
	if g.count == 0 {
		close(g.entered)
		<-g.finish
	}
	return g.testGrabber.GrabInto(dst)
}

func TestManualStopDuringCapture(t *testing.T) {
	g := &gatedGrabber{entered: make(chan struct{}), finish: make(chan struct{})}
	opts := Options{Region: image.Rect(0, 0, 16, 16), FPS: 30}
	rec, err := start(opts, func() (grabber, error) { return g, nil })
	if err != nil {
		t.Fatal(err)
	}
	select {
	case <-g.entered:
	case <-time.After(5 * time.Second):
		close(g.finish)
		rec.Stop().Close()
		t.Fatal("no capture started")
	}
	result := make(chan *Clip, 2)
	for range 2 {
		go func() { result <- rec.Stop() }()
	}
	<-rec.stopCh
	close(g.finish)
	received := 0
	for range 2 {
		select {
		case clip := <-result:
			if clip != nil {
				defer clip.Close()
				received++
				if clip.Len() != 1 || !g.closed {
					t.Fatal("manual stop did not finish the in-flight capture")
				}
			}
		case <-time.After(5 * time.Second):
			t.Fatal("stop blocked")
		}
	}
	if received != 1 || rec.Err() != nil {
		t.Fatalf("clip returned %d times, error %v", received, rec.Err())
	}
}

func TestRecorderAutoStopAndPause(t *testing.T) {
	g := &testGrabber{}
	opts := Options{Region: image.Rect(0, 0, 16, 16), FPS: 30, MaxFrames: 3}
	rec, err := start(opts, func() (grabber, error) { return g, nil })
	if err != nil {
		t.Fatal(err)
	}
	defer func() { rec.Stop().Close() }()
	if !rec.TogglePause() {
		t.Fatal("pause failed")
	}
	// One frame may already be in flight.
	select {
	case <-rec.Done():
		t.Fatal("completed while paused")
	case <-time.After(150 * time.Millisecond):
	}
	if paused, n, _ := rec.Status(); !paused || n > 1 {
		t.Fatalf("paused frames=%d", n)
	}
	if rec.TogglePause() {
		t.Fatal("resume failed")
	}
	select {
	case <-rec.Done():
	case <-time.After(5 * time.Second):
		t.Fatal("did not auto-stop")
	}
	if !g.closed || g.count != 3 || rec.Err() != nil {
		t.Fatalf("unexpected final status: %+v, %v", g, rec.Err())
	}
	clip := rec.Stop()
	defer clip.Close()
	if clip.Len() != 3 || clip.Duration() != 100*time.Millisecond || rec.Stop() != nil {
		t.Fatal("wrong stop semantics")
	}
	for i := range 3 {
		img, err := clip.Frame(i)
		if err != nil || img.Pix[0] != byte(i+1) {
			t.Fatalf("reused buffer overwrote frame %d", i)
		}
	}
	if _, err := start(opts, func() (grabber, error) { return nil, errors.New("synthetic") }); err == nil {
		t.Fatal("grabber initialization failure was ignored")
	}
}
