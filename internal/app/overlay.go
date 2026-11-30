package app

import (
	"fmt"
	"image"
	"image/color"
	"log/slog"
	"math"
	"strconv"
	"strings"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/barcode"
	"pinpix/internal/canvas"
	"pinpix/internal/icons"
	"pinpix/internal/redact"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

type overlayMode int

const (
	modeCapture overlayMode = iota
	modeScrollSelect
	modeRecordSelect
)

type overlayMonitor struct {
	capture winapi.MonitorCapture
	bmp     *ui.Bitmap
	win     *mygo.Window
	dipW    float32
	dipH    float32
}

type overlaySession struct {
	app       *App
	mode      overlayMode
	shape     canvas.CaptureShape
	monitors  []*overlayMonitor
	windows   []winapi.WindowInfo
	activeMon int
	closed    bool

	// Selection state (in active monitor local pixels)
	hasSel      bool
	selecting   bool
	snapEnabled bool
	selStart    canvas.Pt
	selRect     image.Rectangle
	polyPts     []canvas.Pt
	snapRect    image.Rectangle
	snapTitle   string
	dragHandle  int // -1=none, 0=move, 1..8=resize corners/edges
	dragStart   canvas.Pt
	origSel     image.Rectangle

	// Cursor & precision color picker state
	cursorX    float32
	cursorY    float32
	colorMode  canvas.ColorFormat
	hoverColor color.RGBA

	// Annotation state (all 14 PixPin tools)
	tool        canvas.Tool
	moreOpen    bool
	aiMenuOpen  bool
	inkColor    ui.Color
	strokeWidth float64
	filled      bool
	blockSize   int
	stepCounter int
	anns        []canvas.Annotation
	redoStack   [][]canvas.Annotation
	undoStack   [][]canvas.Annotation
	drawing     bool
	curAnn      canvas.Annotation
	selectedAnn int
	draggingAnn bool
	dragAnnLast canvas.Pt
	nextAnnID   int

	// In-place text input state
	textActive bool
	textPos    canvas.Pt
	textDraft  string
}

// StartCapture freezes all displays and opens PinPix's minimalist capture overlay.
func (a *App) StartCapture(shape canvas.CaptureShape) {
	a.startOverlay(modeCapture, shape)
}

// StartScrollCaptureFromOverlay lets the user drag a region and immediately launch scrolling capture.
func (a *App) StartScrollCaptureFromOverlay() {
	a.startOverlay(modeScrollSelect, canvas.ShapeRect)
}

// StartRecordFromOverlay lets the user drag a region and immediately start screen/GIF recording.
func (a *App) StartRecordFromOverlay() {
	a.startOverlay(modeRecordSelect, canvas.ShapeRect)
}

func (a *App) startOverlay(mode overlayMode, shape canvas.CaptureShape) {
	sess := &overlaySession{
		app:         a,
		mode:        mode,
		shape:       shape,
		snapEnabled: true,
		dragHandle:  -1,
		selectedAnn: -1,
		inkColor:    theme.AnnotationSwatches[0],
		strokeWidth: 3.0,
		blockSize:   10,
		stepCounter: 1,
	}
	a.mu.Lock()
	if a.activeOverlay != nil {
		a.mu.Unlock()
		return
	}
	a.activeOverlay = sess
	a.mu.Unlock()

	mygo.RunOnMain(func() {
		// Snapshot the visible desktop before creating an input overlay. This
		// includes any visible PinPix windows that are part of the screenshot.
		sess.windows = winapi.ListVisibleWindows()
		caps, err := winapi.CaptureAllMonitors()
		if err != nil || len(caps) == 0 {
			slog.Error("capture monitors failed", "error", err, "monitor_count", len(caps))
			sess.closeAll()
			a.ShowToast(a.T("toast.capture_failed"))
			return
		}
		displays := mygo.Screen.Displays()
		for i, mc := range caps {
			idx := i
			om := &overlayMonitor{
				capture: mc,
				bmp:     ui.NewBitmap(mc.Image),
			}
			sess.monitors = append(sess.monitors, om)
			// MyGo has an origin for each display in its desktop DIP space.
			// Match the HMONITOR and finalize the client bounds in pixels.
			b := mygo.Rectangle{Width: mc.Monitor.Bounds.Dx(), Height: mc.Monitor.Bounds.Dy()}
			for _, d := range displays {
				if d.ID == int64(mc.Monitor.Handle) {
					b = d.Bounds
					break
				}
			}
			om.win = mygo.NewWindow(mygo.WindowOptions{
				Title:         "PinPix Capture",
				X:             b.X,
				Y:             b.Y,
				Width:         b.Width,
				Height:        b.Height,
				Hidden:        true,
				Frameless:     true,
				AlwaysOnTop:   true,
				SkipTaskbar:   true,
				DisableResize: true,
				DisableMove:   true,
				DisableShadow: true,
				Content: ui.View(func(c *ui.Context) {
					sess.renderMonitor(c, idx)
				}),
			})
			sc, ok := winapi.PlaceFramelessWindowPixels(om.win.NativeHandle(), mc.Monitor.Bounds)
			if !ok {
				sess.closeAll()
				a.ShowToast(a.T("toast.capture_failed"))
				return
			}
			if sc > 0 {
				om.capture.Monitor.Scale = sc
			}
			om.dipW = float32(float64(mc.Monitor.Bounds.Dx()) / sess.scaleOf(idx))
			om.dipH = float32(float64(mc.Monitor.Bounds.Dy()) / sess.scaleOf(idx))
		}
		x, y := winapi.CursorPos()
		sess.initSnap(image.Pt(x, y))
		for i, om := range sess.monitors {
			if i != sess.activeMon {
				om.win.ShowInactive()
			}
		}
		sess.monitors[sess.activeMon].win.Show()
	})
}

// NewInteractiveOverlayForTest constructs a fresh (unselected) overlay with synthetic
// desktop windows so tests can verify hover auto-snapping and live drag selection rendering.
func (a *App) NewInteractiveOverlayForTest(img *image.RGBA, wins []winapi.WindowInfo) func(c *ui.Context) {
	b := img.Bounds()
	sess := &overlaySession{
		app:         a,
		mode:        modeCapture,
		shape:       canvas.ShapeRect,
		windows:     wins,
		snapEnabled: true,
		dragHandle:  -1,
		selectedAnn: -1,
		inkColor:    theme.AnnotationSwatches[0],
		strokeWidth: 3.0,
		blockSize:   10,
		stepCounter: 1,
		monitors: []*overlayMonitor{{
			capture: winapi.MonitorCapture{
				Monitor: winapi.Monitor{Bounds: b, Work: b, DPI: 96, Scale: 1, Primary: true},
				Image:   img,
			},
			bmp:  ui.NewBitmap(img),
			dipW: float32(b.Dx()),
			dipH: float32(b.Dy()),
		}},
	}
	return func(c *ui.Context) {
		sess.renderMonitor(c, 0)
	}
}

// NewOverlaySessionForTest constructs an offline overlay session for headless UI & visual QA tests.
func (a *App) NewOverlaySessionForTest(img *image.RGBA) func(c *ui.Context) {
	b := img.Bounds()
	sess := &overlaySession{
		app:         a,
		mode:        modeCapture,
		shape:       canvas.ShapeRect,
		hasSel:      true,
		selRect:     image.Rect(b.Dx()/6, b.Dy()/6, b.Dx()*5/6, b.Dy()*4/5),
		dragHandle:  -1,
		selectedAnn: -1,
		tool:        canvas.ToolArrow,
		inkColor:    theme.AnnotationSwatches[0],
		strokeWidth: 3.0,
		blockSize:   10,
		stepCounter: 1,
		monitors: []*overlayMonitor{{
			capture: winapi.MonitorCapture{
				Monitor: winapi.Monitor{Bounds: b, Work: b, DPI: 96, Scale: 1, Primary: true},
				Image:   img,
			},
			bmp:  ui.NewBitmap(img),
			dipW: float32(b.Dx()),
			dipH: float32(b.Dy()),
		}},
	}
	return func(c *ui.Context) {
		sess.renderMonitor(c, 0)
	}
}

func (s *overlaySession) closeAll() {
	if s.closed {
		return
	}
	s.closed = true
	for _, m := range s.monitors {
		if m.win != nil && !m.win.IsDestroyed() {
			m.win.Close()
		}
		m.bmp = nil
		m.capture.Image = nil
		m.capture.HDR = nil
	}
	s.monitors = nil
	s.app.mu.Lock()
	if s.app.activeOverlay == s {
		s.app.activeOverlay = nil
	}
	s.app.mu.Unlock()
	s.app.scheduleMemoryTrim()
}

func (s *overlaySession) invalidateAll() {
	for _, m := range s.monitors {
		if m.win != nil && !m.win.IsDestroyed() {
			m.win.Invalidate()
		}
	}
}

func (s *overlaySession) activeMonitor() *overlayMonitor {
	if s.activeMon >= 0 && s.activeMon < len(s.monitors) {
		return s.monitors[s.activeMon]
	}
	if len(s.monitors) > 0 {
		return s.monitors[0]
	}
	return nil
}

func (s *overlaySession) scaleOf(idx int) float64 {
	sc := s.monitors[idx].capture.Monitor.Scale
	if sc <= 0 {
		return 1
	}
	return sc
}

func (s *overlaySession) initSnap(cursor image.Point) {
	for i, om := range s.monitors {
		if om.capture.Monitor.Primary {
			s.activeMon = i
		}
		if cursor.In(om.capture.Monitor.Bounds) {
			s.activeMon = i
			break
		}
	}
	local := cursor.Sub(s.activeMonitor().capture.Monitor.Bounds.Min)
	sc := s.scaleOf(s.activeMon)
	s.cursorX, s.cursorY = float32(float64(local.X)/sc), float32(float64(local.Y)/sc)
	s.updateSnap(local)
}

func (s *overlaySession) updateSnap(local image.Point) {
	if !s.snapEnabled {
		s.snapRect, s.snapTitle = image.Rectangle{}, ""
		return
	}
	om := s.activeMonitor()
	client := om.capture.Image.Bounds()
	if local.In(client) {
		absolute := local.Add(om.capture.Monitor.Bounds.Min)
		if w, ok := winapi.SnapRectAt(s.windows, absolute.X, absolute.Y); ok {
			s.snapRect = w.Bounds.Sub(om.capture.Monitor.Bounds.Min).Intersect(client)
			s.snapTitle = w.Title
			return
		}
	}
	s.snapRect, s.snapTitle = client, s.app.T("ov.entire_screen")
}

func (s *overlaySession) pushUndo() {
	cp := append([]canvas.Annotation(nil), s.anns...)
	s.undoStack = append(s.undoStack, cp)
	if len(s.undoStack) > 24 {
		s.undoStack = s.undoStack[1:]
	}
	s.redoStack = nil
}

func (s *overlaySession) undo() {
	if len(s.undoStack) == 0 {
		return
	}
	s.redoStack = append(s.redoStack, append([]canvas.Annotation(nil), s.anns...))
	s.anns = s.undoStack[len(s.undoStack)-1]
	s.undoStack = s.undoStack[:len(s.undoStack)-1]
	s.selectedAnn = -1
}

func (s *overlaySession) redo() {
	if len(s.redoStack) == 0 {
		return
	}
	s.undoStack = append(s.undoStack, append([]canvas.Annotation(nil), s.anns...))
	s.anns = s.redoStack[len(s.redoStack)-1]
	s.redoStack = s.redoStack[:len(s.redoStack)-1]
	s.selectedAnn = -1
}

func (s *overlaySession) renderMonitor(c *ui.Context, idx int) {
	if s.closed || idx >= len(s.monitors) {
		return
	}
	om := s.monitors[idx]
	tk := s.app.Tokens()
	c.SetTheme(tk.MyGoTheme())
	sc := float32(s.scaleOf(idx))

	// Global keyboard shortcuts inside overlay
	if !s.textActive {
		if c.Shortcut(0, ui.KeyEscape) {
			s.closeAll()
			return
		}
		if c.Shortcut(0, ui.KeyEnter) && s.hasSel {
			s.finishCopy()
			return
		}
		if c.Shortcut(ui.Ctrl, ui.KeyZ) {
			s.undo()
		}
		if c.Shortcut(ui.Ctrl|ui.Shift, ui.KeyZ) || c.Shortcut(ui.Ctrl, ui.KeyY) {
			s.redo()
		}
		if c.Shortcut(ui.Ctrl, ui.KeyTab) {
			s.shape = (s.shape + 1) % 3
			s.polyPts = nil
		}
		if c.Shortcut(0, ui.KeySpace) && !s.hasSel && !s.selecting {
			s.snapEnabled = !s.snapEnabled
			scale := s.scaleOf(s.activeMon)
			s.updateSnap(pointerPixel(float64(s.cursorX)*scale, float64(s.cursorY)*scale))
		}
		if c.Shortcut(0, ui.KeyC) && !s.hasSel {
			txt := canvas.FormatColor(s.hoverColor, s.colorMode)
			mygo.Clipboard.WriteText(txt)
			s.app.ShowToast(s.app.T("toast.copied_color", txt))
			s.closeAll()
			return
		}
		if c.Shortcut(ui.Shift, ui.KeyC) {
			s.colorMode = (s.colorMode + 1) % 4
		}
		if s.hasSel {
			// 1px arrow-key nudge / Shift+arrow resize
			step := 1
			if c.Shortcut(0, ui.KeyLeft) {
				s.selRect = s.selRect.Add(image.Pt(-step, 0))
			} else if c.Shortcut(0, ui.KeyRight) {
				s.selRect = s.selRect.Add(image.Pt(step, 0))
			} else if c.Shortcut(0, ui.KeyUp) {
				s.selRect = s.selRect.Add(image.Pt(0, -step))
			} else if c.Shortcut(0, ui.KeyDown) {
				s.selRect = s.selRect.Add(image.Pt(0, step))
			}
			// Quick single-key annotation shortcuts
			switch {
			case c.Shortcut(0, ui.KeyR):
				s.setTool(canvas.ToolRect)
			case c.Shortcut(0, ui.KeyO):
				s.setTool(canvas.ToolEllipse)
			case c.Shortcut(0, ui.KeyA):
				s.setTool(canvas.ToolArrow)
			case c.Shortcut(0, ui.KeyP):
				s.setTool(canvas.ToolBrush)
			case c.Shortcut(0, ui.KeyH):
				s.setTool(canvas.ToolHighlight)
			case c.Shortcut(0, ui.KeyT):
				s.setTool(canvas.ToolText)
			case c.Shortcut(0, ui.KeyN):
				s.setTool(canvas.ToolStep)
			case c.Shortcut(0, ui.KeyX):
				s.setTool(canvas.ToolMosaic)
			case c.Shortcut(0, ui.KeyM):
				s.setTool(canvas.ToolRuler)
			case c.Shortcut(0, ui.KeyDelete) && s.selectedAnn >= 0 && s.selectedAnn < len(s.anns):
				s.pushUndo()
				s.anns = append(s.anns[:s.selectedAnn], s.anns[s.selectedAnn+1:]...)
				s.selectedAnn = -1
			}
		}
	}

	root := ui.Box(c).
		Size(om.dipW, om.dipH).
		Cursor(ifCursor(s.hasSel && s.tool == canvas.ToolNone, ui.CursorDefault, ui.CursorCrosshair)).
		Draw(func(p *ui.Painter, r ui.Rect) {
			// 1. Frozen monitor image
			if om.bmp != nil {
				p.Image(om.bmp, r, ui.FillBox)
			}

			// 2. Determine live active cutout:
			//    - Actively dragging (s.selecting) -> show live drag box s.selRect immediately!
			//    - Confirmed selection (s.hasSel)  -> show s.selRect + handles + annotations
			//    - Hovering before drag            -> show auto-snapped window s.snapRect!
			var activeRect image.Rectangle
			showCutout := false
			isSnapPreview := false

			if s.activeMon == idx {
				switch {
				case s.selecting && !s.selRect.Empty():
					activeRect = s.selRect
					showCutout = true
				case s.hasSel && !s.selRect.Empty():
					activeRect = s.selRect
					showCutout = true
				case !s.hasSel && !s.selecting && s.snapEnabled && !s.snapRect.Empty():
					activeRect = s.snapRect
					showCutout = true
					isSnapPreview = true
				}
			}

			if showCutout {
				sr := ui.Rect{
					X: float32(activeRect.Min.X) / sc,
					Y: float32(activeRect.Min.Y) / sc,
					W: float32(activeRect.Dx()) / sc,
					H: float32(activeRect.Dy()) / sc,
				}
				// Paint 4 clean scrim strips around the cutout (zero overlap!)
				p.Fill(ui.Rect{X: 0, Y: 0, W: r.W, H: sr.Y}, tk.Scrim, 0)
				p.Fill(ui.Rect{X: 0, Y: sr.Y + sr.H, W: r.W, H: r.H - (sr.Y + sr.H)}, tk.Scrim, 0)
				p.Fill(ui.Rect{X: 0, Y: sr.Y, W: sr.X, H: sr.H}, tk.Scrim, 0)
				p.Fill(ui.Rect{X: sr.X + sr.W, Y: sr.Y, W: r.W - (sr.X + sr.W), H: sr.H}, tk.Scrim, 0)

				borderW := float32(2.0)
				if isSnapPreview {
					// Subtle Apple Blue tint & stronger 2.5px frame so auto-snapped window is unmistakable
					p.Fill(sr, tk.Accent.Alpha(0.06), 0)
					borderW = 2.5
				}
				p.Stroke(sr, tk.Accent, 0, borderW)

				// Freehand / Polygon contour overlay
				if len(s.polyPts) > 1 {
					pts := make([][2]float32, len(s.polyPts))
					for i, pt := range s.polyPts {
						pts[i] = [2]float32{float32(pt.X) / sc, float32(pt.Y) / sc}
					}
					p.StrokePolyline(pts, 2, tk.Accent)
				}

				// 8 crisp resize handles when selection is active or being dragged
				if s.hasSel || s.selecting {
					drawSelectionHandles(p, sr, tk.Accent)
				}
				if s.hasSel {
					// Live annotations clipped to selection
					p.Clip(sr, 0, func() {
						all := s.anns
						if s.drawing {
							all = append(append([]canvas.Annotation(nil), s.anns...), s.curAnn)
						}
						canvas.PaintAnnotations(p, all, s.selectedAnn, sr.X, sr.Y, 1.0/sc)
					})
				}

				// Crisp dimension & snap status pill top-left of selection
				badgeY := sr.Y - 28
				if badgeY < 8 {
					badgeY = sr.Y + 8
				}
				dimText := fmt.Sprintf("%d × %d", activeRect.Dx(), activeRect.Dy())
				if isSnapPreview {
					if s.snapTitle != "" {
						dimText += " · " + truncateRunes(s.snapTitle, 18)
					}
					dimText += " · " + s.app.T("ov.snap_hint")
				}
				bw := estimatePillWidth(dimText) + 18
				bx := sr.X
				if bx+bw > r.W-8 {
					bx = r.W - bw - 8
				}
				if bx < 8 {
					bx = 8
				}
				badgeRect := ui.Rect{X: bx, Y: badgeY, W: bw, H: 22}
				p.Fill(badgeRect, tk.BadgeBg, 6)
				p.Stroke(badgeRect, tk.BadgeBorder, 6, 1)
				p.Text(bx+9, badgeY+4.5, dimText, 11.5, tk.BadgeText)
			} else {
				p.Fill(r, tk.Scrim, 0)
			}

			// 2.5 Precision thin crosshair guides at cursor while hovering/dragging
			if !s.hasSel && s.activeMon == idx && s.cursorX > 0 && s.cursorY > 0 {
				guideCol := tk.Accent.Alpha(0.42)
				p.Line(s.cursorX, 0, s.cursorX, r.H, 1, guideCol)
				p.Line(0, s.cursorY, r.W, s.cursorY, 1, guideCol)
			}

			// 3. Precision Pixel Magnifier + HEX/RGB/HSV/HSL color loupe before final selection
			if !s.hasSel && s.activeMon == idx && om.capture.Image != nil {
				s.drawMagnifierLoupe(p, om, tk, sc)
			}

			// 4. Pixel distance ruler readout
			if s.hasSel && s.tool == canvas.ToolRuler && s.drawing {
				x0 := float32(s.selRect.Min.X+int(s.curAnn.Start.X)) / sc
				y0 := float32(s.selRect.Min.Y+int(s.curAnn.Start.Y)) / sc
				x1 := float32(s.selRect.Min.X+int(s.curAnn.End.X)) / sc
				y1 := float32(s.selRect.Min.Y+int(s.curAnn.End.Y)) / sc
				p.Line(x0, y0, x1, y1, 1.5, tk.Accent)
				dist := math.Hypot(s.curAnn.End.X-s.curAnn.Start.X, s.curAnn.End.Y-s.curAnn.Start.Y)
				lbl := fmt.Sprintf("%.0f px (Δ%d, %d)", dist, int(math.Abs(s.curAnn.End.X-s.curAnn.Start.X)), int(math.Abs(s.curAnn.End.Y-s.curAnn.Start.Y)))
				rb := ui.Rect{X: x1 + 8, Y: y1 - 12, W: estimatePillWidth(lbl) + 16, H: 22}
				p.Fill(rb, tk.BadgeBg, 6)
				p.Stroke(rb, tk.BadgeBorder, 6, 1)
				p.Text(x1+16, y1-7, lbl, 11.5, tk.BadgeText)
			}
		}).
		Children(func() {
			// Keep raw canvas input on a background sibling. An ancestor handler
			// sees toolbar presses first and can dismiss a submenu or draw an
			// annotation before the clicked button receives its release.
			ui.Box(c).Absolute().Size(om.dipW, om.dipH).
				HandleInput(func(ev ui.InputEvent) bool {
					return s.handleCanvasInput(idx, ev)
				})

			// Compact top-center shape mode indicator before selection (Rect / Freehand / Polygon)
			if !s.hasSel && s.activeMon == idx && s.mode == modeCapture {
				s.renderShapeBar(c, om, tk)
			}

			// In-place text input box when Text tool clicked
			if s.textActive && s.activeMon == idx {
				tx := float32(s.selRect.Min.X+int(s.textPos.X)) / sc
				ty := float32(s.selRect.Min.Y+int(s.textPos.Y)) / sc
				inp := ui.TextInput(c, &s.textDraft).
					Absolute().Left(tx).Top(ty).Width(200).
					AutoFocus().
					Background(tk.ToolbarBg).Border(1.5, tk.Accent).Radius(6)
				if inp.Submitted() {
					s.commitTextAnnotation()
				}
				if c.Shortcut(0, ui.KeyEscape) {
					s.textActive = false
					s.textDraft = ""
				}
			}

			// Single-row Swiss floating capsule toolbar + progressive contextual sub-bar
			if s.hasSel && !s.selecting && s.activeMon == idx && s.mode == modeCapture {
				s.renderFloatingToolbar(c, om, tk, sc)
			}
		})
	_ = root
}

func (s *overlaySession) renderShapeBar(c *ui.Context, om *overlayMonitor, tk theme.Tokens) {
	barW := float32(236)
	ui.Row(c).
		Absolute().
		Left((om.dipW-barW)/2).
		Top(18).
		Width(barW).
		Height(34).
		PaddingX(5).
		Gap(3).
		AlignItems(ui.Center).
		Justify(ui.Center).
		Background(tk.ToolbarBg).
		Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(17).
		Shadow(0, 8, 24, 0, tk.ToolbarShadow).
		Children(func() {
			shapes := []struct {
				sh    canvas.CaptureShape
				label string
				icon  *ui.SVG
			}{
				{canvas.ShapeRect, s.app.T("ov.shape_rect"), icons.CaptureRect},
				{canvas.ShapeFreehand, s.app.T("ov.shape_free"), icons.CaptureFree},
				{canvas.ShapePolygon, s.app.T("ov.shape_poly"), icons.CapturePoly},
			}
			for _, item := range shapes {
				active := s.shape == item.sh
				bg := ui.Transparent
				fg := tk.ToolbarTextMuted
				if active {
					bg = tk.ToolbarActiveBg
					fg = tk.ToolbarActiveText
				}
				btn := ui.Row(c).
					Height(24).PaddingX(9).Gap(5).AlignItems(ui.Center).Radius(12).
					Background(bg).Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(item.label).
					Children(func() {
						ui.Icon(c, item.icon).Size(12.5, 12.5).TextColor(fg)
						ui.Text(c, item.label).SingleLine().FontSize(11.5).FontWeight(ifInt(active, 600, 400)).TextColor(fg)
					})
				if !active && btn.Hovered() {
					btn.Background(tk.ToolbarHover)
				}
				if btn.Clicked() {
					s.shape = item.sh
					s.polyPts = nil
				}
			}
		})
}

func (s *overlaySession) renderFloatingToolbar(c *ui.Context, om *overlayMonitor, tk theme.Tokens, sc float32) {
	sr := ui.Rect{
		X: float32(s.selRect.Min.X) / sc,
		Y: float32(s.selRect.Min.Y) / sc,
		W: float32(s.selRect.Dx()) / sc,
		H: float32(s.selRect.Dy()) / sc,
	}

	barW := float32(692)
	barH := float32(42)
	bx := sr.X + sr.W - barW
	if bx < 12 {
		bx = 12
	}
	if bx+barW > om.dipW-12 {
		bx = om.dipW - barW - 12
	}
	by := sr.Y + sr.H + 10
	subAbove := false
	if by+barH+52 > om.dipH {
		by = sr.Y - barH - 10
		subAbove = true
		if by < 12 {
			by = om.dipH - barH - 12
		}
	}

	iconBtn := func(ic *ui.SVG, tip string, active bool, fn func()) {
		bg := ui.Transparent
		fg := tk.ToolbarText
		if active {
			bg = tk.ToolbarActiveBg
			fg = tk.ToolbarActiveText
		}
		b := ui.Box(c).
			Size(28, 28).
			Radius(7).
			Justify(ui.Center).
			AlignItems(ui.Center).
			Background(bg).
			Cursor(ui.CursorPointer).
			Role(ui.RoleButton).
			Label(tip).
			Tooltip(tip).
			Children(func() {
				ui.Icon(c, ic).Size(15, 15).TextColor(fg)
			})
		if !active && b.Hovered() {
			b.Background(tk.ToolbarHover)
		}
		if b.Clicked() {
			fn()
		}
	}

	sep := func() {
		ui.Box(c).Size(1, 16).Background(tk.ToolbarDivider)
	}

	// Apple macOS Screenshot.app adaptive frosted HUD capsule (follows Light / Dark theme!)
	ui.Row(c).
		Absolute().
		Left(bx).
		Top(by).
		Height(40).
		PaddingX(8).
		Gap(3).
		AlignItems(ui.Center).
		Background(tk.ToolbarBg).
		Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(12).
		Shadow(0, 10, 28, 0, tk.ToolbarShadow).
		Children(func() {
			// Core Annotation Tools (compact primary set)
			iconBtn(icons.ToolRect, s.app.T("ov.tool_rect"), s.tool == canvas.ToolRect, func() { s.setTool(canvas.ToolRect) })
			iconBtn(icons.ToolEllipse, s.app.T("ov.tool_ellipse"), s.tool == canvas.ToolEllipse, func() { s.setTool(canvas.ToolEllipse) })
			iconBtn(icons.ToolArrow, s.app.T("ov.tool_arrow"), s.tool == canvas.ToolArrow, func() { s.setTool(canvas.ToolArrow) })
			iconBtn(icons.ToolBrush, s.app.T("ov.tool_brush"), s.tool == canvas.ToolBrush, func() { s.setTool(canvas.ToolBrush) })
			iconBtn(icons.ToolHighlight, s.app.T("ov.tool_highlight"), s.tool == canvas.ToolHighlight, func() { s.setTool(canvas.ToolHighlight) })
			iconBtn(icons.ToolText, s.app.T("ov.tool_text"), s.tool == canvas.ToolText, func() { s.setTool(canvas.ToolText) })
			iconBtn(icons.ToolStep, s.app.T("ov.tool_step"), s.tool == canvas.ToolStep, func() { s.setTool(canvas.ToolStep) })
			iconBtn(icons.ToolMosaic, s.app.T("ov.tool_mosaic"), s.tool == canvas.ToolMosaic, func() { s.setTool(canvas.ToolMosaic) })
			iconBtn(icons.ToolAutoMosaic, s.app.T("ov.tool_automosaic"), false, s.runAutoMosaic)
			iconBtn(icons.More, s.app.T("ov.tool_more"), s.moreOpen, func() {
				s.moreOpen = !s.moreOpen
				s.aiMenuOpen = false
			})

			sep()

			// Smart Workflows
			iconBtn(icons.CaptureScroll, s.app.T("ov.switch_scroll"), false, s.switchToScroll)
			iconBtn(icons.CaptureRecord, s.app.T("ov.switch_record"), false, s.switchToRecord)
			iconBtn(icons.OCR, s.app.T("ov.local_ocr"), false, s.runLocalOCR)
			iconBtn(icons.Sparkles, s.app.T("ov.ai_suite"), s.aiMenuOpen, func() {
				s.aiMenuOpen = !s.aiMenuOpen
				s.moreOpen = false
			})

			sep()

			// History & Output Actions
			iconBtn(icons.Undo, s.app.T("ov.undo"), false, s.undo)
			iconBtn(icons.Redo, s.app.T("ov.redo"), false, s.redo)
			iconBtn(icons.Pin, s.app.T("ov.pin"), false, s.finishPin)
			iconBtn(icons.Save, s.app.T("ov.export"), false, s.finishExportPreview)

			// Compact Apple #007AFF macOS pill CTA — Copy & Finish
			copyBtn := ui.Row(c).
				Height(26).
				PaddingX(11).
				Gap(4).
				AlignItems(ui.Center).
				Radius(7).
				Gradient(ui.Hex("#1A88FF"), ui.Hex("#007AFF"), 180).
				InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.22)).
				Cursor(ui.CursorPointer).
				Role(ui.RoleButton).
				Label(s.app.T("ov.done")).
				Tooltip(s.app.T("ov.copy_tip")).
				Children(func() {
					ui.Icon(c, icons.Check).Size(13, 13).TextColor(ui.Hex("#FFFFFF"))
					ui.Text(c, s.app.T("ov.done")).SingleLine().FontSize(12).FontWeight(500).TextColor(ui.Hex("#FFFFFF"))
				})
			if copyBtn.Hovered() {
				copyBtn.Background(ui.Hex("#3096FF"))
			}
			if copyBtn.Clicked() {
				s.finishCopy()
			}

			iconBtn(icons.Close, s.app.T("ov.cancel"), false, s.closeAll)
		})

	subY := by + barH + 6
	if subAbove {
		subY = by - 44
	}

	// Progressive Disclosure Sub-Bar 1: More Annotation Tools (adaptive Light/Dark frosted pill)
	if s.moreOpen {
		ui.Row(c).
			Absolute().Left(bx).Top(subY).Height(36).PaddingX(8).Gap(4).
			AlignItems(ui.Center).Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).Radius(10).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow).
			Children(func() {
				extras := []struct {
					t    canvas.Tool
					ic   *ui.SVG
					name string
				}{
					{canvas.ToolSelect, icons.ToolSelect, s.app.T("ov.more_select")},
					{canvas.ToolSpotlight, icons.ToolSpotlight, s.app.T("ov.more_spotlight")},
					{canvas.ToolPolyline, icons.ToolPolyline, s.app.T("ov.more_polyline")},
					{canvas.ToolMagnifier, icons.ToolMagnifier, s.app.T("ov.more_magnifier")},
					{canvas.ToolWatermark, icons.ToolWatermark, s.app.T("ov.more_watermark")},
					{canvas.ToolBlur, icons.ToolMosaic, s.app.T("ov.more_blur")},
					{canvas.ToolSmartErase, icons.ToolEraser, s.app.T("ov.more_eraser")},
					{canvas.ToolRuler, icons.ToolRuler, s.app.T("ov.more_ruler")},
				}
				for _, ex := range extras {
					active := s.tool == ex.t
					bg := ui.Transparent
					fg := tk.ToolbarText
					if active {
						bg = tk.ToolbarActiveBg
						fg = tk.ToolbarActiveText
					}
					b := ui.Row(c).Height(26).PaddingX(8).Gap(5).AlignItems(ui.Center).
						Radius(6).Background(bg).Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(ex.name).
						Children(func() {
							ui.Icon(c, ex.ic).Size(13.5, 13.5).TextColor(fg)
							ui.Text(c, ex.name).SingleLine().FontSize(11.5).TextColor(fg)
						})
					if !active && b.Hovered() {
						b.Background(tk.ToolbarHover)
					}
					if b.Clicked() {
						s.setTool(ex.t)
						if ex.t == canvas.ToolWatermark {
							s.addWatermarkAnnotation()
						}
						s.moreOpen = false
					}
				}
			})
		return
	}

	// Progressive Disclosure Sub-Bar 2: AI Vision & Barcode Suite (adaptive Light/Dark frosted pill)
	if s.aiMenuOpen {
		ui.Row(c).
			Absolute().Left(bx+200).Top(subY).Height(36).PaddingX(8).Gap(4).
			AlignItems(ui.Center).Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).Radius(10).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow).
			Children(func() {
				items := []struct {
					ic   *ui.SVG
					name string
					fn   func()
				}{
					{icons.Translate, s.app.T("ov.ai_translate"), func() { s.runAI(ai.TaskTranslate) }},
					{icons.Document, s.app.T("ov.ai_document"), func() { s.runAI(ai.TaskDocument) }},
					{icons.Table, s.app.T("ov.ai_table"), func() { s.runAI(ai.TaskTable) }},
					{icons.Formula, s.app.T("ov.ai_formula"), func() { s.runAI(ai.TaskFormula) }},
					{icons.QRCode, s.app.T("ov.ai_barcode"), s.runBarcodeScan},
				}
				for _, it := range items {
					b := ui.Row(c).Height(26).PaddingX(9).Gap(5).AlignItems(ui.Center).
						Radius(6).Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(it.name).
						Children(func() {
							ui.Icon(c, it.ic).Size(13.5, 13.5).TextColor(tk.Accent)
							ui.Text(c, it.name).SingleLine().FontSize(11.5).FontWeight(500).TextColor(tk.ToolbarText)
						})
					if b.Hovered() {
						b.Background(tk.ToolbarHover)
					}
					if b.Clicked() {
						s.aiMenuOpen = false
						it.fn()
					}
				}
				if prof := s.app.settings.ActiveAIProfile(); prof != nil && strings.TrimSpace(prof.Name) != "" {
					sep()
					ui.Text(c, truncateRunes(prof.Name, 14)).SingleLine().PaddingX(4).FontSize(10.5).TextColor(tk.ToolbarTextMuted)
				}
			})
		return
	}

	// Progressive Disclosure Sub-Bar 3: Tool Property Bar (adaptive Light/Dark frosted pill)
	if s.tool != canvas.ToolNone && s.tool != canvas.ToolSelect && s.tool != canvas.ToolRuler {
		ui.Row(c).
			Absolute().Left(bx).Top(subY).Height(34).PaddingX(10).Gap(8).
			AlignItems(ui.Center).Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).Radius(10).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow).
			Children(func() {
				// 3 clean stroke weights
				weights := []float64{2, 4, 7}
				for _, w := range weights {
					active := math.Abs(s.strokeWidth-w) < 0.6
					sz := float32(w + 4.5)
					b := ui.Box(c).Size(22, 22).Radius(11).Justify(ui.Center).AlignItems(ui.Center).
						Background(ifColor(active, tk.ToolbarActiveBg, ui.Transparent)).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.stroke_weight", w)).
						Children(func() {
							ui.Box(c).Size(sz, sz).Radius(sz / 2).Background(ifColor(active, tk.ToolbarActiveText, tk.ToolbarTextMuted))
						})
					if !active && b.Hovered() {
						b.Background(tk.ToolbarHover)
					}
					if b.Clicked() {
						s.strokeWidth = w
						s.blockSize = int(w*2 + 6)
					}
				}

				sep()

				// 8 Apple System markup swatches
				for _, sw := range theme.AnnotationSwatches {
					active := sw == s.inkColor
					b := ui.Box(c).Size(18, 18).Radius(9).Background(sw).
						Border(ifFloat(active, 2, 1), ifColor(active, tk.Accent, tk.ToolbarBorder)).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.color_swatch"))
					if b.Clicked() {
						s.inkColor = sw
						if s.selectedAnn >= 0 && s.selectedAnn < len(s.anns) {
							s.anns[s.selectedAnn].Color = canvas.UIToNRGBA(sw)
						}
					}
				}

				if s.tool == canvas.ToolRect || s.tool == canvas.ToolEllipse {
					sep()
					fillBtn := ui.Row(c).Height(22).PaddingX(8).AlignItems(ui.Center).Radius(6).
						Background(ifColor(s.filled, tk.ToolbarActiveBg, ui.Transparent)).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.fill_toggle")).
						Children(func() {
							ui.Text(c, ifStr(s.filled, s.app.T("ov.filled"), s.app.T("ov.stroked"))).
								SingleLine().FontSize(11.5).TextColor(ifColor(s.filled, tk.ToolbarActiveText, tk.ToolbarText))
						})
					if !s.filled && fillBtn.Hovered() {
						fillBtn.Background(tk.ToolbarHover)
					}
					if fillBtn.Clicked() {
						s.filled = !s.filled
					}
				}
			})
	}
}

func (s *overlaySession) drawMagnifierLoupe(p *ui.Painter, om *overlayMonitor, tk theme.Tokens, sc float32) {
	px := int(math.Round(float64(s.cursorX * sc)))
	py := int(math.Round(float64(s.cursorY * sc)))
	img := om.capture.Image
	if px < 0 || py < 0 || px >= img.Bounds().Dx() || py >= img.Bounds().Dy() {
		return
	}
	off := py*img.Stride + px*4
	s.hoverColor = color.RGBA{R: img.Pix[off+0], G: img.Pix[off+1], B: img.Pix[off+2], A: 255}

	const gridN = 11
	const cell = float32(10)
	loupeW := float32(gridN) * cell
	loupeH := loupeW + 46
	lx := s.cursorX + 18
	ly := s.cursorY + 18
	if lx+loupeW > om.dipW-12 {
		lx = s.cursorX - loupeW - 18
	}
	if ly+loupeH > om.dipH-12 {
		ly = s.cursorY - loupeH - 18
	}

	card := ui.Rect{X: lx, Y: ly, W: loupeW, H: loupeH}
	p.Fill(card, tk.BadgeBg, 8)
	p.Stroke(card, tk.BadgeBorder, 8, 1)

	half := gridN / 2
	for gy := 0; gy < gridN; gy++ {
		for gx := 0; gx < gridN; gx++ {
			sx := px + gx - half
			sy := py + gy - half
			c := ui.Hex("#0F172A")
			if sx >= 0 && sy >= 0 && sx < img.Bounds().Dx() && sy < img.Bounds().Dy() {
				o := sy*img.Stride + sx*4
				c = ui.RGB(img.Pix[o+0], img.Pix[o+1], img.Pix[o+2])
			}
			p.Fill(ui.Rect{X: lx + float32(gx)*cell, Y: ly + float32(gy)*cell, W: cell, H: cell}, c, 0)
		}
	}
	// Center precision reticle
	centerCell := ui.Rect{X: lx + float32(half)*cell, Y: ly + float32(half)*cell, W: cell, H: cell}
	p.Stroke(centerCell, tk.Accent, 1, 1.5)

	// Coordinates & formatted color readout
	infoY := ly + loupeW + 6
	p.Fill(ui.Rect{X: lx + 8, Y: infoY + 2, W: 12, H: 12}, ui.RGB(s.hoverColor.R, s.hoverColor.G, s.hoverColor.B), 3)
	p.Stroke(ui.Rect{X: lx + 8, Y: infoY + 2, W: 12, H: 12}, tk.BadgeBorder, 3, 1)
	p.Text(lx+26, infoY, canvas.FormatColor(s.hoverColor, s.colorMode), 11, tk.BadgeText)
	p.Text(lx+8, infoY+19, fmt.Sprintf("%d, %d · %s", px, py, s.app.T("ov.loupe_copy")), 10.5, tk.BadgeText.Alpha(0.72))
}

func pointerPixel(x, y float64) image.Point {
	// Native input starts in integer client pixels. Round the conversion
	// back to pixels to avoid floating-point drift at window edges.
	return image.Pt(int(math.Round(x)), int(math.Round(y)))
}

func (s *overlaySession) handleCanvasInput(idx int, ev ui.InputEvent) bool {
	if s.closed || idx < 0 || idx >= len(s.monitors) {
		return false
	}
	om := s.monitors[idx]
	if (s.hasSel || s.selecting) && idx != s.activeMon {
		return false
	}
	sc := s.scaleOf(idx)
	px := float64(ev.X) * sc
	py := float64(ev.Y) * sc

	switch ev.Kind {
	case ui.InputPointerMove:
		prevMon := s.activeMon
		s.activeMon = idx
		s.cursorX, s.cursorY = ev.X, ev.Y

		if !s.hasSel && !s.selecting {
			s.updateSnap(pointerPixel(px, py))
			if prevMon != idx {
				s.invalidateAll()
			}
			return true
		}

		if s.selecting {
			if s.shape == canvas.ShapeFreehand {
				s.polyPts = append(s.polyPts, canvas.Pt{X: px, Y: py})
				s.selRect = polyBounds(s.polyPts).Intersect(om.capture.Image.Bounds())
			} else if s.shape == canvas.ShapeRect {
				s.updateRectDrag(px, py, om.capture.Image.Bounds())
			}
			return true
		}

		if s.dragHandle >= 0 {
			s.updateSelectionDrag(px, py, om.capture.Image.Bounds())
			return true
		}

		if s.draggingAnn && s.selectedAnn >= 0 && s.selectedAnn < len(s.anns) {
			lx := px - float64(s.selRect.Min.X)
			ly := py - float64(s.selRect.Min.Y)
			s.anns[s.selectedAnn].Translate(lx-s.dragAnnLast.X, ly-s.dragAnnLast.Y)
			s.dragAnnLast = canvas.Pt{X: lx, Y: ly}
			return true
		}

		if s.drawing {
			lx := px - float64(s.selRect.Min.X)
			ly := py - float64(s.selRect.Min.Y)
			s.curAnn.End = canvas.Pt{X: lx, Y: ly}
			if s.curAnn.Tool == canvas.ToolBrush || s.curAnn.Tool == canvas.ToolHighlight || s.curAnn.Tool == canvas.ToolSmartErase {
				s.curAnn.Points = append(s.curAnn.Points, canvas.Pt{X: lx, Y: ly})
			}
			return true
		}
		return false

	case ui.InputPointerDown:
		prevMon := s.activeMon
		s.activeMon = idx
		s.cursorX, s.cursorY = ev.X, ev.Y
		if prevMon != idx {
			s.invalidateAll()
		}
		s.moreOpen = false
		s.aiMenuOpen = false

		// Right-click resets selection or exits
		if ev.Button == 1 {
			if s.drawing && s.curAnn.Tool == canvas.ToolPolyline {
				s.commitCurrentAnnotation()
				return true
			}
			if s.hasSel {
				s.hasSel = false
				s.tool = canvas.ToolNone
				s.anns = nil
				s.polyPts = nil
				s.textActive = false
				s.updateSnap(pointerPixel(px, py))
			} else {
				s.closeAll()
			}
			return true
		}

		if ev.Button != 0 {
			return false
		}

		// Polygon multi-click selection mode
		if !s.hasSel && s.shape == canvas.ShapePolygon {
			if ev.Clicks >= 2 && len(s.polyPts) >= 3 {
				s.selRect = polyBounds(s.polyPts).Intersect(om.capture.Image.Bounds())
				s.hasSel = true
				return true
			}
			s.polyPts = append(s.polyPts, canvas.Pt{X: px, Y: py})
			return true
		}

		// Start region drag selection
		if !s.hasSel {
			s.updateSnap(pointerPixel(px, py))
			s.selecting = true
			s.selStart = canvas.Pt{X: px, Y: py}
			s.polyPts = []canvas.Pt{{X: px, Y: py}}
			s.selRect = image.Rectangle{}
			return true
		}

		// Double-click inside selection copies & closes immediately (QQ/PixPin feel)
		if ev.Clicks >= 2 && s.tool == canvas.ToolNone && image.Pt(int(px), int(py)).In(s.selRect) {
			s.finishCopy()
			return true
		}

		// Inside active selection with an annotation tool
		lx := px - float64(s.selRect.Min.X)
		ly := py - float64(s.selRect.Min.Y)

		if s.tool == canvas.ToolText {
			if s.textActive {
				s.commitTextAnnotation()
			}
			s.textActive = true
			s.textPos = canvas.Pt{X: lx, Y: ly}
			s.textDraft = ""
			return true
		}

		if s.tool == canvas.ToolStep {
			s.pushUndo()
			s.nextAnnID++
			s.anns = append(s.anns, canvas.Annotation{
				ID:         s.nextAnnID,
				Tool:       canvas.ToolStep,
				Color:      canvas.UIToNRGBA(s.inkColor),
				FontSize:   18,
				StepNumber: s.stepCounter,
				Start:      canvas.Pt{X: lx, Y: ly},
				End:        canvas.Pt{X: lx, Y: ly},
			})
			s.stepCounter++
			return true
		}

		if s.tool == canvas.ToolPolyline {
			if !s.drawing {
				s.drawing = true
				s.nextAnnID++
				s.curAnn = canvas.Annotation{
					ID:          s.nextAnnID,
					Tool:        canvas.ToolPolyline,
					Color:       canvas.UIToNRGBA(s.inkColor),
					StrokeWidth: s.strokeWidth,
					Points:      []canvas.Pt{{X: lx, Y: ly}},
				}
			} else {
				s.curAnn.Points = append(s.curAnn.Points, canvas.Pt{X: lx, Y: ly})
				if ev.Clicks >= 2 {
					s.commitCurrentAnnotation()
				}
			}
			return true
		}

		if s.tool == canvas.ToolSelect {
			hit := canvas.HitTest(s.anns, lx, ly)
			s.selectedAnn = hit
			if hit >= 0 {
				s.pushUndo()
				s.draggingAnn = true
				s.dragAnnLast = canvas.Pt{X: lx, Y: ly}
				return true
			}
		}

		if s.tool != canvas.ToolNone && s.tool != canvas.ToolSelect && s.tool != canvas.ToolWatermark {
			s.drawing = true
			s.nextAnnID++
			s.curAnn = canvas.Annotation{
				ID:          s.nextAnnID,
				Tool:        s.tool,
				Color:       canvas.UIToNRGBA(s.inkColor),
				StrokeWidth: s.strokeWidth,
				Filled:      s.filled,
				BlockSize:   s.blockSize,
				ZoomFactor:  2.2,
				Start:       canvas.Pt{X: lx, Y: ly},
				End:         canvas.Pt{X: lx, Y: ly},
				Points:      []canvas.Pt{{X: lx, Y: ly}},
			}
			return true
		}

		// Handle selection border resize or move
		if h := hitSelectionHandle(s.selRect, px, py, 10*sc); h >= 0 {
			s.dragHandle = h
			s.dragStart = canvas.Pt{X: px, Y: py}
			s.origSel = s.selRect
			return true
		}
		return false

	case ui.InputPointerUp:
		if s.selecting && ev.Button == 0 {
			s.selecting = false
			if ev.Canceled {
				s.selRect, s.polyPts = image.Rectangle{}, nil
				return true
			}
			if s.shape == canvas.ShapeRect {
				s.updateRectDrag(px, py, om.capture.Image.Bounds())
			}
			if s.selRect.Dx() < 8 || s.selRect.Dy() < 8 {
				s.selRect = image.Rectangle{}
				if math.Abs(px-s.selStart.X) < 8 && math.Abs(py-s.selStart.Y) < 8 {
					s.selRect = s.snapRect
				}
				s.polyPts = nil
			}
			s.hasSel = !s.selRect.Empty()
			if s.hasSel {
				if s.mode == modeScrollSelect {
					s.switchToScroll()
					return true
				}
				if s.mode == modeRecordSelect {
					s.switchToRecord()
					return true
				}
			}
			return true
		}
		if s.dragHandle >= 0 {
			s.dragHandle = -1
			return true
		}
		if s.draggingAnn {
			s.draggingAnn = false
			return true
		}
		if s.drawing && s.curAnn.Tool != canvas.ToolPolyline {
			if s.curAnn.Tool == canvas.ToolRuler {
				s.drawing = false
				return true
			}
			s.commitCurrentAnnotation()
			return true
		}
	}
	return false
}

func (s *overlaySession) updateRectDrag(x, y float64, clip image.Rectangle) {
	start := pointerPixel(s.selStart.X, s.selStart.Y)
	end := pointerPixel(x, y)
	s.selRect = image.Rect(start.X, start.Y, end.X, end.Y).Intersect(clip)
}

func (s *overlaySession) commitCurrentAnnotation() {
	s.drawing = false
	s.pushUndo()
	s.anns = append(s.anns, s.curAnn)
}

func (s *overlaySession) commitTextAnnotation() {
	txt := strings.TrimSpace(s.textDraft)
	s.textActive = false
	s.textDraft = ""
	if txt == "" {
		return
	}
	s.pushUndo()
	s.nextAnnID++
	s.anns = append(s.anns, canvas.Annotation{
		ID:       s.nextAnnID,
		Tool:     canvas.ToolText,
		Color:    canvas.UIToNRGBA(s.inkColor),
		FontSize: 16,
		Text:     txt,
		Start:    s.textPos,
		End:      s.textPos,
	})
}

func (s *overlaySession) addWatermarkAnnotation() {
	txt := strings.TrimSpace(s.app.settings.WatermarkText)
	if txt == "" {
		txt = "PinPix · 内部预览"
	}
	s.pushUndo()
	s.nextAnnID++
	s.anns = append(s.anns, canvas.Annotation{
		ID:      s.nextAnnID,
		Tool:    canvas.ToolWatermark,
		Color:   color.NRGBA{R: 120, G: 130, B: 145, A: 90},
		Opacity: 0.28,
		Text:    txt,
		Start:   canvas.Pt{X: 24, Y: 24},
	})
	s.app.ShowToast(s.app.T("toast.watermark_added", txt))
}

func (s *overlaySession) setTool(t canvas.Tool) {
	if s.tool == t {
		s.tool = canvas.ToolNone
		return
	}
	s.tool = t
	s.selectedAnn = -1
}

func (s *overlaySession) cropSelectionImage() *image.RGBA {
	om := s.activeMonitor()
	if om == nil || om.capture.Image == nil {
		return nil
	}
	if (s.shape == canvas.ShapeFreehand || s.shape == canvas.ShapePolygon) && len(s.polyPts) >= 3 {
		return canvas.CropPolygon(om.capture.Image, s.polyPts)
	}
	return canvas.CropRGBA(om.capture.Image, s.selRect)
}

func (s *overlaySession) renderSelectionFinal() *image.RGBA {
	base := s.cropSelectionImage()
	if base == nil {
		return nil
	}
	style := canvas.ExportStyle{
		CornerRadius: s.app.settings.CornerRadius,
		ShadowSize:   s.app.settings.ShadowSize,
	}
	return canvas.RenderFinal(base, s.anns, style)
}

func (s *overlaySession) finishCopy() {
	img := s.renderSelectionFinal()
	s.closeAll()
	if img != nil {
		s.app.CopyImageToClipboard(img, "区域截图")
	}
}

func (s *overlaySession) finishPin() {
	img := s.renderSelectionFinal()
	om := s.activeMonitor()
	x, y := 140, 100
	if om != nil {
		origin := om.capture.Monitor.Bounds.Min.Add(s.selRect.Min)
		x, y = origin.X, origin.Y
	}
	s.closeAll()
	if img != nil {
		s.app.RecordHistory(img, "屏幕贴图")
		s.app.OpenImagePin(img, x, y)
	}
}

func (s *overlaySession) finishExportPreview() {
	base := s.cropSelectionImage()
	anns := append([]canvas.Annotation(nil), s.anns...)
	s.closeAll()
	if base != nil {
		s.app.OpenExportPreview(base, anns)
	}
}

func (s *overlaySession) runAutoMosaic() {
	base := s.cropSelectionImage()
	if base == nil {
		return
	}
	go func() {
		res, err := s.app.RecognizeImage(base)
		if err != nil {
			s.app.ShowToast("自动打码需要本地 OCR: " + err.Error())
			return
		}
		matches := redact.FindSensitiveRegions(res.Words, s.app.settings.RedactKeywords)
		mygo.RunOnMain(func() {
			if s.closed {
				return
			}
			if len(matches) == 0 {
				s.app.ShowToast(s.app.T("toast.no_sensitive"))
				return
			}
			s.pushUndo()
			for _, m := range matches {
				s.nextAnnID++
				s.anns = append(s.anns, canvas.Annotation{
					ID:        s.nextAnnID,
					Tool:      canvas.ToolMosaic,
					BlockSize: 10,
					Start:     canvas.Pt{X: float64(m.Rect.Min.X), Y: float64(m.Rect.Min.Y)},
					End:       canvas.Pt{X: float64(m.Rect.Max.X), Y: float64(m.Rect.Max.Y)},
				})
			}
			s.invalidateAll()
			s.app.ShowToast(s.app.T("toast.redacted_count", len(matches)))
		})
	}()
}

func (s *overlaySession) runLocalOCR() {
	img := s.renderSelectionFinal()
	s.closeAll()
	if img != nil {
		s.app.OpenOCRWindow(img)
	}
}

func (s *overlaySession) runAI(task ai.Task) {
	img := s.renderSelectionFinal()
	s.closeAll()
	if img != nil {
		s.app.OpenAIWindow(img, task)
	}
}

func (s *overlaySession) runBarcodeScan() {
	img := s.renderSelectionFinal()
	s.closeAll()
	if img == nil {
		return
	}
	res, err := barcode.Decode(img)
	if err != nil {
		s.app.ShowToast(err.Error())
		return
	}
	s.app.ShowBarcodeWindow(res, false)
}

func (s *overlaySession) switchToScroll() {
	om := s.activeMonitor()
	if om == nil || s.selRect.Empty() {
		return
	}
	phys := s.selRect.Add(om.capture.Monitor.Bounds.Min)
	sc := s.scaleOf(s.activeMon)
	s.closeAll()
	s.app.StartScrollSession(phys, sc)
}

func (s *overlaySession) switchToRecord() {
	om := s.activeMonitor()
	if om == nil || s.selRect.Empty() {
		return
	}
	phys := s.selRect.Add(om.capture.Monitor.Bounds.Min)
	sc := s.scaleOf(s.activeMon)
	s.closeAll()
	s.app.StartRecordSession(phys, sc)
}

func (s *overlaySession) updateSelectionDrag(px, py float64, bounds image.Rectangle) {
	dx := int(px - s.dragStart.X)
	dy := int(py - s.dragStart.Y)
	r := s.origSel
	switch s.dragHandle {
	case 0:
		r = r.Add(image.Pt(dx, dy))
	case 1:
		r.Min.X += dx
		r.Min.Y += dy
	case 2:
		r.Max.X += dx
		r.Min.Y += dy
	case 3:
		r.Min.X += dx
		r.Max.Y += dy
	case 4:
		r.Max.X += dx
		r.Max.Y += dy
	}
	r = r.Canon().Intersect(bounds)
	if r.Dx() >= 16 && r.Dy() >= 16 {
		s.selRect = r
	}
}

func hitSelectionHandle(r image.Rectangle, px, py, tol float64) int {
	near := func(x, y int) bool {
		return math.Abs(px-float64(x)) <= tol && math.Abs(py-float64(y)) <= tol
	}
	switch {
	case near(r.Min.X, r.Min.Y):
		return 1
	case near(r.Max.X, r.Min.Y):
		return 2
	case near(r.Min.X, r.Max.Y):
		return 3
	case near(r.Max.X, r.Max.Y):
		return 4
	case image.Pt(int(px), int(py)).In(r):
		return 0
	default:
		return -1
	}
}

func drawSelectionHandles(p *ui.Painter, sr ui.Rect, accent ui.Color) {
	pts := [8][2]float32{
		{sr.X, sr.Y}, {sr.X + sr.W/2, sr.Y}, {sr.X + sr.W, sr.Y},
		{sr.X, sr.Y + sr.H/2}, {sr.X + sr.W, sr.Y + sr.H/2},
		{sr.X, sr.Y + sr.H}, {sr.X + sr.W/2, sr.Y + sr.H}, {sr.X + sr.W, sr.Y + sr.H},
	}
	for _, pt := range pts {
		h := ui.Rect{X: pt[0] - 3.5, Y: pt[1] - 3.5, W: 7, H: 7}
		p.Fill(h, ui.Hex("#FFFFFF"), 1.5)
		p.Stroke(h, accent, 1.5, 1.5)
	}
}

func polyBounds(pts []canvas.Pt) image.Rectangle {
	if len(pts) == 0 {
		return image.Rectangle{}
	}
	minX, minY := pts[0].X, pts[0].Y
	maxX, maxY := minX, minY
	for _, p := range pts[1:] {
		if p.X < minX {
			minX = p.X
		}
		if p.Y < minY {
			minY = p.Y
		}
		if p.X > maxX {
			maxX = p.X
		}
		if p.Y > maxY {
			maxY = p.Y
		}
	}
	return image.Rect(int(minX), int(minY), int(maxX), int(maxY))
}

func truncateRunes(s string, maxLen int) string {
	r := []rune(s)
	if len(r) <= maxLen {
		return s
	}
	return string(r[:maxLen]) + "…"
}

func estimatePillWidth(s string) float32 {
	var w float32
	for _, r := range s {
		if r < 128 {
			w += 6.6
		} else {
			w += 11.8
		}
	}
	return w
}

func ifCursor(cond bool, a, b ui.Cursor) ui.Cursor {
	if cond {
		return a
	}
	return b
}

func ifColor(cond bool, a, b ui.Color) ui.Color {
	if cond {
		return a
	}
	return b
}

func ifFloat(cond bool, a, b float32) float32 {
	if cond {
		return a
	}
	return b
}

func ifStr(cond bool, a, b string) string {
	if cond {
		return a
	}
	return b
}

// Unused helper guard for strconv import if needed
var _ = strconv.Itoa
