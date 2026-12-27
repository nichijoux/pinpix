package app

import (
	"os"
	"strings"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/i18n"
	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

func (a *App) renderGeneralView(c *ui.Context, tk theme.Tokens) {
	uiViewHeader(c, tk, a.T("nav.general"), nil)

	// 1. Startup & Appearance
	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("gen.section_startup"), nil)
		uiCard(c, tk, func() {
			uiSettingRow(c, tk, a.T("gen.launch_at_startup"), "", false, func() {
				launch := a.settings.LaunchAtStartup
				if uiSwitch(c, tk, &launch, a.T("gen.launch_at_startup")) {
					if a.setLaunchAtStartup(launch) {
						a.saveSettings()
					}
				}
			})

			uiSettingRow(c, tk, a.T("gen.theme"), "", false, func() {
				modes := []ThemeMode{ThemeSystem, ThemeLight, ThemeDark}
				sel := 0
				for i, m := range modes {
					if a.settings.Theme == m {
						sel = i
						break
					}
				}
				uiSegmented(c, tk, "gen-theme", sel, []string{
					a.T("gen.theme_auto"),
					a.T("gen.theme_light"),
					a.T("gen.theme_dark"),
				}, func(idx int) {
					a.settings.Theme = modes[idx]
					a.recomputeTheme()
					a.saveSettings()
					a.invalidateAllWindows()
				})
			})

			uiSettingRow(c, tk, a.T("gen.language"), "", false, func() {
				langs := []i18n.Locale{i18n.LocaleAuto, i18n.LocaleZhCN, i18n.LocaleEn}
				cur := i18n.Normalize(a.settings.Language)
				sel := 0
				for i, l := range langs {
					if cur == l {
						sel = i
						break
					}
				}
				uiSegmented(c, tk, "gen-lang", sel, []string{
					a.T("gen.lang_auto"),
					a.T("gen.lang_zh"),
					a.T("gen.lang_en"),
				}, func(idx int) {
					a.settings.Language = string(langs[idx])
					a.saveSettings()
					a.rebuildTrayMenu()
					a.invalidateAllWindows()
				})
			})
		})
	})

	// 2. Export Style
	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("gen.section_export"), nil)
		uiCard(c, tk, func() {
			uiSettingRow(c, tk, a.T("gen.default_format"), "", false, func() {
				fmts := []string{"png", "jpg", "webp", "pdf"}
				sel := 0
				for i, f := range fmts {
					if strings.EqualFold(a.settings.DefaultFormat, f) {
						sel = i
						break
					}
				}
				uiSegmented(c, tk, "gen-fmt", sel, []string{"PNG", "JPG", "WebP", "PDF"}, func(idx int) {
					a.settings.DefaultFormat = fmts[idx]
					a.saveSettings()
				})
			})

			uiSettingRow(c, tk, a.T("gen.corner_radius"), "", false, func() {
				uiStepper(c, tk, &a.settings.CornerRadius, 0, 32, 4, " px", a.saveSettings)
			})

			uiSettingRow(c, tk, a.T("gen.shadow_size"), "", false, func() {
				uiStepper(c, tk, &a.settings.ShadowSize, 0, 36, 4, " px", a.saveSettings)
			})

			uiSettingRow(c, tk, a.T("gen.save_dir"), a.settings.SaveDir, true, func() {
				if uiSecondaryBtn(c, tk, icons.Folder, a.T("gen.browse"), false) {
					a.pickSaveDirectory()
				}
			})

			uiSettingRow(c, tk, a.T("gen.watermark"), "", false, func() {
				if uiTextInput(c, tk, &a.settings.WatermarkText, uiControlWidth, "PinPix", false, false) {
					a.saveSettings()
				}
			})
		})
	})

	// 3. Scroll & Recording
	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("gen.section_scroll_rec"), nil)
		uiCard(c, tk, func() {
			uiSettingRow(c, tk, a.T("gen.auto_crop_scroll"), "", false, func() {
				if uiSwitch(c, tk, &a.settings.AutoCropScroll, a.T("gen.auto_crop_scroll")) {
					a.saveSettings()
				}
			})

			uiSettingRow(c, tk, a.T("gen.record_inputs"), "", false, func() {
				if uiSwitch(c, tk, &a.settings.RecordInputs, a.T("gen.record_inputs")) {
					a.saveSettings()
				}
			})

			uiSettingRow(c, tk, a.T("gen.record_fps"), "", false, func() {
				fpsVals := []int{10, 15, 24, 30}
				sel := 1
				for i, f := range fpsVals {
					if a.settings.RecordFPS == f {
						sel = i
						break
					}
				}
				uiSegmented(c, tk, "gen-fps", sel, []string{"10", "15", "24", "30"}, func(idx int) {
					a.settings.RecordFPS = fpsVals[idx]
					a.saveSettings()
				})
			})
		})
	})

	// 4. Sync & Backup
	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("gen.section_sync"), nil)
		uiCard(c, tk, func() {
			syncSub := a.T("gen.sync_path_empty")
			mono := false
			if strings.TrimSpace(a.settings.SyncPath) != "" {
				syncSub = a.settings.SyncPath
				mono = true
			}
			uiSettingRow(c, tk, a.T("gen.sync_path"), syncSub, mono, func() {
				if uiSecondaryBtn(c, tk, icons.Folder, a.T("gen.browse"), false) {
					a.pickSyncDirectory()
				}
			})

			uiSettingRow(c, tk, a.T("gen.import_export"), "", false, func() {
				if uiSecondaryBtn(c, tk, icons.Upload, a.T("gen.export_cfg"), false) {
					a.exportConfigFile()
				}
				if uiSecondaryBtn(c, tk, icons.Download, a.T("gen.import_cfg"), false) {
					a.importConfigFile()
				}
			})
		})
	})
}

func (a *App) pickSaveDirectory() {
	parent := a.panelWindow()
	go func() {
		dirs, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
			Parent:            parent,
			Title:             a.T("gen.choose_save_dir"),
			DefaultPath:       a.settings.SaveDir,
			Directory:         true,
			CreateDirectories: true,
		})
		if err != nil || len(dirs) == 0 || strings.TrimSpace(dirs[0]) == "" {
			return
		}
		chosen := dirs[0]
		mygo.RunOnMain(func() {
			a.settings.SaveDir = chosen
			a.saveSettings()
			a.invalidateAllWindows()
			a.ShowFileSavedToast(a.T("toast.save_dir_updated"), chosen)
		})
	}()
}

func (a *App) pickSyncDirectory() {
	parent := a.panelWindow()
	go func() {
		dirs, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
			Parent:            parent,
			Title:             a.T("gen.choose_sync_dir"),
			DefaultPath:       a.settings.SyncPath,
			Directory:         true,
			CreateDirectories: true,
		})
		if err != nil || len(dirs) == 0 || strings.TrimSpace(dirs[0]) == "" {
			return
		}
		chosen := dirs[0]
		mygo.RunOnMain(func() {
			a.settings.SyncPath = chosen
			a.saveSettings()
			a.invalidateAllWindows()
			a.ShowFileSavedToast(a.T("toast.sync_path_updated"), chosen)
		})
	}()
}

func (a *App) exportConfigFile() {
	parent := a.panelWindow()
	go func() {
		dst, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
			Parent:      parent,
			Title:       a.T("gen.export_cfg_title"),
			DefaultPath: "pinpix-settings.json",
			Filters:     []mygo.FileFilter{{Name: "JSON", Extensions: []string{"json"}}},
		})
		if err != nil || strings.TrimSpace(dst) == "" {
			return
		}
		if err := SaveSettings(dst, a.settings); err != nil {
			a.ShowToast(err.Error())
			return
		}
		a.ShowFileSavedToast(a.T("toast.config_exported"), dst)
	}()
}

func (a *App) importConfigFile() {
	parent := a.panelWindow()
	go func() {
		paths, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
			Parent:  parent,
			Title:   a.T("gen.import_cfg_title"),
			Filters: []mygo.FileFilter{{Name: "JSON", Extensions: []string{"json"}}},
		})
		if err != nil || len(paths) == 0 || strings.TrimSpace(paths[0]) == "" {
			return
		}
		if _, err := os.Stat(paths[0]); err != nil {
			return
		}
		loaded := LoadSettings(paths[0])
		mygo.RunOnMain(func() {
			a.settings = loaded
			a.recomputeTheme()
			a.saveSettings()
			a.registerHotkeys()
			a.rebuildTrayMenu()
			a.invalidateAllWindows()
			a.ShowToast(a.T("toast.config_imported"))
		})
	}()
}
