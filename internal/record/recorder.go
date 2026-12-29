package record

import (
	"fmt"
	"image"
	"image/color"
	"math"
	"runtime"
	"sync"
	"time"

	"github.com/klauspost/compress/s2"
	"golang.org/x/image/font"
	"golang.org/x/image/font/basicfont"
	"golang.org/x/image/math/fixed"

	"pinpix/internal/storage"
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
	Region     image.Rectangle
	FPS        int
	ShowInputs bool // Bake keystroke pills & click ripples ("录制键盘与鼠标")
	ShowCursor bool
	MaxFrames  int
}

// Recorder owns the native grabber on one OS thread. Only the capture loop
// writes the clip; Stop transfers it after the loop has released the grabber.
type Recorder struct {
	mu      sync.Mutex
	opts    Options
	count   int
	clip    *Clip
	err     error
	stopped bool
	paused  bool
	stopCh  chan struct{}
	doneCh  chan struct{}

	lastCombo    string
	comboExpires time.Time
}

type grabber interface {
	GrabInto(*image.RGBA) (*image.RGBA, error)
	Close()
}

// Start creates and starts a new screen recording session.
func Start(opts Options) (*Recorder, error) {
	return start(opts, func() (grabber, error) { return winapi.NewScreenGrabber(opts.Region) })
}

func start(opts Options, open func() (grabber, error)) (*Recorder, error) {
	opts.Region = opts.Region.Canon()
	w, h := opts.Region.Dx(), opts.Region.Dy()
	if w <= 0 || h <= 0 || w > (1<<30)/h || s2.MaxEncodedLen(w*h*4) < 0 {
		return nil, fmt.Errorf("record: invalid region %v", opts.Region)
	}
	if opts.FPS <= 0 {
		opts.FPS = 15
	}
	opts.FPS = min(opts.FPS, 30)
	if opts.MaxFrames <= 0 {
		opts.MaxFrames = opts.FPS * 120
	}
	rec := &Recorder{
		opts: opts, clip: &Clip{Width: w, Height: h, FPS: opts.FPS},
		stopCh: make(chan struct{}), doneCh: make(chan struct{}),
	}
	ready := make(chan error, 1)
	go func() {
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		defer close(rec.doneCh)
		g, err := open()
		ready <- err
		if err != nil {
			return
		}
		defer g.Close()
		rec.err = rec.loop(g)
	}()
	if err := <-ready; err != nil {
		return nil, err
	}
	return rec, nil
}

func (r *Recorder) loop(g grabber) error {
	interval := time.Second / time.Duration(r.opts.FPS)
	ticker := time.NewTicker(interval)
	defer ticker.Stop()
	writer := frameWriter{clip: r.clip, dir: storage.Default().Temp(), remaining: frameCacheBytes}
	var scratch *image.RGBA
	for {
		select {
		case <-r.stopCh:
			return nil
		case now := <-ticker.C:
			r.mu.Lock()
			paused, stopped := r.paused, r.stopped
			r.mu.Unlock()
			if stopped {
				return nil
			}
			if paused {
				continue
			}
			img, err := g.GrabInto(scratch)
			if err != nil {
				continue
			}
			scratch = img
			if r.opts.ShowInputs || r.opts.ShowCursor {
				r.overlayInputs(img, now)
			}
			if err := writer.append(img); err != nil {
				return err
			}
			r.mu.Lock()
			r.count++
			full := r.count >= r.opts.MaxFrames
			r.mu.Unlock()
			if full {
				return nil
			}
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
	return r.paused, r.count, time.Duration(r.count) * time.Second / time.Duration(r.opts.FPS)
}

// Done reports both manual stops and automatic stops (duration or storage).
func (r *Recorder) Done() <-chan struct{} { return r.doneCh }

// Err reports the storage error that ended a recording, if any.
func (r *Recorder) Err() error {
	select {
	case <-r.doneCh:
		return r.err
	default:
		return nil
	}
}

// Stop waits for the current frame to finish and returns the clip once.
func (r *Recorder) Stop() *Clip {
	r.mu.Lock()
	if r.stopped {
		r.mu.Unlock()
		return nil
	}
	r.stopped = true
	close(r.stopCh)
	r.mu.Unlock()

	<-r.doneCh
	clip := r.clip
	r.clip = nil
	return clip
}
