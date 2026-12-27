package app

import (
	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

func (a *App) renderHotkeysView(c *ui.Context, tk theme.Tokens) {
	uiViewHeader(c, tk, a.T("nav.hotkeys"), func() {
		if uiSecondaryBtn(c, tk, icons.Rotate, a.T("hk.reset_default"), false) {
			a.stopHotkeyRecording(false)
			a.settings.Hotkeys = DefaultHotkeys()
			a.saveSettings()
			a.registerHotkeys()
			a.rebuildTrayMenu()
			a.ShowToast(a.T("toast.hk_reset"))
		}
	})

	type hkRow struct {
		id     string
		icon   *ui.SVG
		label  string
		target *string
	}
	rows := []hkRow{
		{"capture", icons.CaptureRect, a.T("hk.capture"), &a.settings.Hotkeys.Capture},
		{"pin_clipboard", icons.Pin, a.T("hk.pin_clipboard"), &a.settings.Hotkeys.PinClipboard},
		{"restore_pin", icons.History, a.T("hk.restore_pin"), &a.settings.Hotkeys.RestorePin},
		{"scroll", icons.CaptureScroll, a.T("hk.scroll"), &a.settings.Hotkeys.Scroll},
		{"record", icons.CaptureRecord, a.T("hk.record"), &a.settings.Hotkeys.Record},
		{"fullscreen", icons.CaptureFull, a.T("hk.fullscreen"), &a.settings.Hotkeys.Fullscreen},
		{"delay", icons.CaptureDelay, a.T("hk.delay"), &a.settings.Hotkeys.DelayCapture},
	}

	uiCard(c, tk, func() {
		for _, r := range rows {
			item := r
			ui.Row(c).
				WidthPercent(100).
				Padding(12, 18).
				Gap(12).
				AlignItems(ui.Center).
				Justify(ui.SpaceBetween).
				Children(func() {
					ui.Row(c).Gap(12).AlignItems(ui.Center).Grow(1).Shrink(1).Children(func() {
						uiIconWell(c, tk, item.icon, 32, 14.5, false)
						ui.Text(c, item.label).SingleLine().FontSize(13.5).FontWeight(500).TextColor(tk.Text)
					})
					a.renderHotkeyRecorder(c, tk, item.id, item.label, item.target)
				})
		}
	})
}
