package record

import (
	"bytes"
	"encoding/binary"
	"hash/crc32"
	"image"
	"image/png"
	"io"
)

// EncodeAPNG creates a standard lossless Animated PNG (acTL / fcTL / fdAT) from RGBA frames.
func EncodeAPNG(frames []*image.RGBA, fps int) ([]byte, error) {
	if len(frames) == 0 {
		return nil, nil
	}
	var out bytes.Buffer
	if err := writeAPNG(&out, rawClip(frames, fps)); err != nil {
		return nil, err
	}
	return out.Bytes(), nil
}

type pngBuffers struct{ buf *png.EncoderBuffer }

func (p *pngBuffers) Get() *png.EncoderBuffer    { return p.buf }
func (p *pngBuffers) Put(buf *png.EncoderBuffer) { p.buf = buf }

// A single IHDR describes every APNG frame. Callers can pass a mix of
// opaque and translucent frames. Keep the alpha channel in that case.
type withAlpha struct{ *image.RGBA }

func (withAlpha) Opaque() bool { return false }

// Keep only one encoded PNG and one decoded image at a time. IDAT data is
// streamed directly to the output with the animation sequence number.
func writeAPNG(out io.Writer, c *Clip) error {
	fps := c.FPS
	if fps <= 0 {
		fps = 15
	}
	s := streamWriter{w: out}
	s.write([]byte{137, 80, 78, 71, 13, 10, 26, 10})
	enc := png.Encoder{CompressionLevel: png.BestSpeed, BufferPool: &pngBuffers{}}
	// Native screen captures are always opaque.
	forceAlpha := false
	for _, img := range c.Frames {
		if img != nil && !img.Opaque() {
			forceAlpha = true
			break
		}
	}
	var buf bytes.Buffer
	r := frameReader{clip: c}
	var chunks []pngChunk
	var img *image.RGBA
	var seq uint32
	for i := range c.Len() {
		if s.err != nil {
			return s.err
		}
		if !c.repeated(i) {
			var err error
			img, err = r.read(i)
			if err != nil {
				return err
			}
			var source image.Image = img
			if forceAlpha && img.Opaque() {
				source = withAlpha{img}
			}
			buf.Reset()
			if err := enc.Encode(&buf, source); err != nil {
				return err
			}
			chunks = splitPNGChunks(buf.Bytes())
		}
		if i == 0 {
			writePNGChunk(&s, "IHDR", chunks[0].data, nil)
			var actl [8]byte
			binary.BigEndian.PutUint32(actl[:], uint32(c.Len()))
			writePNGChunk(&s, "acTL", actl[:], nil)
		}
		var fctl [26]byte
		binary.BigEndian.PutUint32(fctl[:], seq)
		seq++
		binary.BigEndian.PutUint32(fctl[4:], uint32(img.Rect.Dx()))
		binary.BigEndian.PutUint32(fctl[8:], uint32(img.Rect.Dy()))
		binary.BigEndian.PutUint16(fctl[20:], 1)
		binary.BigEndian.PutUint16(fctl[22:], uint16(fps))
		writePNGChunk(&s, "fcTL", fctl[:], nil)
		for _, ch := range chunks {
			if ch.typ != "IDAT" {
				continue
			}
			if i == 0 {
				writePNGChunk(&s, "IDAT", ch.data, nil)
			} else {
				var prefix [4]byte
				binary.BigEndian.PutUint32(prefix[:], seq)
				seq++
				writePNGChunk(&s, "fdAT", prefix[:], ch.data)
			}
		}
	}
	writePNGChunk(&s, "IEND", nil, nil)
	return s.err
}

type pngChunk struct {
	typ  string
	data []byte
}

func splitPNGChunks(raw []byte) []pngChunk {
	if len(raw) < 8 {
		return nil
	}
	var chunks []pngChunk
	pos := 8
	for pos+12 <= len(raw) {
		n := int(binary.BigEndian.Uint32(raw[pos : pos+4]))
		typ := string(raw[pos+4 : pos+8])
		if pos+12+n > len(raw) {
			break
		}
		chunks = append(chunks, pngChunk{
			typ:  typ,
			data: raw[pos+8 : pos+8+n],
		})
		pos += 12 + n
	}
	return chunks
}

func writePNGChunk(s *streamWriter, typ string, prefix, data []byte) {
	var hdr [8]byte
	binary.BigEndian.PutUint32(hdr[:], uint32(len(prefix)+len(data)))
	copy(hdr[4:], typ)
	s.write(hdr[:])
	s.write(prefix)
	s.write(data)
	sum := crc32.ChecksumIEEE(hdr[4:])
	sum = crc32.Update(sum, crc32.IEEETable, prefix)
	sum = crc32.Update(sum, crc32.IEEETable, data)
	binary.BigEndian.PutUint32(hdr[:], sum)
	s.write(hdr[:4])
}
