package app

import (
	"math"
	"strings"

	"github.com/egoist/mygo/plugins/glass"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/canvas"
	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

type shapeMatchKey struct{}

func overlayGlassMaterial(tk theme.Tokens) glass.Glass {
	tint := ui.RGBA(252, 252, 254, 0.72)
	if tk.Dark {
		tint = ui.RGBA(24, 26, 31, 0.74)
	}
	return glass.Glass{
		Style:   glass.Regular,
		Tint:    tint,
		Clarity: 0.25,
	}
}

func (s *overlaySession) renderShapeBar(c *ui.Context, om *overlayMonitor, tk theme.Tokens) {
	barW := float32(236)
	ui.Row(c).
		Key("overlay-shape-bar").
		Absolute().
		Left((om.dipW-barW)/2).
		Top(18).
		Width(barW).
		Height(34).
		PaddingX(5).
		Gap(3).
		AlignItems(ui.Center).
		Justify(ui.Center).
		Material(overlayGlassMaterial(tk)).
		Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(17).
		Shadow(0, 8, 24, 0, tk.ToolbarShadow).
		Transition(theme.MotionPopoverTransition).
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
				fg := tk.ToolbarTextMuted
				if active {
					fg = tk.ToolbarActiveText
				}
				btn := ui.Row(c).
					Key(item.sh).
					Height(24).
					Radius(12).
					Cursor(ui.CursorPointer).
					Role(ui.RoleButton).
					Label(item.label).
					Children(func() {
						if active {
							ui.Box(c).
								Absolute().
								Fill().
								ZIndex(-1).
								Radius(12).
								Background(tk.ToolbarActiveBg).
								Transition(ui.ElementTransition{
									Animation: &theme.MotionNav,
									Match:     shapeMatchKey{},
								})
						}
						ui.Row(c).
							Height(24).
							PaddingX(9).
							Gap(5).
							AlignItems(ui.Center).
							ZIndex(1).
							Children(func() {
								ui.Icon(c, item.icon).Size(12.5, 12.5).TextColor(fg)
								ui.Text(c, item.label).SingleLine().FontSize(11.5).FontWeight(ifInt(active, 600, 400)).TextColor(fg)
							})
					})
				if !active && btn.Hovered() {
					btn.Background(tk.ToolbarHover)
				}
				btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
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

	barW := float32(724)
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
			Transition(theme.MotionColorTransition).
			Children(func() {
				ui.Icon(c, ic).Size(15, 15).TextColor(fg)
			})
		if !active && b.Hovered() {
			b.Background(tk.ToolbarHover)
		}
		b.AnimatePose(theme.PressPose(b.Pressed(), false), theme.MotionTap)
		if b.Clicked() {
			fn()
		}
	}

	sep := func() {
		ui.Box(c).Size(1, 16).Margin(0, 2, 0, 2).Background(tk.ToolbarDivider)
	}

	// Primary Liquid Glass HUD capsule over the frozen desktop capture
	ui.Row(c).
		Key("overlay-main-toolbar").
		Absolute().
		Left(bx).
		Top(by).
		Height(40).
		PaddingX(8).
		Gap(3).
		AlignItems(ui.Center).
		Material(overlayGlassMaterial(tk)).
		Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Radius(tk.RadiusXL).
		Shadow(0, 10, 28, 0, tk.ToolbarShadow).
		Transition(theme.MotionPopoverTransition).
		Children(func() {
			// Group 1: Markup tools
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

			// Group 2: Smart workflows
			iconBtn(icons.CaptureScroll, s.app.T("ov.switch_scroll"), false, s.switchToScroll)
			iconBtn(icons.CaptureRecord, s.app.T("ov.switch_record"), false, s.switchToRecord)
			iconBtn(icons.OCR, s.app.T("ov.local_ocr"), false, s.runLocalOCR)
			iconBtn(icons.QRCode, s.app.T("ov.scan_qrcode"), false, s.runBarcodeScan)
			iconBtn(icons.Sparkles, s.app.T("ov.ai_suite"), s.aiMenuOpen, func() {
				s.aiMenuOpen = !s.aiMenuOpen
				s.moreOpen = false
			})

			sep()

			// Group 3: History & Output
			iconBtn(icons.Undo, s.app.T("ov.undo"), false, s.undo)
			iconBtn(icons.Redo, s.app.T("ov.redo"), false, s.redo)
			iconBtn(icons.Pin, s.app.T("ov.pin"), false, s.finishPin)
			iconBtn(icons.Save, s.app.T("ov.export"), false, s.finishExportPreview)

			// Cobalt primary CTA — Copy & Done
			copyBtn := ui.Row(c).
				Height(26).
				PaddingX(11).
				Gap(4).
				AlignItems(ui.Center).
				Radius(7).
				Background(tk.Accent).
				InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.24)).
				Cursor(ui.CursorPointer).
				Role(ui.RoleButton).
				Label(s.app.T("ov.done")).
				Tooltip(s.app.T("ov.copy_tip")).
				Transition(theme.MotionColorTransition).
				Children(func() {
					ui.Icon(c, icons.Check).Size(13, 13).TextColor(tk.AccentText)
					ui.Text(c, s.app.T("ov.done")).SingleLine().FontSize(12).FontWeight(500).TextColor(tk.AccentText)
				})
			if copyBtn.Pressed() {
				copyBtn.Background(tk.AccentPressed)
			} else if copyBtn.Hovered() {
				copyBtn.Background(tk.AccentHover)
			}
			copyBtn.AnimatePose(theme.PressPose(copyBtn.Pressed(), false), theme.MotionTap)
			if copyBtn.Clicked() {
				s.finishCopy()
			}

			iconBtn(icons.Close, s.app.T("ov.cancel"), false, s.closeAll)
		})

	subY := by + barH + 6
	if subAbove {
		subY = by - 44
	}

	// Sub-bar 1: Extended markup tools
	if s.moreOpen {
		ui.Row(c).
			Key("overlay-sub-more").
			Absolute().Left(bx).Top(subY).Height(36).PaddingX(8).Gap(4).
			AlignItems(ui.Center).
			Material(overlayGlassMaterial(tk)).
			Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
			Radius(tk.RadiusLG).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow).
			Transition(theme.MotionPopoverTransition).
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
						Radius(tk.RadiusSM).Background(bg).Cursor(ui.CursorPointer).
						Role(ui.RoleButton).Label(ex.name).
						Transition(theme.MotionColorTransition).
						Children(func() {
							ui.Icon(c, ex.ic).Size(13.5, 13.5).TextColor(fg)
							ui.Text(c, ex.name).SingleLine().FontSize(11.5).FontWeight(ifInt(active, 500, 400)).TextColor(fg)
						})
					if !active && b.Hovered() {
						b.Background(tk.ToolbarHover)
					}
					b.AnimatePose(theme.PressPose(b.Pressed(), false), theme.MotionTap)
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

	// Sub-bar 2: AI Vision & Barcode suite
	if s.aiMenuOpen {
		ui.Row(c).
			Key("overlay-sub-ai").
			Absolute().Left(bx+200).Top(subY).Height(36).PaddingX(8).Gap(4).
			AlignItems(ui.Center).
			Material(overlayGlassMaterial(tk)).
			Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
			Radius(tk.RadiusLG).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow).
			Transition(theme.MotionPopoverTransition).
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
						Radius(tk.RadiusSM).Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(it.name).
						Transition(theme.MotionColorTransition).
						Children(func() {
							ui.Icon(c, it.ic).Size(13.5, 13.5).TextColor(tk.Accent)
							ui.Text(c, it.name).SingleLine().FontSize(11.5).FontWeight(500).TextColor(tk.ToolbarText)
						})
					if b.Hovered() {
						b.Background(tk.ToolbarHover)
					}
					b.AnimatePose(theme.PressPose(b.Pressed(), false), theme.MotionTap)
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

	// Sub-bar 3: Active tool stroke / color / fill properties
	if s.tool != canvas.ToolNone && s.tool != canvas.ToolSelect && s.tool != canvas.ToolRuler {
		ui.Row(c).
			Key("overlay-sub-props").
			Absolute().Left(bx).Top(subY).Height(34).PaddingX(10).Gap(8).
			AlignItems(ui.Center).
			Material(overlayGlassMaterial(tk)).
			Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
			Radius(tk.RadiusLG).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow).
			Transition(theme.MotionPopoverTransition).
			Children(func() {
				weights := []float64{2, 4, 7}
				for _, w := range weights {
					active := math.Abs(s.strokeWidth-w) < 0.6
					sz := float32(w + 4.5)
					b := ui.Box(c).Size(22, 22).Radius(11).Justify(ui.Center).AlignItems(ui.Center).
						Background(ifColor(active, tk.ToolbarActiveBg, ui.Transparent)).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.stroke_weight", w)).
						Transition(theme.MotionColorTransition).
						Children(func() {
							ui.Box(c).Size(sz, sz).Radius(sz / 2).Background(ifColor(active, tk.ToolbarActiveText, tk.ToolbarTextMuted))
						})
					if !active && b.Hovered() {
						b.Background(tk.ToolbarHover)
					}
					b.AnimatePose(theme.PressPose(b.Pressed(), false), theme.MotionTap)
					if b.Clicked() {
						s.strokeWidth = w
						s.blockSize = int(w*2 + 6)
					}
				}

				sep()

				for _, sw := range theme.AnnotationSwatches {
					active := sw == s.inkColor
					b := ui.Box(c).Size(18, 18).Radius(9).Background(sw).
						Border(ifFloat(active, 2, 1), ifColor(active, tk.Accent, tk.ToolbarBorder)).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.color_swatch"))
					b.AnimatePose(theme.PressPose(b.Pressed(), false), theme.MotionTap)
					if b.Clicked() {
						s.inkColor = sw
						if s.selectedAnn >= 0 && s.selectedAnn < len(s.anns) {
							s.anns[s.selectedAnn].Color = canvas.UIToNRGBA(sw)
						}
					}
				}

				if s.tool == canvas.ToolRect || s.tool == canvas.ToolEllipse {
					sep()
					fillBtn := ui.Row(c).Height(22).PaddingX(8).AlignItems(ui.Center).Radius(tk.RadiusSM).
						Background(ifColor(s.filled, tk.ToolbarActiveBg, ui.Transparent)).
						Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(s.app.T("ov.fill_toggle")).
						Transition(theme.MotionColorTransition).
						Children(func() {
							ui.Text(c, ifStr(s.filled, s.app.T("ov.filled"), s.app.T("ov.stroked"))).
								SingleLine().FontSize(11.5).FontWeight(ifInt(s.filled, 500, 400)).
								TextColor(ifColor(s.filled, tk.ToolbarActiveText, tk.ToolbarText))
						})
					if !s.filled && fillBtn.Hovered() {
						fillBtn.Background(tk.ToolbarHover)
					}
					fillBtn.AnimatePose(theme.PressPose(fillBtn.Pressed(), false), theme.MotionTap)
					if fillBtn.Clicked() {
						s.filled = !s.filled
					}
				}
			})
	}
}
