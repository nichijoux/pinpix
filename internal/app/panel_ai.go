package app

import (
	"fmt"
	"strings"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
	"pinpix/internal/icons"
	"pinpix/internal/ocr"
	"pinpix/internal/theme"
)

// renderAITab renders the OCR & AI view standalone for headless unit tests.
func (a *App) renderAITab(c *ui.Context, tk theme.Tokens) {
	c.SetTheme(tk.MyGoTheme())
	ui.Column(c).
		WidthPercent(100).
		Padding(16).
		Gap(16).
		Background(tk.Bg).
		Children(func() {
			a.renderAIView(c, tk)
		})
}

func (a *App) renderAIView(c *ui.Context, tk theme.Tokens) {
	a.settings.EnsureAIProfiles()

	uiViewHeader(c, tk, a.T("nav.ai"), nil)

	// 1. Local Offline OCR
	a.mu.Lock()
	ocrDir := a.ocrDataDir
	downloading := a.ocrDownloading
	dlPct := a.ocrDownloadPct
	dlMsg := a.ocrDownloadMsg
	dlErr := a.ocrDownloadErr
	a.mu.Unlock()
	installed := ocr.Installed(ocrDir)
	curEngine := ocr.NormalizeEngine(a.settings.OCREngine)

	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("ai.section_ocr"), nil)
		uiCard(c, tk, func() {
			uiSettingRow(c, tk, a.T("ai.ocr_engine"), "", false, func() {
				sel := 0
				if curEngine == ocr.EnginePPOCRv6 {
					sel = 1
				}
				uiSegmented(c, tk, "ai-ocr-eng", sel, []string{
					a.T("ai.ocr_system"),
					a.T("ai.ocr_ppocr"),
				}, func(idx int) {
					if idx == 0 {
						a.settings.OCREngine = string(ocr.EngineSystem)
						a.saveSettings()
						return
					}
					if installed {
						a.settings.OCREngine = string(ocr.EnginePPOCRv6)
						a.saveSettings()
					} else {
						a.StartPPOCRDownload()
					}
				})
			})

			// PP-OCRv6 model row
			ui.Column(c).WidthPercent(100).Padding(14, 18).Gap(8).Children(func() {
				statusSub := a.T("ai.ppocr_not_ready")
				statusCol := tk.TextMuted
				if downloading {
					statusSub = dlMsg
					statusCol = tk.TextSecondary
				} else if dlErr != "" {
					statusSub = dlErr
					statusCol = tk.Danger
				} else if installed {
					statusSub = a.T("ai.ppocr_ready_sub", formatByteSize(ocr.DiskUsageBytes(ocrDir)))
					statusCol = tk.Success
				}

				ui.Row(c).WidthPercent(100).AlignItems(ui.Center).Justify(ui.SpaceBetween).Gap(12).Children(func() {
					ui.Column(c).Grow(1).Shrink(1).Gap(2).Children(func() {
						ui.Text(c, a.T("ai.ppocr_title")).SingleLine().FontSize(13.5).FontWeight(500).TextColor(tk.Text)
						ui.Text(c, statusSub).SingleLine().Ellipsis("…").FontSize(11.5).TextColor(statusCol)
					})
					if downloading {
						if uiSecondaryBtn(c, tk, icons.Close, a.T("ai.cancel"), false) {
							a.CancelPPOCRDownload()
						}
					} else if installed {
						if uiDangerBtn(c, tk, icons.Trash, a.T("ai.remove_model"), false) {
							a.UninstallPPOCR()
						}
					} else {
						if uiPrimaryBtn(c, tk, icons.Download, a.T("ai.download_engine"), false) {
							a.StartPPOCRDownload()
						}
					}
				})

				if downloading {
					uiProgressBar(c, tk, dlPct)
				}
			})

			uiSettingRow(c, tk, a.T("ai.redact_keywords"), "", false, func() {
				if uiTextInput(c, tk, &a.settings.RedactKeywords, uiControlWidth, a.T("ai.redact_ph"), false, false) {
					a.saveSettings()
				}
			})
		})
	})

	// 2. AI Vision Multi-Profile
	activeProfile := a.settings.ActiveAIProfile()
	profLabels, profByLabel, activeLabel := buildAIProfileOptions(a.settings.AIProfiles, a.settings.ActiveAIProfileID)
	modelState := a.aiModelList(*activeProfile)

	ui.Column(c).WidthPercent(100).Gap(8).Children(func() {
		uiSectionHeader(c, tk, a.T("ai.section_vision"), nil)
		uiCard(c, tk, func() {
			uiSettingRow(c, tk, a.T("ai.active_profile"), a.T("ai.profile_count", len(a.settings.AIProfiles)), false, func() {
				chosen := activeLabel
				if uiSelect(c, tk, &chosen, profLabels, 180, "", false) {
					if id, ok := profByLabel[chosen]; ok && id != a.settings.ActiveAIProfileID {
						a.settings.ActiveAIProfileID = id
						a.settings.EnsureAIProfiles()
						a.saveSettings()
					}
				}
				if uiSecondaryBtn(c, tk, icons.Plus, a.T("ai.add_profile"), false) {
					name := a.T("ai.new_profile_name", len(a.settings.AIProfiles)+1)
					a.settings.AddAIProfile(name)
					a.saveSettings()
					a.ShowToast(a.T("toast.ai_profile_added"))
				}
				if len(a.settings.AIProfiles) > 1 {
					if uiDangerBtn(c, tk, icons.Trash, a.T("ai.delete_profile"), false) {
						if a.settings.DeleteAIProfile(activeProfile.ID) {
							a.saveSettings()
							a.ShowToast(a.T("toast.ai_profile_deleted"))
						}
					}
				}
			})

			// Refresh active profile after potential add/delete above
			activeProfile = a.settings.ActiveAIProfile()
			modelState = a.aiModelList(*activeProfile)

			uiSettingRow(c, tk, a.T("ai.profile_name"), "", false, func() {
				if uiTextInput(c, tk, &activeProfile.Name, uiControlWidth, "OpenAI GPT-4o", false, false) {
					a.settings.EnsureAIProfiles()
					a.saveSettings()
				}
			})

			uiSettingRow(c, tk, a.T("ai.base_url"), "", false, func() {
				if uiTextInput(c, tk, &activeProfile.BaseURL, uiControlWidth, "https://api.openai.com/v1", true, false) {
					a.settings.EnsureAIProfiles()
					a.saveSettings()
				}
			})

			uiSettingRow(c, tk, a.T("ai.api_key"), "", false, func() {
				if uiTextInput(c, tk, &activeProfile.APIKey, uiControlWidth, "sk-…", true, true) {
					a.settings.EnsureAIProfiles()
					a.saveSettings()
				}
			})

			uiSettingRow(c, tk, a.T("ai.model_name"), "", false, func() {
				if uiTextInput(c, tk, &activeProfile.Model, uiControlWidth, a.T("ai.model_input"), true, false) {
					a.settings.EnsureAIProfiles()
					a.saveSettings()
				}
			})

			// Remote model list fetcher + selector
			remoteMeta := ""
			remoteCol := tk.TextMuted
			if modelState.loading {
				remoteMeta = a.T("ai.models_loading")
				remoteCol = tk.TextSecondary
			} else if modelState.err != "" {
				remoteMeta = a.T("ai.models_error", modelState.err)
				remoteCol = tk.Danger
			} else if modelState.fetched {
				if len(modelState.models) == 0 {
					remoteMeta = a.T("ai.models_empty")
				} else {
					remoteMeta = a.T("ai.models_count", len(modelState.models))
					remoteCol = tk.Success
				}
			}

			ui.Row(c).
				WidthPercent(100).
				Padding(14, 18).
				Gap(16).
				AlignItems(ui.Center).
				Justify(ui.SpaceBetween).
				Children(func() {
					ui.Column(c).Grow(1).Shrink(1).Gap(2).Children(func() {
						ui.Text(c, a.T("ai.remote_models")).SingleLine().FontSize(13.5).FontWeight(500).TextColor(tk.Text)
						if remoteMeta != "" {
							ui.Text(c, remoteMeta).FontSize(11.5).TextColor(remoteCol)
						}
					})
					ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
						if len(modelState.models) > 0 {
							selectedRemote := ""
							for _, m := range modelState.models {
								if m == activeProfile.Model {
									selectedRemote = m
									break
								}
							}
							if uiSelect(c, tk, &selectedRemote, modelState.models, 180, a.T("ai.choose_model"), true) && selectedRemote != "" {
								activeProfile.Model = selectedRemote
								a.settings.EnsureAIProfiles()
								a.saveSettings()
							}
						}
						fetchLabel := a.T("ai.fetch_models")
						if modelState.loading {
							fetchLabel = a.T("ai.models_loading")
						}
						if uiSecondaryBtn(c, tk, icons.Globe, fetchLabel, modelState.loading) {
							a.fetchAIModels(*activeProfile)
						}
					})
				})

			uiSettingRow(c, tk, a.T("ai.target_lang"), "", false, func() {
				if uiTextInput(c, tk, &a.settings.TargetLang, uiControlWidth, "简体中文", false, false) {
					a.saveSettings()
				}
			})
		})
	})
}

// buildAIProfileOptions returns unique dropdown labels, label->ID map, and active label.
func buildAIProfileOptions(profiles []ai.Profile, activeID string) (labels []string, idByLabel map[string]string, selected string) {
	idByLabel = make(map[string]string, len(profiles))
	seen := make(map[string]int, len(profiles))
	for i, prof := range profiles {
		base := strings.TrimSpace(prof.Name)
		if base == "" {
			base = fmt.Sprintf("AI %d", i+1)
		}
		seen[base]++
		lbl := base
		if seen[base] > 1 {
			lbl = fmt.Sprintf("%s (%d)", base, seen[base])
		}
		labels = append(labels, lbl)
		idByLabel[lbl] = prof.ID
		if prof.ID == activeID {
			selected = lbl
		}
	}
	if selected == "" && len(labels) > 0 {
		selected = labels[0]
	}
	return labels, idByLabel, selected
}
