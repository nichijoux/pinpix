package record

import (
	"bytes"
	"compress/lzw"
	"encoding/binary"
	"errors"
	"image"
	"image/color"
	"image/color/palette"
	"image/draw"
	"io"
)

// EncodeGIF encodes RGBA frames into a compact, crisp animated GIF with adaptive
// palette quantization and Floyd-Steinberg dithering.
func EncodeGIF(frames []*image.RGBA, fps int) ([]byte, error) {
	var buf bytes.Buffer
	if err := writeGIF(&buf, rawClip(frames, fps)); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

// writeGIF uses a single global palette and reuses the paletted frame and
// LZW workspace. gif.EncodeAll would retain every paletted image at once.
func writeGIF(out io.Writer, c *Clip) error {
	r := frameReader{clip: c}
	first, err := r.read(0)
	if err != nil {
		return err
	}
	w, h := first.Rect.Dx(), first.Rect.Dy()
	if w > 65535 || h > 65535 {
		return errors.New("record: GIF dimensions exceed 65535")
	}
	fps := c.FPS
	if fps <= 0 {
		fps = 12
	}
	delay := max(2, 100/fps)
	pal := buildAdaptivePalette(first)
	dst := image.NewPaletted(image.Rect(0, 0, w, h), pal)
	s := streamWriter{w: out}
	header := []byte("GIF89a")
	header = binary.LittleEndian.AppendUint16(header, uint16(w))
	header = binary.LittleEndian.AppendUint16(header, uint16(h))
	header = append(header, 0xf7, 0, 0) // 256-entry global color table
	for _, cl := range pal {
		red, green, blue, _ := cl.RGBA()
		header = append(header, byte(red>>8), byte(green>>8), byte(blue>>8))
	}
	s.write(header)
	if c.Len() > 1 {
		s.write([]byte("\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00"))
	}
	control := []byte{0x21, 0xf9, 4, 0, byte(delay), byte(delay >> 8), 0, 0, 0x2c, 0, 0, 0, 0, byte(w), byte(w >> 8), byte(h), byte(h >> 8), 0, 8}
	var compressed bytes.Buffer
	var encoder lzw.Writer
	for i := range c.Len() {
		if s.err != nil {
			return s.err
		}
		if !c.repeated(i) {
			img := first
			if i > 0 {
				img, err = r.read(i)
				if err != nil {
					return err
				}
			}
			draw.FloydSteinberg.Draw(dst, dst.Bounds(), img, img.Rect.Min)
			compressed.Reset()
			encoder.Reset(&compressed, lzw.LSB, 8)
			if _, err := encoder.Write(dst.Pix); err != nil {
				return err
			}
			if err := encoder.Close(); err != nil {
				return err
			}
		}
		s.write(control)
		for data := compressed.Bytes(); len(data) > 0; {
			n := min(255, len(data))
			s.write([]byte{byte(n)})
			s.write(data[:n])
			data = data[n:]
		}
		s.write([]byte{0})
	}
	s.write([]byte{0x3b})
	return s.err
}

// buildAdaptivePalette blends the standard Plan9 web palette with sampled colors
// from the captured UI so flat UI backgrounds and crisp text stay artifact-free.
func buildAdaptivePalette(sample *image.RGBA) color.Palette {
	if sample == nil {
		return palette.Plan9
	}
	// Histogram top 64 frequent colors (quantized to 5 bits per channel) + 192 uniform colors.
	counts := make(map[uint32]int, 512)
	w, h := sample.Bounds().Dx(), sample.Bounds().Dy()
	stepX := max(1, w/80)
	stepY := max(1, h/80)
	for y := 0; y < h; y += stepY {
		row := y * sample.Stride
		for x := 0; x < w; x += stepX {
			o := row + x*4
			r := uint32(sample.Pix[o+0] & 0xF8)
			g := uint32(sample.Pix[o+1] & 0xF8)
			b := uint32(sample.Pix[o+2] & 0xF8)
			counts[(r<<16)|(g<<8)|b]++
		}
	}

	type kv struct {
		k uint32
		v int
	}
	top := make([]kv, 0, len(counts))
	for k, v := range counts {
		top = append(top, kv{k, v})
	}
	// Partial selection of top 64 colors
	limit := min(64, len(top))
	for i := 0; i < limit; i++ {
		best := i
		for j := i + 1; j < len(top); j++ {
			if top[j].v > top[best].v {
				best = j
			}
		}
		top[i], top[best] = top[best], top[i]
	}

	out := make(color.Palette, 0, 256)
	for i := 0; i < limit; i++ {
		k := top[i].k
		out = append(out, color.RGBA{R: uint8(k >> 16), G: uint8(k >> 8), B: uint8(k), A: 255})
	}
	for _, c := range palette.Plan9 {
		if len(out) >= 256 {
			break
		}
		out = append(out, c)
	}
	return out
}
