package app

import (
	"image"
	"math"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/barcode"
	"pinpix/internal/canvas"
	"pinpix/internal/icons"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

const trayMenuCardW float32 = 228

type trayMenuSession struct {
	app         *App
	items       []pinMenuItem
	highlighted int
	onClose     func()
}

func (a *App) buildTrayMenuItems() []pinMenuItem {
	hk := a.settings.Hotkeys
	totalPins, passthroughPins := a.ActivePinStats()
	upd := a.GetUpdateState()

	items := []pinMenuItem{
		{
			Label:    a.T("tray.capture"),
			Shortcut: hk.Capture,
			Icon:     icons.CaptureRect,
			Action:   func() { a.StartCapture(canvas.ShapeRect) },
		},
		{
			Label:    a.T("tray.scroll"),
			Shortcut: hk.Scroll,
			Icon:     icons.CaptureScroll,
			Action:   a.StartScrollCaptureFromOverlay,
		},
		{
			Label:    a.T("tray.record"),
			Shortcut: hk.Record,
			Icon:     icons.CaptureRecord,
			Action:   a.StartRecordFromOverlay,
		},
		{
			Label:    a.T("tray.fullscreen"),
			Shortcut: hk.Fullscreen,
			Icon:     icons.CaptureFull,
			Action:   a.CaptureFullscreenNow,
		},
		{
			Label:    a.T("tray.delay", a.settings.DelaySeconds),
			Shortcut: hk.DelayCapture,
			Icon:     icons.CaptureDelay,
			Action:   a.StartDelayCapture,
		},
		{Sep: true},
		{
			Label:    a.T("tray.pin_clipboard"),
			Shortcut: hk.PinClipboard,
			Icon:     icons.Pin,
			Action:   a.PinFromClipboard,
		},
		{
			Label:    a.T("tray.restore_pin"),
			Shortcut: hk.RestorePin,
			Icon:     icons.History,
			Action:   a.RestoreLastClosedPin,
		},
	}

	if passthroughPins > 0 {
		items = append(items, pinMenuItem{
			Label:   a.T("tray.disable_passthrough", passthroughPins),
			Icon:    icons.Ghost,
			Checked: true,
			Action:  a.DisableAllClickThrough,
		})
	}
	if totalPins > 0 {
		items = append(items, pinMenuItem{
			Label:  a.T("tray.close_all_pins", totalPins),
			Icon:   icons.Close,
			Danger: true,
			Action: a.CloseAllPins,
		})
	}

	items = append(items,
		pinMenuItem{
			Label:  a.T("tray.qrcode"),
			Icon:   icons.QRCode,
			Action: func() { a.ShowBarcodeWindow(barcode.Result{}, true) },
		},
		pinMenuItem{Sep: true},
		pinMenuItem{
			Label:  a.T("tray.open_panel"),
			Icon:   icons.Zap,
			Action: func() { a.ShowPanel(tabQuickStart) },
		},
		pinMenuItem{
			Label:  a.T("tray.preferences"),
			Icon:   icons.Settings,
			Action: func() { a.ShowPanel(tabGeneral) },
		},
		pinMenuItem{
			Label: ifStr(upd.HasUpdate, a.T("tray.update_found", upd.LatestVer), a.T("tray.check_updates")),
			Icon:  ifSVG(upd.HasUpdate, icons.Download, icons.Rotate),
			Action: func() {
				a.ShowPanel(tabAbout)
				a.CheckForUpdates(false)
			},
		},
		pinMenuItem{Sep: true},
		pinMenuItem{
			Label:  a.T("tray.quit"),
			Icon:   icons.Close,
			Danger: true,
			Action: func() { mygo.App.Quit() },
		},
	)
	return items
}

func ifSVG(cond bool, a, b *ui.SVG) *ui.SVG {
	if cond {
		return a
	}
	return b
}

func trayMenuCardSize(items []pinMenuItem) (float32, float32) {
	_, h := pinMenuCardSize(items)
	return trayMenuCardW, h
}

func (a *App) closeTrayContextMenu(only *mygo.Window) {
	a.mu.Lock()
	w := a.trayMenuWin
	if w == nil || (only != nil && w != only) {
		a.mu.Unlock()
		return
	}
	a.trayMenuWin = nil
	a.mu.Unlock()
	if !w.IsDestroyed() {
		w.Close()
	}
}

func (a *App) openTrayContextMenu() {
	if !mygo.App.IsReady() {
		return
	}
	mygo.RunOnMain(func() {
		a.closePinContextMenu(nil)
		a.closeTrayContextMenu(nil)

		items := a.buildTrayMenuItems()
		cardW, cardH := trayMenuCardSize(items)
		winW := int(math.Ceil(float64(cardW + pinMenuOuterPad*2)))
		winH := int(math.Ceil(float64(cardH + pinMenuOuterPad*2)))

		cx, cy := winapi.CursorPos()
		work, scale := monitorForPoint(image.Pt(cx, cy))
		margin := max(0, int(math.Round(8*scale)))
		paddedWork := image.Rect(work.Min.X+margin, work.Min.Y+margin, work.Max.X-margin, work.Max.Y-margin)
		if paddedWork.Empty() {
			paddedWork = work
		}
		bounds := placePinMenuRect(image.Pt(cx, cy), paddedWork, scale, cardW, cardH, pinMenuOuterPad)

		var menuWin *mygo.Window
		sess := &trayMenuSession{
			app:         a,
			items:       items,
			highlighted: -1,
			onClose: func() {
				a.closeTrayContextMenu(menuWin)
			},
		}

		menuWin = mygo.NewWindow(mygo.WindowOptions{
			Title:         "PinPix Tray Menu",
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

		a.mu.Lock()
		a.trayMenuWin = menuWin
		a.mu.Unlock()

		menuWin.OnClosed(func() {
			a.mu.Lock()
			if a.trayMenuWin == menuWin {
				a.trayMenuWin = nil
			}
			a.mu.Unlock()
		})

		menuWin.Show()
		menuWin.Focus()
		menuWin.OnBlur(func() {
			a.closeTrayContextMenu(menuWin)
		})
	})
}

func (s *trayMenuSession) moveHighlight(delta int) {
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

func (s *trayMenuSession) trigger(it pinMenuItem) {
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

func (s *trayMenuSession) render(c *ui.Context) {
	tk := s.app.Tokens()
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
			Key("tray-menu-card").
			Absolute().Left(pinMenuOuterPad).Top(pinMenuOuterPad).
			Width(trayMenuCardW).
			Padding(pinMenuCardPad).
			Radius(tk.RadiusLG).
			Background(tk.ToolbarBg).
			Border(1, tk.ToolbarBorder).
			InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow)

		uiEntrancePose(c, card, "tray-menu-entered", ui.Pose{Y: 6, Scale: 0.97, Fade: 0.35}, theme.MotionPopover)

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
