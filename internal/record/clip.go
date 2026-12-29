package record

import (
	"bytes"
	"errors"
	"fmt"
	"hash/crc32"
	"image"
	"os"
	"slices"
	"sync/atomic"
	"time"

	"github.com/klauspost/compress/s2"

	"pinpix/internal/storage"
)

// Only compressed frame payloads count toward this budget. Capture, playback
// and encoding each need a bounded number of full-size working buffers.
const (
	frameCacheBytes = 32 << 20
	diskReserve     = 512 << 20
)

type frameBlock struct {
	data   []byte // nil for blocks stored in the scratch file
	offset int64
	size   int
	repeat bool
}

// Export and preview may be active at the same time. Each clip owns one
// reference, so closing the trim window cannot close the file under an export.
type frameFile struct {
	*os.File
	refs atomic.Int32
}

// Clip holds either caller-supplied RGBA frames or indexed lossless blocks.
// Recorder clips and their trims must be closed when no longer needed.
type Clip struct {
	FPS, Width, Height int
	Frames             []*image.RGBA
	blocks             []frameBlock
	file               *frameFile
}

func (c *Clip) Len() int {
	if c == nil {
		return 0
	}
	if c.blocks != nil {
		return len(c.blocks)
	}
	return len(c.Frames)
}

func (c *Clip) Duration() time.Duration {
	if c == nil || c.FPS <= 0 {
		return 0
	}
	return time.Duration(c.Len()) * time.Second / time.Duration(c.FPS)
}

// Repeated frames still have a timestamp. The first frame of a trim always
// has to be read, even if it used the same storage as its original predecessor.
func (c *Clip) repeated(i int) bool {
	if i == 0 {
		return false
	}
	if c.blocks != nil {
		return c.blocks[i].repeat
	}
	return c.Frames[i] != nil && c.Frames[i] == c.Frames[i-1]
}

// Trim keeps only the selected references, including both endpoints.
func (c *Clip) Trim(start, end int) *Clip {
	if c.Len() == 0 {
		return c
	}
	start = min(max(start, 0), c.Len()-1)
	end = max(start, min(end, c.Len()-1))
	part := &Clip{FPS: c.FPS, Width: c.Width, Height: c.Height}
	if c.blocks == nil {
		part.Frames = slices.Clone(c.Frames[start : end+1])
	} else {
		part.blocks = slices.Clone(c.blocks[start : end+1])
		for _, block := range part.blocks {
			if block.data == nil {
				part.file = c.file
				part.file.refs.Add(1)
				break
			}
		}
	}
	return part
}

func (c *Clip) Close() {
	if c == nil {
		return
	}
	if c.file != nil && c.file.refs.Add(-1) == 0 {
		c.file.Close()
	}
	c.file, c.blocks, c.Frames = nil, nil, nil
}

// frameWriter is confined to the capture loop. Each block is independent,
// so slider seeks never need to decode preceding frames.
type frameWriter struct {
	clip      *Clip
	dir       string
	remaining int
	work      []byte
	offset    int64
	checkAt   int64
	lastCRC   uint32
	compare   []byte
}

// Check a possible duplicate against the file in chunks. The checksum only
// filters out changes. Equality always requires comparing every byte.
func (w *frameWriter) sameOnDisk(last frameBlock, sum uint32) bool {
	if last.data != nil || last.size != len(w.work) || sum != w.lastCRC {
		return false
	}
	if w.compare == nil {
		w.compare = make([]byte, 256<<10)
	}
	for pos := 0; pos < last.size; {
		part := w.compare[:min(len(w.compare), last.size-pos)]
		if _, err := w.clip.file.ReadAt(part, last.offset+int64(pos)); err != nil ||
			!bytes.Equal(part, w.work[pos:pos+len(part)]) {
			return false
		}
		pos += len(part)
	}
	return true
}

func (w *frameWriter) append(img *image.RGBA) error {
	c := w.clip
	if img == nil || img.Bounds().Size() != image.Pt(c.Width, c.Height) ||
		img.Stride != 4*c.Width || len(img.Pix) != c.Height*img.Stride {
		return errors.New("record: unexpected captured frame layout")
	}
	w.work = s2.Encode(w.work, img.Pix)
	var block, last frameBlock
	if n := len(c.blocks); n != 0 {
		last = c.blocks[n-1]
	}
	if bytes.Equal(last.data, w.work) {
		block = last
		block.repeat = true
	} else if len(w.work) <= w.remaining {
		block.data = make([]byte, len(w.work))
		copy(block.data, w.work)
		w.remaining -= len(block.data)
	} else {
		sum := crc32.ChecksumIEEE(w.work)
		if w.sameOnDisk(last, sum) {
			last.repeat = true
			c.blocks = append(c.blocks, last)
			return nil
		}
		if c.file == nil {
			f, err := storage.OpenScratch(w.dir)
			if err != nil {
				return err
			}
			c.file = &frameFile{File: f}
			c.file.refs.Store(1)
		}
		if w.offset+int64(len(w.work)) > w.checkAt {
			available, err := storage.ScratchAvailable(w.dir)
			if err != nil {
				return err
			}
			if available < diskReserve+uint64(len(w.work)) {
				return errors.New("record: insufficient temporary disk space")
			}
			// Check every 64 MiB, more frequently when nearly full.
			w.checkAt = w.offset + int64(min(64<<20, available-diskReserve))
		}
		block.offset, block.size = w.offset, len(w.work)
		if _, err := c.file.Write(w.work); err != nil {
			return err
		}
		w.offset += int64(block.size)
		w.lastCRC = sum
	}
	c.blocks = append(c.blocks, block)
	return nil
}

// Frame returns an independently usable preview. Encoders instead use one
// frameReader per export and consume the image before the next read.
func (c *Clip) Frame(i int) (*image.RGBA, error) {
	return (&frameReader{clip: c}).read(i)
}

// NewPreviewReader reuses its disk buffer across seeks. The caller may return
// a previous frame for reuse only after the renderer has stopped using it.
func (c *Clip) NewPreviewReader() func(int, *image.RGBA) (*image.RGBA, error) {
	r := &frameReader{clip: c}
	return func(i int, spare *image.RGBA) (*image.RGBA, error) {
		if spare != nil && (spare.Rect != image.Rect(0, 0, c.Width, c.Height) ||
			spare.Stride != c.Width*4 || len(spare.Pix) != c.Width*c.Height*4) {
			spare = nil
		}
		r.img = spare
		return r.read(i)
	}
}

type frameReader struct {
	clip    *Clip
	encoded []byte
	img     *image.RGBA
}

func (r *frameReader) read(i int) (*image.RGBA, error) {
	c := r.clip
	if i < 0 || i >= c.Len() {
		return nil, fmt.Errorf("record: frame %d out of range", i)
	}
	if c.blocks == nil {
		img := c.Frames[i]
		if img == nil || img.Rect.Empty() || c.Frames[0] == nil || img.Rect.Size() != c.Frames[0].Rect.Size() {
			return nil, fmt.Errorf("record: invalid frame %d", i)
		}
		return img, nil
	}
	b := c.blocks[i]
	data := b.data
	if data == nil {
		r.encoded = slices.Grow(r.encoded[:0], b.size)
		data = r.encoded[:b.size]
		if _, err := c.file.ReadAt(data, b.offset); err != nil {
			return nil, err
		}
	}
	n, err := s2.DecodedLen(data)
	if err != nil || n != c.Width*c.Height*4 {
		return nil, errors.New("record: invalid frame size")
	}
	if r.img == nil {
		r.img = image.NewRGBA(image.Rect(0, 0, c.Width, c.Height))
	}
	if _, err := s2.Decode(r.img.Pix, data); err != nil {
		return nil, err
	}
	return r.img, nil
}
