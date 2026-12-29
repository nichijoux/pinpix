package record

import (
	"bufio"
	"encoding/binary"
	"errors"
	"image"
	"io"
	"os"
	"path/filepath"

	"pinpix/internal/winapi"
)

// Export streams the requested range to a sibling temporary file, so an error
// never replaces an existing recording with a partial stream.
func (c *Clip) Export(outPath string, format Format) error {
	if c.Len() == 0 {
		return errors.New("record: empty clip")
	}
	suffix := ".tmp"
	// Media Foundation selects the muxer by extension.
	if format == FormatMP4 {
		suffix = ".mp4"
	}
	f, err := os.CreateTemp(filepath.Dir(outPath), ".pinpix-*"+suffix)
	if err != nil {
		return err
	}
	path := f.Name()
	defer os.Remove(path)
	if format == FormatMP4 {
		if err := f.Close(); err != nil {
			return err
		}
		r := &frameReader{clip: c}
		err = winapi.EncodeMP4Frames(path, c.Len(), c.FPS, r.read)
	} else {
		err = c.writeAnimation(f, format)
		if closeErr := f.Close(); err == nil {
			err = closeErr
		}
	}
	if err != nil {
		return err
	}
	return os.Rename(path, outPath)
}

func (c *Clip) writeAnimation(f *os.File, format Format) error {
	w := bufio.NewWriterSize(f, 64<<10)
	var err error
	var riffSize uint32
	switch format {
	case FormatAPNG:
		err = writeAPNG(w, c)
	case FormatWebP:
		riffSize, err = writeWebP(w, c)
	default:
		err = writeGIF(w, c)
	}
	if err != nil {
		return err
	}
	if err := w.Flush(); err != nil {
		return err
	}
	if format == FormatWebP {
		var size [4]byte
		binary.LittleEndian.PutUint32(size[:], riffSize)
		_, err = f.WriteAt(size[:], 4)
	}
	return err
}

// New in-memory callers can still use the existing byte-returning encoders.
func rawClip(frames []*image.RGBA, fps int) *Clip {
	c := &Clip{FPS: fps, Frames: frames}
	if len(frames) > 0 && frames[0] != nil {
		c.Width, c.Height = frames[0].Rect.Dx(), frames[0].Rect.Dy()
	}
	return c
}

// Animation headers contain many small fields; keep the first error and
// check it at frame boundaries before decoding the next frame.
type streamWriter struct {
	w   io.Writer
	n   int64
	err error
}

func (s *streamWriter) write(data []byte) {
	if s.err != nil {
		return
	}
	n, err := s.w.Write(data)
	s.n += int64(n)
	if err == nil && n != len(data) {
		err = io.ErrShortWrite
	}
	s.err = err
}
