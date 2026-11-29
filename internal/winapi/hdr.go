package winapi

import (
	"bytes"
	"image"
	"image/color"
	"image/png"
	"math"
)

// HDRFrame holds a raw scRGB FP16 desktop capture from an active HDR display.
type HDRFrame struct {
	Width        int
	Height       int
	SDRWhiteNits float32
	Float16      []uint16 // Width*Height*4 RGBA half-floats
}

func effectiveSDRWhiteNits(nits float32) float32 {
	if nits < 80 || nits > 1000 {
		return 240.0
	}
	return nits
}

func float16ToFloat32(h uint16) float32 {
	sign := uint32(h>>15) & 1
	exp := uint32(h>>10) & 0x1F
	frac := uint32(h) & 0x3FF
	var bits uint32
	switch exp {
	case 0:
		if frac == 0 {
			bits = sign << 31
		} else {
			for (frac & 0x400) == 0 {
				frac <<= 1
				exp--
			}
			exp++
			frac &= 0x3FF
			bits = (sign << 31) | ((exp + 112) << 23) | (frac << 13)
		}
	case 31:
		bits = (sign << 31) | (0xFF << 23) | (frac << 13)
	default:
		bits = (sign << 31) | ((exp + 112) << 23) | (frac << 13)
	}
	return math.Float32frombits(bits)
}

func linearToSRGB(v float64) uint8 {
	if v <= 0 {
		return 0
	}
	if v >= 1 {
		return 255
	}
	var s float64
	if v <= 0.0031308 {
		s = v * 12.92
	} else {
		s = 1.055*math.Pow(v, 1.0/2.4) - 0.055
	}
	return uint8(ClampInt(int(s*255.0+0.5), 0, 255))
}

// ToneMapHDRToSDR converts a scRGB FP16 HDR desktop frame into an accurate,
// non-washed-out SDR sRGB RGBA image scaled by the display's SDR white level.
func ToneMapHDRToSDR(frame *HDRFrame) *image.RGBA {
	if frame == nil || frame.Width <= 0 || frame.Height <= 0 || len(frame.Float16) < frame.Width*frame.Height*4 {
		return nil
	}
	scale := 80.0 / float64(effectiveSDRWhiteNits(frame.SDRWhiteNits))
	out := image.NewRGBA(image.Rect(0, 0, frame.Width, frame.Height))
	pix := out.Pix
	src := frame.Float16
	n := frame.Width * frame.Height
	for i := 0; i < n; i++ {
		off := i * 4
		r := float64(float16ToFloat32(src[off+0])) * scale
		g := float64(float16ToFloat32(src[off+1])) * scale
		b := float64(float16ToFloat32(src[off+2])) * scale
		// Soft highlight roll-off above 1.0 (Reinhard knee) so SDR UI stays bit-accurate
		// while bright HDR highlights compress smoothly instead of clipping flat white.
		mx := math.Max(r, math.Max(g, b))
		if mx > 1.0 {
			knee := 1.0 + (mx-1.0)/(1.0+(mx-1.0))
			ratio := knee / mx
			r *= ratio
			g *= ratio
			b *= ratio
		}
		pix[off+0] = linearToSRGB(r)
		pix[off+1] = linearToSRGB(g)
		pix[off+2] = linearToSRGB(b)
		pix[off+3] = 255
	}
	return out
}

// EncodeHDRPNG16 encodes a cropped HDRFrame region as a 16-bit RGBA PNG.
func EncodeHDRPNG16(frame *HDRFrame, crop image.Rectangle) ([]byte, error) {
	if frame == nil {
		return nil, nil
	}
	bounds := image.Rect(0, 0, frame.Width, frame.Height)
	crop = crop.Canon().Intersect(bounds)
	if crop.Empty() {
		crop = bounds
	}
	scale := 80.0 / float64(effectiveSDRWhiteNits(frame.SDRWhiteNits))
	dst := image.NewRGBA64(image.Rect(0, 0, crop.Dx(), crop.Dy()))
	for y := 0; y < crop.Dy(); y++ {
		sy := crop.Min.Y + y
		for x := 0; x < crop.Dx(); x++ {
			sx := crop.Min.X + x
			off := (sy*frame.Width + sx) * 4
			r := float64(float16ToFloat32(frame.Float16[off+0])) * scale
			g := float64(float16ToFloat32(frame.Float16[off+1])) * scale
			b := float64(float16ToFloat32(frame.Float16[off+2])) * scale
			to16 := func(v float64) uint16 {
				if v <= 0 {
					return 0
				}
				if v >= 1 {
					return 65535
				}
				return uint16(v*65535.0 + 0.5)
			}
			dst.SetRGBA64(x, y, color.RGBA64{R: to16(r), G: to16(g), B: to16(b), A: 65535})
		}
	}
	var buf bytes.Buffer
	if err := png.Encode(&buf, dst); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}
