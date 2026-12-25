package app

import (
	"path/filepath"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

func (a *App) renderAboutView(c *ui.Context, tk theme.Tokens) {
	upd := a.GetUpdateState()
	ver := a.AppVersion()

	uiViewHeader(c, tk, a.T("nav.about_title"), nil)

	// Minimal brand identity card (no marketing filler)
	ui.Row(c).
		WidthPercent(100).
		Padding(16, 18).
		Gap(14).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Background(tk.Surface).
		Border(1, tk.Border).
		InsetShadow(0, 1, 0, 0, tk.InnerRim).
		Shadow(0, 1, 3, 0, tk.CardShadow).
		Radius(tk.RadiusLG).
		Children(func() {
			ui.Row(c).Gap(12).AlignItems(ui.Center).Children(func() {
				uiBrandMark(c, tk, 40, 22)
				ui.Column(c).Gap(2).Children(func() {
					ui.Text(c, "PinPix").
						SingleLine().
						FontSize(17).
						FontWeight(600).
						LetterSpacing(-0.25).
						TextColor(tk.Text)
					ui.Text(c, a.T("app.version_prefix", ver)).
						SingleLine().
						Font(theme.FontMono).
						FontSize(11.5).
						TextColor(tk.TextMuted)
				})
			})
			uiBadgePill(c, tk.SurfaceSubtle, tk.TextSecondary, "Windows · D3D11", true)
		})

	// Software Update
	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("about.section_update"), nil)
		uiCard(c, tk, func() {
			uiSettingRow(c, tk, a.T("about.auto_check"), "", false, func() {
				if uiSwitch(c, tk, &a.settings.AutoCheckUpdates, a.T("about.auto_check")) {
					a.saveSettings()
				}
			})

			uiSettingRow(c, tk, a.T("about.update_repo"), "", false, func() {
				if uiTextInput(c, tk, &a.settings.UpdateRepo, uiControlWidth, "owner/pinpix", true, false) {
					a.saveSettings()
				}
			})

			ui.Column(c).WidthPercent(100).Padding(11, 14).Gap(8).Children(func() {
				statusText := a.T("about.up_to_date")
				statusCol := tk.TextMuted
				if upd.ErrorMsg != "" {
					statusText = upd.ErrorMsg
					statusCol = tk.Danger
				} else if upd.StatusMsg != "" {
					statusText = upd.StatusMsg
					if upd.HasUpdate {
						statusCol = tk.Accent
					} else {
						statusCol = tk.Success
					}
				} else if upd.HasUpdate {
					statusText = a.T("about.update_found", upd.LatestVer)
					statusCol = tk.Accent
				}

				ui.Row(c).WidthPercent(100).AlignItems(ui.Center).Justify(ui.SpaceBetween).Gap(12).Children(func() {
					ui.Column(c).Grow(1).Shrink(1).Gap(2).Children(func() {
						ui.Text(c, a.T("about.version_status")).SingleLine().FontSize(13).FontWeight(500).TextColor(tk.Text)
						ui.Text(c, statusText).SingleLine().Ellipsis("…").FontSize(11.5).TextColor(statusCol)
					})
					ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
						if upd.HasUpdate && !upd.Downloading {
							if uiPrimaryBtn(c, tk, icons.Download, a.T("about.update_now"), false) {
								a.InstallAvailableUpdate()
							}
						}
						chkLbl := a.T("about.check_updates")
						if upd.Checking {
							chkLbl = a.T("about.checking")
						}
						if uiSecondaryBtn(c, tk, icons.Rotate, chkLbl, upd.Checking || upd.Downloading) {
							a.CheckForUpdates(false)
						}
					})
				})

				if upd.Downloading {
					uiProgressBar(c, tk, upd.DownloadPct)
				}
			})
		})
	})

	// Data Directory
	cfgDir := filepath.Dir(a.settingsPath)
	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("about.section_data"), nil)
		uiCard(c, tk, func() {
			uiSettingRow(c, tk, a.T("about.config_dir"), cfgDir, true, func() {
				if uiSecondaryBtn(c, tk, icons.Copy, a.T("about.copy_path"), false) {
					c.WriteClipboard(cfgDir)
					a.ShowToast(a.T("toast.path_copied"))
				}
			})
		})
	})
}
