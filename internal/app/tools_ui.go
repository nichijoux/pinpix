package app

import (
	"context"
	"fmt"
	"image"
	"log/slog"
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
	"pinpix/internal/icons"
	"pinpix/internal/logging"
	"pinpix/internal/theme"
)

// OpenOCRWindow runs local offline OCR and opens an editable result window.
func (a *App) OpenOCRWindow(img *image.RGBA) {
	if img == nil {
		return
	}
	loading := true
	text := ""
	errMsg := ""
	thumb := ui.NewBitmap(makeThumbnail(img, 360, 260))

	mygo.RunOnMain(func() {
		var win *mygo.Window
		win = mygo.NewWindow(mygo.WindowOptions{
			Title:     "PinPix · " + a.T("ocr.win_title"),
			Width:     620,
			Height:    420,
			MinWidth:  520,
			MinHeight: 360,
			Vibrancy:  mygo.VibrancyMica,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(9).AlignItems(ui.Center).Children(func() {
							uiIconWell(c, tk, icons.OCR, 28, 14, false)
							ui.Text(c, a.T("ocr.heading")).SingleLine().FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						uiBadgePill(c, tk.SurfaceSubtle, tk.TextSecondary, a.T("ocr.privacy_badge"), false)
					})

					ui.Row(c).Grow(1).Gap(14).WidthPercent(100).Children(func() {
						// Left original preview
						prev := ui.Box(c).Width(210).HeightPercent(100).Clip()
						uiStageCard(prev, tk).
							Draw(func(p *ui.Painter, r ui.Rect) {
								if thumb != nil {
									p.Image(thumb, r, ui.Contain)
								}
							})

						// Right editable recognized text
						ui.Column(c).Grow(1).HeightPercent(100).Gap(8).Children(func() {
							if loading {
								card := ui.Column(c).Grow(1).WidthPercent(100).Justify(ui.Center).AlignItems(ui.Center).Gap(8)
								uiStageCard(card, tk).
									Children(func() {
										ui.Spinner(c)
										ui.Text(c, a.T("ocr.recognizing")).FontSize(12.5).TextColor(tk.TextMuted)
									})
							} else if errMsg != "" {
								ui.Column(c).Grow(1).WidthPercent(100).Padding(16).Background(tk.DangerSoft).
									Border(1, tk.Danger.Alpha(0.28)).Radius(tk.RadiusLG).
									Children(func() {
										ui.Text(c, errMsg).FontSize(12.5).TextColor(tk.Danger)
									})
							} else {
								ui.TextArea(c, &text).Grow(1).WidthPercent(100)
							}
						})
					})

					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(8).Children(func() {
							if uiSecondaryBtn(c, tk, icons.Translate, a.T("ov.ai_translate"), false) {
								a.OpenAIWindow(img, ai.TaskTranslate)
							}
							if uiSecondaryBtn(c, tk, icons.Pin, a.T("ocr.pin_as_text"), text == "") {
								a.OpenTextPin(text)
							}
						})
						if uiPrimaryBtn(c, tk, icons.Copy, a.T("ocr.copy_all"), text == "") {
							mygo.Clipboard.WriteText(text)
							a.ShowToast(a.T("toast.copied_text"))
						}
					})
				})
			}),
		})

		go func() {
			res, err := a.RecognizeImage(img)
			mygo.RunOnMain(func() {
				loading = false
				if err != nil {
					errMsg = err.Error()
				} else if strings.TrimSpace(res.Text) == "" {
					errMsg = a.T("ocr.no_text")
				} else {
					text = res.Text
				}
				if win != nil && !win.IsDestroyed() {
					win.Invalidate()
				}
			})
		}()
	})
}

// OpenAIWindow runs one of PinPix's 4 AI Vision workflows (Translate, Document, Table, Formula).
func (a *App) OpenAIWindow(img *image.RGBA, task ai.Task) {
	if img == nil {
		return
	}
	targetLang := a.settings.TargetLang
	if targetLang == "" {
		targetLang = "简体中文"
	}
	loading := true
	result := ""
	errMsg := ""

	titleMap := map[ai.Task]string{
		ai.TaskTranslate: a.T("ai.win_translate"),
		ai.TaskDocument:  a.T("ai.win_document"),
		ai.TaskTable:     a.T("ai.win_table"),
		ai.TaskFormula:   a.T("ai.win_formula"),
	}

	mygo.RunOnMain(func() {
		var win *mygo.Window
		runNow := func() {
			loading = true
			errMsg = ""
			if win != nil && !win.IsDestroyed() {
				win.Invalidate()
			}
			cfg := a.settings.ActiveAIConfig()
			lang := targetLang
			go func() {
				ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
				defer cancel()
				out, err := ai.RunVisionTask(ctx, cfg, img, task, lang)
				if err != nil {
					slog.Warn("AI vision request failed", "task", task, "error", logging.RemoteError(err))
				}
				mygo.RunOnMain(func() {
					loading = false
					if err != nil {
						errMsg = err.Error()
					} else {
						result = out
					}
					if win != nil && !win.IsDestroyed() {
						win.Invalidate()
					}
				})
			}()
		}

		win = mygo.NewWindow(mygo.WindowOptions{
			Title:     "PinPix · " + titleMap[task],
			Width:     660,
			Height:    460,
			MinWidth:  540,
			MinHeight: 380,
			Vibrancy:  mygo.VibrancyMica,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				a.settings.EnsureAIProfiles()
				profLabels, profByLabel, activeProfLabel := buildAIProfileOptions(a.settings.AIProfiles, a.settings.ActiveAIProfileID)

				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(9).AlignItems(ui.Center).Children(func() {
							uiIconWell(c, tk, icons.Sparkles, 28, 14, false)
							ui.Text(c, titleMap[task]).SingleLine().FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
							if len(profLabels) > 0 {
								if uiSelect(c, tk, &activeProfLabel, profLabels, 150, "", false) {
									if id, ok := profByLabel[activeProfLabel]; ok {
										a.settings.ActiveAIProfileID = id
										a.settings.EnsureAIProfiles()
										a.saveSettings()
										runNow()
									}
								}
							}
							if task == ai.TaskTranslate {
								if uiSelect(c, tk, &targetLang, ai.SupportedLanguages, 120, "", false) {
									a.settings.TargetLang = targetLang
									a.saveSettings()
									runNow()
								}
							}
						})
					})

					if loading {
						card := ui.Column(c).Grow(1).WidthPercent(100).Justify(ui.Center).AlignItems(ui.Center).Gap(8)
						uiStageCard(card, tk).
							Children(func() {
								ui.Spinner(c)
								ui.Text(c, a.T("ai.analyzing")).FontSize(12.5).TextColor(tk.TextMuted)
							})
					} else if errMsg != "" {
						ui.Column(c).Grow(1).WidthPercent(100).Padding(16).Gap(12).
							Background(tk.DangerSoft).Border(1, tk.Danger.Alpha(0.28)).Radius(tk.RadiusLG).
							Children(func() {
								ui.Text(c, errMsg).FontSize(12.5).TextColor(tk.Danger)
								ui.Row(c).Gap(8).Children(func() {
									if uiSecondaryBtn(c, tk, nil, a.T("ai.goto_settings"), false) {
										a.ShowPanel(tabAI)
									}
									if uiSecondaryBtn(c, tk, icons.Rotate, a.T("ai.retry"), false) {
										runNow()
									}
								})
							})
					} else {
						ui.TextArea(c, &result).Grow(1).WidthPercent(100)
					}

					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(8).Children(func() {
							if task == ai.TaskDocument && result != "" {
								if uiSecondaryBtn(c, tk, icons.Document, a.T("ai.export_docx"), false) {
									saveBytesDialog(a, "PinPix_Doc.docx", "Word", "docx", func() ([]byte, error) {
										return export.EncodeDOCX("PinPix Document", result)
									})
								}
								if uiSecondaryBtn(c, tk, icons.Save, a.T("ai.export_md"), false) {
									saveBytesDialog(a, "PinPix_Doc.md", "Markdown", "md", func() ([]byte, error) {
										return []byte(result), nil
									})
								}
							}
							if task == ai.TaskTable && result != "" {
								if uiSecondaryBtn(c, tk, icons.Table, a.T("ai.export_xlsx"), false) {
									saveBytesDialog(a, "PinPix_Table.xlsx", "Excel", "xlsx", func() ([]byte, error) {
										return export.EncodeXLSX("Table", export.ParseTableText(result))
									})
								}
								if uiSecondaryBtn(c, tk, icons.Save, a.T("ai.export_csv"), false) {
									saveBytesDialog(a, "PinPix_Table.csv", "CSV", "csv", func() ([]byte, error) {
										return export.EncodeCSV(export.ParseTableText(result))
									})
								}
							}
						})
						ui.Row(c).Gap(8).Children(func() {
							if uiSecondaryBtn(c, tk, icons.Rotate, a.T("ai.rerun"), loading) {
								runNow()
							}
							if uiPrimaryBtn(c, tk, icons.Copy, a.T("ai.copy_result"), result == "") {
								mygo.Clipboard.WriteText(result)
								a.ShowToast(a.T("toast.copied"))
							}
						})
					})
				})
			}),
		})
		runNow()
	})
}

// ScanImageBarcode decodes an original image off the UI thread and shows the result.
func (a *App) ScanImageBarcode(img *image.RGBA) {
	if img == nil || img.Bounds().Empty() {
		return
	}
	a.ShowToast(a.T("barcode.scanning"))
	go func() {
		res, err := barcode.Decode(img)
		mygo.RunOnMain(func() {
			if err != nil {
				a.ShowToast(a.T("barcode.not_found"))
				return
			}
			a.ShowBarcodeWindow(res, false)
		})
	}()
}

// ShowBarcodeWindow displays decoded QR/Code128/EAN/UPC results and a QR generator.
func (a *App) ShowBarcodeWindow(res barcode.Result, startGen bool) {
	tab := 0
	if startGen || res.Text == "" {
		tab = 1
	}
	decoded := res.Text
	genInput := res.Text
	if genInput == "" {
		genInput = "https://pinpix.local"
	}
	var qrImg *image.RGBA
	var qrBmp *ui.Bitmap
	regen := func() {
		if img, err := barcode.GenerateQR(genInput, 220); err == nil {
			qrImg = img
			qrBmp = ui.NewBitmap(img)
		}
	}
	regen()

	mygo.RunOnMain(func() {
		mygo.NewWindow(mygo.WindowOptions{
			Title:     "PinPix · " + a.T("barcode.win_title"),
			Width:     460,
			Height:    420,
			MinWidth:  420,
			MinHeight: 380,
			Vibrancy:  mygo.VibrancyMica,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(9).AlignItems(ui.Center).Children(func() {
							uiIconWell(c, tk, icons.QRCode, 28, 14, false)
							ui.Text(c, a.T("barcode.heading")).SingleLine().FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						uiSegmented(c, tk, "barcode-tab", tab, []string{
							a.T("barcode.results"),
							a.T("barcode.generate"),
						}, func(idx int) {
							tab = idx
						})
					})

					if tab == 0 {
						ui.Column(c).Grow(1).WidthPercent(100).Gap(10).Children(func() {
							if res.Format != "" {
								uiBadgePill(c, tk.AccentSoft, tk.Accent, a.T("barcode.format", res.Format), true)
							}
							ui.TextArea(c, &decoded).Grow(1).WidthPercent(100)
							ui.Row(c).Justify(ui.End).Gap(8).WidthPercent(100).Children(func() {
								if uiSecondaryBtn(c, tk, icons.Pin, a.T("barcode.pin_text"), decoded == "") {
									a.OpenTextPin(decoded)
								}
								if uiPrimaryBtn(c, tk, icons.Copy, a.T("barcode.copy_content"), decoded == "") {
									mygo.Clipboard.WriteText(decoded)
									a.ShowToast(a.T("toast.copied_text"))
								}
							})
						})
					} else {
						ui.Column(c).Grow(1).WidthPercent(100).Gap(12).AlignItems(ui.Center).Children(func() {
							if uiTextInput(c, tk, &genInput, 420, "https://…", true, false) {
								regen()
							}
							ui.Box(c).Size(200, 200).Radius(tk.RadiusLG).Background(ui.Hex("#FFFFFF")).
								Border(1, tk.Border).Shadow(0, 2, 10, 0, tk.CardShadow).Padding(8).
								Draw(func(p *ui.Painter, r ui.Rect) {
									if qrBmp != nil {
										p.Image(qrBmp, r, ui.Contain)
									}
								})
							ui.Row(c).Gap(8).Children(func() {
								if uiSecondaryBtn(c, tk, icons.Pin, a.T("barcode.pin_image"), qrImg == nil) {
									a.OpenImagePin(qrImg, 200, 140)
								}
								if uiPrimaryBtn(c, tk, icons.Copy, a.T("barcode.copy_qrcode"), qrImg == nil) {
									a.CopyImageToClipboard(qrImg, a.T("barcode.qrcode"))
								}
							})
						})
					}
				})
			}),
		})
	})
}

// OpenExportPreview opens PinPix's real-time Export Preview window comparing format,
// quality, corner radius, shadow, and exact encoded file size before saving.
func (a *App) OpenExportPreview(base *image.RGBA, anns []canvas.Annotation) {
	if base == nil {
		return
	}
	fmtIdx := 0 // 0=PNG, 1=JPG, 2=WebP, 3=PDF
	quality := float64(a.settings.JPEGQuality)
	radius := float64(a.settings.CornerRadius)
	shadow := float64(a.settings.ShadowSize)
	wm := a.settings.WatermarkText

	fmts := []export.ImageFormat{export.FmtPNG, export.FmtJPEG, export.FmtWebP, export.FmtPDF}
	var lastRes export.PreviewResult
	var previewBmp *ui.Bitmap
	anns = cloneAnnotations(anns)
	jobs := make(previewQueue, 1)
	var desired previewRequest
	var status string

	recalc := func() {
		style := canvas.ExportStyle{
			CornerRadius: int(radius + 0.5),
			ShadowSize:   int(shadow + 0.5),
			Watermark:    wm,
		}
		req := previewRequest{style: style, format: fmts[fmtIdx], quality: int(quality + 0.5)}
		if req == desired {
			return
		}
		desired = req
		lastRes = export.PreviewResult{}
		status = a.T("export.working")
		jobs.submit(req)
	}
	recalc()

	mygo.RunOnMain(func() {
		var win *mygo.Window
		win = mygo.NewWindow(mygo.WindowOptions{
			Title:     "PinPix · " + a.T("export.win_title"),
			Width:     640,
			Height:    480,
			MinWidth:  560,
			MinHeight: 420,
			Vibrancy:  mygo.VibrancyMica,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(9).AlignItems(ui.Center).Children(func() {
							uiIconWell(c, tk, icons.Save, 28, 14, false)
							ui.Text(c, a.T("export.heading")).SingleLine().FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						uiBadgePill(c, tk.SurfaceSubtle, tk.Text, status, true)
					})

					stage := ui.Box(c).Grow(1).WidthPercent(100).Clip()
					uiStageCard(stage, tk).
						Draw(func(p *ui.Painter, r ui.Rect) {
							if previewBmp != nil {
								p.Image(previewBmp, r, ui.Contain)
							}
						})

					uiCard(c, tk, func() {
						uiSettingRow(c, tk, a.T("export.format"), "", false, func() {
							uiSegmented(c, tk, "exp-fmt", fmtIdx, []string{"PNG", "JPEG", "WebP", "PDF"}, func(idx int) {
								fmtIdx = idx
								recalc()
							})
						})
						if fmtIdx == 1 || fmtIdx == 3 {
							ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Padding(9, 14).Children(func() {
								ui.Textf(c, "%s %d%%", a.T("export.quality"), int(quality+0.5)).
									Font(theme.FontMono).FontSize(12).TextColor(tk.TextSecondary)
								if ui.Slider(c, &quality, 30, 100).Width(240).Changed() {
									recalc()
								}
							})
						}
						ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Padding(9, 14).Children(func() {
							ui.Textf(c, "%s %d px", a.T("export.radius"), int(radius+0.5)).
								Font(theme.FontMono).FontSize(12).TextColor(tk.TextSecondary)
							if ui.Slider(c, &radius, 0, 28).Width(240).Changed() {
								recalc()
							}
						})
						ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Padding(9, 14).Children(func() {
							ui.Textf(c, "%s %d px", a.T("export.shadow"), int(shadow+0.5)).
								Font(theme.FontMono).FontSize(12).TextColor(tk.TextSecondary)
							if ui.Slider(c, &shadow, 0, 36).Width(240).Changed() {
								recalc()
							}
						})
					})

					ui.Row(c).Justify(ui.End).Gap(8).WidthPercent(100).Children(func() {
						if uiSecondaryBtn(c, tk, icons.Copy, a.T("export.copy_image"), false) {
							if lastRes.Format == export.FmtPNG && len(lastRes.Data) > 0 {
								a.CopyPNGToClipboard(lastRes.Data)
							} else {
								a.CopyImageToClipboardOnly(export.RenderImage(base, anns, desired.style))
							}
						}
						if uiPrimaryBtn(c, tk, icons.Save, a.T("export.save_file"), len(lastRes.Data) == 0) {
							ext := string(lastRes.Format)
							data := lastRes.Data
							sizeStr := lastRes.SizeStr
							dir, title := a.settings.SaveDir, a.T("export.save_title")
							go func() {
								defName := fmt.Sprintf("PinPix_%s.%s", time.Now().Format("20060102_150405"), ext)
								defPath := defName
								if dir != "" {
									_ = os.MkdirAll(dir, 0o755)
									defPath = filepath.Join(dir, defName)
								}
								chosen, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
									Title:       title,
									DefaultPath: defPath,
									Filters:     []mygo.FileFilter{{Name: strings.ToUpper(ext), Extensions: []string{ext}}},
								})
								if err == nil && chosen != "" {
									if err := os.WriteFile(chosen, data, 0o644); err == nil {
										a.ShowFileSavedToast(a.T("toast.saved_file", filepath.Base(chosen), sizeStr), chosen)
										mygo.RunOnMain(func() { win.Close() })
									} else {
										slog.Error("cannot save export preview", "path", chosen, "error", err)
										a.ShowToast(a.T("toast.save_failed", err.Error()))
									}
								}
							}()
						}
					})
				})
			}),
		})
		ctx, cancel := context.WithCancel(context.Background())
		win.OnClosed(func() {
			cancel()
			previewBmp = nil
			lastRes = export.PreviewResult{}
		})
		go jobs.run(ctx, base, anns, func(update previewUpdate) {
			mygo.RunOnMain(func() {
				if win.IsDestroyed() || update.request != desired {
					return
				}
				if previewBmp == nil {
					previewBmp = ui.NewBitmap(update.thumbnail)
				} else {
					previewBmp.Update(update.thumbnail)
				}
				lastRes = update.encoded
				if update.err != nil {
					status = a.T("export.error")
					a.ShowToast(a.T("toast.export_failed", update.err.Error()))
				} else {
					status = fmt.Sprintf("%d×%d · %s", lastRes.Width, lastRes.Height, lastRes.SizeStr)
				}
				win.Invalidate()
			})
		})
	})
}

func saveBytesDialog(a *App, defaultName, filterName, ext string, build func() ([]byte, error)) {
	go func() {
		data, err := build()
		if err != nil {
			slog.Error("cannot generate export document", "format", ext, "error", err)
			a.ShowToast(a.T("toast.export_failed", err.Error()))
			return
		}
		defPath := defaultName
		if a.settings.SaveDir != "" {
			_ = os.MkdirAll(a.settings.SaveDir, 0o755)
			defPath = filepath.Join(a.settings.SaveDir, defaultName)
		}
		p, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
			Title:       a.T("export.save_title"),
			DefaultPath: defPath,
			Filters:     []mygo.FileFilter{{Name: filterName, Extensions: []string{ext}}},
		})
		if err != nil || p == "" {
			return
		}
		if err := os.WriteFile(p, data, 0o644); err != nil {
			slog.Error("cannot save export document", "path", p, "error", err)
			a.ShowToast(a.T("toast.save_failed", err.Error()))
			return
		}
		a.ShowFileSavedToast(a.T("toast.exported_file", filepath.Base(p)), p)
	}()
}
