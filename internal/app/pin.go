package app

import (
	"fmt"
	"image"
	"image/color"
	"log/slog"
	"math"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/canvas"
	"pinpix/internal/export"
	"pinpix/internal/i18n"
	"pinpix/internal/icons"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

// PinKind identifies the four PixPin pin card types (Image, Text, Color Swatch, File).
type PinKind int

const (
	PinKindImage PinKind = iota
	PinKindText
	PinKindColor
	PinKindFile
)

// TextMarkStyle represents PixPin's document-style markings on pinned images.
type TextMarkStyle int

const (
	MarkNone TextMarkStyle = iota
	MarkHighlight
	MarkWavy
	MarkUnderline
	MarkStrike
)

// TextMark highlights a set of OCR words directly on a pinned image.
type TextMark struct {
	Style TextMarkStyle
	Rect  image.Rectangle
}

// PinWindow is an always-on-top floating desktop reference window supporting zoom,
// rotation, flip, opacity, grayscale, click-through, thumbnail collapse,
// direct OCR text selection/marking, and in-pin annotation.
type PinWindow struct {
	app       *App
	kind      PinKind
	win       *mygo.Window
	img       *image.RGBA // immutable, shared with the unmodified bitmap and OCR
	bmp       *ui.Bitmap
	historyID int

	textContent string
	colorValue  color.RGBA
	filePath    string
	fileSize    string

	baseW, baseH int
	scale        float64
	opacity      float64
	rotation     int // 0, 90, 180, 270
	flipH        bool
	grayscale    bool
	clickThrough bool
	thumbnail    bool
	hovered      bool
	resizing     bool
	position     image.Point // Last desktop pixel origin of an image pin.

	// Direct OCR text selection on pinned images (always active by default)
	ocrReady            bool
	ocrLoading          bool
	ocrCancel           chan struct{}
	ocrWords            []winapi.OCRWord
	selDragging         bool
	textHovered         bool
	selStartPt          canvas.Pt
	selEndPt            canvas.Pt
	selectedWord        map[int]bool
	selBarWin           *mygo.Window
	textMarks           []TextMark
	rightPressing       bool
	contextMenuRequests int

	// In-pin annotation mode (toggled via right-click context menu)
	annotateMode bool
	tool         canvas.Tool
	inkColor     ui.Color
	anns         []canvas.Annotation
	drawing      bool
	curAnn       canvas.Annotation

	// Transient HUD readout for scroll-wheel zoom / opacity feedback
	hudText  string
	hudSeq   int
	hudUntil time.Time
}

// OpenImagePin pins an image at (x, y) in desktop pixels.
func (a *App) OpenImagePin(img *image.RGBA, x, y int) *PinWindow {
	if img == nil || img.Bounds().Empty() {
		return nil
	}
	return a.openOwnedImagePin(canvas.CloneRGBA(img), x, y, 0)
}

// openOwnedImagePin takes ownership of a detached, zero-origin image.
func (a *App) openOwnedImagePin(img *image.RGBA, x, y, historyID int) *PinWindow {
	p := &PinWindow{
		app:          a,
		kind:         PinKindImage,
		img:          img,
		historyID:    historyID,
		bmp:          ui.NewBitmap(img),
		baseW:        img.Bounds().Dx(),
		baseH:        img.Bounds().Dy(),
		position:     image.Pt(x, y),
		scale:        1.0,
		opacity:      1.0,
		inkColor:     theme.AnnotationSwatches[0],
		selectedWord: map[int]bool{},
	}
	size := p.imageDisplaySize()
	p.createWindow(x, y, size.X, size.Y)
	return p
}

// OpenTextPin pins clipboard text as a clean Swiss note card.
func (a *App) OpenTextPin(text string) *PinWindow {
	p := &PinWindow{
		app:         a,
		kind:        PinKindText,
		textContent: text,
		baseW:       320,
		baseH:       180,
		scale:       1.0,
		opacity:     0.98,
	}
	lines := strings.Count(text, "\n") + 1
	p.baseH = min(460, max(110, lines*22+64))
	p.createWindow(160, 140, p.baseW, p.baseH)
	return p
}

// OpenColorPin pins a PixPin-style HEX/RGB/HSV/HSL color reference card.
func (a *App) OpenColorPin(c color.RGBA) *PinWindow {
	p := &PinWindow{
		app:        a,
		kind:       PinKindColor,
		colorValue: c,
		baseW:      248,
		baseH:      196,
		scale:      1.0,
		opacity:    1.0,
	}
	p.createWindow(180, 160, p.baseW, p.baseH)
	return p
}

// OpenFilePin pins a compact file reference card (filename + size + open action).
func (a *App) OpenFilePin(path string) *PinWindow {
	sz := ""
	if st, err := os.Stat(path); err == nil {
		sz = export.FormatBytes(int(st.Size()))
	}
	p := &PinWindow{
		app:      a,
		kind:     PinKindFile,
		filePath: path,
		fileSize: sz,
		baseW:    264,
		baseH:    84,
		scale:    1.0,
		opacity:  1.0,
	}
	p.createWindow(180, 180, p.baseW, p.baseH)
	return p
}

func (p *PinWindow) createWindow(x, y, w, h int) {
	mygo.RunOnMain(func() {
		imagePin := p.kind == PinKindImage
		win := mygo.NewWindow(mygo.WindowOptions{
			Title:         "PinPix Pin",
			X:             x,
			Y:             y,
			Width:         w,
			Height:        h,
			Hidden:        imagePin,
			Frameless:     true,
			Transparent:   true,
			AlwaysOnTop:   true,
			SkipTaskbar:   true,
			DisableResize: true,
			Content:       ui.View(p.render),
		})
		p.win = win
		win.OnClosed(func() {
			p.closeSelectionBar()
			if p.ocrCancel != nil {
				close(p.ocrCancel)
				p.ocrCancel = nil
			}
			p.app.mu.Lock()
			quitting := p.app.quitting
			var menuWin *mygo.Window
			if p.app.pinMenuOwner == p {
				menuWin = p.app.pinMenuWin
			}
			for i, item := range p.app.pins {
				if item == p {
					p.app.pins = slices.Delete(p.app.pins, i, i+1)
					break
				}
			}
			p.app.mu.Unlock()
			if !quitting {
				p.snapshotToClosed()
			}
			if menuWin != nil {
				p.app.closePinContextMenu(menuWin)
			}
			p.img = nil
			p.bmp = nil
			p.app.rebuildTrayMenu()
			p.app.invalidateAllWindows()
			p.app.scheduleMemoryTrim()
		})
		p.app.mu.Lock()
		p.app.pins = append(p.app.pins, p)
		p.app.mu.Unlock()
		p.app.rebuildTrayMenu()
		p.app.invalidateAllWindows()
		if imagePin {
			_, _ = winapi.PlaceFramelessWindowPixels(win.NativeHandle(), image.Rect(x, y, x+w, y+h))
			win.OnMove(func() {
				if bounds := winapi.WindowClientPixelBounds(win.NativeHandle()); !bounds.Empty() {
					p.position = bounds.Min
				} else {
					x, y := win.Position()
					p.position = image.Pt(x, y)
				}
				p.syncSelectionBar()
			})
			win.OnResize(func() {
				// Windows may suggest a new size when a drag crosses displays.
				if bounds := winapi.WindowClientPixelBounds(win.NativeHandle()); !bounds.Empty() {
					p.resizeImagePin(bounds)
				}
				p.syncSelectionBar()
			})
			win.Show()
			p.ensureOCR(false)
		}
	})
}

func (p *PinWindow) snapshotToClosed() {
	x, y := 160, 120
	if p.kind == PinKindImage {
		x, y = p.position.X, p.position.Y
	} else if p.win != nil {
		x, y = p.win.Position()
	}
	snap := ClosedPinSnapshot{
		Kind:      p.kind,
		historyID: p.historyID,
		Text:      p.textContent,
		ColorHex:  canvas.FormatColor(p.colorValue, canvas.ColorHEX),
		FilePath:  p.filePath,
		X:         x,
		Y:         y,
		Scale:     p.scale,
		Opacity:   p.opacity,
		Rotation:  p.rotation,
		FlipH:     p.flipH,
		Grayscale: p.grayscale,
	}
	if p.img != nil {
		if p.historyID != 0 {
			p.app.mu.Lock()
			for _, item := range p.app.history {
				if item.ID == p.historyID {
					snap.PNG = item.PNG
					break
				}
			}
			p.app.mu.Unlock()
		}
		if snap.PNG == nil {
			raw, err := encodeCapturePNG(p.img)
			if err != nil {
				slog.Warn("cannot encode restore snapshot", "error", err)
				return
			}
			snap.PNG = compactPNG(raw)
		}
	}
	p.app.pushClosedPin(snap)
}

func (p *PinWindow) applyWindowTransform() {
	if p.win == nil || p.win.IsDestroyed() {
		return
	}
	if p.kind == PinKindImage {
		p.resizeImagePin(winapi.WindowClientPixelBounds(p.win.NativeHandle()))
	} else if p.thumbnail {
		p.win.SetSize(76, 76)
	} else {
		p.win.SetSize(p.baseW, p.baseH)
	}
	p.win.SetOpacity(p.opacity)
	p.win.Invalidate()
	p.syncSelectionBar()
}

func (p *PinWindow) imageDisplaySize() image.Point {
	if p.thumbnail {
		return image.Pt(76, 76)
	}
	w := max(1, int(math.Round(float64(p.baseW)*p.scale)))
	h := max(1, int(math.Round(float64(p.baseH)*p.scale)))
	if p.rotation%180 != 0 {
		w, h = h, w
	}
	return image.Pt(w, h)
}

func (p *PinWindow) resizeImagePin(bounds image.Rectangle) {
	size := p.imageDisplaySize()
	if bounds.Empty() {
		p.win.SetSize(size.X, size.Y)
		return
	}
	if bounds.Size() == size || p.resizing {
		return
	}
	// Setting the native size can synchronously emit another resize event.
	p.resizing = true
	bounds.Max = bounds.Min.Add(size)
	_, _ = winapi.PlaceFramelessWindowPixels(p.win.NativeHandle(), bounds)
	p.resizing = false
}

func (p *PinWindow) rebuildBitmap() {
	if p.img == nil {
		return
	}
	src := p.img
	if len(p.anns) > 0 || p.grayscale || p.flipH {
		src = canvas.RenderFinal(p.img, p.anns, canvas.ExportStyle{})
	}
	if p.grayscale {
		for i := 0; i < len(src.Pix); i += 4 {
			l := uint8(0.299*float64(src.Pix[i]) + 0.587*float64(src.Pix[i+1]) + 0.114*float64(src.Pix[i+2]))
			src.Pix[i], src.Pix[i+1], src.Pix[i+2] = l, l, l
		}
	}
	if p.flipH {
		w, h := src.Bounds().Dx(), src.Bounds().Dy()
		for y := 0; y < h; y++ {
			for x := 0; x < w/2; x++ {
				o1 := y*src.Stride + x*4
				o2 := y*src.Stride + (w-1-x)*4
				for c := 0; c < 4; c++ {
					src.Pix[o1+c], src.Pix[o2+c] = src.Pix[o2+c], src.Pix[o1+c]
				}
			}
		}
	}
	if p.rotation%360 != 0 {
		src = rotateRGBA(src, p.rotation)
	}
	p.bmp = ui.NewBitmap(src)
	if p.win != nil && !p.win.IsDestroyed() {
		p.win.Invalidate()
	}
}

// Only background pin recognition is limited. Explicit OCR requests can start
// immediately even while a batch of new pins is waiting.
var pinOCRSlots = make(chan struct{}, 2)

func (p *PinWindow) ensureOCR(reportError bool) {
	if p.ocrReady || p.ocrLoading || p.img == nil {
		return
	}
	p.ocrLoading = true
	img := p.img
	cancel := make(chan struct{})
	p.ocrCancel = cancel
	go func() {
		select {
		case <-cancel:
			return
		case pinOCRSlots <- struct{}{}:
		}
		select {
		case <-cancel:
			<-pinOCRSlots
			return
		default:
		}
		res, err := p.app.RecognizeImage(img)
		<-pinOCRSlots
		mygo.RunOnMain(func() {
			p.ocrCancel = nil
			p.ocrLoading = false
			if p.img == nil || p.win == nil || p.win.IsDestroyed() {
				return
			}
			if err != nil {
				if reportError {
					p.app.ShowToast(err.Error())
				}
				return
			}
			p.ocrWords = makeSelectableOCRWords(res.Words)
			p.ocrReady = true
			if p.win != nil && !p.win.IsDestroyed() {
				p.win.Invalidate()
			}
		})
	}()
}

func (p *PinWindow) invalidate() {
	if p.win != nil && !p.win.IsDestroyed() {
		p.win.Invalidate()
	}
}

func (p *PinWindow) toggleAnnotateMode() {
	if p.kind != PinKindImage {
		return
	}
	p.annotateMode = !p.annotateMode
	p.drawing = false
	if p.annotateMode {
		if p.tool == canvas.ToolNone {
			p.tool = canvas.ToolArrow
		}
		p.selectedWord = nil
		p.selDragging = false
		p.textHovered = false
	}
	p.syncSelectionBar()
	p.invalidate()
}

func (p *PinWindow) rotate90() {
	if p.kind != PinKindImage {
		return
	}
	p.rotation = (p.rotation + 90) % 360
	p.rebuildBitmap()
	p.applyWindowTransform()
}

func (p *PinWindow) toggleFlipH() {
	if p.kind != PinKindImage {
		return
	}
	p.flipH = !p.flipH
	p.rebuildBitmap()
}

func (p *PinWindow) toggleGrayscale() {
	if p.kind != PinKindImage {
		return
	}
	p.grayscale = !p.grayscale
	p.rebuildBitmap()
}

func (p *PinWindow) resetActualSize() {
	if p.kind != PinKindImage {
		return
	}
	p.thumbnail = false
	p.scale = 1.0
	p.applyWindowTransform()
}

func (p *PinWindow) toggleThumbnail() {
	p.thumbnail = !p.thumbnail
	if p.thumbnail {
		p.annotateMode = false
		p.drawing = false
		p.selDragging = false
		p.textHovered = false
	}
	p.applyWindowTransform()
}

func (p *PinWindow) toggleClickThrough() {
	p.clickThrough = !p.clickThrough
	if p.clickThrough {
		p.selectedWord = nil
		p.selDragging = false
		p.closeSelectionBar()
	}
	if p.win != nil && !p.win.IsDestroyed() {
		p.win.SetIgnoreMouseEvents(p.clickThrough)
	}
	if p.app != nil {
		p.app.rebuildTrayMenu()
		p.app.invalidateAllWindows()
		if p.clickThrough {
			p.app.ShowToast(p.app.T("toast.pin_passthrough"))
		}
	}
}

func (p *PinWindow) undoAnnotation() {
	if len(p.anns) == 0 {
		return
	}
	p.anns = p.anns[:len(p.anns)-1]
	p.rebuildBitmap()
}

func (p *PinWindow) render(c *ui.Context) {
	tk := p.app.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().Background(ui.Transparent)

	w, h := c.Size()

	// Keyboard shortcuts on focused pin
	if c.Shortcut(0, ui.KeyEscape) {
		switch {
		case p.annotateMode:
			p.annotateMode = false
			p.drawing = false
		case len(p.selectedWord) > 0:
			p.selectedWord = nil
			p.syncSelectionBar()
		default:
			if p.win != nil && !p.win.IsDestroyed() {
				p.win.Close()
			}
			return
		}
	}
	if c.Shortcut(ui.Ctrl, ui.KeyC) {
		p.copySelectedOrWhole()
	}
	if c.Shortcut(ui.Ctrl, ui.KeyZ) && p.annotateMode {
		p.undoAnnotation()
	}
	if c.Shortcut(0, ui.KeyR) && p.kind == PinKindImage {
		p.rotate90()
	}
	if c.Shortcut(0, ui.KeyH) && p.kind == PinKindImage {
		p.toggleFlipH()
	}
	if c.Shortcut(0, ui.KeyG) && p.kind == PinKindImage {
		p.toggleGrayscale()
	}
	if c.Shortcut(0, ui.Key0) && p.kind == PinKindImage {
		p.resetActualSize()
	}
	if c.Shortcut(0, ui.KeyM) {
		p.toggleThumbnail()
	}
	if c.Shortcut(0, ui.KeyT) {
		p.toggleClickThrough()
	}

	root := ui.Box(c).
		Key("pin-root").
		Size(w, h).
		Radius(tk.RadiusMD).
		Border(1.5, ifColor(p.hovered, tk.Accent, tk.BorderStrong)).
		Clip().
		Transition(theme.MotionColorTransition)

	// Subtle physical spring entrance when a pin first appears
	uiEntrancePose(c, root, "pin-entered", ui.Pose{Scale: 0.96, Fade: 0.35}, theme.MotionPopover)

	root.DragWindow().HandleInput(func(ev ui.InputEvent) bool {
		return p.handleRootInput(ev, w, h)
	})
	// WindowDoubleClicked keeps the element eligible for native window dragging.
	if root.WindowDoubleClicked() && (p.thumbnail || !p.annotateMode) {
		if p.win != nil && !p.win.IsDestroyed() {
			p.win.Close()
		}
		return
	}
	p.hovered = root.Hovered()
	if !p.hovered && !p.selDragging {
		p.textHovered = false
	}

	switch p.kind {
	case PinKindText:
		p.renderTextCard(c, root, tk, w, h)
	case PinKindColor:
		p.renderColorCard(c, root, tk, w, h)
	case PinKindFile:
		p.renderFileCard(c, root, tk, w, h)
	default:
		p.renderImagePin(c, root, tk, w, h)
	}
}

func (p *PinWindow) renderImagePin(c *ui.Context, root ui.Element, tk theme.Tokens, w, h float32) {
	scX := w / float32(max(1, p.baseW))

	root.Draw(func(pt *ui.Painter, r ui.Rect) {
		if p.bmp != nil {
			pt.Image(p.bmp, r, ui.FillBox)
		}

		// Render PixPin document markings (荧光笔 / 波浪线 / 直线 / 删除线)
		for _, mk := range p.textMarks {
			mr := p.imageRectToView(mk.Rect, w, h)
			switch mk.Style {
			case MarkHighlight:
				pt.Fill(mr, ui.RGBA(250, 204, 21, 0.42), 2)
			case MarkUnderline:
				pt.Line(mr.X, mr.Y+mr.H, mr.X+mr.W, mr.Y+mr.H, 2, tk.Accent)
			case MarkStrike:
				pt.Line(mr.X, mr.Y+mr.H/2, mr.X+mr.W, mr.Y+mr.H/2, 2, tk.Danger)
			case MarkWavy:
				var pts [][2]float32
				for x := mr.X; x <= mr.X+mr.W; x += 4 {
					dy := float32(2)
					if int(x/4)%2 == 0 {
						dy = -2
					}
					pts = append(pts, [2]float32{x, mr.Y + mr.H + dy})
				}
				if len(pts) > 1 {
					pt.StrokePolyline(pts, 1.6, tk.ActionOrange)
				}
			}
		}

		// Highlight selected OCR words directly on pin
		if p.ocrReady && !p.thumbnail {
			for i, wd := range p.ocrWords {
				if !p.selectedWord[i] {
					continue
				}
				wr := p.imageRectToView(wd.Rect, w, h)
				pt.Fill(wr, tk.Accent.Alpha(0.32), 2)
			}
		}

		// Live in-pin annotation preview
		if p.drawing {
			canvas.PaintAnnotations(pt, []canvas.Annotation{p.curAnn}, -1, 0, 0, scX)
		}
	}).Children(func() {
		// Default mode seamlessly combines window dragging (blank pixels or Alt+drag)
		// and direct OCR text selection (pressing on recognized text) with zero
		// mode-switch buttons. HandleInput does not set interactive flags, so any
		// unhandled primary press falls through to root.DragWindow().
		if !p.thumbnail {
			surface := ui.Box(c).Absolute().Size(w, h).
				HandleInput(func(ev ui.InputEvent) bool { return p.handlePinInput(ev, w, h) })
			if p.annotateMode {
				surface.Cursor(ui.CursorCrosshair)
			} else if p.ocrReady && c.Modifiers()&ui.Alt == 0 && (p.textHovered || p.selDragging) {
				surface.Cursor(ui.CursorText)
			}
		}

		// When hosted in a real OS window, the selection toolbar floats cleanly
		// outside the pin via syncSelectionBar() so it never occludes pin text.
		// In headless test rendering (p.win == nil), only draw inline when there
		// is clear non-overlapping room away from recognized OCR text.
		if p.win == nil && !p.thumbnail && !p.annotateMode && len(p.selectedWord) > 0 {
			if show, atTop := p.inlineSelectionBarPlacement(w, h); show {
				p.renderSelectionBar(c, tk, atTop)
			}
		}

		// Compact annotation controls appear only while annotation mode is toggled on via right-click menu.
		if !p.thumbnail && p.annotateMode && w >= 200 && h >= 56 {
			p.renderAnnotateBar(c, tk)
		}

		// Transient precision readout pill while zooming or adjusting opacity
		if !p.thumbnail && p.hudText != "" && time.Now().Before(p.hudUntil) && w >= 72 && h >= 40 {
			ui.Row(c).
				Key("pin-hud-badge").
				Absolute().Top(8).Right(8).
				Height(22).PaddingX(8).
				AlignItems(ui.Center).Justify(ui.Center).
				Radius(tk.RadiusPill).
				Background(tk.BadgeBg).
				Border(1, tk.BadgeBorder).
				InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
				PassThrough().
				Transition(ui.ElementTransition{
					Animation: &theme.MotionFade,
					Enter:     &ui.Motion{Opacity: 0},
					Exit:      &ui.Motion{Opacity: 0},
				}).
				Children(func() {
					ui.Text(c, p.hudText).SingleLine().Font(theme.FontMono).FontSize(10.5).FontWeight(600).TextColor(tk.BadgeText)
				})
		}
	})
}

const (
	pinSelBarH        float32 = 30
	pinSelBarGap      float32 = 8
	pinSelBarOuterPad float32 = 12
)

func (p *PinWindow) selectionBarWidth() float32 {
	if p.app != nil && p.app.Locale() == i18n.LocaleEn {
		return 372
	}
	return 316
}

// placePinSelectionBarRect positions the external floating selection toolbar
// strictly outside pinBounds (below by default, flipping above near the screen
// bottom) so OCR text on small or compact pins is never occluded.
func placePinSelectionBarRect(pinBounds, work image.Rectangle, scale float64, barW, barH, gap, outerPad float32) image.Rectangle {
	if scale <= 0 {
		scale = 1
	}
	bw := max(1, int(math.Round(float64(barW)*scale)))
	bh := max(1, int(math.Round(float64(barH)*scale)))
	g := max(2, int(math.Round(float64(gap)*scale)))
	pad := max(0, int(math.Round(float64(outerPad)*scale)))

	x := pinBounds.Min.X
	y := pinBounds.Max.Y + g
	if !work.Empty() {
		if y+bh > work.Max.Y {
			above := pinBounds.Min.Y - g - bh
			if above >= work.Min.Y {
				y = above
			} else {
				y = max(work.Min.Y, work.Max.Y-bh)
			}
		}
		if x+bw > work.Max.X {
			x = work.Max.X - bw
		}
		if x < work.Min.X {
			x = work.Min.X
		}
	}
	return image.Rect(x-pad, y-pad, x+bw+pad, y+bh+pad)
}

func (p *PinWindow) inlineSelectionBarPlacement(w, h float32) (show bool, atTop bool) {
	if w < 260 || h < 120 {
		return false, false
	}
	overlaps := func(y0, y1 float32) bool {
		for _, wd := range p.ocrWords {
			r := p.imageRectToView(wd.Rect, w, h)
			if r.Y+r.H > y0 && r.Y < y1 {
				return true
			}
		}
		return false
	}
	if !overlaps(h-pinSelBarH-12, h-4) {
		return true, false
	}
	if !overlaps(4, pinSelBarH+12) {
		return true, true
	}
	return false, false
}

func (p *PinWindow) closeSelectionBar() {
	w := p.selBarWin
	p.selBarWin = nil
	if w != nil && !w.IsDestroyed() {
		w.Close()
	}
}

func (p *PinWindow) syncSelectionBar() {
	need := p.win != nil && !p.win.IsDestroyed() && mygo.App.IsReady() &&
		!p.thumbnail && !p.annotateMode && !p.clickThrough && len(p.selectedWord) > 0
	if !need {
		p.closeSelectionBar()
		return
	}
	pinBounds := winapi.WindowClientPixelBounds(p.win.NativeHandle())
	if pinBounds.Empty() {
		sz := p.imageDisplaySize()
		pinBounds = image.Rect(p.position.X, p.position.Y, p.position.X+sz.X, p.position.Y+sz.Y)
	}
	work, scale := monitorForPoint(pinBounds.Min)
	barW := p.selectionBarWidth()
	bounds := placePinSelectionBarRect(pinBounds, work, scale, barW, pinSelBarH, pinSelBarGap, pinSelBarOuterPad)
	winW := int(math.Ceil(float64(barW + pinSelBarOuterPad*2)))
	winH := int(math.Ceil(float64(pinSelBarH + pinSelBarOuterPad*2)))

	if p.selBarWin == nil || p.selBarWin.IsDestroyed() {
		barWin := mygo.NewWindow(mygo.WindowOptions{
			Title:         "PinPix Selection Bar",
			X:             bounds.Min.X,
			Y:             bounds.Min.Y,
			Width:         winW,
			Height:        winH,
			Hidden:        true,
			Frameless:     true,
			Transparent:   true,
			AlwaysOnTop:   true,
			SkipTaskbar:   true,
			DisableResize: true,
			DisableShadow: true,
			Content:       ui.View(p.renderExternalSelectionBar),
		})
		barWin.SetContentProtection(true)
		p.selBarWin = barWin
		_, _ = winapi.PlaceFramelessWindowPixels(barWin.NativeHandle(), bounds)
		barWin.ShowInactive()
		return
	}
	_, _ = winapi.PlaceFramelessWindowPixels(p.selBarWin.NativeHandle(), bounds)
	p.selBarWin.Invalidate()
}

func (p *PinWindow) renderExternalSelectionBar(c *ui.Context) {
	tk := p.app.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().Background(ui.Transparent)
	w, h := c.Size()
	ui.Box(c).Size(w, h).Background(ui.Transparent).Children(func() {
		p.renderSelectionBarRow(c, tk).Absolute().Left(pinSelBarOuterPad).Top(pinSelBarOuterPad)
	})
}

func (p *PinWindow) renderSelectionBar(c *ui.Context, tk theme.Tokens, atTop bool) {
	bar := p.renderSelectionBarRow(c, tk).Absolute().Left(8)
	if atTop {
		bar.Top(8)
	} else {
		bar.Bottom(8)
	}
}

func (p *PinWindow) renderSelectionBarRow(c *ui.Context, tk theme.Tokens) ui.Element {
	return ui.Row(c).
		Height(pinSelBarH).PaddingX(6).Gap(3).AlignItems(ui.Center).
		Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(tk.RadiusMD).Shadow(0, 6, 18, 0, tk.ToolbarShadow).
		Children(func() {
			action := func(lbl string, fn func()) {
				b := ui.Row(c).Height(22).PaddingX(7).AlignItems(ui.Center).Radius(tk.RadiusSM).
					Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(lbl).
					Children(func() { ui.Text(c, lbl).SingleLine().FontSize(11.5).FontWeight(500).TextColor(tk.ToolbarText) })
				if b.Hovered() {
					b.Background(tk.ToolbarHover)
				}
				if b.Clicked() {
					fn()
				}
			}
			action(p.app.T("pin.copy_text"), p.copySelectedText)
			action(p.app.T("pin.mark_highlight"), func() { p.addMarkToSelection(MarkHighlight) })
			action(p.app.T("pin.mark_wavy"), func() { p.addMarkToSelection(MarkWavy) })
			action(p.app.T("pin.mark_underline"), func() { p.addMarkToSelection(MarkUnderline) })
			action(p.app.T("pin.mark_strike"), func() { p.addMarkToSelection(MarkStrike) })
		})
}

func (p *PinWindow) renderAnnotateBar(c *ui.Context, tk theme.Tokens) {
	ui.Row(c).
		Absolute().Bottom(8).Left(8).
		Height(32).PaddingX(6).Gap(3).AlignItems(ui.Center).
		Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(tk.RadiusMD).Shadow(0, 6, 18, 0, tk.ToolbarShadow).
		Children(func() {
			toolBtn := func(t canvas.Tool, ic *ui.SVG, lbl string) {
				active := p.tool == t
				b := ui.Box(c).Size(24, 24).Radius(tk.RadiusSM).Justify(ui.Center).AlignItems(ui.Center).
					Background(ifColor(active, tk.ToolbarActiveBg, ui.Transparent)).
					Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(lbl).Tooltip(lbl).
					Children(func() {
						ui.Icon(c, ic).Size(13, 13).TextColor(ifColor(active, tk.ToolbarActiveText, tk.ToolbarText))
					})
				if !active && b.Hovered() {
					b.Background(tk.ToolbarHover)
				}
				if b.Clicked() {
					p.tool = t
				}
			}
			toolBtn(canvas.ToolArrow, icons.ToolArrow, p.app.T("pin.annotate_arrow"))
			toolBtn(canvas.ToolBrush, icons.ToolBrush, p.app.T("pin.annotate_brush"))
			toolBtn(canvas.ToolRect, icons.ToolRect, p.app.T("pin.annotate_rect"))

			ui.Box(c).Width(1).Height(14).Margin(0, 2, 0, 2).Background(tk.ToolbarDivider)

			undo := ui.Box(c).Size(24, 24).Radius(tk.RadiusSM).Justify(ui.Center).AlignItems(ui.Center).
				Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(p.app.T("pin.annotate_undo")).
				Disabled(len(p.anns) == 0).
				Children(func() {
					col := tk.ToolbarText
					if len(p.anns) == 0 {
						col = tk.TextMuted.Alpha(0.45)
					}
					ui.Icon(c, icons.Undo).Size(13, 13).TextColor(col)
				})
			if len(p.anns) > 0 && undo.Hovered() {
				undo.Background(tk.ToolbarHover)
			}
			if len(p.anns) > 0 && undo.Clicked() {
				p.undoAnnotation()
			}

			done := ui.Row(c).Height(22).PaddingX(8).Gap(4).AlignItems(ui.Center).
				Radius(tk.RadiusSM).Background(tk.Accent).
				Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(p.app.T("pin.annotate_done")).
				Children(func() {
					ui.Icon(c, icons.Check).Size(11.5, 11.5).TextColor(tk.AccentText)
					ui.Text(c, p.app.T("pin.annotate_done")).SingleLine().FontSize(11.5).FontWeight(500).TextColor(tk.AccentText)
				})
			if done.Hovered() {
				done.Background(tk.AccentHover)
			}
			if done.Clicked() {
				p.annotateMode = false
				p.drawing = false
			}
		})
}

func (p *PinWindow) renderTextCard(c *ui.Context, root ui.Element, tk theme.Tokens, w, h float32) {
	root.Background(tk.ToolbarBg).InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).Children(func() {
		ui.Column(c).Size(w, h).Padding(14).Gap(8).Children(func() {
			ui.Text(c, p.app.T("pin.text_card")).FontSize(11).FontWeight(600).TextColor(tk.TextMuted)
			ui.Scroll(c).Grow(1).WidthPercent(100).Children(func() {
				ui.Text(c, p.textContent).FontSize(13).TextColor(tk.ToolbarText).Selectable()
			})
		})
	})
}

func (p *PinWindow) renderColorCard(c *ui.Context, root ui.Element, tk theme.Tokens, w, h float32) {
	swCol := ui.RGB(p.colorValue.R, p.colorValue.G, p.colorValue.B)
	details := canvas.ColorDetails(p.colorValue)
	root.Background(tk.ToolbarBg).InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).Children(func() {
		ui.Column(c).Size(w, h).Children(func() {
			ui.Box(c).WidthPercent(100).Height(58).Background(swCol)
			ui.Column(c).Padding(10).Gap(4).Children(func() {
				for _, kv := range details {
					row := ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).
						Height(24).PaddingX(6).Radius(6).Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(kv[1]).
						Transition(theme.MotionColorTransition).
						Children(func() {
							ui.Text(c, kv[0]).Font(theme.FontMono).FontSize(10.5).FontWeight(600).TextColor(tk.TextMuted)
							ui.Text(c, kv[1]).Font(theme.FontMono).FontSize(11.5).TextColor(tk.ToolbarText)
						})
					if row.Hovered() {
						row.Background(tk.ToolbarHover)
					}
					row.AnimatePose(theme.PressPose(row.Pressed(), false), theme.MotionTap)
					if row.Clicked() {
						mygo.Clipboard.WriteText(kv[1])
						p.app.ShowToast(p.app.T("toast.copied_color", kv[1]))
					}
				}
			})
		})
	})
}

func (p *PinWindow) renderFileCard(c *ui.Context, root ui.Element, tk theme.Tokens, w, h float32) {
	base := filepath.Base(p.filePath)
	ext := strings.ToUpper(strings.TrimPrefix(filepath.Ext(p.filePath), "."))
	if ext == "" {
		ext = "FILE"
	}
	root.Background(tk.ToolbarBg).InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).Children(func() {
		ui.Row(c).Size(w, h).Padding(14).Gap(12).AlignItems(ui.Center).Children(func() {
			ui.Box(c).Size(44, 44).Radius(tk.RadiusMD).Background(tk.SurfaceSubtle).
				Border(1, tk.ToolbarBorder).InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
				Justify(ui.Center).AlignItems(ui.Center).
				Children(func() {
					ui.Text(c, ext).FontSize(11).FontWeight(700).TextColor(tk.ToolbarText)
				})
			ui.Column(c).Grow(1).Gap(3).Children(func() {
				ui.Text(c, truncateRunes(base, 20)).FontSize(13).FontWeight(600).TextColor(tk.ToolbarText)
				ui.Text(c, p.fileSize).FontSize(11.5).TextColor(tk.TextMuted)
			})
		})
	})
}

func (p *PinWindow) showHUDReadout(text string) {
	p.hudText = text
	p.hudSeq++
	seq := p.hudSeq
	p.hudUntil = time.Now().Add(900 * time.Millisecond)
	p.invalidate()
	time.AfterFunc(920*time.Millisecond, func() {
		mygo.RunOnMain(func() {
			if p.hudSeq == seq {
				p.hudText = ""
				p.invalidate()
			}
		})
	})
}

func (p *PinWindow) handleRootInput(ev ui.InputEvent, w, h float32) bool {
	if ev.Kind == ui.InputScroll {
		if (ev.Mods & ui.Ctrl) != 0 {
			// Ctrl + Scroll adjusts opacity cleanly
			delta := 0.08
			if ev.DY > 0 {
				delta = -0.08
			}
			p.opacity = math.Max(0.2, math.Min(1.0, p.opacity+delta))
			if p.win != nil && !p.win.IsDestroyed() {
				p.win.SetOpacity(p.opacity)
			}
			p.showHUDReadout(fmt.Sprintf("%d%%", int(math.Round(p.opacity*100))))
			return true
		}
		if p.kind == PinKindImage && !p.thumbnail {
			factor := 1.08
			if ev.DY > 0 {
				factor = 1.0 / 1.08
			}
			p.scale = math.Max(0.25, math.Min(4.0, p.scale*factor))
			p.applyWindowTransform()
			p.showHUDReadout(fmt.Sprintf("%d%%", int(math.Round(p.scale*100))))
			return true
		}
	}

	if ev.Button == 1 {
		switch ev.Kind {
		case ui.InputPointerDown:
			p.rightPressing = true
			return true
		case ui.InputPointerUp:
			if p.rightPressing {
				p.rightPressing = false
				if !ev.Canceled {
					p.openContextMenu()
				}
				return true
			}
		}
	}
	return false
}

func (p *PinWindow) handlePinInput(ev ui.InputEvent, w, h float32) bool {
	if p.handleRootInput(ev, w, h) {
		return true
	}

	if p.kind != PinKindImage || p.thumbnail || p.baseW <= 0 || p.baseH <= 0 {
		return false
	}
	pt := p.viewPointToImage(ev.X, ev.Y, w, h)
	imgX, imgY := pt.X, pt.Y

	// Alt always leaves a new press to the native window-drag region.
	if ev.Kind == ui.InputPointerDown && ev.Mods&ui.Alt != 0 {
		return false
	}

	// Default mode: pressing directly on OCR text selects text; pressing on
	// blank pixels leaves the press to root.DragWindow() so the pin moves
	// immediately without any mode-switch button.
	if !p.annotateMode && p.ocrReady {
		switch ev.Kind {
		case ui.InputPointerDown:
			if ev.Button == 0 {
				if idx := p.wordAtPoint(pt); idx >= 0 {
					if ev.Clicks >= 2 {
						p.selDragging = false
						p.selectLineOfWord(idx)
						return true
					}
					p.selDragging = true
					p.selStartPt = pt
					p.selEndPt = pt
					p.updateWordSelection()
					return true
				}
				if len(p.selectedWord) > 0 {
					p.selectedWord = nil
					p.syncSelectionBar()
					p.invalidate()
				}
				return false
			}
		case ui.InputPointerMove:
			if p.selDragging {
				p.selEndPt = pt
				p.updateWordSelection()
				return true
			}
			overText := ev.Mods&ui.Alt == 0 && p.wordAtPoint(pt) >= 0
			if p.textHovered != overText {
				p.textHovered = overText
				return true
			}
		case ui.InputPointerUp:
			if p.selDragging && ev.Button == 0 {
				p.selDragging = false
				if !ev.Canceled {
					p.selEndPt = pt
					p.updateWordSelection()
				}
				return true
			}
		}
	}

	if p.annotateMode {
		switch ev.Kind {
		case ui.InputPointerDown:
			if ev.Button == 0 {
				p.drawing = true
				p.curAnn = canvas.Annotation{
					Tool:        p.tool,
					Color:       canvas.UIToNRGBA(p.inkColor),
					StrokeWidth: 3,
					Start:       canvas.Pt{X: imgX, Y: imgY},
					End:         canvas.Pt{X: imgX, Y: imgY},
					Points:      []canvas.Pt{{X: imgX, Y: imgY}},
				}
				return true
			}
		case ui.InputPointerMove:
			if p.drawing {
				p.curAnn.End = canvas.Pt{X: imgX, Y: imgY}
				p.curAnn.Points = append(p.curAnn.Points, canvas.Pt{X: imgX, Y: imgY})
				return true
			}
		case ui.InputPointerUp:
			if p.drawing && ev.Button == 0 {
				p.drawing = false
				if !ev.Canceled {
					p.anns = append(p.anns, p.curAnn)
					p.rebuildBitmap()
				}
				return true
			}
		}
	}
	return false
}

func (p *PinWindow) selectLineOfWord(idx int) {
	if idx < 0 || idx >= len(p.ocrWords) {
		return
	}
	line := p.ocrWords[idx].Line
	p.selectedWord = map[int]bool{}
	for i, w := range p.ocrWords {
		if w.Line == line {
			p.selectedWord[i] = true
		}
	}
	p.syncSelectionBar()
}

func (p *PinWindow) updateWordSelection() {
	// Include the endpoint pixel so clicks and perfectly horizontal or
	// vertical drags still select text instead of producing an empty rect.
	sel := image.Rect(
		int(math.Floor(math.Min(p.selStartPt.X, p.selEndPt.X))),
		int(math.Floor(math.Min(p.selStartPt.Y, p.selEndPt.Y))),
		int(math.Floor(math.Max(p.selStartPt.X, p.selEndPt.X)))+1,
		int(math.Floor(math.Max(p.selStartPt.Y, p.selEndPt.Y)))+1,
	)
	p.selectedWord = map[int]bool{}
	for i, w := range p.ocrWords {
		if !sel.Intersect(w.Rect).Empty() {
			p.selectedWord[i] = true
		}
	}
	p.syncSelectionBar()
}

func (p *PinWindow) copySelectedText() {
	var selected []winapi.OCRWord
	for i, w := range p.ocrWords {
		if p.selectedWord[i] {
			selected = append(selected, w)
		}
	}
	if len(selected) == 0 {
		return
	}
	var b strings.Builder
	for i, w := range selected {
		if i > 0 {
			b.WriteString(selectionTextSeparator(selected[i-1], w))
		}
		b.WriteString(w.Text)
	}
	txt := b.String()
	if txt != "" {
		mygo.Clipboard.WriteText(txt)
		p.app.ShowToast(p.app.T("toast.copied_text"))
	}
}

func (p *PinWindow) addMarkToSelection(st TextMarkStyle) {
	for i, w := range p.ocrWords {
		if p.selectedWord[i] {
			p.textMarks = append(p.textMarks, TextMark{Style: st, Rect: w.Rect})
		}
	}
	p.selectedWord = map[int]bool{}
	p.syncSelectionBar()
	p.invalidate()
}

func (p *PinWindow) copyWholeImage() {
	if p.img != nil {
		final := p.img
		if len(p.anns) > 0 {
			final = canvas.RenderFinal(p.img, p.anns, canvas.ExportStyle{})
		}
		p.app.CopyImageToClipboardOnly(final)
	}
}

func (p *PinWindow) copySelectedOrWhole() {
	if len(p.selectedWord) > 0 {
		p.copySelectedText()
		return
	}
	switch p.kind {
	case PinKindText:
		mygo.Clipboard.WriteText(p.textContent)
		p.app.ShowToast(p.app.T("toast.copied_text"))
	case PinKindColor:
		hex := canvas.FormatColor(p.colorValue, canvas.ColorHEX)
		mygo.Clipboard.WriteText(hex)
		p.app.ShowToast(p.app.T("toast.copied_color", hex))
	case PinKindFile:
		if p.filePath != "" {
			mygo.Clipboard.WriteText(p.filePath)
			p.app.ShowToast(p.app.T("toast.copied"))
		}
	case PinKindImage:
		p.copyWholeImage()
	}
}

func rotateRGBA(src *image.RGBA, deg int) *image.RGBA {
	w, h := src.Bounds().Dx(), src.Bounds().Dy()
	switch deg % 360 {
	case 90:
		dst := image.NewRGBA(image.Rect(0, 0, h, w))
		for y := 0; y < h; y++ {
			for x := 0; x < w; x++ {
				so := y*src.Stride + x*4
				do := x*dst.Stride + (h-1-y)*4
				copy(dst.Pix[do:do+4], src.Pix[so:so+4])
			}
		}
		return dst
	case 180:
		dst := image.NewRGBA(image.Rect(0, 0, w, h))
		for y := 0; y < h; y++ {
			for x := 0; x < w; x++ {
				so := y*src.Stride + x*4
				do := (h-1-y)*dst.Stride + (w-1-x)*4
				copy(dst.Pix[do:do+4], src.Pix[so:so+4])
			}
		}
		return dst
	case 270:
		dst := image.NewRGBA(image.Rect(0, 0, h, w))
		for y := 0; y < h; y++ {
			for x := 0; x < w; x++ {
				so := y*src.Stride + x*4
				do := (w-1-x)*dst.Stride + y*4
				copy(dst.Pix[do:do+4], src.Pix[so:so+4])
			}
		}
		return dst
	default:
		return src
	}
}

var _ = fmt.Sprintf
