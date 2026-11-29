package record

import (
	"fmt"
	"image"
	"image/color"
	"math"
	"os"
	"sync"
	"time"

	"golang.org/x/image/font"
	"golang.org/x/image/font/basicfont"
	"golang.org/x/image/math/fixed"

	"pinpix/internal/canvas"
	"pinpix/internal/winapi"
)

// Format identifies screen-recording export formats supported by PinPix.
type Format string

const (
	FormatGIF  Format = "gif"
	FormatMP4  Format = "mp4"
	FormatAPNG Format = "apng"
	FormatWebP Format = "webp"
)

// Options configures a regional screen recording session.
type Options struct {
	Region       image.Rectangle
	FPS          int
	ShowInputs   bool // Bake keystroke pills & click ripples ("录制键盘与鼠标")
	ShowCursor   bool
	MaxFrames    int
}

// Clip holds recorded frames ready for post-record trimming and multi-format export.
type Clip struct {
	FPS    int
	Width  int
	Height int
	Frames []*image.RGBA
}

// Duration returns total duration of the clip.
func (c *Clip) Duration() time.Duration {
	if c == nil || c.FPS <= 0 {
		return 0
	}
	return time.Duration(len(c.Frames)) * time.Second / time.Duration(c.FPS)
}

// Trim returns a sliced view of frames in [startIdx, endIdx] inclusive.
func (c *Clip) Trim(startIdx, endIdx int) *Clip {
	if c == nil || len(c.Frames) == 0 {
		return c
	}
	if startIdx < 0 {
		startIdx = 0
	}
	if endIdx >= len(c.Frames) {
		endIdx = len(c.Frames) - 1
	}
	if endIdx < startIdx {
		endIdx = startIdx
	}
	return &Clip{
		FPS:    c.FPS,
		Width:  c.Width,
		Height: c.Height,
		Frames: c.Frames[startIdx : endIdx+1],
	}
}

// Export writes the clip to outPath in the chosen format (GIF, MP4, APNG, or WebP).
func (c *Clip) Export(outPath string, format Format) error {
	if c == nil || len(c.Frames) == 0 {
		return fmt.Errorf("record: empty clip")
	}
	switch format {
	case FormatMP4:
		return winapi.EncodeMP4H264(outPath, c.Frames, c.FPS)
	case FormatAPNG:
		data, err := EncodeAPNG(c.Frames, c.FPS)
		if err != nil {
			return err
		}
		return os.WriteFile(outPath, data, 0o644)
	case FormatWebP:
		data, err := EncodeAnimatedWebP(c.Frames, c.FPS)
		if err != nil {
			return err
		}
		return os.WriteFile(outPath, data, 0o644)
	default:
		data, err := EncodeGIF(c.Frames, c.FPS)
		if err != nil {
			return err
		}
		return os.WriteFile(outPath, data, 0o644)
	}
}

// Recorder captures a desktop region into memory at a steady frame rate.
type Recorder struct {
	mu      sync.Mutex
	opts    Options
	grabber *winapi.ScreenGrabber
	frames  []*image.RGBA
	running bool
	paused  bool
	stopCh  chan struct{}
	doneCh  chan struct{}
	started time.Time
	elapsed time.Duration

	lastCombo    string
	comboExpires time.Time
}

// Start creates and starts a new screen recording session.
func Start(opts Options) (*Recorder, error) {
	if opts.FPS <= 0 {
		opts.FPS = 15
	}
	if opts.FPS > 30 {
		opts.FPS = 30
	}
	if opts.MaxFrames <= 0 {
		opts.MaxFrames = opts.FPS * 120 // up to 2 minutes in memory
	}
	grab, err := winapi.NewScreenGrabber(opts.Region)
	if err != nil {
		return nil, err
	}
	rec := &Recorder{
		opts:    opts,
		grabber: grab,
		running: true,
		stopCh:  make(chan struct{}),
		doneCh:  make(chan struct{}),
		started: time.Now(),
	}
	go rec.loop()
	return rec, nil
}

func (r *Recorder) loop() {
	defer close(r.doneCh)
	interval := time.Second / time.Duration(r.opts.FPS)
	ticker := time.NewTicker(interval)
	defer ticker.Stop()

	var scratch *image.RGBA
	for {
		select {
		case <-r.stopCh:
			return
		case now := <-ticker.C:
			r.mu.Lock()
			if r.paused {
				r.mu.Unlock()
				continue
			}
			if len(r.frames) >= r.opts.MaxFrames {
				r.mu.Unlock()
				return
			}
			r.mu.Unlock()

			img, err := r.grabber.GrabInto(scratch)
			if err != nil {
				continue
			}
			scratch = img
			frame := canvas.CloneRGBA(img)
			if r.opts.ShowInputs || r.opts.ShowCursor {
				r.overlayInputs(frame, now)
			}

			r.mu.Lock()
			r.frames = append(r.frames, frame)
			r.elapsed = time.Duration(len(r.frames)) * interval
			r.mu.Unlock()
		}
	}
}

func (r *Recorder) overlayInputs(frame *image.RGBA, now time.Time) {
	snap := winapi.PollInputState()
	lx := snap.CursorX - r.opts.Region.Min.X
	ly := snap.CursorY - r.opts.Region.Min.Y

	if snap.ActiveCombo != "" {
		r.lastCombo = snap.ActiveCombo
		r.comboExpires = now.Add(900 * time.Millisecond)
	}

	// Click highlight ring + subtle cursor dot when inside recording bounds
	if lx >= 0 && ly >= 0 && lx < frame.Bounds().Dx() && ly < frame.Bounds().Dy() {
		if r.opts.ShowInputs && (snap.LeftDown || snap.RightDown || snap.MiddleDown) {
			ringCol := color.NRGBA{R: 0, G: 122, B: 255, A: 210}
			if snap.RightDown {
				ringCol = color.NRGBA{R: 234, G: 88, B: 12, A: 210}
			}
			drawRing(frame, lx, ly, 16, 2.5, ringCol)
		}
		if r.opts.ShowCursor {
			drawRing(frame, lx, ly, 4, 2, color.NRGBA{R: 15, G: 23, B: 42, A: 220})
		}
	}

	// Crisp Swiss dark keystroke pill in bottom-center of recorded frame
	if r.opts.ShowInputs && r.lastCombo != "" && now.Before(r.comboExpires) {
		drawKeyPill(frame, r.lastCombo)
	}
}

func drawRing(img *image.RGBA, cx, cy int, rad, thick float64, c color.NRGBA) {
	minX := max(0, int(float64(cx)-rad-thick-1))
	maxX := min(img.Bounds().Dx()-1, int(float64(cx)+rad+thick+1))
	minY := max(0, int(float64(cy)-rad-thick-1))
	maxY := min(img.Bounds().Dy()-1, int(float64(cy)+rad+thick+1))
	for y := minY; y <= maxY; y++ {
		for x := minX; x <= maxX; x++ {
			d := math.Abs(math.Hypot(float64(x-cx), float64(y-cy)) - rad)
			if d <= thick {
				a := float64(c.A) / 255.0 * (1.0 - d/(thick+0.5))
				off := y*img.Stride + x*4
				inv := 1 - a
				img.Pix[off+0] = uint8(float64(c.R)*a + float64(img.Pix[off+0])*inv)
				img.Pix[off+1] = uint8(float64(c.G)*a + float64(img.Pix[off+1])*inv)
				img.Pix[off+2] = uint8(float64(c.B)*a + float64(img.Pix[off+2])*inv)
			}
		}
	}
}

func drawKeyPill(img *image.RGBA, label string) {
	w, h := img.Bounds().Dx(), img.Bounds().Dy()
	pw := len(label)*7 + 20
	ph := 24
	if pw > w-16 || h < 48 {
		return
	}
	x0 := (w - pw) / 2
	y0 := h - ph - 14
	for y := y0; y < y0+ph; y++ {
		for x := x0; x < x0+pw; x++ {
			off := y*img.Stride + x*4
			// Dark slate pill (rgba(15, 23, 42, 0.85))
			img.Pix[off+0] = uint8(15*0.85 + float64(img.Pix[off+0])*0.15)
			img.Pix[off+1] = uint8(23*0.85 + float64(img.Pix[off+1])*0.15)
			img.Pix[off+2] = uint8(42*0.85 + float64(img.Pix[off+2])*0.15)
		}
	}
	d := &font.Drawer{
		Dst:  img,
		Src:  image.NewUniform(color.RGBA{R: 248, G: 250, B: 252, A: 255}),
		Face: basicfont.Face7x13,
		Dot:  fixed.P(x0+10, y0+16),
	}
	d.DrawString(label)
}

// TogglePause pauses or resumes frame capture.
func (r *Recorder) TogglePause() bool {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.paused = !r.paused
	return r.paused
}

// Status returns current paused state, frame count, and elapsed recording duration.
func (r *Recorder) Status() (paused bool, frameCount int, elapsed time.Duration) {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.paused, len(r.frames), r.elapsed
}

// Stop ends capture, releases GDI handles, and returns the recorded Clip.
func (r *Recorder) Stop() *Clip {
	r.mu.Lock()
	if !r.running {
		r.mu.Unlock()
		return nil
	}
	r.running = false
	close(r.stopCh)
	r.mu.Unlock()

	<-r.doneCh
	r.grabber.Close()

	r.mu.Lock()
	defer r.mu.Unlock()
	clip := &Clip{
		FPS:    r.opts.FPS,
		Width:  r.opts.Region.Dx(),
		Height: r.opts.Region.Dy(),
		Frames: r.frames,
	}
	r.frames = nil
	return clip
}
