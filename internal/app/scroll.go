package app

import (
	"fmt"
	"image"
	"log/slog"
	"math"
	"sync"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/stitch"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

type scrollSession struct {
	app      *App
	mu       sync.Mutex
	region   image.Rectangle
	scale    float64
	dir      stitch.Direction
	stitcher *stitch.Stitcher
	grabber  *winapi.ScreenGrabber

	autoScroll bool
	autoCrop   bool
	closed     bool
	stopCh     chan struct{}

	previewBmp *ui.Bitmap
	totalW     int
	totalH     int
	cropTop    int
	cropBot    int

	frameWin   *mygo.Window
	previewWin *mygo.Window
	barWin     *mygo.Window
}

// StartScrollSession begins live scrolling long-screenshot capture over physRect.
func (a *App) StartScrollSession(physRect image.Rectangle, scale float64) {
	if scale <= 0 {
		scale = 1
	}
	a.mu.Lock()
	if a.activeScroll != nil {
		a.mu.Unlock()
		return
	}
	a.mu.Unlock()

	grab, err := winapi.NewScreenGrabber(physRect)
	if err != nil {
		slog.Error("cannot start scrolling capture", "error", err)
		a.ShowToast(a.T("scroll.failed", err.Error()))
		return
	}

	s := &scrollSession{
		app:      a,
		region:   physRect,
		scale:    scale,
		dir:      stitch.Vertical,
		stitcher: stitch.New(stitch.Vertical, a.settings.AutoCropScroll),
		grabber:  grab,
		autoCrop: a.settings.AutoCropScroll,
		stopCh:   make(chan struct{}),
		totalW:   physRect.Dx(),
		totalH:   physRect.Dy(),
	}

	// Capture initial frame & hand focus back to target window underneath
	first, err := grab.GrabInto(nil)
	if err == nil {
		s.stitcher.AddFrame(first)
		s.previewBmp = ui.NewBitmap(makeThumbnail(first, 220, 420))
	}
	cx := physRect.Min.X + physRect.Dx()/2
	cy := physRect.Min.Y + physRect.Dy()/2
	winapi.ActivateWindowAt(cx, cy)

	mygo.RunOnMain(func() {
		a.mu.Lock()
		a.activeScroll = s
		a.mu.Unlock()
		s.openHUDWindows()
	})
	go s.pollLoop(first)
}

func (s *scrollSession) openHUDWindows() {
	dipX := int(math.Round(float64(s.region.Min.X) / s.scale))
	dipY := int(math.Round(float64(s.region.Min.Y) / s.scale))
	dipW := max(40, int(math.Round(float64(s.region.Dx())/s.scale)))
	dipH := max(40, int(math.Round(float64(s.region.Dy())/s.scale)))

	// 1. Transparent click-through capture frame border
	s.frameWin = mygo.NewWindow(mygo.WindowOptions{
		Title:         "PinPix Scroll Frame",
		X:             dipX - 2,
		Y:             dipY - 2,
		Width:         dipW + 4,
		Height:        dipH + 4,
		Frameless:     true,
		Transparent:   true,
		AlwaysOnTop:   true,
		SkipTaskbar:   true,
		DisableResize: true,
		DisableShadow: true,
		Hidden:        true,
		Content: ui.View(func(c *ui.Context) {
			tk := s.app.Tokens()
			c.SetTheme(tk.MyGoTheme())
			c.Root().Background(ui.Transparent)
			w, h := c.Size()
			ui.Box(c).Size(w, h).Border(2, tk.Accent).Radius(3)
		}),
	})
	s.frameWin.SetIgnoreMouseEvents(true)
	s.frameWin.SetContentProtection(true)
	s.frameWin.ShowInactive()

	// 2. Live side preview card
	prevW, prevH := 212, min(460, max(240, dipH))
	prevX := dipX + dipW + 14
	if prevX+prevW > 1880 {
		prevX = max(12, dipX-prevW-14)
	}
	s.previewWin = mygo.NewWindow(mygo.WindowOptions{
		Title:         "PinPix Scroll Preview",
		X:             prevX,
		Y:             dipY,
		Width:         prevW,
		Height:        prevH,
		Frameless:     true,
		Transparent:   true,
		AlwaysOnTop:   true,
		SkipTaskbar:   true,
		DisableResize: true,
		DisableShadow: true,
		Hidden:        true,
		Content:       ui.View(s.renderPreview),
	})
	s.previewWin.SetContentProtection(true)
	s.previewWin.ShowInactive()

	// 3. Compact Swiss floating control pill below region
	barW, barH := 520, 42
	barX := max(12, dipX+(dipW-barW)/2)
	barY := dipY + dipH + 12
	s.barWin = mygo.NewWindow(mygo.WindowOptions{
		Title:         "PinPix Scroll Controls",
		X:             barX,
		Y:             barY,
		Width:         barW,
		Height:        barH,
		Frameless:     true,
		Transparent:   true,
		AlwaysOnTop:   true,
		SkipTaskbar:   true,
		DisableResize: true,
		DisableShadow: true,
		Hidden:        true,
		Content:       ui.View(s.renderBar),
	})
	s.barWin.SetContentProtection(true)
	s.barWin.ShowInactive()
}

func (s *scrollSession) renderPreview(c *ui.Context) {
	tk := s.app.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().Background(ui.Transparent)
	w, h := c.Size()

	s.mu.Lock()
	bmp := s.previewBmp
	tw, th := s.totalW, s.totalH
	s.mu.Unlock()

	ui.Column(c).Size(w, h).Padding(10).Gap(8).
		Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(tk.RadiusXL).
		Children(func() {
			ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
				ui.Text(c, s.app.T("scroll.live_preview")).FontSize(12).FontWeight(600).TextColor(tk.ToolbarText)
				ui.Textf(c, "%d × %d", tw, th).Font(theme.FontMono).FontSize(11).TextColor(tk.Accent)
			})
			ui.Box(c).Grow(1).WidthPercent(100).Radius(7).Background(tk.SurfaceSubtle).Clip().
				Draw(func(p *ui.Painter, r ui.Rect) {
					if bmp != nil {
						p.Image(bmp, r, ui.Contain)
					}
				})
		})
}

func (s *scrollSession) renderBar(c *ui.Context) {
	tk := s.app.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().Background(ui.Transparent)
	w, h := c.Size()

	s.mu.Lock()
	auto := s.autoScroll
	ac := s.autoCrop
	horiz := s.dir == stitch.Horizontal
	s.mu.Unlock()

	pill := func(lbl string, active bool, fn func()) {
		b := ui.Row(c).Height(28).PaddingX(9).AlignItems(ui.Center).Radius(tk.RadiusSM).
			Background(ifColor(active, tk.ToolbarActiveBg, ui.Transparent)).
			Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(lbl).
			Transition(theme.MotionColorTransition).
			Children(func() {
				ui.Text(c, lbl).SingleLine().FontSize(12).FontWeight(ifInt(active, 600, 400)).
					TextColor(ifColor(active, tk.ToolbarActiveText, tk.ToolbarTextMuted))
			})
		if !active && b.Hovered() {
			b.Background(tk.ToolbarHover)
		}
		b.AnimatePose(theme.PressPose(b.Pressed(), false), theme.MotionTap)
		if b.Clicked() {
			fn()
		}
	}

	ui.Row(c).Size(w, h).PaddingX(8).Gap(4).AlignItems(ui.Center).Justify(ui.Center).
		Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(tk.RadiusXL).
		Children(func() {
			pill(ifStr(auto, s.app.T("scroll.stop_auto"), s.app.T("scroll.start_auto")), auto, func() {
				s.mu.Lock()
				s.autoScroll = !s.autoScroll
				s.mu.Unlock()
			})
			pill(ifStr(horiz, s.app.T("scroll.horizontal"), s.app.T("scroll.vertical")), horiz, func() {
				s.mu.Lock()
				if s.dir == stitch.Vertical {
					s.dir = stitch.Horizontal
				} else {
					s.dir = stitch.Vertical
				}
				s.stitcher = stitch.New(s.dir, s.autoCrop)
				s.mu.Unlock()
			})
			pill(s.app.T("scroll.auto_crop"), ac, func() {
				s.mu.Lock()
				s.autoCrop = !s.autoCrop
				s.stitcher.SetAutoCrop(s.autoCrop)
				s.mu.Unlock()
			})
			pill(s.app.T("scroll.crop_top"), false, func() {
				s.mu.Lock()
				s.cropTop += 24
				s.stitcher.SetManualCrop(s.cropTop, s.cropBot)
				s.refreshPreviewLocked()
				s.mu.Unlock()
			})
			pill(s.app.T("scroll.crop_bottom"), false, func() {
				s.mu.Lock()
				s.cropBot += 24
				s.stitcher.SetManualCrop(s.cropTop, s.cropBot)
				s.refreshPreviewLocked()
				s.mu.Unlock()
			})

			ui.Box(c).Size(1, 18).Background(tk.ToolbarDivider)

			pinB := ui.Box(c).Size(28, 28).Radius(7).Justify(ui.Center).AlignItems(ui.Center).
				Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.pin")).Tooltip(s.app.T("ov.pin")).
				Transition(theme.MotionColorTransition).
				Children(func() { ui.Icon(c, icons.Pin).Size(15, 15).TextColor(tk.ToolbarText) })
			if pinB.Hovered() {
				pinB.Background(tk.ToolbarHover)
			}
			pinB.AnimatePose(theme.PressPose(pinB.Pressed(), false), theme.MotionTap)
			if pinB.Clicked() {
				s.finish(true)
			}

			done := ui.Row(c).Height(28).PaddingX(10).Gap(4).AlignItems(ui.Center).Radius(7).
				Background(tk.Accent).InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.22)).
				Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.done")).
				Transition(theme.MotionColorTransition).
				Children(func() {
					ui.Icon(c, icons.Check).Size(13, 13).TextColor(tk.AccentText)
					ui.Text(c, s.app.T("ov.done")).SingleLine().FontSize(12).FontWeight(500).TextColor(tk.AccentText)
				})
			if done.Pressed() {
				done.Background(tk.AccentPressed)
			} else if done.Hovered() {
				done.Background(tk.AccentHover)
			}
			done.AnimatePose(theme.PressPose(done.Pressed(), false), theme.MotionTap)
			if done.Clicked() {
				s.finish(false)
			}

			cls := ui.Box(c).Size(28, 28).Radius(7).Justify(ui.Center).AlignItems(ui.Center).
				Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.cancel")).
				Transition(theme.MotionColorTransition).
				Children(func() { ui.Icon(c, icons.Close).Size(15, 15).TextColor(tk.ToolbarTextMuted) })
			if cls.Hovered() {
				cls.Background(tk.ToolbarHover)
			}
			cls.AnimatePose(theme.PressPose(cls.Pressed(), false), theme.MotionTap)
			if cls.Clicked() {
				s.close()
			}
		})
}

func (s *scrollSession) refreshPreviewLocked() {
	// View borrows the canvas only while we hold s.mu. The thumbnail owns
	// independent pixels and is safe to show during the next append.
	res := s.stitcher.View()
	if res == nil {
		return
	}
	s.totalW, s.totalH = res.Bounds().Dx(), res.Bounds().Dy()
	s.previewBmp = ui.NewBitmap(makeThumbnail(res, 200, 420))
	if s.previewWin != nil && !s.previewWin.IsDestroyed() {
		s.previewWin.Invalidate()
	}
}

func (s *scrollSession) pollLoop(scratch *image.RGBA) {
	ticker := time.NewTicker(140 * time.Millisecond)
	defer ticker.Stop()

	cx := s.region.Min.X + s.region.Dx()/2
	cy := s.region.Min.Y + s.region.Dy()/2
	stalled := 0

	for {
		select {
		case <-s.stopCh:
			return
		case <-ticker.C:
			if winapi.IsEscapeDown() {
				mygo.RunOnMain(s.close)
				return
			}
			s.mu.Lock()
			if s.closed {
				s.mu.Unlock()
				return
			}
			auto := s.autoScroll
			horiz := s.dir == stitch.Horizontal
			s.mu.Unlock()

			if auto {
				winapi.ScrollWindowAt(cx, cy, -winapi.WheelDelta*3, horiz, stalled >= 2)
				select {
				case <-s.stopCh:
					return
				case <-time.After(60 * time.Millisecond):
				}
			}
			// Never release the DIB while GrabInto is reading its pixels.
			s.mu.Lock()
			if s.closed {
				s.mu.Unlock()
				return
			}
			img, err := s.grabber.GrabInto(scratch)
			if err != nil {
				s.mu.Unlock()
				continue
			}
			scratch = img
			r := s.stitcher.AddFrame(img)
			if r.Appended || r.AutoCropped {
				stalled = 0
				s.refreshPreviewLocked()
			} else if auto {
				stalled++
				if stalled > 10 {
					s.autoScroll = false
					if s.barWin != nil && !s.barWin.IsDestroyed() {
						s.barWin.Invalidate()
					}
				}
			}
			s.mu.Unlock()
		}
	}
}

func (s *scrollSession) finish(asPin bool) {
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return
	}
	final := s.stitcher.Result()
	s.mu.Unlock()
	s.close()
	if final == nil {
		return
	}
	if asPin {
		id := s.app.recordCapture(final, "长截图")
		s.app.openOwnedImagePin(final, 140, 80, id)
		return
	}
	s.app.CopyImageToClipboard(final, fmt.Sprintf("长截图 %d×%d", final.Bounds().Dx(), final.Bounds().Dy()))
}

func (s *scrollSession) close() {
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return
	}
	s.closed = true
	close(s.stopCh)
	s.stitcher = nil
	s.previewBmp = nil
	s.mu.Unlock()

	s.grabber.Close()
	s.app.mu.Lock()
	if s.app.activeScroll == s {
		s.app.activeScroll = nil
	}
	s.app.mu.Unlock()

	for _, w := range []*mygo.Window{s.frameWin, s.previewWin, s.barWin} {
		if w != nil && !w.IsDestroyed() {
			w.Close()
		}
	}
	s.app.scheduleMemoryTrim()
}
