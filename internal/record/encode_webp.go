package record

import (
	"bytes"
	"encoding/binary"
	"errors"
	"image"
	"io"
	"math"
	"slices"
)

// EncodeWebPStatic writes a lossless VP8L image. Reserve header space in
// the pixel buffer itself rather than wrapping it in two full-size copies.
func EncodeWebPStatic(img *image.RGBA) ([]byte, error) {
	if img == nil || img.Rect.Empty() || img.Rect.Dx() > 1<<14 || img.Rect.Dy() > 1<<14 {
		return nil, errors.New("record: invalid WebP dimensions (maximum 16384 per side)")
	}
	b := appendVP8L(make([]byte, 20, 20+128+img.Rect.Dx()*img.Rect.Dy()*4), img)
	size := len(b) - 20
	if size&1 != 0 {
		b = append(b, 0)
	}
	copy(b, "RIFF")
	binary.LittleEndian.PutUint32(b[4:], uint32(len(b)-8))
	copy(b[8:], "WEBPVP8L")
	binary.LittleEndian.PutUint32(b[16:], uint32(size))
	return b, nil
}

func EncodeAnimatedWebP(frames []*image.RGBA, fps int) ([]byte, error) {
	if len(frames) == 0 {
		return nil, nil
	}
	if len(frames) == 1 {
		return EncodeWebPStatic(frames[0])
	}
	var out bytes.Buffer
	size, err := writeWebP(&out, rawClip(frames, fps))
	if err != nil {
		return nil, err
	}
	binary.LittleEndian.PutUint32(out.Bytes()[4:], size)
	return out.Bytes(), nil
}

// writeWebP returns the final RIFF length for the caller to patch at offset 4.
// Full frames replace only the rectangle that changed since the last frame.
// Identical frames keep their own duration and use a single replacement pixel.
func writeWebP(out io.Writer, c *Clip) (uint32, error) {
	r := frameReader{clip: c}
	first, err := r.read(0)
	if err != nil {
		return 0, err
	}
	if c.Len() == 1 {
		b, err := EncodeWebPStatic(first)
		if err != nil {
			return 0, err
		}
		_, err = out.Write(b)
		return uint32(len(b) - 8), err
	}
	width, height := first.Rect.Dx(), first.Rect.Dy()
	if width < 1 || height < 1 || width > 1<<14 || height > 1<<14 {
		return 0, errors.New("record: invalid WebP dimensions (maximum 16384 per side)")
	}
	fps := c.FPS
	if fps <= 0 {
		fps = 12
	}
	w := streamWriter{w: out}
	var header [44]byte
	copy(header[:], "RIFF")
	copy(header[8:], "WEBPVP8X")
	header[16] = 10
	header[20] = 0x12 // animation and alpha
	putUint24LE(header[24:], uint32(width-1))
	putUint24LE(header[27:], uint32(height-1))
	copy(header[30:], "ANIM")
	header[34] = 6
	w.write(header[:])
	var prev *image.RGBA
	var encoded []byte
	for i := range c.Len() {
		if w.err != nil {
			return 0, w.err
		}
		img := first
		if c.repeated(i) {
			img = prev
		} else if i != 0 {
			img, err = r.read(i)
			if err != nil {
				return 0, err
			}
		}
		rect := changedRect(prev, img)
		sub := img.SubImage(rect.Add(img.Rect.Min)).(*image.RGBA)
		encoded = appendVP8L(encoded[:0], sub)
		pad := len(encoded) & 1
		size := 24 + len(encoded) + pad
		if w.n+int64(size) > math.MaxUint32 {
			return 0, errors.New("record: WebP exceeds the 4 GiB RIFF limit")
		}
		var hdr [32]byte
		copy(hdr[:], "ANMF")
		binary.LittleEndian.PutUint32(hdr[4:], uint32(size))
		putUint24LE(hdr[8:], uint32(rect.Min.X/2))
		putUint24LE(hdr[11:], uint32(rect.Min.Y/2))
		putUint24LE(hdr[14:], uint32(rect.Dx()-1))
		putUint24LE(hdr[17:], uint32(rect.Dy()-1))
		putUint24LE(hdr[20:], uint32(max(20, 1000/fps)))
		hdr[23] = 2 // source replaces destination, including transparent pixels
		copy(hdr[24:], "VP8L")
		binary.LittleEndian.PutUint32(hdr[28:], uint32(len(encoded)))
		w.write(hdr[:])
		w.write(encoded)
		if pad != 0 {
			w.write([]byte{0})
		}
		// The next decode can overwrite the previous frame, not this one.
		if img != prev {
			r.img, prev = prev, img
		}
	}
	return uint32(w.n - 8), w.err
}

// WebP frame offsets are stored in units of two pixels.
func changedRect(prev, cur *image.RGBA) image.Rectangle {
	w, h := cur.Rect.Dx(), cur.Rect.Dy()
	if prev == nil {
		return image.Rect(0, 0, w, h)
	}
	if prev == cur {
		return image.Rect(0, 0, 1, 1)
	}
	left, right, top, bottom := w, 0, h, 0
	for y := range h {
		a, b := prev.Pix[y*prev.Stride:][:4*w], cur.Pix[y*cur.Stride:][:4*w]
		if bytes.Equal(a, b) {
			continue
		}
		top = min(top, y)
		bottom = y + 1
		for x := 0; x < left; x++ {
			if binary.LittleEndian.Uint32(a[x*4:]) != binary.LittleEndian.Uint32(b[x*4:]) {
				left = x
				break
			}
		}
		for x := w - 1; x >= right; x-- {
			if binary.LittleEndian.Uint32(a[x*4:]) != binary.LittleEndian.Uint32(b[x*4:]) {
				right = x + 1
				break
			}
		}
	}
	if bottom == 0 {
		return image.Rect(0, 0, 1, 1)
	}
	return image.Rect(left&^1, top&^1, right, bottom)
}

func appendVP8L(dst []byte, img *image.RGBA) []byte {
	w, h := img.Rect.Dx(), img.Rect.Dy()
	opaque := img.Opaque()
	channels := 4
	if opaque {
		channels = 3
	}
	bw := bitWriter{buf: slices.Grow(dst, 128+w*h*channels)}
	bw.writeBits(0x2f, 8)
	bw.writeBits(uint32(w-1), 14)
	bw.writeBits(uint32(h-1), 14)
	if opaque {
		bw.writeBits(0, 1)
	} else {
		bw.writeBits(1, 1)
	}
	bw.writeBits(0, 6) // version, transforms, cache, meta-prefix
	for range channels {
		writeUniform256PrefixCode(&bw)
	}
	if opaque {
		bw.writeBits(5, 3) // single 8-bit symbol for alpha
		bw.writeBits(255, 8)
	}
	bw.writeBits(1, 4) // distance code: single zero
	for y := range h {
		line := img.Pix[y*img.Stride:][:w*4]
		for x := 0; x < len(line); x += 4 {
			red, green, blue, alpha := line[x], line[x+1], line[x+2], line[x+3]
			if alpha != 255 && alpha != 0 {
				// RGBA is premultiplied. VP8L stores straight color channels.
				red = uint8((uint32(red) * 0x101 * 0xff / uint32(alpha)) >> 8)
				green = uint8((uint32(green) * 0x101 * 0xff / uint32(alpha)) >> 8)
				blue = uint8((uint32(blue) * 0x101 * 0xff / uint32(alpha)) >> 8)
			}
			rgb := uint32(bitRev8[green]) | uint32(bitRev8[red])<<8 | uint32(bitRev8[blue])<<16
			if opaque {
				bw.writeBits(rgb, 24)
			} else {
				bw.writeBits(rgb|uint32(bitRev8[alpha])<<24, 32)
			}
		}
	}
	return bw.bytes()
}

// writeUniform256PrefixCode emits a VP8L normal prefix code where symbols 0..255 all
// have code length 8 (encoded compactly with code-length symbol 8 + repeat-previous symbol 16).
func writeUniform256PrefixCode(bw *bitWriter) {
	// is_simple = 0
	bw.writeBits(0, 1)
	// Code-length alphabet order: [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, ...]
	// We only need symbols 8 (index 11) and 16 (index 8) -> num_code_lengths = 12 => write (12-4)=8 in 4 bits.
	bw.writeBits(8, 4)
	// Emit 3-bit code lengths for the 12 symbols:
	// idx 0..7 -> 0, idx 8 (sym 16) -> 1, idx 9..10 -> 0, idx 11 (sym 8) -> 1
	lens := [12]uint32{0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1}
	for _, l := range lens {
		bw.writeBits(l, 3)
	}
	// max_symbol counts encoded length instructions, not expanded symbols.
	const repeats = 42
	const instructions = 1 + repeats + 1
	bw.writeBits(1, 1)
	bw.writeBits(3, 3)
	bw.writeBits(instructions-2, 8)

	// In canonical Huffman with two symbols of length 1:
	// sym 8 gets code 0 (1 bit), sym 16 (repeat prev 3..6 times) gets code 1 (1 bit).
	// Emit sym 8 once, then repeat 255 times using sym 16:
	// 42 * 6 = 252, plus 1 * 3 = 3 => 1 + 252 + 3 = 256 symbols!
	bw.writeBits(0, 1) // symbol 0 -> length 8
	for i := 0; i < repeats; i++ {
		bw.writeBits(1, 1) // sym 16
		bw.writeBits(3, 2) // 3+3 = 6 repeats
	}
	bw.writeBits(1, 1) // sym 16
	bw.writeBits(0, 2) // 0+3 = 3 repeats
}

var bitRev8 = func() [256]byte {
	var t [256]byte
	for i := 0; i < 256; i++ {
		v := byte(i)
		var r byte
		for b := 0; b < 8; b++ {
			r = (r << 1) | (v & 1)
			v >>= 1
		}
		t[i] = r
	}
	return t
}()

type bitWriter struct {
	buf  []byte
	acc  uint64
	bits uint
}

func (bw *bitWriter) writeBits(val uint32, n uint) {
	bw.acc |= uint64(val) << bw.bits
	bw.bits += n
	for bw.bits >= 8 {
		bw.buf = append(bw.buf, byte(bw.acc))
		bw.acc >>= 8
		bw.bits -= 8
	}
}

func (bw *bitWriter) bytes() []byte {
	if bw.bits > 0 {
		bw.buf = append(bw.buf, byte(bw.acc))
		bw.acc = 0
		bw.bits = 0
	}
	return bw.buf
}

func putUint24LE(dst []byte, v uint32) {
	dst[0] = byte(v)
	dst[1] = byte(v >> 8)
	dst[2] = byte(v >> 16)
}
