package app

import (
	"image"
	"math"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/canvas"
	"pinpix/internal/icons"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

const (
	pinMenuCardW    float32 = 216
	pinMenuCardPad  float32 = 5
	pinMenuRowH     float32 = 28
	pinMenuSepH     float32 = 9
	pinMenuOuterPad float32 = 14
)

type pinMenuItem struct {
	Label    string
	Shortcut string
	Icon     *ui.SVG
	Checked  bool
	Danger   bool
	Disabled bool
	Sep      bool
	Action   func()
}

type pinMenuSession struct {
	pin         *PinWindow
	items       []pinMenuItem
	highlighted int
	onClose     func()
}

func (p *PinWindow) buildContextMenuItems() []pinMenuItem {
	t := p.app.T
	var items []pinMenuItem

	addSep := func() {
		if len(items) > 0 && !items[len(items)-1].Sep {
			items = append(items, pinMenuItem{Sep: true})
		}
	}

	switch p.kind {
	case PinKindImage:
		if len(p.selectedWord) > 0 && !p.thumbnail {
			items = append(items,
				pinMenuItem{
					Label:    t("pin.menu_copy_text"),
					Shortcut: "Ctrl+C",
					Icon:     icons.Copy,
					Action:   p.copySelectedText,
				},
				pinMenuItem{
					Label:  t("pin.mark_highlight"),
					Icon:   icons.ToolHighlight,
					Action: func() { p.addMarkToSelection(MarkHighlight) },
				},
				pinMenuItem{
					Label:  t("pin.mark_wavy"),
					Icon:   icons.ToolBrush,
					Action: func() { p.addMarkToSelection(MarkWavy) },
				},
				pinMenuItem{
					Label:  t("pin.mark_underline"),
					Icon:   icons.ToolText,
					Action: func() { p.addMarkToSelection(MarkUnderline) },
				},
				pinMenuItem{
					Label:  t("pin.mark_strike"),
					Icon:   icons.Scissors,
					Action: func() { p.addMarkToSelection(MarkStrike) },
				},
				pinMenuItem{
					Label:    t("pin.menu_clear_selection"),
					Shortcut: "Esc",
					Icon:     icons.Close,
					Action: func() {
						p.selectedWord = nil
						p.syncSelectionBar()
						p.invalidate()
					},
				},
			)
			addSep()
		}

		copyShortcut := "Ctrl+C"
		if len(p.selectedWord) > 0 {
			copyShortcut = ""
		}
		items = append(items,
			pinMenuItem{
				Label:    t("pin.menu_copy_image"),
				Shortcut: copyShortcut,
				Icon:     icons.Copy,
				Action:   p.copyWholeImage,
			},
			pinMenuItem{
				Label:  t("pin.menu_export"),
				Icon:   icons.Save,
				Action: func() { p.app.OpenExportPreview(p.img, p.anns) },
			},
			pinMenuItem{
				Label:   t("pin.menu_annotate"),
				Icon:    icons.ToolBrush,
				Checked: p.annotateMode,
				Action:  p.toggleAnnotateMode,
			},
			pinMenuItem{
				Label:  t("pin.menu_translate"),
				Icon:   icons.Translate,
				Action: func() { p.app.OpenAIWindow(p.img, ai.TaskTranslate) },
			},
			pinMenuItem{
				Label:  t("pin.menu_ocr"),
				Icon:   icons.OCR,
				Action: func() { p.app.OpenOCRWindow(p.img) },
			},
			pinMenuItem{
				Label:  t("pin.menu_scan_qrcode"),
				Icon:   icons.QRCode,
				Action: func() { p.app.ScanImageBarcode(p.img) },
			},
		)

		addSep()
		isActualSize := !p.thumbnail && math.Abs(p.scale-1.0) < 0.01
		items = append(items,
			pinMenuItem{
				Label:    t("pin.menu_rotate"),
				Shortcut: "R",
				Icon:     icons.Rotate,
				Action:   p.rotate90,
			},
			pinMenuItem{
				Label:    t("pin.menu_flip_h"),
				Shortcut: "H",
				Icon:     icons.FlipH,
				Checked:  p.flipH,
				Action:   p.toggleFlipH,
			},
			pinMenuItem{
				Label:    t("pin.menu_grayscale"),
				Shortcut: "G",
				Icon:     icons.Eye,
				Checked:  p.grayscale,
				Action:   p.toggleGrayscale,
			},
			pinMenuItem{
				Label:    t("pin.menu_reset_size"),
				Shortcut: "0",
				Icon:     icons.CaptureFull,
				Disabled: isActualSize,
				Action:   p.resetActualSize,
			},
			pinMenuItem{
				Label:    t("pin.menu_thumbnail"),
				Shortcut: "M",
				Icon:     icons.Layers,
				Checked:  p.thumbnail,
				Action:   p.toggleThumbnail,
			},
			pinMenuItem{
				Label:    t("pin.menu_passthrough"),
				Shortcut: "T",
				Icon:     icons.Ghost,
				Checked:  p.clickThrough,
				Action:   p.toggleClickThrough,
			},
		)

	case PinKindText:
		items = append(items,
			pinMenuItem{
				Label:    t("pin.menu_copy_content"),
				Shortcut: "Ctrl+C",
				Icon:     icons.Copy,
				Action:   p.copySelectedOrWhole,
			},
			pinMenuItem{
				Label:    t("pin.menu_thumbnail"),
				Shortcut: "M",
				Icon:     icons.Layers,
				Checked:  p.thumbnail,
				Action:   p.toggleThumbnail,
			},
			pinMenuItem{
				Label:    t("pin.menu_passthrough"),
				Shortcut: "T",
				Icon:     icons.Ghost,
				Checked:  p.clickThrough,
				Action:   p.toggleClickThrough,
			},
		)

	case PinKindColor:
		items = append(items,
			pinMenuItem{
				Label:    t("pin.menu_copy_color"),
				Shortcut: "Ctrl+C",
				Icon:     icons.Copy,
				Action:   p.copySelectedOrWhole,
			},
			pinMenuItem{
				Label:    t("pin.menu_thumbnail"),
				Shortcut: "M",
				Icon:     icons.Layers,
				Checked:  p.thumbnail,
				Action:   p.toggleThumbnail,
			},
			pinMenuItem{
				Label:    t("pin.menu_passthrough"),
				Shortcut: "T",
				Icon:     icons.Ghost,
				Checked:  p.clickThrough,
				Action:   p.toggleClickThrough,
			},
		)

	case PinKindFile:
		items = append(items,
			pinMenuItem{
				Label:    t("pin.menu_copy_path"),
				Shortcut: "Ctrl+C",
				Icon:     icons.Copy,
				Action:   p.copySelectedOrWhole,
			},
			pinMenuItem{
				Label:    t("pin.menu_thumbnail"),
				Shortcut: "M",
				Icon:     icons.Layers,
				Checked:  p.thumbnail,
				Action:   p.toggleThumbnail,
			},
			pinMenuItem{
				Label:    t("pin.menu_passthrough"),
				Shortcut: "T",
				Icon:     icons.Ghost,
				Checked:  p.clickThrough,
				Action:   p.toggleClickThrough,
			},
		)
	}

	addSep()
	items = append(items, pinMenuItem{
		Label:    t("pin.menu_close"),
		Shortcut: "Esc",
		Icon:     icons.Close,
		Danger:   true,
		Action: func() {
			if p.win != nil && !p.win.IsDestroyed() {
				p.win.Close()
			}
		},
	})

	return items
}

func pinMenuCardSize(items []pinMenuItem) (float32, float32) {
	h := pinMenuCardPad*2 + 2 // top/bottom border
	for _, it := range items {
		if it.Sep {
			h += pinMenuSepH
		} else {
			h += pinMenuRowH
		}
	}
	return pinMenuCardW, h
}

func placePinMenuRect(cursor image.Point, work image.Rectangle, scale float64, cardW, cardH, outerPad float32) image.Rectangle {
	if scale <= 0 {
		scale = 1
	}
	cw := max(1, int(math.Round(float64(cardW)*scale)))
	ch := max(1, int(math.Round(float64(cardH)*scale)))
	pad := max(0, int(math.Round(float64(outerPad)*scale)))

	x := cursor.X
	y := cursor.Y
	if !work.Empty() {
		if x+cw > work.Max.X {
			x = cursor.X - cw
		}
		if y+ch > work.Max.Y {
			y = cursor.Y - ch
		}
		if x+cw > work.Max.X {
			x = work.Max.X - cw
		}
		if y+ch > work.Max.Y {
			y = work.Max.Y - ch
		}
		if x < work.Min.X {
			x = work.Min.X
		}
		if y < work.Min.Y {
			y = work.Min.Y
		}
	}
	return image.Rect(x-pad, y-pad, x+cw+pad, y+ch+pad)
}

func monitorForPoint(pt image.Point) (image.Rectangle, float64) {
	mons := winapi.ListMonitors()
	if len(mons) == 0 {
		return image.Rectangle{}, 1
	}
	chosen := mons[0]
	for _, m := range mons {
		if pt.In(m.Bounds) {
			chosen = m
			break
		}
		if m.Primary {
			chosen = m
		}
	}
	work := chosen.Work
	if work.Empty() {
		work = chosen.Bounds
	}
	sc := chosen.Scale
	if sc <= 0 {
		sc = 1
	}
	return work, sc
}

func (a *App) closePinContextMenu(only *mygo.Window) {
	a.mu.Lock()
	w := a.pinMenuWin
	if w == nil || (only != nil && w != only) {
		a.mu.Unlock()
		return
	}
	a.pinMenuWin = nil
	a.pinMenuOwner = nil
	a.mu.Unlock()

	if !w.IsDestroyed() {
		w.Close()
	}
}

func (p *PinWindow) openContextMenu() {
	p.contextMenuRequests++
	if p.app == nil || !mygo.App.IsReady() {
		return
	}
	mygo.RunOnMain(func() {
		p.app.closePinContextMenu(nil)

		items := p.buildContextMenuItems()
		cardW, cardH := pinMenuCardSize(items)
		winW := int(math.Ceil(float64(cardW + pinMenuOuterPad*2)))
		winH := int(math.Ceil(float64(cardH + pinMenuOuterPad*2)))

		cx, cy := winapi.CursorPos()
		work, scale := monitorForPoint(image.Pt(cx, cy))
		bounds := placePinMenuRect(image.Pt(cx, cy), work, scale, cardW, cardH, pinMenuOuterPad)

		var menuWin *mygo.Window
		sess := &pinMenuSession{
			pin:         p,
			items:       items,
			highlighted: -1,
			onClose: func() {
				p.app.closePinContextMenu(menuWin)
			},
		}

		menuWin = mygo.NewWindow(mygo.WindowOptions{
			Title:         "PinPix Menu",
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
			Content:       ui.View(sess.render),
		})
		_, _ = winapi.PlaceFramelessWindowPixels(menuWin.NativeHandle(), bounds)

		p.app.mu.Lock()
		p.app.pinMenuWin = menuWin
		p.app.pinMenuOwner = p
		p.app.mu.Unlock()

		menuWin.OnClosed(func() {
			p.app.mu.Lock()
			if p.app.pinMenuWin == menuWin {
				p.app.pinMenuWin = nil
				p.app.pinMenuOwner = nil
			}
			p.app.mu.Unlock()
		})

		menuWin.Show()
		menuWin.Focus()
		menuWin.OnBlur(func() {
			p.app.closePinContextMenu(menuWin)
		})
	})
}

// NewPinContextMenuForTest constructs a headless renderer for PinWindow's unified context menu.
func (p *PinWindow) NewPinContextMenuForTest() (func(c *ui.Context), int, int) {
	items := p.buildContextMenuItems()
	cardW, cardH := pinMenuCardSize(items)
	sess := &pinMenuSession{
		pin:         p,
		items:       items,
		highlighted: -1,
		onClose:     func() {},
	}
	winW := int(math.Ceil(float64(cardW + pinMenuOuterPad*2)))
	winH := int(math.Ceil(float64(cardH + pinMenuOuterPad*2)))
	return sess.render, winW, winH
}

func (s *pinMenuSession) moveHighlight(delta int) {
	n := len(s.items)
	if n == 0 {
		return
	}
	idx := s.highlighted
	for step := 0; step < n; step++ {
		if idx < 0 {
			if delta > 0 {
				idx = 0
			} else {
				idx = n - 1
			}
		} else {
			idx = (idx + delta + n) % n
		}
		if !s.items[idx].Sep && !s.items[idx].Disabled {
			s.highlighted = idx
			return
		}
	}
}

func (s *pinMenuSession) trigger(it pinMenuItem) {
	if it.Disabled || it.Sep {
		return
	}
	if s.onClose != nil {
		s.onClose()
	}
	if it.Action != nil {
		it.Action()
	}
}

func (s *pinMenuSession) render(c *ui.Context) {
	tk := s.pin.app.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().Background(ui.Transparent)

	if c.Shortcut(0, ui.KeyEscape) {
		if s.onClose != nil {
			s.onClose()
		}
		return
	}
	if c.Shortcut(0, ui.KeyDown) {
		s.moveHighlight(1)
	}
	if c.Shortcut(0, ui.KeyUp) {
		s.moveHighlight(-1)
	}
	if c.Shortcut(0, ui.KeyEnter) || c.Shortcut(0, ui.KeySpace) {
		if s.highlighted >= 0 && s.highlighted < len(s.items) {
			s.trigger(s.items[s.highlighted])
			return
		}
	}

	w, h := c.Size()
	// Clicking in the transparent outer shadow margin dismisses the menu cleanly.
	backdrop := ui.Box(c).Size(w, h).Background(ui.Transparent)
	backdrop.HandleInput(func(ev ui.InputEvent) bool {
		if ev.Kind == ui.InputPointerDown {
			inCard := ev.X >= pinMenuOuterPad && ev.X <= w-pinMenuOuterPad &&
				ev.Y >= pinMenuOuterPad && ev.Y <= h-pinMenuOuterPad
			if !inCard && s.onClose != nil {
				s.onClose()
				return true
			}
		}
		return false
	}).Children(func() {
		card := ui.Column(c).
			Key("pin-menu-card").
			Absolute().Left(pinMenuOuterPad).Top(pinMenuOuterPad).
			Width(pinMenuCardW).
			Padding(pinMenuCardPad).
			Radius(tk.RadiusLG).
			Background(tk.ToolbarBg).
			Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow)

		uiEntrancePose(c, card, "pin-menu-entered", ui.Pose{Y: -4, Scale: 0.97, Fade: 0.35}, theme.MotionPopover)

		card.Children(func() {
			for i, item := range s.items {
				idx := i
				it := item
				if it.Sep {
					ui.Box(c).
						WidthPercent(100).
						Height(pinMenuSepH).
						Padding(4, 8, 4, 8).
						Children(func() {
							ui.Box(c).WidthPercent(100).Height(1).Background(tk.ToolbarDivider)
						})
					continue
				}

				row := ui.Row(c).
					WidthPercent(100).
					Height(pinMenuRowH).
					PaddingX(8).
					Gap(8).
					AlignItems(ui.Center).
					Radius(tk.RadiusSM).
					Role(ui.RoleMenuItem).
					Label(it.Label).
					Disabled(it.Disabled)

				if !it.Disabled {
					row.Cursor(ui.CursorPointer).HandleInput(func(ev ui.InputEvent) bool {
						if ev.Kind == ui.InputPointerMove && s.highlighted != idx {
							s.highlighted = idx
							return true
						}
						return false
					})
				}

				// Resolve pointer input before building the frame so every row
				// uses the same active index, including during keyboard navigation.
				hovered := !it.Disabled && s.highlighted == idx

				textCol := tk.ToolbarText
				iconCol := tk.ToolbarTextMuted
				shortcutCol := tk.TextMuted

				switch {
				case it.Disabled:
					textCol = tk.TextMuted
					iconCol = tk.TextMuted
					shortcutCol = tk.TextMuted
				case it.Danger:
					textCol = tk.Danger
					iconCol = tk.Danger
					shortcutCol = tk.Danger.Alpha(0.75)
					if hovered {
						row.Background(tk.DangerSoft)
					}
				default:
					if it.Checked {
						iconCol = tk.Accent
					}
					if hovered {
						row.Background(tk.ToolbarHover)
						if !it.Checked {
							iconCol = tk.ToolbarText
						}
					}
				}

				row.Children(func() {
					if it.Icon != nil {
						ui.Icon(c, it.Icon).Size(13.5, 13.5).TextColor(iconCol)
					} else {
						ui.Box(c).Size(13.5, 13.5)
					}
					ui.Text(c, it.Label).
						Grow(1).
						SingleLine().
						FontSize(12).
						FontWeight(ifInt(it.Checked, 500, 400)).
						TextColor(textCol)
					if it.Checked {
						ui.Icon(c, icons.Check).Size(12, 12).TextColor(tk.Accent)
					}
					if it.Shortcut != "" {
						ui.Text(c, it.Shortcut).
							SingleLine().
							Font(theme.FontMono).
							FontSize(10.5).
							TextColor(shortcutCol)
					}
				})

				if !it.Disabled && row.Clicked() {
					s.trigger(it)
					return
				}
			}
		})
	})
}

var _ = canvas.ToolNone
