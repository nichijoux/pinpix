package app

import (
	"bytes"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"math"
	"os"
	"path/filepath"
	"strings"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/canvas"
	"pinpix/internal/export"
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
	app  *App
	kind PinKind
	win  *mygo.Window
	img  *image.RGBA
	bmp  *ui.Bitmap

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

	// Direct OCR text selection on pinned images
	ocrReady     bool
	ocrLoading   bool
	ocrWords     []winapi.OCRWord
	selectMode   bool
	selDragging  bool
	textHovered  bool
	selStartPt   canvas.Pt
	selEndPt     canvas.Pt
	selectedWord map[int]bool
	textMarks    []TextMark

	// In-pin annotation mode
	annotateMode bool
	tool         canvas.Tool
	inkColor     ui.Color
	anns         []canvas.Annotation
	drawing      bool
	curAnn       canvas.Annotation
}

// OpenImagePin pins an image at (x, y) in desktop pixels.
func (a *App) OpenImagePin(img *image.RGBA, x, y int) *PinWindow {
	if img == nil || img.Bounds().Empty() {
		return nil
	}
	p := &PinWindow{
		app:          a,
		kind:         PinKindImage,
		img:          canvas.CloneRGBA(img),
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
			p.snapshotToClosed()
			p.app.mu.Lock()
			for i, item := range p.app.pins {
				if item == p {
					p.app.pins = append(p.app.pins[:i], p.app.pins[i+1:]...)
					break
				}
			}
			p.app.mu.Unlock()
			p.img = nil
			p.bmp = nil
			p.app.scheduleMemoryTrim()
		})
		p.app.mu.Lock()
		p.app.pins = append(p.app.pins, p)
		p.app.mu.Unlock()
		if imagePin {
			_, _ = winapi.PlaceFramelessWindowPixels(win.NativeHandle(), image.Rect(x, y, x+w, y+h))
			win.OnMove(func() {
				if bounds := winapi.WindowClientPixelBounds(win.NativeHandle()); !bounds.Empty() {
					p.position = bounds.Min
				} else {
					x, y := win.Position()
					p.position = image.Pt(x, y)
				}
			})
			win.OnResize(func() {
				// Windows may suggest a new size when a drag crosses displays.
				if bounds := winapi.WindowClientPixelBounds(win.NativeHandle()); !bounds.Empty() {
					p.resizeImagePin(bounds)
				}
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
		var buf bytes.Buffer
		_ = png.Encode(&buf, p.img)
		snap.PNG = buf.Bytes()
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
	src := canvas.RenderFinal(p.img, p.anns, canvas.ExportStyle{})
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

func (p *PinWindow) ensureOCR(reportError bool) {
	if p.ocrReady || p.ocrLoading || p.img == nil {
		return
	}
	p.ocrLoading = true
	imgCopy := canvas.CloneRGBA(p.img)
	go func() {
		res, err := p.app.RecognizeImage(imgCopy)
		mygo.RunOnMain(func() {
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

func (p *PinWindow) render(c *ui.Context) {
	tk := p.app.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().Background(ui.Transparent)

	w, h := c.Size()

	// Keyboard shortcuts on focused pin
	if c.Shortcut(0, ui.KeyEscape) {
		p.win.Close()
		return
	}
	if c.Shortcut(ui.Ctrl, ui.KeyC) {
		p.copySelectedOrWhole()
	}
	if c.Shortcut(0, ui.KeyR) && p.kind == PinKindImage {
		p.rotation = (p.rotation + 90) % 360
		p.rebuildBitmap()
		p.applyWindowTransform()
	}
	if c.Shortcut(0, ui.KeyH) && p.kind == PinKindImage {
		p.flipH = !p.flipH
		p.rebuildBitmap()
	}
	if c.Shortcut(0, ui.KeyG) && p.kind == PinKindImage {
		p.grayscale = !p.grayscale
		p.rebuildBitmap()
	}
	if c.Shortcut(0, ui.KeyM) {
		p.thumbnail = !p.thumbnail
		p.applyWindowTransform()
	}
	if c.Shortcut(0, ui.KeyT) {
		p.clickThrough = !p.clickThrough
		p.win.SetIgnoreMouseEvents(p.clickThrough)
		if p.clickThrough {
			p.app.ShowToast(p.app.T("toast.pin_passthrough"))
		}
	}

	root := ui.Box(c).
		Size(w, h).
		Radius(tk.RadiusMD).
		Border(1.5, ifColor(p.hovered, tk.Accent, tk.BorderStrong)).
		Clip()

	root.DragWindow().HandleInput(func(ev ui.InputEvent) bool {
		return ev.Kind == ui.InputScroll && p.handlePinInput(ev, w, h)
	})
	// WindowDoubleClicked keeps the element eligible for native window dragging.
	if root.WindowDoubleClicked() && (p.thumbnail || !p.selectMode && !p.annotateMode) {
		p.win.Close()
		return
	}
	p.hovered = root.Hovered()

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
		// Normal image mode has no input layer: the root DragWindow above
		// receives every primary drag, including drags that start on OCR text.
		// Selection and annotation are explicit modes and temporarily take
		// over the image surface only while they are active.
		if !p.thumbnail && (p.selectMode || p.annotateMode) {
			ui.Box(c).Absolute().Size(w, h).
				HandleInput(func(ev ui.InputEvent) bool { return p.handlePinInput(ev, w, h) })
		}

		// Leave very small pins clear so there is room to grab the image.
		if w >= 222 && h >= 42 && !p.thumbnail && (p.hovered || p.selectMode || p.annotateMode || len(p.selectedWord) > 0) {
			p.renderPinHoverBar(c, tk, w)
		}
	})
}

func (p *PinWindow) renderPinHoverBar(c *ui.Context, tk theme.Tokens, w float32) {
	btn := func(ic *ui.SVG, tip string, active bool, fn func()) {
		b := ui.Box(c).Size(24, 24).Radius(5).Justify(ui.Center).AlignItems(ui.Center).
			Background(ifColor(active, tk.ToolbarActiveBg, ui.Transparent)).
			Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(tip).Tooltip(tip).
			Children(func() {
				ui.Icon(c, ic).Size(13, 13).TextColor(ifColor(active, tk.ToolbarActiveText, tk.ToolbarText))
			})
		if !active && b.Hovered() {
			b.Background(tk.ToolbarHover)
		}
		if b.Clicked() {
			fn()
		}
	}

	ui.Row(c).
		Absolute().Top(6).Right(6).
		Height(30).PaddingX(5).Gap(2).AlignItems(ui.Center).
		Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).Radius(tk.RadiusMD).
		Shadow(0, 4, 14, 0, tk.ToolbarShadow).
		Children(func() {
			btn(icons.OCR, p.app.T("pin.select_text"), p.selectMode, func() {
				p.selectMode = !p.selectMode
				p.annotateMode = false
				if p.selectMode {
					p.ensureOCR(true)
				}
			})
			btn(icons.ToolBrush, p.app.T("pin.annotate"), p.annotateMode, func() {
				p.annotateMode = !p.annotateMode
				p.selectMode = false
				if p.annotateMode {
					p.tool = canvas.ToolArrow
					p.selectedWord = nil
				}
			})
			btn(icons.Translate, p.app.T("ov.ai_translate"), false, func() { p.app.OpenAIWindow(p.img, ai.TaskTranslate) })
			btn(icons.Rotate, p.app.T("pin.rotate"), false, func() {
				p.rotation = (p.rotation + 90) % 360
				p.rebuildBitmap()
				p.applyWindowTransform()
			})
			btn(icons.FlipH, p.app.T("pin.flip_h"), p.flipH, func() {
				p.flipH = !p.flipH
				p.rebuildBitmap()
			})
			btn(icons.Copy, p.app.T("home.copy"), false, p.copySelectedOrWhole)
			btn(icons.Save, p.app.T("home.export_preview"), false, func() { p.app.OpenExportPreview(p.img, p.anns) })
			btn(icons.Close, p.app.T("pin.close_tip"), false, func() { p.win.Close() })
		})

	// When OCR words are selected on the pinned image, show PixPin's Copy / Highlight / Wavy / Line / Strike mini-bar!
	if !p.annotateMode && len(p.selectedWord) > 0 && w >= 200 {
		ui.Row(c).
			Absolute().Bottom(8).Left(8).
			Height(30).PaddingX(8).Gap(6).AlignItems(ui.Center).
			Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).Radius(tk.RadiusMD).
			Children(func() {
				action := func(lbl string, fn func()) {
					b := ui.Row(c).Height(22).PaddingX(6).AlignItems(ui.Center).Radius(4).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(lbl).
						Children(func() { ui.Text(c, lbl).FontSize(11.5).TextColor(tk.ToolbarText) })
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
}

func (p *PinWindow) renderTextCard(c *ui.Context, root ui.Element, tk theme.Tokens, w, h float32) {
	root.Background(tk.Surface).Children(func() {
		ui.Column(c).Size(w, h).Padding(14).Gap(8).Children(func() {
			ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
				ui.Text(c, "文本贴图").FontSize(11).FontWeight(600).TextColor(tk.Accent)
				ui.Row(c).Gap(4).Children(func() {
					cp := ui.Box(c).Size(22, 22).Radius(4).Justify(ui.Center).AlignItems(ui.Center).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label("复制").
						Children(func() { ui.Icon(c, icons.Copy).Size(12, 12).TextColor(tk.TextSecondary) })
					if cp.Clicked() {
						mygo.Clipboard.WriteText(p.textContent)
						p.app.ShowToast("已复制文本")
					}
					cl := ui.Box(c).Size(22, 22).Radius(4).Justify(ui.Center).AlignItems(ui.Center).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label("关闭").
						Children(func() { ui.Icon(c, icons.Close).Size(12, 12).TextColor(tk.TextSecondary) })
					if cl.Clicked() {
						p.win.Close()
					}
				})
			})
			ui.Scroll(c).Grow(1).WidthPercent(100).Children(func() {
				ui.Text(c, p.textContent).FontSize(13).TextColor(tk.Text).Selectable()
			})
		})
	})
}

func (p *PinWindow) renderColorCard(c *ui.Context, root ui.Element, tk theme.Tokens, w, h float32) {
	swCol := ui.RGB(p.colorValue.R, p.colorValue.G, p.colorValue.B)
	details := canvas.ColorDetails(p.colorValue)
	root.Background(tk.Surface).Children(func() {
		ui.Column(c).Size(w, h).Children(func() {
			ui.Box(c).WidthPercent(100).Height(58).Background(swCol)
			ui.Column(c).Padding(12).Gap(5).Children(func() {
				for _, kv := range details {
					row := ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).
						Height(22).PaddingX(4).Radius(4).Cursor(ui.CursorPointer).Role(ui.RoleButton).Label("复制 " + kv[1]).
						Children(func() {
							ui.Text(c, kv[0]).FontSize(11).FontWeight(600).TextColor(tk.TextMuted)
							ui.Text(c, kv[1]).FontSize(12).TextColor(tk.Text)
						})
					if row.Hovered() {
						row.Background(tk.SurfaceHover)
					}
					if row.Clicked() {
						mygo.Clipboard.WriteText(kv[1])
						p.app.ShowToast("已复制 " + kv[1])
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
	root.Background(tk.Surface).Children(func() {
		ui.Row(c).Size(w, h).Padding(14).Gap(12).AlignItems(ui.Center).Children(func() {
			ui.Box(c).Size(44, 44).Radius(tk.RadiusMD).Background(tk.AccentSoft).
				Justify(ui.Center).AlignItems(ui.Center).
				Children(func() {
					ui.Text(c, ext).FontSize(11).FontWeight(700).TextColor(tk.Accent)
				})
			ui.Column(c).Grow(1).Gap(3).Children(func() {
				ui.Text(c, truncateRunes(base, 20)).FontSize(13).FontWeight(600).TextColor(tk.Text)
				ui.Text(c, p.fileSize).FontSize(11.5).TextColor(tk.TextMuted)
			})
			cl := ui.Box(c).Size(24, 24).Radius(5).Justify(ui.Center).AlignItems(ui.Center).
				Cursor(ui.CursorPointer).Role(ui.RoleButton).Label("关闭").
				Children(func() { ui.Icon(c, icons.Close).Size(13, 13).TextColor(tk.TextMuted) })
			if cl.Clicked() {
				p.win.Close()
			}
		})
	})
}

func (p *PinWindow) handlePinInput(ev ui.InputEvent, w, h float32) bool {
	if ev.Kind == ui.InputScroll {
		if (ev.Mods & ui.Ctrl) != 0 {
			// Ctrl + Scroll adjusts opacity cleanly
			delta := 0.08
			if ev.DY > 0 {
				delta = -0.08
			}
			p.opacity = math.Max(0.2, math.Min(1.0, p.opacity+delta))
			p.win.SetOpacity(p.opacity)
			return true
		}
		if p.kind == PinKindImage && !p.thumbnail {
			factor := 1.08
			if ev.DY > 0 {
				factor = 1.0 / 1.08
			}
			p.scale = math.Max(0.25, math.Min(4.0, p.scale*factor))
			p.applyWindowTransform()
			return true
		}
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
	// Text selection is intentionally available only in the explicit
	// selection mode. Normal image dragging must never be intercepted by OCR.
	if !p.annotateMode && p.ocrReady && p.selectMode {
		switch ev.Kind {
		case ui.InputPointerDown:
			if ev.Button == 0 {
				p.selDragging = true
				p.selStartPt = pt
				p.selEndPt = pt
				p.updateWordSelection()
				return true
			}
		case ui.InputPointerMove:
			if p.selDragging {
				p.selEndPt = pt
				p.updateWordSelection()
				return true
			}
			overText := p.wordAtPoint(pt) >= 0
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
			if ev.Button == 0 && ev.Y > 40 {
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
			if p.drawing {
				p.drawing = false
				p.anns = append(p.anns, p.curAnn)
				p.rebuildBitmap()
				return true
			}
		}
	}
	return false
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
		p.app.ShowToast("已复制划选文字")
	}
}

func (p *PinWindow) addMarkToSelection(st TextMarkStyle) {
	for i, w := range p.ocrWords {
		if p.selectedWord[i] {
			p.textMarks = append(p.textMarks, TextMark{Style: st, Rect: w.Rect})
		}
	}
	p.selectedWord = map[int]bool{}
}

func (p *PinWindow) copySelectedOrWhole() {
	if len(p.selectedWord) > 0 {
		p.copySelectedText()
		return
	}
	switch p.kind {
	case PinKindText:
		mygo.Clipboard.WriteText(p.textContent)
		p.app.ShowToast("已复制文本")
	case PinKindColor:
		mygo.Clipboard.WriteText(canvas.FormatColor(p.colorValue, canvas.ColorHEX))
		p.app.ShowToast("已复制色值")
	case PinKindImage:
		if p.img != nil {
			final := canvas.RenderFinal(p.img, p.anns, canvas.ExportStyle{})
			p.app.CopyImageToClipboard(final, "贴图")
		}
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
