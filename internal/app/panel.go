package app

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/barcode"
	"pinpix/internal/canvas"
	"pinpix/internal/export"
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
	settingControlW = float32(236)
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

	tabTitles := [5]string{"快速开始", "常规与外观", "快捷键", "识别与 AI", "关于 PinPix"}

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

				renderSidebarRow(tabQuickStart, "快速开始", icons.CaptureRect, tk.SystemBlue, false)
				renderSidebarRow(tabGeneral, "常规与外观", icons.Settings, tk.SystemGray, false)
				renderSidebarRow(tabHotkeys, "快捷键", icons.Keyboard, tk.SystemOrange, false)
				renderSidebarRow(tabAI, "识别与 AI", icons.Sparkles, tk.SystemPurple, false)

				ui.Spacer(c)

				// Bottom anchored "关于" item (macOS System Settings General/About rhythm)
				renderSidebarRow(tabAbout, "关于", icons.Info, tk.SystemIndigo, upd.HasUpdate)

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
						ui.Text(c, "版本 "+a.AppVersion()).FontSize(11).TextColor(tk.TextMuted)
						tIcon := icons.Moon
						tLabel := "切换深色模式"
						if a.darkMode {
							tIcon = icons.Sun
							tLabel = "切换浅色模式"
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
	// 1. Calm, balanced 2x2 Apple Bento Capture Grid (no jarring giant blue banner)
	ui.Column(c).Gap(10).WidthPercent(100).Children(func() {
		ui.Row(c).AlignItems(ui.Center).Justify(ui.SpaceBetween).PaddingX(4).WidthPercent(100).Children(func() {
			ui.Text(c, "捕捉与贴图").FontSize(11.5).FontWeight(600).TextColor(tk.TextMuted)
			ui.Text(c, "关闭窗口自动常驻托盘").FontSize(11).TextColor(tk.TextMuted)
		})

		actions := []struct {
			title    string
			subtitle string
			shortcut string
			icon     *ui.SVG
			color    ui.Color
			run      func()
		}{
			{"区域截图", "吸附窗口 · 原位标注", a.settings.Hotkeys.Capture, icons.CaptureRect, tk.SystemBlue, func() { a.hidePanelAnd(func() { a.StartCapture(canvas.ShapeRect) }) }},
			{"滚动长截图", "自动拼接 · 智能裁剪", a.settings.Hotkeys.Scroll, icons.CaptureScroll, tk.SystemIndigo, func() { a.hidePanelAnd(func() { a.StartScrollCaptureFromOverlay() }) }},
			{"录屏 & GIF", "MP4 · GIF · WebP", a.settings.Hotkeys.Record, icons.CaptureRecord, tk.SystemRed, func() { a.hidePanelAnd(func() { a.StartRecordFromOverlay() }) }},
			{"贴图剪贴板", "图片 · 文字 · 色值", a.settings.Hotkeys.PinClipboard, icons.Pin, tk.SystemOrange, func() { a.PinFromClipboard() }},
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
				stripItem(icons.CaptureFull, "全屏截图", true, func() { a.hidePanelAnd(a.CaptureFullscreenNow) })
				stripItem(icons.CaptureDelay, fmt.Sprintf("%d 秒延时", a.settings.DelaySeconds), true, func() { a.hidePanelAnd(a.StartDelayCapture) })
				stripItem(icons.History, "恢复贴图", true, a.RestoreLastClosedPin)
				stripItem(icons.QRCode, "二维码工具", false, func() { a.ShowBarcodeWindow(barcode.Result{}, true) })
			})
	})

	// 3. Recent Captures Section
	ui.Column(c).Gap(8).WidthPercent(100).Children(func() {
		a.mu.Lock()
		hist := append([]HistoryEntry(nil), a.history...)
		a.mu.Unlock()

		ui.Row(c).AlignItems(ui.Center).Justify(ui.SpaceBetween).PaddingX(4).WidthPercent(100).Children(func() {
			ui.Textf(c, "最近截图 (%d)", len(hist)).FontSize(11.5).FontWeight(600).TextColor(tk.TextMuted)
			if len(hist) > 0 {
				if ghostBtn(c, tk, icons.Trash, "清空").Clicked() {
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
					ui.Textf(c, "按 %s 开始第一张截图", a.settings.Hotkeys.Capture).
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
								Cursor(ui.CursorPointer).Role(ui.RoleButton).Label("贴图 " + item.Title).
								Tooltip("点击贴到屏幕").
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
											Cursor(ui.CursorPointer).Role(ui.RoleButton).Label("复制").Tooltip("复制").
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
											Cursor(ui.CursorPointer).Role(ui.RoleButton).Label("导出预览").Tooltip("导出预览").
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
	appleGroupedSection(c, tk, "外观", func() {
		appleFormRow(c, tk, "主题外观", "", false, func() {
			themeIdx := 0
			switch a.settings.Theme {
			case ThemeLight:
				themeIdx = 1
			case ThemeDark:
				themeIdx = 2
			}
			if appleSegmented(c, tk, &themeIdx, settingControlW, "自动", "浅色", "深色") {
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
	})

	appleGroupedSection(c, tk, "导出与画面样式", func() {
		appleFormRow(c, tk, "默认保存格式", "", true, func() {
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

		appleFormRow(c, tk, "圆角半径", "", true, func() {
			ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(10).Children(func() {
				rVal := float64(a.settings.CornerRadius)
				if ui.Slider(c, &rVal, 0, 28).Grow(1).Changed() {
					a.settings.CornerRadius = int(rVal + 0.5)
					a.saveSettings()
				}
				valueBadge(c, tk, fmt.Sprintf("%d px", a.settings.CornerRadius), 42)
			})
		})

		appleFormRow(c, tk, "阴影外扩", "", true, func() {
			ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(10).Children(func() {
				sVal := float64(a.settings.ShadowSize)
				if ui.Slider(c, &sVal, 0, 36).Grow(1).Changed() {
					a.settings.ShadowSize = int(sVal + 0.5)
					a.saveSettings()
				}
				valueBadge(c, tk, fmt.Sprintf("%d px", a.settings.ShadowSize), 42)
			})
		})

		appleFormRow(c, tk, "默认保存目录", "", true, func() {
			if ui.TextInput(c, &a.settings.SaveDir).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})

		appleFormRow(c, tk, "默认水印文字", "", false, func() {
			if ui.TextInput(c, &a.settings.WatermarkText).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
	})

	appleGroupedSection(c, tk, "长截图与录屏", func() {
		appleFormRow(c, tk, "往回滚动自动裁剪", "回滚时自动裁掉尾部多余拼接", true, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).AlignItems(ui.Center).Children(func() {
				if ui.Switch(c, &a.settings.AutoCropScroll).Changed() {
					a.saveSettings()
				}
			})
		})
		appleFormRow(c, tk, "录屏显示按键与点击", "录制教程时自动叠加热键与点击波纹", true, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).AlignItems(ui.Center).Children(func() {
				if ui.Switch(c, &a.settings.RecordInputs).Changed() {
					a.saveSettings()
				}
			})
		})
		appleFormRow(c, tk, "录屏帧率", "", false, func() {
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

	appleGroupedSection(c, tk, "配置同步与备份", func() {
		appleFormRow(c, tk, "云盘同步路径", "支持 OneDrive / iCloud Drive 本地文件夹", true, func() {
			if ui.TextInput(c, &a.settings.SyncPath).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
		appleFormRow(c, tk, "导入或导出设置", "", false, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).Gap(8).Children(func() {
				if secondaryBtn(c, tk, nil, "导出配置…", false).Clicked() {
					go func() {
						p, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
							Title:       "导出 PinPix 配置",
							DefaultPath: "pinpix-settings.json",
							Filters:     []mygo.FileFilter{{Name: "JSON", Extensions: []string{"json"}}},
						})
						if err == nil && p != "" {
							if raw, err := json.MarshalIndent(a.settings, "", "  "); err == nil {
								_ = os.WriteFile(p, raw, 0o644)
								a.ShowToast("配置已导出")
							}
						}
					}()
				}
				if secondaryBtn(c, tk, nil, "导入配置…", false).Clicked() {
					go func() {
						files, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
							Title:   "导入 PinPix 配置",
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
								a.ShowToast("配置已导入并生效")
							})
						}
					}()
				}
			})
		})
	})
}

func (a *App) renderHotkeysTab(c *ui.Context, tk theme.Tokens) {
	appleGroupedSection(c, tk, "全局快捷键（点击右侧按键框后直接按下组合键，Backspace 清除）", func() {
		rows := []struct {
			id    string
			label string
			val   *string
		}{
			{"capture", "区域截图", &a.settings.Hotkeys.Capture},
			{"pin", "贴图剪贴板内容", &a.settings.Hotkeys.PinClipboard},
			{"restore", "恢复上次关闭的贴图", &a.settings.Hotkeys.RestorePin},
			{"scroll", "滚动长截图", &a.settings.Hotkeys.Scroll},
			{"record", "录屏 & GIF", &a.settings.Hotkeys.Record},
			{"fullscreen", "全屏截图", &a.settings.Hotkeys.Fullscreen},
			{"delay", "延时截图", &a.settings.Hotkeys.DelayCapture},
		}
		for i, r := range rows {
			appleFormRow(c, tk, r.label, "", i < len(rows)-1, func() {
				a.appleHotkeyRecorder(c, tk, r.id, r.label, r.val)
			})
		}
	})

	ui.Row(c).WidthPercent(100).Justify(ui.End).Children(func() {
		if secondaryBtn(c, tk, nil, "恢复默认快捷键", false).Clicked() {
			if a.recordingHotkeyID != "" {
				a.stopHotkeyRecording(false)
			}
			a.settings.Hotkeys = DefaultHotkeys()
			a.saveSettings()
			a.registerHotkeys()
			a.rebuildTrayMenu()
			a.ShowToast("已恢复默认快捷键")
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

	appleGroupedSection(c, tk, "本地离线 OCR 引擎（全离线运行 · 不上传数据）", func() {
		appleFormRow(c, tk, "识别引擎", "", true, func() {
			if appleSegmented(c, tk, &engIdx, settingControlW, "系统原生", "PP-OCRv6 高精度") {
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
		sub := "中英混排与代码识别精度最佳 · ModelScope 国内高速源（约 35 MB）"
		if ppInstalled {
			sub = fmt.Sprintf("已安装并通过 SHA256 校验（%s）· 闲置 60s 自动卸载释放内存", export.FormatBytes(int(ppSize)))
		} else if dlErr != "" {
			sub = dlErr
		}
		appleFormRow(c, tk, "PP-OCRv6 中文离线模型", sub, true, func() {
			if downloading {
				ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(8).Children(func() {
					ui.Column(c).Grow(1).Gap(4).Children(func() {
						ui.Text(c, dlMsg).SingleLine().FontSize(10.5).TextColor(tk.Accent)
						ui.Progress(c, dlPct/100.0).WidthPercent(100)
					})
					if secondaryBtn(c, tk, nil, "取消", false).Clicked() {
						a.CancelPPOCRDownload()
					}
				})
			} else if ppInstalled {
				ui.Row(c).Width(settingControlW).Justify(ui.End).Children(func() {
					if dangerBtn(c, tk, nil, "移除模型", false).Clicked() {
						a.UninstallPPOCR()
					}
				})
			} else {
				ui.Row(c).Width(settingControlW).Justify(ui.End).Children(func() {
					if primaryBtn(c, tk, icons.Download, "下载引擎", false).Clicked() {
						a.StartPPOCRDownload()
					}
				})
			}
		})

		appleFormRow(c, tk, "自动打码敏感词", "多个词用逗号分隔，本地自动识别遮挡", false, func() {
			if ui.TextInput(c, &a.settings.RedactKeywords).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
	})

	appleGroupedSection(c, tk, "AI 视觉接口（支持 OpenAI / Gemini / Qwen-VL / 本地 Ollama）", func() {
		appleFormRow(c, tk, "API Base URL", "", true, func() {
			if ui.TextInput(c, &a.settings.AI.BaseURL).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
		appleFormRow(c, tk, "API Key", "", true, func() {
			if ui.TextInput(c, &a.settings.AI.APIKey).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
		appleFormRow(c, tk, "视觉模型名称", "", true, func() {
			if ui.TextInput(c, &a.settings.AI.Model).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
		appleFormRow(c, tk, "默认翻译语言", "", false, func() {
			if ui.Select(c, &a.settings.TargetLang, ai.SupportedLanguages).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
	})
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
						ui.Text(c, "版本 "+a.AppVersion()).FontSize(12).TextColor(tk.TextMuted)
					})
					ui.Text(c, "轻盈、克制、全能的 Windows 原生截屏与贴图工具").FontSize(12.5).TextColor(tk.TextSecondary)
					ui.Text(c, "纯 Go + Direct3D 11 打造 · 单文件约 15 MB · 零 WebView · 零广告").FontSize(11).TextColor(tk.TextMuted)
				})
			})
			ui.Icon(c, icons.AboutHeroIllust).Size(108, 68).TextColor(tk.Accent)
		})

	// Software Update Grouped Section
	appleGroupedSection(c, tk, "软件更新", func() {
		appleFormRow(c, tk, "自动检查更新", "启动与后台静默检测新版本", true, func() {
			ui.Row(c).Width(settingControlW).Justify(ui.End).AlignItems(ui.Center).Children(func() {
				if ui.Switch(c, &a.settings.AutoCheckUpdates).Changed() {
					a.saveSettings()
				}
			})
		})
		appleFormRow(c, tk, "GitHub 发行仓库", "填写 owner/repo 以启用自动更新检测", true, func() {
			if ui.TextInput(c, &a.settings.UpdateRepo).Width(settingControlW).Changed() {
				a.saveSettings()
			}
		})
		statusSub := "当前已是最新版本"
		if upd.ErrorMsg != "" {
			statusSub = upd.ErrorMsg
		} else if upd.HasUpdate {
			statusSub = fmt.Sprintf("发现新版本 v%s（当前 v%s）", upd.LatestVer, a.AppVersion())
		} else if upd.StatusMsg != "" {
			statusSub = upd.StatusMsg
		}
		appleFormRow(c, tk, "版本状态", statusSub, false, func() {
			if upd.Downloading {
				ui.Row(c).Width(settingControlW).AlignItems(ui.Center).Gap(8).Children(func() {
					ui.Progress(c, upd.DownloadPct/100.0).Grow(1)
					valueBadge(c, tk, fmt.Sprintf("%.0f%%", upd.DownloadPct), 38)
				})
			} else {
				ui.Row(c).Width(settingControlW).Justify(ui.End).Gap(8).Children(func() {
					if upd.HasUpdate {
						if primaryBtn(c, tk, icons.Download, "立即更新", false).Clicked() {
							a.InstallAvailableUpdate()
						}
					}
					if secondaryBtn(c, tk, nil, ifStr(upd.Checking, "检测中…", "检查更新"), upd.Checking).Clicked() {
						a.CheckForUpdates(false)
					}
				})
			}
		})
	})

	// Capabilities & Runtime Info Grouped Section
	appleGroupedSection(c, tk, "架构与核心能力", func() {
		appleFormRow(c, tk, "渲染引擎", "Direct3D 11 原生渲染，零 WebView / Electron 负担", true, func() {
			ui.Text(c, "Pure Go 1.27 · MyGo").FontSize(12).TextColor(tk.TextMuted)
		})
		appleFormRow(c, tk, "离线 OCR 引擎", "支持原生 WinRT 与可选高精度 PP-OCRv6（ONNX）", true, func() {
			ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
				ui.Text(c, ocr.NormalizeEngine(a.settings.OCREngine).DisplayName()).FontSize(12).TextColor(tk.TextMuted)
				if secondaryBtn(c, tk, nil, "管理", false).Clicked() {
					a.panelTab = tabAI
				}
			})
		})
		appleFormRow(c, tk, "配置与数据目录", filepath.Dir(a.settingsPath), false, func() {
			if secondaryBtn(c, tk, nil, "复制路径", false).Clicked() {
				mygo.Clipboard.WriteText(filepath.Dir(a.settingsPath))
				a.ShowToast("已复制配置目录路径")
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
