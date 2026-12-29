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

	// 1. Mi Home ceramic 2×2 command cards (borderless matte porcelain, circular icon wells)
	ui.Column(c).WidthPercent(100).Gap(12).Children(func() {
		ui.Grid(c).
			WidthPercent(100).
			ColumnTracks(ui.Fr(1), ui.Fr(1)).
			Gap(12).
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

		// Borderless secondary utilities strip
		ui.Row(c).
			WidthPercent(100).
			Background(tk.Surface).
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

	// 2. Active screen pins strip (tonal wash for pass-through warning, zero harsh borders)
	if totalPins, passthroughPins := a.ActivePinStats(); totalPins > 0 {
		barBg := tk.Surface
		if passthroughPins > 0 {
			barBg = tk.WarningSoft
		}
		ui.Row(c).
			Key("active-pins-bar").
			WidthPercent(100).
			Padding(12, 16).
			Gap(12).
			AlignItems(ui.Center).
			Justify(ui.SpaceBetween).
			Radius(tk.RadiusLG).
			Background(barBg).
			Transition(theme.MotionCollapseTransition).
			Children(func() {
				ui.Row(c).Gap(10).AlignItems(ui.Center).Grow(1).Shrink(1).Children(func() {
					uiIconWell(c, tk, icons.Pin, 30, 14, passthroughPins == 0)
					ui.Text(c, a.T("home.active_pins", totalPins)).
						SingleLine().
						FontSize(13).
						FontWeight(500).
						TextColor(tk.Text)
					if passthroughPins > 0 {
						uiBadgePill(c, tk.Surface, tk.Warning, a.T("home.passthrough_badge", passthroughPins), false)
					}
				})
				ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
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

	// 3. Recent captures gallery
	a.mu.Lock()
	hist := append([]HistoryEntry(nil), a.history...)
	a.mu.Unlock()

	ui.Column(c).WidthPercent(100).Gap(12).Children(func() {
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
				Padding(36, 20).
				Gap(10).
				AlignItems(ui.Center).
				Justify(ui.Center).
				Radius(tk.RadiusXL).
				Background(tk.Surface).
				Children(func() {
					ui.Icon(c, icons.EmptyHistoryIllust).Size(72, 48).TextColor(tk.TextMuted.Alpha(0.55))
					ui.Text(c, a.T("home.empty_hint", hk.Capture)).
						FontSize(12.5).
						TextColor(tk.TextMuted)
				})
			return
		}

		ui.Grid(c).
			WidthPercent(100).
			ColumnTracks(ui.Fr(1), ui.Fr(1)).
			Gap(14).
			Children(func() {
				for _, entry := range hist {
					item := entry
					a.renderHistoryCard(c, tk, item)
				}
			})
	})
}

func (a *App) renderPrimaryCommandTile(c *ui.Context, tk theme.Tokens, ic *ui.SVG, title, shortcut string, accent bool, onClick func()) {
	tile := ui.ButtonBase(c).
		WidthPercent(100).
		Height(62).
		PaddingX(16).
		Justify(ui.SpaceBetween).
		AlignItems(ui.Center).
		Radius(tk.RadiusXL).
		Background(tk.Surface).
		Cursor(ui.CursorPointer).
		Label(title).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Row(c).WidthPercent(100).AlignItems(ui.Center).Justify(ui.SpaceBetween).Gap(10).Children(func() {
				ui.Row(c).Gap(12).AlignItems(ui.Center).Grow(1).Shrink(1).Children(func() {
					uiIconWell(c, tk, ic, 36, 16, accent)
					ui.Text(c, title).
						SingleLine().
						Ellipsis("…").
						FontSize(13.5).
						FontWeight(600).
						TextColor(tk.Text)
				})
				uiKeycap(c, tk, shortcut)
			})
		})

	if tile.Pressed() {
		tile.Background(tk.SurfacePressed)
	} else if tile.Hovered() {
		tile.Background(ifColor(tk.Dark, tk.SurfaceElev, ui.Hex("#FAFAFC")))
	}
	tile.AnimatePose(theme.LiftPose(tile.Hovered(), tile.Pressed()), theme.MotionTap)
	if tile.Clicked() && onClick != nil {
		onClick()
	}
}

func (a *App) renderUtilityTile(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label, shortcut string, onClick func()) {
	tile := ui.ButtonBase(c).
		Grow(1).
		Height(40).
		PaddingX(10).
		Gap(7).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Cursor(ui.CursorPointer).
		Label(label).
		Tooltip(shortcut).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Icon(c, ic).Size(14, 14).TextColor(tk.TextSecondary)
			ui.Text(c, label).SingleLine().FontSize(12.5).FontWeight(500).TextColor(tk.Text)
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

func (a *App) historyDragData(item HistoryEntry) transfer.Data {
	// transfer.Bytes clones its input. Only materialize a PNG when a drop
	// target requests it, keeping the immutable snapshot alive during a drag.
	return transfer.New(transfer.NewItem(
		transfer.Lazy(transfer.FileList, func() ([]byte, error) {
			fp, err := a.materializeHistoryFile(item)
			if err != nil {
				return nil, err
			}
			fd, err := transfer.FileData(fp)
			if err != nil {
				return nil, err
			}
			return fd.Read(transfer.FileList)
		}),
		transfer.Lazy(transfer.PNG, func() ([]byte, error) { return item.PNG, nil }),
	))
}

func (a *App) renderHistoryCard(c *ui.Context, tk theme.Tokens, item HistoryEntry) {
	ui.Column(c).
		Key(item.ID).
		Background(tk.Surface).
		Radius(tk.RadiusXL).
		Padding(10).
		Gap(10).
		Clip().
		Transition(ui.ElementTransition{
			Animation: &theme.MotionSurface,
			Position:  true,
		}).
		Children(func() {
			// Framed matte inner preview stage (Mi Home card-inside-card breathing margin)
			stage := ui.ButtonBase(c).
				WidthPercent(100).
				Height(106).
				Padding(8).
				Radius(tk.RadiusMD).
				Background(tk.SurfaceSubtle).
				Cursor(ui.CursorPointer).
				Label(a.T("home.pin_item_label", item.Title)).
				Tooltip(a.T("home.click_to_pin")).
				DragDataFrom(func() transfer.Data { return a.historyDragData(item) }).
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
					a.openOwnedImagePin(img, 180, 140, item.ID)
				}
			}

			// Clean metadata & borderless pill actions
			ui.Column(c).PaddingX(4).Gap(8).Children(func() {
				ui.Row(c).Gap(6).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
					ui.Text(c, item.Title).
						Grow(1).
						Shrink(1).
						SingleLine().
						Ellipsis("…").
						FontSize(12.5).
						FontWeight(500).
						TextColor(tk.Text)
					meta := fmt.Sprintf("%d×%d · %s", item.Width, item.Height, item.CapturedAt.Format("15:04"))
					ui.Text(c, meta).
						SingleLine().
						Font(theme.FontMono).
						FontSize(10.5).
						TextColor(tk.TextMuted)
				})
				ui.Row(c).Gap(4).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
					ui.Row(c).Gap(4).AlignItems(ui.Center).Children(func() {
						if uiHistoryActionPill(c, tk, icons.Pin, a.T("home.pin")) {
							if img := item.DecodeImage(); img != nil {
								a.openOwnedImagePin(img, 180, 140, item.ID)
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
		PaddingX(8).
		Gap(4).
		Radius(tk.RadiusPill).
		Background(tk.SurfaceSubtle).
		Cursor(ui.CursorPointer).
		Label(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Icon(c, ic).Size(11.5, 11.5).TextColor(tk.TextSecondary)
			ui.Text(c, label).SingleLine().FontSize(11).FontWeight(500).TextColor(tk.Text)
		})
	if btn.Hovered() {
		btn.Background(tk.SurfaceHover)
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
	return btn.Clicked()
}

func uiHistoryIconBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, danger bool) bool {
	iconCol := tk.TextSecondary
	btn := ui.ButtonBase(c).
		Size(24, 24).
		Radius(tk.RadiusPill).
		Background(tk.SurfaceSubtle).
		Cursor(ui.CursorPointer).
		Label(label).
		Tooltip(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			ui.Icon(c, ic).Size(12, 12).TextColor(iconCol)
		})
	if btn.Hovered() {
		if danger {
			btn.Background(tk.DangerSoft)
		} else {
			btn.Background(tk.SurfaceHover)
		}
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
	return btn.Clicked()
}
