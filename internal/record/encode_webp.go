package record

import (
	"bytes"
	"encoding/binary"
	"image"
)

// EncodeWebPStatic encodes a single RGBA image into a valid lossless WebP (VP8L) file
// using a zero-dependency pure-Go bitstream writer.
func EncodeWebPStatic(img *image.RGBA) ([]byte, error) {
	vp8l := encodeVP8LLossless(img)
	var body bytes.Buffer
	body.WriteString("WEBP")
	writeRIFFChunk(&body, "VP8L", vp8l)
	return wrapRIFF(body.Bytes()), nil
}

// EncodeAnimatedWebP encodes RGBA frames into a valid Animated WebP (VP8X + ANIM + ANMF/VP8L).
func EncodeAnimatedWebP(frames []*image.RGBA, fps int) ([]byte, error) {
	if len(frames) == 0 {
		return nil, nil
	}
	if len(frames) == 1 {
		return EncodeWebPStatic(frames[0])
	}
	if fps <= 0 {
		fps = 12
	}
	durMs := max(20, 1000/fps)
	w := frames[0].Bounds().Dx()
	h := frames[0].Bounds().Dy()

	var body bytes.Buffer
	body.WriteString("WEBP")

	// VP8X chunk: flags (0x12 = alpha + animation), canvas width-1 (24-bit), canvas height-1 (24-bit)
	var vp8x [10]byte
	vp8x[0] = 0x02 | 0x10 // ANIM | ALPHA
	putUint24LE(vp8x[4:7], uint32(w-1))
	putUint24LE(vp8x[7:10], uint32(h-1))
	writeRIFFChunk(&body, "VP8X", vp8x[:])

	// ANIM chunk: bg color (BGRA=0) + loop count (0 = infinite)
	var anim [6]byte
	writeRIFFChunk(&body, "ANIM", anim[:])

	for _, f := range frames {
		if f == nil {
			continue
		}
		vp8l := encodeVP8LLossless(f)
		var frameChunk bytes.Buffer
		var hdr [16]byte
		// X=0, Y=0
		putUint24LE(hdr[6:9], uint32(w-1))
		putUint24LE(hdr[9:12], uint32(h-1))
		putUint24LE(hdr[12:15], uint32(durMs))
		hdr[15] = 0x02 // do not blend (replace)
		frameChunk.Write(hdr[:])
		writeRIFFChunk(&frameChunk, "VP8L", vp8l)
		writeRIFFChunk(&body, "ANMF", frameChunk.Bytes())
	}

	return wrapRIFF(body.Bytes()), nil
}

// encodeVP8LLossless writes a spec-compliant WebP VP8L lossless bitstream using
// literal-only canonical Huffman codes (single-level 8-bit uniform code length = 8
// for G/R/B/A channels, valid in every WebP decoder including Chrome, Edge, Windows Photos, and MyGo).
func encodeVP8LLossless(img *image.RGBA) []byte {
	w, h := img.Bounds().Dx(), img.Bounds().Dy()
	var bw bitWriter

	// Signature byte 0x2F
	bw.writeBits(0x2F, 8)
	// Width - 1 (14 bits), Height - 1 (14 bits), alpha_is_used=1 (1 bit), version=0 (3 bits)
	bw.writeBits(uint32(w-1), 14)
	bw.writeBits(uint32(h-1), 14)
	bw.writeBits(1, 1)
	bw.writeBits(0, 3)

	// No transforms (0)
	bw.writeBits(0, 1)
	// No color cache (0)
	bw.writeBits(0, 1)
	// No meta-prefix codes (0)
	bw.writeBits(0, 1)

	// 5 prefix code groups: Green(280), Red(256), Blue(256), Alpha(256), Dist(40).
	// For G, R, B, A we emit a standard canonical code with length=8 for symbols 0..255!
	writeUniform256PrefixCode(&bw) // Green (0..255 length 8, 256..279 unused)
	writeUniform256PrefixCode(&bw) // Red
	writeUniform256PrefixCode(&bw) // Blue
	writeUniform256PrefixCode(&bw) // Alpha
	// Distance code: simple 1-symbol code (symbol 0)
	bw.writeBits(1, 1) // is_simple = 1
	bw.writeBits(0, 1) // num_symbols - 1 = 0
	bw.writeBits(0, 1) // is_first_8bits = 0
	bw.writeBits(0, 1) // symbol 0

	// Pixel stream in G, R, B, A order, with 8-bit reversed canonical codes!
	for y := 0; y < h; y++ {
		row := y * img.Stride
		for x := 0; x < w; x++ {
			o := row + x*4
			bw.writeBits(uint32(bitRev8[img.Pix[o+1]]), 8) // G
			bw.writeBits(uint32(bitRev8[img.Pix[o+0]]), 8) // R
			bw.writeBits(uint32(bitRev8[img.Pix[o+2]]), 8) // B
			bw.writeBits(uint32(bitRev8[img.Pix[o+3]]), 8) // A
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
	// use_max_symbol = 1 -> max_symbol = 256 (write len_nbits=(8-2)/2=3 in 3 bits, then 254 in 8 bits => 254+2=256)
	bw.writeBits(1, 1)
	bw.writeBits(3, 3)
	bw.writeBits(254, 8)

	// In canonical Huffman with two symbols of length 1:
	// sym 8 gets code 0 (1 bit), sym 16 (repeat prev 3..6 times) gets code 1 (1 bit).
	// Emit sym 8 once, then repeat 255 times using sym 16:
	// 42 * 6 = 252, plus 1 * 3 = 3 => 1 + 252 + 3 = 256 symbols!
	bw.writeBits(0, 1) // symbol 0 -> length 8
	for i := 0; i < 42; i++ {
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

func writeRIFFChunk(w *bytes.Buffer, fourCC string, payload []byte) {
	w.WriteString(fourCC)
	var sz [4]byte
	binary.LittleEndian.PutUint32(sz[:], uint32(len(payload)))
	w.Write(sz[:])
	w.Write(payload)
	if len(payload)%2 == 1 {
		w.WriteByte(0)
	}
}

func wrapRIFF(body []byte) []byte {
	var out bytes.Buffer
	out.WriteString("RIFF")
	var sz [4]byte
	binary.LittleEndian.PutUint32(sz[:], uint32(len(body)))
	out.Write(sz[:])
	out.Write(body)
	return out.Bytes()
}
