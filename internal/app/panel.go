package app

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/barcode"
	"pinpix/internal/canvas"
	"pinpix/internal/export"
	"pinpix/internal/i18n"
	"pinpix/internal/icons"
	"pinpix/internal/ocr"
	"pinpix/internal/theme"
)

const (
	tabQuickStart = 0
	tabGeneral    = 1
	tabHotkeys    = 2
	tabAI         = 3
	tabAbout      = 4

	// Strict Apple System Settings right-hand control alignment width.
	settingControlW = float32(252)
)

// ShowPanel opens PinPix's native Apple macOS-style Control & Settings window.
func (a *App) ShowPanel(tab int) {
	mygo.RunOnMain(func() {
		a.mu.Lock()
		a.panelTab = tab
		w := a.panelWin
		a.mu.Unlock()

		if w != nil && !w.IsDestroyed() {
			w.Show()
			w.Restore()
			w.Focus()
			w.Invalidate()
			return
		}

		win := mygo.NewWindow(mygo.WindowOptions{
			Title:         "PinPix",
			Width:         760,
			Height:        520,
			MinWidth:      700,
			MinHeight:     470,
			TitleBarStyle: mygo.TitleBarHidden,
			Content:       ui.View(a.renderPanel),
		})
		_ = win.SetIcon(icons.AppIconPNG(64))
		win.OnClose(func(e *mygo.CloseEvent) {
			a.mu.Lock()
			q := a.quitting
			a.mu.Unlock()
			if !q {
				e.PreventDefault()
				win.Hide()
				a.scheduleMemoryTrim()
			}
		})
		a.mu.Lock()
		a.panelWin = win
		a.mu.Unlock()
	})
}

// RenderPanelForTest exposes the Apple macOS-style panel view for headless UI & visual QA tests.
func (a *App) RenderPanelForTest(c *ui.Context) {
	a.renderPanel(c)
}

func (a *App) renderPanel(c *ui.Context) {
	tk := a.Tokens()
	c.SetTheme(tk.MyGoTheme())
	upd := a.GetUpdateState()

	// Official macOS System Settings Sidebar Row (20x20 colored squircle + solid #007AFF active pill)
	renderSidebarRow := func(idx int, label string, ic *ui.SVG, badgeBg ui.Color, showDot bool) {
		active := a.panelTab == idx
		rowBg := ui.Transparent
		textCol := tk.Text
		iconBoxBg := badgeBg
		if active {
			rowBg = tk.Accent
			textCol = ui.Hex("#FFFFFF")
			iconBoxBg = ui.RGBA(255, 255, 255, 0.24)
		}

		btn := ui.Row(c).
			WidthPercent(100).
			Height(32).
			PaddingX(8).
			Gap(9).
			AlignItems(ui.Center).
			Radius(7).
			Background(rowBg).
			Cursor(ui.CursorPointer).
			Role(ui.RoleButton).
			Label(label).
			Children(func() {
				ui.Box(c).
					Size(20, 20).
					Radius(5.5).
					Background(iconBoxBg).
					Justify(ui.Center).
					AlignItems(ui.Center).
					Children(func() {
						ui.Icon(c, ic).Size(12, 12).TextColor(ui.Hex("#FFFFFF"))
					})
				ui.Text(c, label).Grow(1).SingleLine().FontSize(12.5).FontWeight(ifInt(active, 500, 400)).TextColor(textCol)
				if showDot {
					dotCol := tk.Accent
					if active {
						dotCol = ui.Hex("#FFFFFF")
					}
					ui.Box(c).Size(6.5, 6.5).Radius(3.25).Background(dotCol)
				}
			})
		if !active && btn.Hovered() {
			btn.Background(tk.SurfaceHover)
		}
		if btn.Clicked() {
			if a.recordingHotkeyID != "" {
				a.stopHotkeyRecording(true)
			}
			a.panelTab = idx
		}
	}

	tabTitles := [5]string{
		a.T("nav.quick_start"),
		a.T("nav.general"),
		a.T("nav.hotkeys"),
		a.T("nav.ai"),
		a.T("nav.about_title"),
	}

	ui.Row(c).Size(c.Size()).Background(tk.Bg).ObserveInput(func(ev ui.InputEvent) {
		if a.recordingHotkeyID != "" && (ev.Kind == ui.InputKeyDown || ev.Kind == ui.InputKeyUp) {
			a.handleHotkeyRecorderEvent(ev)
		}
	}).Children(func() {
		// Left macOS System Settings Sidebar (200px, pure neutral macOS sidebar material)
		ui.Column(c).
			Width(200).
			HeightPercent(100).
			Background(tk.SidebarBg).
			BorderWidth(0, 1, 0, 0).
			BorderColor(tk.Border).
			Padding(14, 10, 12, 10).
			Gap(3).
			Children(func() {
				// Compact macOS App Identity Header
				ui.Row(c).
					WidthPercent(100).
					Height(34).
					AlignItems(ui.Center).
					Gap(9).
					PaddingX(8).
					DragWindow().
					Children(func() {
						appleSquircleIcon(c, tk.Accent, icons.BrandAperture, 22, 13, 6)
						ui.Text(c, "PinPix").FontSize(14).FontWeight(600).TextColor(tk.Text)
					})

				ui.Box(c).Height(10)

				renderSidebarRow(tabQuickStart, a.T("nav.quick_start"), icons.CaptureRect, tk.SystemBlue, false)
				renderSidebarRow(tabGeneral, a.T("nav.general"), icons.Settings, tk.SystemGray, false)
				renderSidebarRow(tabHotkeys, a.T("nav.hotkeys"), icons.Keyboard, tk.SystemOrange, false)
				renderSidebarRow(tabAI, a.T("nav.ai"), icons.Sparkles, tk.SystemPurple, false)

				ui.Spacer(c)

				// Bottom anchored "About" item
				renderSidebarRow(tabAbout, a.T("nav.about"), icons.Info, tk.SystemIndigo, upd.HasUpdate)

				ui.Box(c).Height(6)
				ui.Box(c).Height(1).WidthPercent(100).Background(tk.Divider)
				ui.Box(c).Height(6)

				ui.Row(c).
					WidthPercent(100).
					Height(26).
					AlignItems(ui.Center).
					Justify(ui.SpaceBetween).
					PaddingX(8).
					Children(func() {
						ui.Text(c, a.T("app.version_prefix", a.AppVersion())).FontSize(11).TextColor(tk.TextMuted)
						tIcon := icons.Moon
						tLabel := a.T("theme.switch_dark")
						if a.darkMode {
							tIcon = icons.Sun
							tLabel = a.T("theme.switch_light")
						}
						tBtn := ui.Box(c).
							Size(24, 24).
							Radius(6).
							Justify(ui.Center).
							AlignItems(ui.Center).
							Cursor(ui.CursorPointer).
							Role(ui.RoleButton).
							Label(tLabel).
							Tooltip(tLabel).
							Children(func() {
								ui.Icon(c, tIcon).Size(13.5, 13.5).TextColor(tk.TextSecondary)
							})
						if tBtn.Hovered() {
							tBtn.Background(tk.SurfaceHover)
						}
						if tBtn.Clicked() {
							if a.darkMode {
								a.settings.Theme = ThemeLight
							} else {
								a.settings.Theme = ThemeDark
							}
							a.recomputeTheme()
							a.saveSettings()
							a.invalidateAllWindows()
						}
					})
			})

		// Right macOS Content Column
		ui.Column(c).
			Grow(1).
			HeightPercent(100).
			Background(tk.Bg).
			Children(func() {
				// Authentic macOS Unified Navigation Header Bar (44px, hairline bottom divider)
				ui.Row(c).
					WidthPercent(100).
					Height(44).
					Padding(0, 22, 0, 22).
					AlignItems(ui.Center).
					Justify(ui.SpaceBetween).
					BorderWidth(0, 0, 1, 0).
					BorderColor(tk.Divider).
					DragWindow().
					Children(func() {
						ui.Text(c, tabTitles[a.panelTab]).FontSize(14.5).FontWeight(600).TextColor(tk.Text)
					})

				ui.Scroll(c).Grow(1).WidthPercent(100).Children(func() {
					ui.Column(c).Padding(18, 22, 24, 22).Gap(18).WidthPercent(100).Children(func() {
						switch a.panelTab {
						case tabQuickStart:
							a.renderQuickStartTab(c, tk)
						case tabGeneral:
							a.renderGeneralTab(c, tk)
						case tabHotkeys:
							a.renderHotkeysTab(c, tk)
						case tabAI:
							a.renderAITab(c, tk)
						case tabAbout:
							a.renderAboutTab(c, tk)
						}
					})
				})
			})
	})
}

func (a *App) renderQuickStartTab(c *ui.Context, tk theme.Tokens) {
	// 1. Calm, balanced 2x2 Apple Bento Capture Grid
	ui.Column(c).Gap(10).WidthPercent(100).Children(func() {
		ui.Row(c).AlignItems(ui.Center).Justify(ui.SpaceBetween).PaddingX(4).WidthPercent(100).Children(func() {
			ui.Text(c, a.T("home.section_capture")).FontSize(11.5).FontWeight(600).TextColor(tk.TextMuted)
			ui.Text(c, a.T("home.tray_hint")).FontSize(11).TextColor(tk.TextMuted)
		})

		actions := []struct {
			title    string
			subtitle string
			shortcut string
			icon     *ui.SVG
			color    ui.Color
			run      func()
		}{
			{a.T("home.capture_rect"), a.T("home.capture_rect_sub"), a.settings.Hotkeys.Capture, icons.CaptureRect, tk.SystemBlue, func() { a.hidePanelAnd(func() { a.StartCapture(canvas.ShapeRect) }) }},
			{a.T("home.capture_scroll"), a.T("home.capture_scroll_sub"), a.settings.Hotkeys.Scroll, icons.CaptureScroll, tk.SystemIndigo, func() { a.hidePanelAnd(func() { a.StartScrollCaptureFromOverlay() }) }},
			{a.T("home.capture_record"), a.T("home.capture_record_sub"), a.settings.Hotkeys.Record, icons.CaptureRecord, tk.SystemRed, func() { a.hidePanelAnd(func() { a.StartRecordFromOverlay() }) }},
			{a.T("home.pin_clipboard"), a.T("home.pin_clipboard_sub"), a.settings.Hotkeys.PinClipboard, icons.Pin, tk.SystemOrange, func() { a.PinFromClipboard() }},
		}

		for row := 0; row < 2; row++ {
			ui.Row(c).Gap(10).WidthPercent(100).Children(func() {
				for col := 0; col < 2; col++ {
					act := actions[row*2+col]
					if appleBentoTile(c, tk, act.color, act.icon, act.title, act.subtitle, act.shortcut).Clicked() {
						act.run()
					}
				}
			})
		}

		// 2. Unified macOS Inset Utility Strip (4 equal actions inside ONE crisp rounded surface)
		ui.Row(c).
			WidthPercent(100).
			Height(36).
			Radius(tk.RadiusLG).
			Background(tk.Surface).
			Border(1, tk.Border).
			Shadow(0, 1, 1.5, 0, ui.RGBA(0, 0, 0, ifFloat(tk.Dark, 0.18, 0.03))).
			AlignItems(ui.Center).
			Children(func() {
				stripItem := func(ic *ui.SVG, label string, sepRight bool, fn func()) {
					b := ui.Row(c).
						Grow(1).
						HeightPercent(100).
						Gap(6).
						Justify(ui.Center).
						AlignItems(ui.Center).
						Cursor(ui.CursorPointer).
						Role(ui.RoleButton).
						Label(label).
						Children(func() {
							ui.Icon(c, ic).Size(13.5, 13.5).TextColor(tk.Accent)
							ui.Text(c, label).SingleLine().FontSize(12).FontWeight(500).TextColor(tk.Text)
						})
					if b.Hovered() {
						b.Background(tk.SurfaceHover)
					}
					if b.Clicked() {
						fn()
					}
					if sepRight {
						ui.Box(c).Size(1, 18).Background(tk.Divider)
					}
				}
				stripItem(icons.CaptureFull, a.T("home.fullscreen"), true, func() { a.hidePanelAnd(a.CaptureFullscreenNow) })
				stripItem(icons.CaptureDelay, a.T("home.delay_capture", a.settings.DelaySeconds), true, func() { a.hidePanelAnd(a.StartDelayCapture) })
				stripItem(icons.History, a.T("home.restore_pin"), true, a.RestoreLastClosedPin)
				stripItem(icons.QRCode, a.T("home.qrcode_tool"), false, func() { a.ShowBarcodeWindow(barcode.Result{}, true) })
			})
	})

	// 3. Recent Captures Section
	ui.Column(c).Gap(8).WidthPercent(100).Children(func() {
		a.mu.Lock()
		hist := append([]HistoryEntry(nil), a.history...)
		a.mu.Unlock()

		ui.Row(c).AlignItems(ui.Center).Justify(ui.SpaceBetween).PaddingX(4).WidthPercent(100).Children(func() {
			ui.Text(c, a.T("home.recent_captures", len(hist))).FontSize(11.5).FontWeight(600).TextColor(tk.TextMuted)
			if len(hist) > 0 {
				if ghostBtn(c, tk, icons.Trash, a.T("home.clear")).Clicked() {
					a.mu.Lock()
					a.history = nil
					a.mu.Unlock()
				}
			}
		})

		if len(hist) == 0 {
			ui.Column(c).
				WidthPercent(100).
				Height(136).
				Justify(ui.Center).
				AlignItems(ui.Center).
				Gap(8).
				Radius(tk.RadiusLG).
				Background(tk.Surface).
				Border(1, tk.Border).
				Children(func() {
					ui.Icon(c, icons.EmptyHistoryIllust).Size(76, 50).TextColor(tk.TextMuted)
					ui.Text(c, a.T("home.empty_hint", a.settings.Hotkeys.Capture)).
						FontSize(12).TextColor(tk.TextMuted)
				})
			return
		}

		limit := min(6, len(hist))
		for row := 0; row < (limit+2)/3; row++ {
			ui.Row(c).Gap(10).WidthPercent(100).Children(func() {
				for col := 0; col < 3; col++ {
					idx := row*3 + col
					if idx >= limit {
						ui.Box(c).Grow(1)
						continue
					}
					item := hist[idx]
					ui.Column(c).
						Grow(1).
						Radius(tk.RadiusLG).
						Background(tk.Surface).
						Border(1, tk.Border).
						Shadow(0, 1, 2, 0, ui.RGBA(0, 0, 0, ifFloat(tk.Dark, 0.20, 0.04))).
						Clip().
						Children(func() {
							thumb := ui.Box(c).Height(82).WidthPercent(100).Background(tk.SurfaceSubtle).
								Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(a.T("home.pin_item_label", item.Title)).
								Tooltip(a.T("home.click_to_pin")).
								Draw(func(p *ui.Painter, r ui.Rect) {
									if item.Thumb != nil {
										p.Image(item.Thumb, r, ui.Contain)
									}
								})
							if thumb.Clicked() {
								if img := item.DecodeImage(); img != nil {
									a.OpenImagePin(img, 180, 140)
								}
							}
							ui.Row(c).Height(30).PaddingX(10).AlignItems(ui.Center).Justify(ui.SpaceBetween).
								BorderWidth(1, 0, 0, 0).BorderColor(tk.Divider).
								Children(func() {
									ui.Textf(c, "%d×%d", item.Width, item.Height).FontSize(11).TextColor(tk.TextMuted)
									ui.Row(c).Gap(2).Children(func() {
										cp := ui.Box(c).Size(22, 22).Radius(5).Justify(ui.Center).AlignItems(ui.Center).
											Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(a.T("home.copy")).Tooltip(a.T("home.copy")).
											Children(func() { ui.Icon(c, icons.Copy).Size(12, 12).TextColor(tk.TextSecondary) })
										if cp.Hovered() {
											cp.Background(tk.SurfaceHover)
										}
										if cp.Clicked() {
											if img := item.DecodeImage(); img != nil {
												a.CopyImageToClipboard(img, item.Title)
											}
										}
										sv := ui.Box(c).Size(22, 22).Radius(5).Justify(ui.Center).AlignItems(ui.Center).
											Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(a.T("home.export_preview")).Tooltip(a.T("home.export_preview")).
											Children(func() { ui.Icon(c, icons.Save).Size(12, 12).TextColor(tk.TextSecondary) })
										if sv.Hovered() {
											sv.Background(tk.SurfaceHover)
										}
										if sv.Clicked() {
											if img := item.DecodeImage(); img != nil {
												a.OpenExportPreview(img, nil)
											}
										}
									})
								})
						})
				}
			})
		}
	})
}

func (a *App) renderGeneralTab(c *ui.Context, tk theme.Tokens) {
	appleGroupedSection(c, tk, a.T("gen.section_appearance"), func() {
		appleFormRow(c, tk, a.T("gen.theme"), a.T("gen.theme_sub"), true, func() {
			themeIdx := 0
			switch a.settings.Theme {
			case ThemeLight:
				themeIdx = 1
			case ThemeDark:
				themeIdx = 2
			}
			if appleSegmented(c, tk, &themeIdx, settingControlW, a.T("gen.theme_auto"), a.T("gen.theme_light"), a.T("gen.theme_dark")) {
				switch themeIdx {
				case 1:
					a.settings.Theme = ThemeLight
				case 2:
					a.settings.Theme = ThemeDark
				default:
					a.settings.Theme = ThemeSystem
				}
				a.recomputeTheme()
				a.saveSettings()
				a.invalidateAllWindows()
			}
		})

		appleFormRow(c, tk, a.T("gen.language"), a.T("gen.language_sub"), false, func() {
			langIdx := 0
			switch i18n.Normalize(a.settings.Language) {
			case i18n.LocaleZhCN:
				langIdx = 1
			case i18n.LocaleEn:
				langIdx = 2
			}
			if appleSegmented(c, tk, &langIdx, settingControlW, a.T("gen.lang_auto"), a.T("gen.lang_zh"), a.T("gen.lang_en")) {
				switch langIdx {
				case 1:
					a.settings.Language = string(i18n.LocaleZhCN)
				case 2:
					a.settings.Language = string(i18n.LocaleEn)
				default:
					a.settings.Language = string(i18n.LocaleAuto)
				}
				a.saveSettings()
				a.rebuildTrayMenu()
				a.invalidateAllWindows()
			}
		})
	})

	appleGroupedSection(c, tk, a.T("gen.section_export"), func() {
		appleFormRow(c, tk, a.T("gen.default_format"), "", true, func() {
			fmts := []string{"png", "jpg", "webp", "pdf"}
			idx := 0
			for i, f := range fmts {
				if f == a.settings.DefaultFormat {
					idx = i
				}
			}
			if appleSegmented(c, tk, &idx, settingControlW, "PNG", "JPG", "WebP", "PDF") {
				a.settings.DefaultFormat = fmts[idx]
				a.saveSettings()
			}
		})

		appleFormRow(c, tk, a.T("gen.corner_radius"), "", true, func() {
			ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(10).Children(func() {
				rVal := float64(a.settings.CornerRadius)
				if ui.Slider(c, &rVal, 0, 28).Grow(1).Changed() {
					a.settings.CornerRadius = int(rVal + 0.5)
					a.saveSettings()
				}
				valueBadge(c, tk, fmt.Sprintf("%d px", a.settings.CornerRadius), 42)
			})
		})

		appleFormRow(c, tk, a.T("gen.shadow_size"), "", true, func() {
			ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(10).Children(func() {
				sVal := float64(a.settings.ShadowSize)
				if ui.Slider(c, &sVal, 0, 36).Grow(1).Changed() {
					a.settings.ShadowSize = int(sVal + 0.5)
					a.saveSettings()
				}
				valueBadge(c, tk, fmt.Sprintf("%d px", a.settings.ShadowSize), 42)
			})
		})

		appleFormRow(c, tk, a.T("gen.save_dir"), "", true, func() {
			ui.Row(c).Width(settingControlW).Gap(6).AlignItems(ui.Center).Children(func() {
				if ui.TextInput(c, &a.settings.SaveDir).Grow(1).Changed() {
					a.saveSettings()
				}
				if secondaryBtn(c, tk, icons.Folder, a.T("gen.browse"), false).Clicked() {
					a.pickSaveDirectory()
				}
			})
		})

		appleFormRow(c, tk, a.T("gen.watermark"), "", false, func() {
			if ui.TextInput(c, &a.settings.WatermarkText).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
	})

	appleGroupedSection(c, tk, a.T("gen.section_scroll_rec"), func() {
		appleFormRow(c, tk, a.T("gen.auto_crop_scroll"), a.T("gen.auto_crop_scroll_sub"), true, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).AlignItems(ui.Center).Children(func() {
				if ui.Switch(c, &a.settings.AutoCropScroll).Changed() {
					a.saveSettings()
				}
			})
		})
		appleFormRow(c, tk, a.T("gen.record_inputs"), a.T("gen.record_inputs_sub"), true, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).AlignItems(ui.Center).Children(func() {
				if ui.Switch(c, &a.settings.RecordInputs).Changed() {
					a.saveSettings()
				}
			})
		})
		appleFormRow(c, tk, a.T("gen.record_fps"), "", false, func() {
			ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(10).Children(func() {
				fps := float64(a.settings.RecordFPS)
				if ui.Slider(c, &fps, 10, 30).Grow(1).Changed() {
					a.settings.RecordFPS = int(fps + 0.5)
					a.saveSettings()
				}
				valueBadge(c, tk, fmt.Sprintf("%d FPS", a.settings.RecordFPS), 48)
			})
		})
	})

	appleGroupedSection(c, tk, a.T("gen.section_sync"), func() {
		appleFormRow(c, tk, a.T("gen.sync_path"), a.T("gen.sync_path_sub"), true, func() {
			ui.Row(c).Width(settingControlW).Gap(6).AlignItems(ui.Center).Children(func() {
				if ui.TextInput(c, &a.settings.SyncPath).Grow(1).Changed() {
					a.saveSettings()
				}
				if secondaryBtn(c, tk, icons.Folder, a.T("gen.browse"), false).Clicked() {
					a.pickSyncDirectory()
				}
			})
		})
		appleFormRow(c, tk, a.T("gen.import_export"), "", false, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).Gap(8).Children(func() {
				if secondaryBtn(c, tk, nil, a.T("gen.export_cfg"), false).Clicked() {
					go func() {
						p, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
							Parent:      a.panelWin,
							Title:       a.T("gen.export_cfg_title"),
							DefaultPath: "pinpix-settings.json",
							Filters:     []mygo.FileFilter{{Name: "JSON", Extensions: []string{"json"}}},
						})
						if err == nil && p != "" {
							if raw, err := json.MarshalIndent(a.settings, "", "  "); err == nil {
								_ = os.WriteFile(p, raw, 0o644)
								a.ShowToast(a.T("toast.config_exported"))
							}
						}
					}()
				}
				if secondaryBtn(c, tk, nil, a.T("gen.import_cfg"), false).Clicked() {
					go func() {
						files, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
							Parent:  a.panelWin,
							Title:   a.T("gen.import_cfg_title"),
							Filters: []mygo.FileFilter{{Name: "JSON", Extensions: []string{"json"}}},
						})
						if err == nil && len(files) > 0 {
							loaded := LoadSettings(files[0])
							mygo.RunOnMain(func() {
								a.settings = loaded
								a.recomputeTheme()
								a.saveSettings()
								a.registerHotkeys()
								a.rebuildTrayMenu()
								a.invalidateAllWindows()
								a.ShowToast(a.T("toast.config_imported"))
							})
						}
					}()
				}
			})
		})
	})
}

func (a *App) pickSaveDirectory() {
	if !mygo.App.IsReady() {
		return
	}
	cur := strings.TrimSpace(a.settings.SaveDir)
	title := a.T("gen.choose_save_dir")
	go func() {
		dirs, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
			Parent:            a.panelWin,
			Title:             title,
			DefaultPath:       cur,
			Directory:         true,
			CreateDirectories: true,
		})
		if err == nil && len(dirs) > 0 && strings.TrimSpace(dirs[0]) != "" {
			chosen := dirs[0]
			mygo.RunOnMain(func() {
				a.settings.SaveDir = chosen
				a.saveSettings()
				a.invalidateAllWindows()
				a.ShowToast(a.T("toast.save_dir_updated"))
			})
		}
	}()
}

func (a *App) pickSyncDirectory() {
	if !mygo.App.IsReady() {
		return
	}
	cur := strings.TrimSpace(a.settings.SyncPath)
	if cur != "" && filepath.Ext(cur) != "" {
		cur = filepath.Dir(cur)
	}
	title := a.T("gen.choose_sync_dir")
	go func() {
		dirs, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
			Parent:            a.panelWin,
			Title:             title,
			DefaultPath:       cur,
			Directory:         true,
			CreateDirectories: true,
		})
		if err == nil && len(dirs) > 0 && strings.TrimSpace(dirs[0]) != "" {
			chosen := dirs[0]
			mygo.RunOnMain(func() {
				a.settings.SyncPath = chosen
				a.saveSettings()
				a.invalidateAllWindows()
				a.ShowToast(a.T("toast.sync_path_updated"))
			})
		}
	}()
}

func (a *App) renderHotkeysTab(c *ui.Context, tk theme.Tokens) {
	appleGroupedSection(c, tk, a.T("hk.section_title"), func() {
		rows := []struct {
			id    string
			label string
			val   *string
		}{
			{"capture", a.T("hk.capture"), &a.settings.Hotkeys.Capture},
			{"pin", a.T("hk.pin_clipboard"), &a.settings.Hotkeys.PinClipboard},
			{"restore", a.T("hk.restore_pin"), &a.settings.Hotkeys.RestorePin},
			{"scroll", a.T("hk.scroll"), &a.settings.Hotkeys.Scroll},
			{"record", a.T("hk.record"), &a.settings.Hotkeys.Record},
			{"fullscreen", a.T("hk.fullscreen"), &a.settings.Hotkeys.Fullscreen},
			{"delay", a.T("hk.delay"), &a.settings.Hotkeys.DelayCapture},
		}
		for i, r := range rows {
			appleFormRow(c, tk, r.label, "", i < len(rows)-1, func() {
				a.appleHotkeyRecorder(c, tk, r.id, r.label, r.val)
			})
		}
	})

	ui.Row(c).WidthPercent(100).Justify(ui.End).Children(func() {
		if secondaryBtn(c, tk, nil, a.T("hk.reset_default"), false).Clicked() {
			if a.recordingHotkeyID != "" {
				a.stopHotkeyRecording(false)
			}
			a.settings.Hotkeys = DefaultHotkeys()
			a.saveSettings()
			a.registerHotkeys()
			a.rebuildTrayMenu()
			a.ShowToast(a.T("toast.hk_reset"))
		}
	})
}

func (a *App) renderAITab(c *ui.Context, tk theme.Tokens) {
	a.mu.Lock()
	downloading := a.ocrDownloading
	dlPct := a.ocrDownloadPct
	dlMsg := a.ocrDownloadMsg
	dlErr := a.ocrDownloadErr
	dir := a.ocrDataDir
	a.mu.Unlock()

	ppInstalled := ocr.Installed(dir)
	ppSize := ocr.DiskUsageBytes(dir)
	engIdx := 0
	if ocr.NormalizeEngine(a.settings.OCREngine) == ocr.EnginePPOCRv6 {
		engIdx = 1
	}

	appleGroupedSection(c, tk, a.T("ai.section_ocr"), func() {
		appleFormRow(c, tk, a.T("ai.ocr_engine"), "", true, func() {
			if appleSegmented(c, tk, &engIdx, settingControlW, a.T("ai.ocr_system"), a.T("ai.ocr_ppocr")) {
				if engIdx == 1 {
					a.settings.OCREngine = string(ocr.EnginePPOCRv6)
					if !ppInstalled && !downloading {
						a.StartPPOCRDownload()
					}
				} else {
					a.settings.OCREngine = string(ocr.EngineSystem)
				}
				a.saveSettings()
			}
		})

		// PP-OCRv6 model management row inside macOS grouped card
		sub := a.T("ai.ppocr_default_sub")
		if ppInstalled {
			sub = a.T("ai.ppocr_ready_sub", export.FormatBytes(int(ppSize)))
		} else if dlErr != "" {
			sub = dlErr
		}
		appleFormRow(c, tk, a.T("ai.ppocr_title"), sub, true, func() {
			if downloading {
				ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(8).Children(func() {
					ui.Column(c).Grow(1).Gap(4).Children(func() {
						ui.Text(c, dlMsg).SingleLine().FontSize(10.5).TextColor(tk.Accent)
						ui.Progress(c, dlPct/100.0).WidthPercent(100)
					})
					if secondaryBtn(c, tk, nil, a.T("ai.cancel"), false).Clicked() {
						a.CancelPPOCRDownload()
					}
				})
			} else if ppInstalled {
				ui.Row(c).Width(settingControlW).Justify(ui.End).Children(func() {
					if dangerBtn(c, tk, nil, a.T("ai.remove_model"), false).Clicked() {
						a.UninstallPPOCR()
					}
				})
			} else {
				ui.Row(c).Width(settingControlW).Justify(ui.End).Children(func() {
					if primaryBtn(c, tk, icons.Download, a.T("ai.download_engine"), false).Clicked() {
						a.StartPPOCRDownload()
					}
				})
			}
		})

		appleFormRow(c, tk, a.T("ai.redact_keywords"), a.T("ai.redact_sub"), false, func() {
			if ui.TextInput(c, &a.settings.RedactKeywords).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
	})

	// Multi-Profile AI Vision Configuration Section
	a.settings.EnsureAIProfiles()
	labels, idByLabel, selectedLabel := buildAIProfileOptions(a.settings.AIProfiles, a.settings.ActiveAIProfileID)
	prof := a.settings.ActiveAIProfile()

	appleGroupedSection(c, tk, a.T("ai.section_vision"), func() {
		appleFormRow(c, tk, a.T("ai.active_profile"), a.T("ai.profile_count", len(a.settings.AIProfiles)), true, func() {
			ui.Row(c).Width(settingControlW).Gap(6).AlignItems(ui.Center).Children(func() {
				if ui.Select(c, &selectedLabel, labels).Grow(1).Changed() {
					if id, ok := idByLabel[selectedLabel]; ok {
						a.settings.ActiveAIProfileID = id
						a.settings.EnsureAIProfiles()
						a.saveSettings()
					}
				}
				// Add Profile icon push button
				addBtn := ui.Box(c).
					Size(26, 26).Radius(6).Justify(ui.Center).AlignItems(ui.Center).
					Background(ifColor(tk.Dark, ui.Hex("#3A3A3D"), ui.Hex("#FFFFFF"))).
					Border(1, tk.BorderStrong).
					Cursor(ui.CursorPointer).Role(ui.RoleButton).
					Label(a.T("ai.add_profile")).Tooltip(a.T("ai.add_profile")).
					Children(func() {
						ui.Icon(c, icons.Plus).Size(13, 13).TextColor(tk.Text)
					})
				if addBtn.Hovered() {
					addBtn.Background(tk.SurfaceHover)
				}
				if addBtn.Clicked() {
					newName := a.T("ai.new_profile_name", len(a.settings.AIProfiles)+1)
					a.settings.AddAIProfile(newName)
					a.saveSettings()
					a.ShowToast(a.T("toast.ai_profile_added"))
				}

				// Delete Profile icon push button (disabled when only 1 profile remains)
				canDel := len(a.settings.AIProfiles) > 1
				delBtn := ui.Box(c).
					Size(26, 26).Radius(6).Justify(ui.Center).AlignItems(ui.Center).
					Background(ifColor(tk.Dark, ui.Hex("#3A3A3D"), ui.Hex("#FFFFFF"))).
					Border(1, tk.BorderStrong).
					Cursor(ui.CursorPointer).Role(ui.RoleButton).
					Label(a.T("ai.delete_profile")).Tooltip(a.T("ai.delete_profile")).
					Disabled(!canDel).
					Children(func() {
						col := tk.Danger
						if !canDel {
							col = tk.TextMuted
						}
						ui.Icon(c, icons.Trash).Size(12.5, 12.5).TextColor(col)
					})
				if canDel && delBtn.Hovered() {
					delBtn.Background(tk.DangerSoft).BorderColor(tk.Danger.Alpha(0.35))
				}
				if canDel && delBtn.Clicked() {
					if a.settings.DeleteAIProfile(a.settings.ActiveAIProfileID) {
						a.saveSettings()
						a.ShowToast(a.T("toast.ai_profile_deleted"))
					}
				}
			})
		})

		if prof != nil {
			appleFormRow(c, tk, a.T("ai.profile_name"), "", true, func() {
				if ui.TextInput(c, &prof.Name).Width(settingControlW).Changed() {
					a.saveSettings()
				}
			})
			appleFormRow(c, tk, a.T("ai.base_url"), "", true, func() {
				if ui.TextInput(c, &prof.BaseURL).Width(settingControlW).Changed() {
					a.settings.AI = prof.Config()
					a.saveSettings()
				}
			})
			appleFormRow(c, tk, a.T("ai.api_key"), "", true, func() {
				if ui.TextInput(c, &prof.APIKey).Width(settingControlW).Changed() {
					a.settings.AI = prof.Config()
					a.saveSettings()
				}
			})
			appleFormRow(c, tk, a.T("ai.model_name"), a.T("ai.model_hint"), true, func() {
				if ui.TextInput(c, &prof.Model).Label(a.T("ai.model_input")).Width(settingControlW).Changed() {
					a.settings.AI = prof.Config()
					a.saveSettings()
				}
			})
			modelList := a.aiModelList(*prof)
			status := a.T("ai.models_hint")
			switch {
			case modelList.loading:
				status = a.T("ai.models_loading")
			case modelList.err != "":
				status = a.T("ai.models_error", modelList.err)
			case modelList.fetched && len(modelList.models) == 0:
				status = a.T("ai.models_empty")
			case modelList.fetched:
				status = a.T("ai.models_count", len(modelList.models))
			}
			appleFormRow(c, tk, a.T("ai.remote_models"), status, true, func() {
				ui.Row(c).Width(settingControlW).Gap(6).AlignItems(ui.Center).Justify(ui.End).Children(func() {
					if len(modelList.models) > 0 {
						selected := prof.Model
						if ui.Select(c, &selected, modelList.models).Label(a.T("ai.choose_model")).Grow(1).MinWidth(0).Changed() {
							prof.Model = selected
							a.settings.AI = prof.Config()
							a.saveSettings()
						}
					}
					label := a.T("ai.fetch_models")
					if modelList.loading {
						label = a.T("ai.models_loading")
					}
					if secondaryBtn(c, tk, icons.Download, label, modelList.loading || strings.TrimSpace(prof.BaseURL) == "").Clicked() {
						a.fetchAIModels(*prof)
					}
				})
			})
		}

		appleFormRow(c, tk, a.T("ai.target_lang"), "", false, func() {
			if ui.Select(c, &a.settings.TargetLang, ai.SupportedLanguages).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
	})
}

func buildAIProfileOptions(profiles []ai.Profile, activeID string) (labels []string, idByLabel map[string]string, selected string) {
	idByLabel = make(map[string]string, len(profiles))
	seen := make(map[string]int, len(profiles))
	for i, p := range profiles {
		name := strings.TrimSpace(p.Name)
		if name == "" {
			name = fmt.Sprintf("AI %d", i+1)
		}
		seen[name]++
		lbl := name
		if seen[name] > 1 {
			lbl = fmt.Sprintf("%s (%d)", name, seen[name])
		}
		labels = append(labels, lbl)
		idByLabel[lbl] = p.ID
		if p.ID == activeID {
			selected = lbl
		}
	}
	if selected == "" && len(labels) > 0 {
		selected = labels[0]
	}
	return labels, idByLabel, selected
}

func (a *App) renderAboutTab(c *ui.Context, tk theme.Tokens) {
	upd := a.GetUpdateState()

	// Official macOS "About This App" Hero Card
	ui.Row(c).
		WidthPercent(100).
		Padding(20).
		Gap(18).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Radius(tk.RadiusXL).
		Background(tk.Surface).
		Border(1, tk.Border).
		Shadow(0, 1, 2, 0, ui.RGBA(0, 0, 0, ifFloat(tk.Dark, 0.20, 0.04))).
		Children(func() {
			ui.Row(c).Grow(1).Gap(16).AlignItems(ui.Center).Children(func() {
				appleSquircleIcon(c, tk.Accent, icons.BrandAperture, 52, 28, 13)
				ui.Column(c).Grow(1).Gap(4).Children(func() {
					ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
						ui.Text(c, "PinPix").FontSize(18).FontWeight(700).TextColor(tk.Text)
						ui.Text(c, a.T("app.version_prefix", a.AppVersion())).FontSize(12).TextColor(tk.TextMuted)
					})
					ui.Text(c, a.T("about.tagline")).FontSize(12.5).TextColor(tk.TextSecondary)
					ui.Text(c, a.T("about.tech_summary")).FontSize(11).TextColor(tk.TextMuted)
				})
			})
			ui.Icon(c, icons.AboutHeroIllust).Size(108, 68).TextColor(tk.Accent)
		})

	// Software Update Grouped Section
	appleGroupedSection(c, tk, a.T("about.section_update"), func() {
		appleFormRow(c, tk, a.T("about.auto_check"), a.T("about.auto_check_sub"), true, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).AlignItems(ui.Center).Children(func() {
				if ui.Switch(c, &a.settings.AutoCheckUpdates).Changed() {
					a.saveSettings()
				}
			})
		})
		appleFormRow(c, tk, a.T("about.update_repo"), a.T("about.update_repo_sub"), true, func() {
			if ui.TextInput(c, &a.settings.UpdateRepo).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
		statusSub := a.T("about.up_to_date")
		if upd.ErrorMsg != "" {
			statusSub = upd.ErrorMsg
		} else if upd.HasUpdate {
			statusSub = a.T("about.update_found", upd.LatestVer, a.AppVersion())
		} else if upd.StatusMsg != "" {
			statusSub = upd.StatusMsg
		}
		appleFormRow(c, tk, a.T("about.version_status"), statusSub, false, func() {
			if upd.Downloading {
				ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(8).Children(func() {
					ui.Progress(c, upd.DownloadPct/100.0).Grow(1)
					valueBadge(c, tk, fmt.Sprintf("%.0f%%", upd.DownloadPct), 38)
				})
			} else {
				ui.Row(c).Width(settingControlW).Justify(ui.End).Gap(8).Children(func() {
					if upd.HasUpdate {
						if primaryBtn(c, tk, icons.Download, a.T("about.update_now"), false).Clicked() {
							a.InstallAvailableUpdate()
						}
					}
					if secondaryBtn(c, tk, nil, ifStr(upd.Checking, a.T("about.checking"), a.T("about.check_updates")), upd.Checking).Clicked() {
						a.CheckForUpdates(false)
					}
				})
			}
		})
	})

	// Capabilities & Runtime Info Grouped Section
	appleGroupedSection(c, tk, a.T("about.section_arch"), func() {
		appleFormRow(c, tk, a.T("about.render_engine"), a.T("about.render_sub"), true, func() {
			ui.Text(c, "Pure Go 1.27 · MyGo").FontSize(12).TextColor(tk.TextMuted)
		})
		appleFormRow(c, tk, a.T("about.ocr_engine"), a.T("about.ocr_sub"), true, func() {
			ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
				ui.Text(c, ocr.NormalizeEngine(a.settings.OCREngine).DisplayName()).FontSize(12).TextColor(tk.TextMuted)
				if secondaryBtn(c, tk, nil, a.T("about.manage"), false).Clicked() {
					a.panelTab = tabAI
				}
			})
		})
		appleFormRow(c, tk, a.T("about.config_dir"), filepath.Dir(a.settingsPath), false, func() {
			if secondaryBtn(c, tk, nil, a.T("about.copy_path"), false).Clicked() {
				mygo.Clipboard.WriteText(filepath.Dir(a.settingsPath))
				a.ShowToast(a.T("toast.path_copied"))
			}
		})
	})
}

func (a *App) hidePanelAnd(fn func()) {
	if a.panelWin != nil && !a.panelWin.IsDestroyed() && a.panelWin.IsVisible() {
		a.panelWin.Hide()
		go func() {
			time.Sleep(90 * time.Millisecond)
			mygo.RunOnMain(fn)
		}()
		return
	}
	fn()
}

func ifInt(cond bool, a, b int) int {
	if cond {
		return a
	}
	return b
}
