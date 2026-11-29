package record

import (
	"bytes"
	"encoding/binary"
	"hash/crc32"
	"image"
	"image/png"
)

// EncodeAPNG creates a standard lossless Animated PNG (acTL / fcTL / fdAT) from RGBA frames.
func EncodeAPNG(frames []*image.RGBA, fps int) ([]byte, error) {
	if len(frames) == 0 {
		return nil, nil
	}
	if fps <= 0 {
		fps = 15
	}
	var out bytes.Buffer
	out.Write([]byte{137, 80, 78, 71, 13, 10, 26, 10}) // PNG signature

	firstPNG, err := encodeSinglePNG(frames[0])
	if err != nil {
		return nil, err
	}
	firstChunks := splitPNGChunks(firstPNG)

	// Write IHDR
	for _, ch := range firstChunks {
		if ch.typ == "IHDR" {
			writePNGChunk(&out, ch.typ, ch.data)
			break
		}
	}

	// Write acTL (Animation Control: num_frames, num_plays=0 infinite)
	var actl [8]byte
	binary.BigEndian.PutUint32(actl[0:4], uint32(len(frames)))
	binary.BigEndian.PutUint32(actl[4:8], 0)
	writePNGChunk(&out, "acTL", actl[:])

	seq := uint32(0)
	w := uint32(frames[0].Bounds().Dx())
	h := uint32(frames[0].Bounds().Dy())

	writeFCTL := func() {
		var fctl [26]byte
		binary.BigEndian.PutUint32(fctl[0:4], seq)
		seq++
		binary.BigEndian.PutUint32(fctl[4:8], w)
		binary.BigEndian.PutUint32(fctl[8:12], h)
		binary.BigEndian.PutUint32(fctl[12:16], 0) // x_offset
		binary.BigEndian.PutUint32(fctl[16:20], 0) // y_offset
		binary.BigEndian.PutUint16(fctl[20:22], 1) // delay_num
		binary.BigEndian.PutUint16(fctl[22:24], uint16(fps))
		fctl[24] = 0 // dispose_op = NONE
		fctl[25] = 0 // blend_op = SOURCE
		writePNGChunk(&out, "fcTL", fctl[:])
	}

	// Frame 0 uses IDAT
	writeFCTL()
	for _, ch := range firstChunks {
		if ch.typ == "IDAT" {
			writePNGChunk(&out, "IDAT", ch.data)
		}
	}

	// Subsequent frames use fdAT
	for i := 1; i < len(frames); i++ {
		if frames[i] == nil {
			continue
		}
		raw, err := encodeSinglePNG(frames[i])
		if err != nil {
			return nil, err
		}
		writeFCTL()
		for _, ch := range splitPNGChunks(raw) {
			if ch.typ == "IDAT" {
				buf := make([]byte, 4+len(ch.data))
				binary.BigEndian.PutUint32(buf[0:4], seq)
				seq++
				copy(buf[4:], ch.data)
				writePNGChunk(&out, "fdAT", buf)
			}
		}
	}

	writePNGChunk(&out, "IEND", nil)
	return out.Bytes(), nil
}

type pngChunk struct {
	typ  string
	data []byte
}

func encodeSinglePNG(img *image.RGBA) ([]byte, error) {
	var b bytes.Buffer
	enc := png.Encoder{CompressionLevel: png.BestSpeed}
	if err := enc.Encode(&b, img); err != nil {
		return nil, err
	}
	return b.Bytes(), nil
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

func writePNGChunk(w *bytes.Buffer, typ string, data []byte) {
	var hdr [4]byte
	binary.BigEndian.PutUint32(hdr[:], uint32(len(data)))
	w.Write(hdr[:])
	w.WriteString(typ)
	w.Write(data)
	crc := crc32.NewIEEE()
	crc.Write([]byte(typ))
	crc.Write(data)
	binary.BigEndian.PutUint32(hdr[:], crc.Sum32())
	w.Write(hdr[:])
}
