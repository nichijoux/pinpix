package record

import (
	"bytes"
	"encoding/binary"
	"image"
	"image/color"
	"image/draw"
	"image/gif"
	"image/png"
	"os"
	"path/filepath"
	"testing"

	"golang.org/x/image/webp"
)

func TestWebPStaticRoundTrip(t *testing.T) {
	for _, sz := range []image.Point{{X: 1, Y: 1}, {X: 4, Y: 3}, {X: 120, Y: 80}, {X: 640, Y: 360}} {
		img := sample(sz.X, sz.Y, 11)
		for _, alpha := range []bool{false, true} {
			if alpha {
				img.SetRGBA(0, 0, color.RGBA{R: 128, G: 0, B: 128, A: 128})
			}
			raw, err := EncodeWebPStatic(img)
			if err != nil {
				t.Fatal(err)
			}
			decoded, err := webp.Decode(bytes.NewReader(raw))
			if err != nil {
				t.Fatalf("size %v alpha %v: %v", sz, alpha, err)
			}
			got := image.NewRGBA(decoded.Bounds())
			draw.Draw(got, got.Rect, decoded, decoded.Bounds().Min, draw.Src)
			if !bytes.Equal(got.Pix, img.Pix) {
				t.Fatalf("changed pixels %v, alpha %v", sz, alpha)
			}
		}
	}
	if _, err := EncodeWebPStatic(image.NewRGBA(image.Rect(0, 0, 16385, 1))); err == nil {
		t.Fatal("oversized VP8L frame must not silently wrap its dimensions")
	}
}

func animationFrames() []*image.RGBA {
	img := sample(160, 96, 5)
	img2 := sample(160, 96, 5)
	img2.SetRGBA(73, 31, color.RGBA{R: 250, G: 90, A: 255})
	img2.SetRGBA(155, 81, color.RGBA{B: 222, A: 255})
	return []*image.RGBA{img, img2, img2, img, sample(160, 96, 80)}
}

func TestStreamingAnimationRoundTrip(t *testing.T) {
	want := animationFrames()
	dir := t.TempDir()
	clip := &Clip{Width: 160, Height: 96, FPS: 10}
	writer := frameWriter{clip: clip, dir: dir, remaining: 0}
	defer clip.Close()
	for _, img := range want {
		if err := writer.append(img); err != nil {
			t.Fatal(err)
		}
	}
	for _, format := range []Format{FormatGIF, FormatAPNG, FormatWebP} {
		t.Run(string(format), func(t *testing.T) {
			p := filepath.Join(dir, "test."+string(format))
			if err := clip.Export(p, format); err != nil {
				t.Fatal(err)
			}
			raw, err := os.ReadFile(p)
			if err != nil {
				t.Fatal(err)
			}
			switch format {
			case FormatGIF:
				g, err := gif.DecodeAll(bytes.NewReader(raw))
				if err != nil {
					t.Fatal(err)
				}
				if len(g.Image) != len(want) || g.LoopCount != 0 {
					t.Fatal("GIF count or loop")
				}
				for i, frame := range g.Image {
					quantized := image.NewPaletted(frame.Rect, frame.Palette)
					draw.FloydSteinberg.Draw(quantized, frame.Rect, want[i], image.Point{})
					if !bytes.Equal(frame.Pix, quantized.Pix) || g.Delay[i] != 10 {
						t.Fatalf("GIF frame %d", i)
					}
				}
			case FormatAPNG:
				checkAPNG(t, raw, want)
			case FormatWebP:
				checkAnimatedWebP(t, raw, want)
			}
		})
	}
}

func TestTrimBeginningOnRepeatedFrame(t *testing.T) {
	want := animationFrames()
	for _, budget := range []int{0, frameCacheBytes} {
		clip := &Clip{FPS: 10, Width: 160, Height: 96}
		defer clip.Close()
		writer := frameWriter{clip: clip, dir: t.TempDir(), remaining: budget}
		for i, img := range want {
			used := writer.offset
			if err := writer.append(img); err != nil {
				t.Fatal(err)
			}
			if clip.repeated(i) != (i == 2) || i == 2 && writer.offset != used {
				t.Fatalf("wrong duplicate or extra disk write at %d", i)
			}
		}
		trim := clip.Trim(2, 4)
		defer trim.Close()
		clip.Close()
		var webpBuf, apng bytes.Buffer
		size, err := writeWebP(&webpBuf, trim)
		if err != nil {
			t.Fatal(err)
		}
		binary.LittleEndian.PutUint32(webpBuf.Bytes()[4:], size)
		checkAnimatedWebP(t, webpBuf.Bytes(), want[2:])
		if err := writeAPNG(&apng, trim); err != nil {
			t.Fatal(err)
		}
		checkAPNG(t, apng.Bytes(), want[2:])
	}
}

func TestAnimationMixedAlpha(t *testing.T) {
	opaque, transparent := sample(9, 7, 3), sample(9, 7, 3)
	transparent.SetRGBA(1, 3, color.RGBA{G: 128, A: 128})
	transparent.SetRGBA(8, 6, color.RGBA{})
	for _, frames := range [][]*image.RGBA{{opaque, transparent, opaque}, {transparent, opaque, transparent}} {
		b, err := EncodeAPNG(frames, 10)
		if err != nil {
			t.Fatal(err)
		}
		checkAPNG(t, b, frames)
		b, err = EncodeAnimatedWebP(frames, 10)
		if err != nil {
			t.Fatal(err)
		}
		checkAnimatedWebP(t, b, frames)
	}
}

func checkAnimatedWebP(t *testing.T, raw []byte, want []*image.RGBA) {
	t.Helper()
	u32 := binary.LittleEndian.Uint32
	u24 := func(b []byte) int { return int(b[0]) | int(b[1])<<8 | int(b[2])<<16 }
	if string(raw[:4]) != "RIFF" || int(u32(raw[4:])) != len(raw)-8 || string(raw[8:12]) != "WEBP" {
		t.Fatal("bad RIFF header")
	}
	canvas := image.NewRGBA(want[0].Rect)
	i := 0
	for pos := 12; pos+8 <= len(raw); {
		key := string(raw[pos : pos+4])
		n := int(u32(raw[pos+4:]))
		payload := raw[pos+8 : pos+8+n]
		pos += 8 + n + n%2
		if key != "ANMF" {
			continue
		}
		if u24(payload[12:]) != 100 || payload[15] != 2 {
			t.Fatal("frame timing or blend")
		}
		x, y := 2*u24(payload), 2*u24(payload[3:])
		w, h := 1+u24(payload[6:]), 1+u24(payload[9:])
		// Decode the nested VP8L frame and apply its replacement semantics.
		frame := binary.LittleEndian.AppendUint32([]byte("RIFF"), uint32(4+n-16))
		frame = append(frame, "WEBP"...)
		frame = append(frame, payload[16:]...)
		img, err := webp.Decode(bytes.NewReader(frame))
		if err != nil {
			t.Fatal(err)
		}
		if img.Bounds().Size() != image.Pt(w, h) {
			t.Fatal("bad VP8L bounds")
		}
		draw.Draw(canvas, image.Rect(x, y, x+w, y+h), img, image.Point{}, draw.Src)
		if i >= len(want) || !bytes.Equal(canvas.Pix, want[i].Pix) {
			t.Fatalf("WebP frame %d", i)
		}
		i++
	}
	if i != len(want) {
		t.Fatalf("got %d WebP frames", i)
	}
}

func checkAPNG(t *testing.T, raw []byte, want []*image.RGBA) {
	t.Helper()
	var frame bytes.Buffer
	s := streamWriter{w: &frame}
	var ihdr []byte
	var seq uint32
	i := 0
	for _, ch := range splitPNGChunks(raw) {
		if ch.typ == "fcTL" || ch.typ == "fdAT" {
			if binary.BigEndian.Uint32(ch.data) != seq {
				t.Fatal("APNG sequence")
			}
			seq++
		}
		if (ch.typ == "fcTL" || ch.typ == "IEND") && frame.Len() > 0 {
			writePNGChunk(&s, "IEND", nil, nil)
			img, err := png.Decode(&frame)
			if err != nil {
				t.Fatal(err)
			}
			dst := image.NewRGBA(img.Bounds())
			draw.Draw(dst, dst.Rect, img, img.Bounds().Min, draw.Src)
			if i >= len(want) || !bytes.Equal(dst.Pix, want[i].Pix) {
				t.Fatalf("APNG frame %d", i)
			}
			i++
			frame.Reset()
		}
		switch ch.typ {
		case "IHDR":
			ihdr = ch.data
		case "acTL":
			if int(binary.BigEndian.Uint32(ch.data)) != len(want) {
				t.Fatal("APNG length")
			}
		case "fcTL":
			if binary.BigEndian.Uint16(ch.data[20:]) != 1 || binary.BigEndian.Uint16(ch.data[22:]) != 10 {
				t.Fatal("APNG timing")
			}
			frame.Write(raw[:8])
			writePNGChunk(&s, "IHDR", ihdr, nil)
		case "IDAT":
			writePNGChunk(&s, "IDAT", ch.data, nil)
		case "fdAT":
			writePNGChunk(&s, "IDAT", ch.data[4:], nil)
		}
	}
	if i != len(want) {
		t.Fatalf("got %d APNG frames", i)
	}
}

func BenchmarkAnimatedWebPIdentical(b *testing.B) {
	img := sample(640, 360, 0)
	frames := make([]*image.RGBA, 10)
	for i := range frames {
		frames[i] = img
	}
	b.ReportAllocs()
	var size int
	for b.Loop() {
		result, err := EncodeAnimatedWebP(frames, 15)
		if err != nil {
			b.Fatal(err)
		}
		size = len(result)
	}
	b.ReportMetric(float64(size), "output-bytes")
}
