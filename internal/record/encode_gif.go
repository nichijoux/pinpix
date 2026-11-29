package record

import (
	"bytes"
	"image"
	"image/color"
	"image/color/palette"
	"image/draw"
	"image/gif"
)

// EncodeGIF encodes RGBA frames into a compact, crisp animated GIF with adaptive
// palette quantization and Floyd-Steinberg dithering.
func EncodeGIF(frames []*image.RGBA, fps int) ([]byte, error) {
	if fps <= 0 {
		fps = 12
	}
	delay := max(2, 100/fps) // GIF delay is in 1/100ths of a second
	pal := buildAdaptivePalette(frames[0])

	g := &gif.GIF{
		Image:     make([]*image.Paletted, 0, len(frames)),
		Delay:     make([]int, 0, len(frames)),
		LoopCount: 0,
	}
	for _, f := range frames {
		if f == nil {
			continue
		}
		p := image.NewPaletted(f.Bounds(), pal)
		draw.FloydSteinberg.Draw(p, p.Bounds(), f, f.Bounds().Min)
		g.Image = append(g.Image, p)
		g.Delay = append(g.Delay, delay)
	}
	var buf bytes.Buffer
	if err := gif.EncodeAll(&buf, g); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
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
