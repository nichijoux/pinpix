package app

import (
	"fmt"

	"github.com/egoist/mygo/transfer"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/barcode"
	"pinpix/internal/canvas"
	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

func (a *App) renderQuickStartView(c *ui.Context, tk theme.Tokens) {
	hk := a.settings.Hotkeys

	uiViewHeader(c, tk, a.T("home.section_capture"), nil)

	// 1. Compact 2×2 primary command grid (clean keycap spacing at any window width)
	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		ui.Grid(c).
			WidthPercent(100).
			ColumnTracks(ui.Fr(1), ui.Fr(1)).
			Gap(8).
			Children(func() {
				a.renderPrimaryCommandTile(c, tk, icons.CaptureRect, a.T("home.capture_rect"), hk.Capture, true, func() {
					a.hidePanelAnd(func() { a.StartCapture(canvas.ShapeRect) })
				})
				a.renderPrimaryCommandTile(c, tk, icons.CaptureScroll, a.T("home.capture_scroll"), hk.Scroll, false, func() {
					a.hidePanelAnd(a.StartScrollCaptureFromOverlay)
				})
				a.renderPrimaryCommandTile(c, tk, icons.CaptureRecord, a.T("home.capture_record"), hk.Record, false, func() {
					a.hidePanelAnd(a.StartRecordFromOverlay)
				})
				a.renderPrimaryCommandTile(c, tk, icons.Pin, a.T("home.pin_clipboard"), hk.PinClipboard, false, func() {
					a.PinFromClipboard()
				})
			})

		// Compact secondary utilities strip
		ui.Row(c).
			WidthPercent(100).
			Background(tk.Surface).
			Border(1, tk.Border).
			InsetShadow(0, 1, 0, 0, tk.InnerRim).
			Radius(tk.RadiusLG).
			Clip().
			Dividers(1, tk.Divider).
			Children(func() {
				a.renderUtilityTile(c, tk, icons.CaptureFull, a.T("home.fullscreen"), hk.Fullscreen, func() {
					a.hidePanelAnd(a.CaptureFullscreenNow)
				})
				a.renderUtilityTile(c, tk, icons.CaptureDelay, a.T("home.delay_capture", a.settings.DelaySeconds), hk.DelayCapture, func() {
					a.hidePanelAnd(a.StartDelayCapture)
				})
				a.renderUtilityTile(c, tk, icons.History, a.T("home.restore_pin"), hk.RestorePin, func() {
					a.RestoreLastClosedPin()
				})
				a.renderUtilityTile(c, tk, icons.QRCode, a.T("home.qrcode_tool"), "", func() {
					a.ShowBarcodeWindow(barcode.Result{}, true)
				})
			})
	})

	// 2. Active screen pins strip (always exposes click-through recovery & bulk close)
	if totalPins, passthroughPins := a.ActivePinStats(); totalPins > 0 {
		ui.Row(c).
			Key("active-pins-bar").
			WidthPercent(100).
			Padding(9, 12).
			Gap(10).
			AlignItems(ui.Center).
			Justify(ui.SpaceBetween).
			Radius(tk.RadiusLG).
			Background(tk.Surface).
			Border(1, ifColor(passthroughPins > 0, tk.Warning.Alpha(0.55), tk.Border)).
			InsetShadow(0, 1, 0, 0, tk.InnerRim).
			Shadow(0, 1, 3, 0, tk.CardShadow).
			Transition(theme.MotionCollapseTransition).
			Children(func() {
				ui.Row(c).Gap(8).AlignItems(ui.Center).Grow(1).Shrink(1).Children(func() {
					ui.Icon(c, icons.Pin).Size(14, 14).TextColor(ifColor(passthroughPins > 0, tk.Warning, tk.Accent))
					ui.Text(c, a.T("home.active_pins", totalPins)).
						SingleLine().
						FontSize(12.5).
						FontWeight(500).
						TextColor(tk.Text)
					if passthroughPins > 0 {
						uiBadgePill(c, tk.WarningSoft, tk.Warning, a.T("home.passthrough_badge", passthroughPins), false)
					}
				})
				ui.Row(c).Gap(6).AlignItems(ui.Center).Children(func() {
					if passthroughPins > 0 {
						if uiPrimaryBtn(c, tk, icons.Ghost, a.T("home.disable_passthrough"), false) {
							a.DisableAllClickThrough()
						}
					}
					if uiDangerBtn(c, tk, icons.Close, a.T("home.close_all_pins"), false) {
						a.CloseAllPins()
					}
				})
			})
	}

	// 3. Recent captures gallery (front-and-center)
	a.mu.Lock()
	hist := append([]HistoryEntry(nil), a.history...)
	a.mu.Unlock()

	ui.Column(c).WidthPercent(100).Gap(10).Children(func() {
		uiSectionHeader(c, tk, a.T("home.recent_captures", len(hist)), func() {
			if len(hist) > 0 && uiGhostBtn(c, tk, icons.Trash, a.T("home.clear")) {
				a.mu.Lock()
				a.history = nil
				a.mu.Unlock()
			}
		})

		if len(hist) == 0 {
			ui.Column(c).
				WidthPercent(100).
				Padding(32, 20).
				Gap(10).
				AlignItems(ui.Center).
				Justify(ui.Center).
				Radius(tk.RadiusLG).
				Background(tk.Surface).
				Border(1, tk.Border).
				Children(func() {
					ui.Icon(c, icons.EmptyHistoryIllust).Size(72, 48).TextColor(tk.TextMuted.Alpha(0.65))
					ui.Text(c, a.T("home.empty_hint", hk.Capture)).
						FontSize(12.5).
						TextColor(tk.TextMuted)
				})
			return
		}

		ui.Grid(c).
			WidthPercent(100).
			ColumnTracks(ui.Fr(1), ui.Fr(1)).
			Gap(12).
			Children(func() {
				for _, entry := range hist {
					item := entry
					a.renderHistoryCard(c, tk, item)
				}
			})
	})
}

func (a *App) renderPrimaryCommandTile(c *ui.Context, tk theme.Tokens, ic *ui.SVG, title, shortcut string, accent bool, onClick func()) {
	bg := tk.Surface
	bdr := tk.Border
	if accent {
		bdr = tk.Accent.Alpha(ifFloat(tk.Dark, 0.36, 0.28))
	}

	tile := ui.ButtonBase(c).
		WidthPercent(100).
		Height(48).
		PaddingX(12).
		Gap(10).
		Justify(ui.SpaceBetween).
		AlignItems(ui.Center).
		Radius(tk.RadiusLG).
		Background(bg).
		Border(1, bdr).
		InsetShadow(0, 1, 0, 0, tk.InnerRim).
		Shadow(0, 1, 3, 0, tk.CardShadow).
		Cursor(ui.CursorPointer).
		Label(title).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Row(c).WidthPercent(100).AlignItems(ui.Center).Justify(ui.SpaceBetween).Gap(8).Children(func() {
				ui.Row(c).Gap(10).AlignItems(ui.Center).Grow(1).Shrink(1).Children(func() {
					uiIconWell(c, tk, ic, 28, 14, accent)
					ui.Text(c, title).
						SingleLine().
						Ellipsis("…").
						FontSize(13).
						FontWeight(600).
						TextColor(tk.Text)
				})
				uiKeycap(c, tk, shortcut)
			})
		})

	if tile.Pressed() {
		tile.Background(tk.SurfacePressed)
	} else if tile.Hovered() {
		tile.Background(tk.SurfaceHover).BorderColor(ifColor(accent, tk.Accent.Alpha(0.6), tk.BorderStrong))
	}
	tile.AnimatePose(theme.LiftPose(tile.Hovered(), tile.Pressed()), theme.MotionTap)
	if tile.Clicked() && onClick != nil {
		onClick()
	}
}

func (a *App) renderUtilityTile(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label, shortcut string, onClick func()) {
	tile := ui.ButtonBase(c).
		Grow(1).
		Height(34).
		PaddingX(10).
		Gap(6).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Cursor(ui.CursorPointer).
		Label(label).
		Tooltip(shortcut).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Icon(c, ic).Size(13.5, 13.5).TextColor(tk.TextSecondary)
			ui.Text(c, label).SingleLine().FontSize(12).FontWeight(500).TextColor(tk.Text)
		})
	if tile.Pressed() {
		tile.Background(tk.SurfacePressed)
	} else if tile.Hovered() {
		tile.Background(tk.SurfaceHover)
	}
	if tile.Clicked() && onClick != nil {
		onClick()
	}
}

func (a *App) renderHistoryCard(c *ui.Context, tk theme.Tokens, item HistoryEntry) {
	dragData := transfer.New(transfer.NewItem(
		transfer.Lazy(transfer.FileList, func() ([]byte, error) {
			fp, err := a.EnsureHistoryTempFile(item.ID)
			if err != nil {
				return nil, err
			}
			fd, err := transfer.FileData(fp)
			if err != nil {
				return nil, err
			}
			return fd.Read(transfer.FileList)
		}),
		transfer.Bytes(transfer.PNG, item.PNG),
	))

	ui.Column(c).
		Key(item.ID).
		Background(tk.Surface).
		Border(1, tk.Border).
		InsetShadow(0, 1, 0, 0, tk.InnerRim).
		Shadow(0, 1, 3, 0, tk.CardShadow).
		Radius(tk.RadiusLG).
		Clip().
		Transition(ui.ElementTransition{
			Animation: &theme.MotionSurface,
			Position:  true,
		}).
		Children(func() {
			// Preview stage: click pins immediately, drag drops PNG file into other apps
			stage := ui.ButtonBase(c).
				WidthPercent(100).
				Height(104).
				Padding(8).
				Background(tk.SurfaceSubtle).
				BorderWidth(0, 0, 1, 0).
				BorderColor(tk.Divider).
				Cursor(ui.CursorPointer).
				Label(a.T("home.pin_item_label", item.Title)).
				Tooltip(a.T("home.click_to_pin")).
				DragData(dragData).
				Transition(theme.MotionColorTransition).
				Children(func() {
					if item.Thumb != nil {
						ui.Image(c, item.Thumb).Fill().Fit(ui.Contain)
					}
				})
			if stage.Hovered() {
				stage.Background(tk.SurfaceHover)
			}
			if stage.Clicked() {
				if img := item.DecodeImage(); img != nil {
					a.OpenImagePin(img, 180, 140)
				}
			}

			// Compact card footer
			ui.Column(c).Padding(9, 10).Gap(7).Children(func() {
				ui.Row(c).Gap(6).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
					ui.Text(c, item.Title).
						Grow(1).
						Shrink(1).
						SingleLine().
						Ellipsis("…").
						FontSize(12).
						FontWeight(500).
						TextColor(tk.Text)
					meta := fmt.Sprintf("%d×%d · %s", item.Width, item.Height, item.CapturedAt.Format("15:04"))
					ui.Text(c, meta).
						SingleLine().
						Font(theme.FontMono).
						FontSize(10).
						TextColor(tk.TextMuted)
				})
				ui.Row(c).Gap(4).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
					ui.Row(c).Gap(4).AlignItems(ui.Center).Children(func() {
						if uiHistoryActionPill(c, tk, icons.Pin, a.T("home.pin")) {
							if img := item.DecodeImage(); img != nil {
								a.OpenImagePin(img, 180, 140)
							}
						}
						if uiHistoryActionPill(c, tk, icons.Copy, a.T("home.copy")) {
							a.CopyPNGToClipboard(item.PNG)
						}
						if uiHistoryIconBtn(c, tk, icons.Save, a.T("home.export_preview"), false) {
							if img := item.DecodeImage(); img != nil {
								a.OpenExportPreview(img, nil)
							}
						}
						if uiHistoryIconBtn(c, tk, icons.OCR, a.T("home.ocr"), false) {
							if img := item.DecodeImage(); img != nil {
								a.OpenOCRWindow(img)
							}
						}
						if uiHistoryIconBtn(c, tk, icons.QRCode, a.T("home.scan_qrcode"), false) {
							if img := item.DecodeImage(); img != nil {
								a.ScanImageBarcode(img)
							}
						}
					})
					if uiHistoryIconBtn(c, tk, icons.Trash, a.T("home.delete_item"), true) {
						a.DeleteHistoryEntry(item.ID)
					}
				})
			})
		})
}

func uiHistoryActionPill(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string) bool {
	btn := ui.ButtonBase(c).
		Height(24).
		PaddingX(7).
		Gap(4).
		Radius(tk.RadiusSM).
		Background(tk.SurfaceSubtle).
		Border(1, tk.Border).
		Cursor(ui.CursorPointer).
		Label(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Icon(c, ic).Size(11.5, 11.5).TextColor(tk.TextSecondary)
			ui.Text(c, label).SingleLine().FontSize(11).FontWeight(500).TextColor(tk.Text)
		})
	if btn.Hovered() {
		btn.Background(tk.SurfaceHover).BorderColor(tk.BorderStrong)
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
	return btn.Clicked()
}

func uiHistoryIconBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, danger bool) bool {
	iconCol := tk.TextSecondary
	btn := ui.ButtonBase(c).
		Size(24, 24).
		Radius(tk.RadiusSM).
		Background(tk.SurfaceSubtle).
		Border(1, tk.Border).
		Cursor(ui.CursorPointer).
		Label(label).
		Tooltip(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Icon(c, ic).Size(12, 12).TextColor(iconCol)
		})
	if btn.Hovered() {
		if danger {
			btn.Background(tk.DangerSoft).BorderColor(tk.Danger.Alpha(0.4))
		} else {
			btn.Background(tk.SurfaceHover).BorderColor(tk.BorderStrong)
		}
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
	return btn.Clicked()
}
