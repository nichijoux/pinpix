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
)

// OpenOCRWindow runs local offline WinRT OCR and opens a clean editable result sheet.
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
			Title:     a.T("ocr.win_title"),
			Width:     620,
			Height:    420,
			MinWidth:  520,
			MinHeight: 360,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
							ui.Icon(c, icons.OCR).Size(17, 17).TextColor(tk.Accent)
							ui.Text(c, a.T("ocr.heading")).FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						ui.Text(c, a.T("ocr.privacy_badge")).FontSize(11.5).TextColor(tk.TextMuted)
					})

					ui.Row(c).Grow(1).Gap(14).WidthPercent(100).Children(func() {
						// Left original preview
						ui.Box(c).Width(210).HeightPercent(100).Radius(tk.RadiusMD).Background(tk.Surface).
							Border(1, tk.Border).Clip().
							Draw(func(p *ui.Painter, r ui.Rect) {
								if thumb != nil {
									p.Image(thumb, r, ui.Contain)
								}
							})

						// Right editable recognized text
						ui.Column(c).Grow(1).HeightPercent(100).Gap(8).Children(func() {
							if loading {
								ui.Column(c).Grow(1).WidthPercent(100).Justify(ui.Center).AlignItems(ui.Center).Gap(8).
									Background(tk.Surface).Border(1, tk.Border).Radius(tk.RadiusMD).
									Children(func() {
										ui.Spinner(c)
										ui.Text(c, a.T("ocr.recognizing")).FontSize(12.5).TextColor(tk.TextMuted)
									})
							} else if errMsg != "" {
								ui.Column(c).Grow(1).WidthPercent(100).Padding(16).Background(tk.DangerSoft).Radius(tk.RadiusMD).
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
							if secondaryBtn(c, tk, icons.Translate, a.T("ov.ai_translate"), false).Clicked() {
								a.OpenAIWindow(img, ai.TaskTranslate)
							}
							if secondaryBtn(c, tk, icons.Pin, a.T("ocr.pin_as_text"), text == "").Clicked() {
								a.OpenTextPin(text)
							}
						})
						if primaryBtn(c, tk, icons.Copy, a.T("ocr.copy_all"), text == "").Clicked() {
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

// OpenAIWindow runs one of PixPin's 4 AI Vision workflows (Translate, Document->Word, Table->Excel, Formula->LaTeX).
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
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				a.settings.EnsureAIProfiles()
				profLabels, profByLabel, activeProfLabel := buildAIProfileOptions(a.settings.AIProfiles, a.settings.ActiveAIProfileID)

				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
							ui.Icon(c, icons.Sparkles).Size(17, 17).TextColor(tk.Accent)
							ui.Text(c, titleMap[task]).FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
							if len(profLabels) > 0 {
								if ui.Select(c, &activeProfLabel, profLabels).Width(150).Changed() {
									if id, ok := profByLabel[activeProfLabel]; ok {
										a.settings.ActiveAIProfileID = id
										a.settings.EnsureAIProfiles()
										a.saveSettings()
										runNow()
									}
								}
							}
							if task == ai.TaskTranslate {
								if ui.Select(c, &targetLang, ai.SupportedLanguages).Width(120).Changed() {
									a.settings.TargetLang = targetLang
									a.saveSettings()
									runNow()
								}
							}
						})
					})

					if loading {
						ui.Column(c).Grow(1).WidthPercent(100).Justify(ui.Center).AlignItems(ui.Center).Gap(8).
							Background(tk.Surface).Border(1, tk.Border).Radius(tk.RadiusMD).
							Children(func() {
								ui.Spinner(c)
								ui.Text(c, a.T("ai.analyzing")).FontSize(12.5).TextColor(tk.TextMuted)
							})
					} else if errMsg != "" {
						ui.Column(c).Grow(1).WidthPercent(100).Padding(16).Gap(12).
							Background(tk.DangerSoft).Radius(tk.RadiusMD).
							Children(func() {
								ui.Text(c, errMsg).FontSize(12.5).TextColor(tk.Danger)
								ui.Row(c).Gap(8).Children(func() {
									if secondaryBtn(c, tk, nil, a.T("ai.goto_settings"), false).Clicked() {
										a.ShowPanel(tabAI)
									}
									if secondaryBtn(c, tk, icons.Rotate, a.T("ai.retry"), false).Clicked() {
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
								if secondaryBtn(c, tk, icons.Document, a.T("ai.export_docx"), false).Clicked() {
									saveBytesDialog(a, "PinPix_Doc.docx", "Word", "docx", func() ([]byte, error) {
										return export.EncodeDOCX("PinPix Document", result)
									})
								}
								if secondaryBtn(c, tk, icons.Save, a.T("ai.export_md"), false).Clicked() {
									saveBytesDialog(a, "PinPix_Doc.md", "Markdown", "md", func() ([]byte, error) {
										return []byte(result), nil
									})
								}
							}
							if task == ai.TaskTable && result != "" {
								if secondaryBtn(c, tk, icons.Table, a.T("ai.export_xlsx"), false).Clicked() {
									saveBytesDialog(a, "PinPix_Table.xlsx", "Excel", "xlsx", func() ([]byte, error) {
										return export.EncodeXLSX("Table", export.ParseTableText(result))
									})
								}
								if secondaryBtn(c, tk, icons.Save, a.T("ai.export_csv"), false).Clicked() {
									saveBytesDialog(a, "PinPix_Table.csv", "CSV", "csv", func() ([]byte, error) {
										return export.EncodeCSV(export.ParseTableText(result))
									})
								}
							}
						})
						ui.Row(c).Gap(8).Children(func() {
							if secondaryBtn(c, tk, icons.Rotate, a.T("ai.rerun"), loading).Clicked() {
								runNow()
							}
							if primaryBtn(c, tk, icons.Copy, a.T("ai.copy_result"), result == "").Clicked() {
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

// ShowBarcodeWindow displays decoded QR/Code128/EAN/UPC results AND includes a live QR Generator.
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
			Title:     "PinPix · 二维码与工业条码",
			Width:     460,
			Height:    420,
			MinWidth:  420,
			MinHeight: 380,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
							ui.Icon(c, icons.QRCode).Size(17, 17).TextColor(tk.Accent)
							ui.Text(c, "二维码 / 条码工具").FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						ui.Segmented(c, &tab, "识别结果", "生成二维码")
					})

					if tab == 0 {
						ui.Column(c).Grow(1).WidthPercent(100).Gap(10).Children(func() {
							if res.Format != "" {
								ui.Textf(c, "格式：%s", res.Format).FontSize(12).FontWeight(600).TextColor(tk.Accent)
							}
							ui.TextArea(c, &decoded).Grow(1).WidthPercent(100)
							ui.Row(c).Justify(ui.End).Gap(8).WidthPercent(100).Children(func() {
								if ui.Button(c, "贴为文本").Disabled(decoded == "").Clicked() {
									a.OpenTextPin(decoded)
								}
								if ui.PrimaryButton(c, "复制内容").Disabled(decoded == "").Clicked() {
									mygo.Clipboard.WriteText(decoded)
									a.ShowToast("已复制扫码结果")
								}
							})
						})
					} else {
						ui.Column(c).Grow(1).WidthPercent(100).Gap(12).AlignItems(ui.Center).Children(func() {
							if ui.TextInput(c, &genInput).WidthPercent(100).Changed() {
								regen()
							}
							ui.Box(c).Size(200, 200).Radius(tk.RadiusMD).Background(ui.Hex("#FFFFFF")).
								Border(1, tk.Border).Padding(8).
								Draw(func(p *ui.Painter, r ui.Rect) {
									if qrBmp != nil {
										p.Image(qrBmp, r, ui.Contain)
									}
								})
							ui.Row(c).Gap(8).Children(func() {
								if ui.Button(c, "贴到屏幕").Disabled(qrImg == nil).Clicked() {
									a.OpenImagePin(qrImg, 200, 140)
								}
								if ui.PrimaryButton(c, "复制二维码").Disabled(qrImg == nil).Clicked() {
									a.CopyImageToClipboard(qrImg, "二维码")
								}
							})
						})
					}
				})
			}),
		})
	})
}

// OpenExportPreview opens PixPin's real-time Export Preview dialog comparing format,
// quality, rounded corners, shadow, and exact encoded file size before saving.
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

	recalc := func() {
		style := canvas.ExportStyle{
			CornerRadius: int(radius + 0.5),
			ShadowSize:   int(shadow + 0.5),
			Watermark:    wm,
		}
		rendered := canvas.RenderFinal(base, anns, style)
		previewBmp = ui.NewBitmap(makeThumbnail(rendered, 460, 280))
		if r, err := export.EncodeImage(base, anns, style, fmts[fmtIdx], int(quality+0.5)); err == nil {
			lastRes = r
		}
	}
	recalc()

	mygo.RunOnMain(func() {
		var win *mygo.Window
		win = mygo.NewWindow(mygo.WindowOptions{
			Title:     "PinPix · 导出预览",
			Width:     640,
			Height:    480,
			MinWidth:  560,
			MinHeight: 420,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())
				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Text(c, "导出预览与体积对比").FontSize(15).FontWeight(600).TextColor(tk.Text)
						ui.Row(c).PaddingX(10).Height(26).AlignItems(ui.Center).Radius(13).Background(tk.AccentSoft).
							Children(func() {
								ui.Textf(c, "%d×%d  ·  %s", lastRes.Width, lastRes.Height, lastRes.SizeStr).
									FontSize(12).FontWeight(600).TextColor(tk.Accent)
							})
					})

					ui.Box(c).Grow(1).WidthPercent(100).Radius(tk.RadiusLG).Background(tk.Surface).
						Border(1, tk.Border).Clip().
						Draw(func(p *ui.Painter, r ui.Rect) {
							if previewBmp != nil {
								p.Image(previewBmp, r, ui.Contain)
							}
						})

					ui.Column(c).Gap(8).Padding(14).Radius(tk.RadiusMD).Background(tk.Surface).Border(1, tk.Border).
						WidthPercent(100).
						Children(func() {
							ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
								ui.Text(c, "格式").FontSize(12.5).TextColor(tk.TextSecondary)
								if ui.Segmented(c, &fmtIdx, "PNG", "JPEG", "WebP", "PDF").Changed() {
									recalc()
								}
							})
							if fmtIdx == 1 || fmtIdx == 3 {
								ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
									ui.Textf(c, "画质 (%d%%)", int(quality+0.5)).FontSize(12.5).TextColor(tk.TextSecondary)
									if ui.Slider(c, &quality, 30, 100).Width(240).Changed() {
										recalc()
									}
								})
							}
							ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
								ui.Textf(c, "圆角 (%d px)", int(radius+0.5)).FontSize(12.5).TextColor(tk.TextSecondary)
								if ui.Slider(c, &radius, 0, 28).Width(240).Changed() {
									recalc()
								}
							})
							ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
								ui.Textf(c, "阴影 (%d px)", int(shadow+0.5)).FontSize(12.5).TextColor(tk.TextSecondary)
								if ui.Slider(c, &shadow, 0, 36).Width(240).Changed() {
									recalc()
								}
							})
						})

					ui.Row(c).Justify(ui.End).Gap(8).WidthPercent(100).Children(func() {
						if secondaryBtn(c, tk, icons.Copy, "复制图片", false).Clicked() {
							style := canvas.ExportStyle{CornerRadius: int(radius + 0.5), ShadowSize: int(shadow + 0.5), Watermark: wm}
							a.CopyImageToClipboard(canvas.RenderFinal(base, anns, style), "导出图片")
						}
						if primaryBtn(c, tk, icons.Save, "保存文件", false).Clicked() {
							ext := string(fmts[fmtIdx])
							data := lastRes.Data
							sizeStr := lastRes.SizeStr
							go func() {
								defName := fmt.Sprintf("PinPix_%s.%s", time.Now().Format("20060102_150405"), ext)
								defPath := defName
								if a.settings.SaveDir != "" {
									_ = os.MkdirAll(a.settings.SaveDir, 0o755)
									defPath = filepath.Join(a.settings.SaveDir, defName)
								}
								chosen, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
									Title:       "保存导出文件",
									DefaultPath: defPath,
									Filters:     []mygo.FileFilter{{Name: strings.ToUpper(ext), Extensions: []string{ext}}},
								})
								if err == nil && chosen != "" {
									if err := os.WriteFile(chosen, data, 0o644); err == nil {
										a.ShowToast("已保存 " + filepath.Base(chosen) + " (" + sizeStr + ")")
										mygo.RunOnMain(func() { win.Close() })
									} else {
										slog.Error("cannot save export preview", "path", chosen, "error", err)
										a.ShowToast("保存失败: " + err.Error())
									}
								}
							}()
						}
					})
				})
			}),
		})
	})
}

func saveBytesDialog(a *App, defaultName, filterName, ext string, build func() ([]byte, error)) {
	go func() {
		data, err := build()
		if err != nil {
			slog.Error("cannot generate export document", "format", ext, "error", err)
			a.ShowToast("生成失败: " + err.Error())
			return
		}
		defPath := defaultName
		if a.settings.SaveDir != "" {
			_ = os.MkdirAll(a.settings.SaveDir, 0o755)
			defPath = filepath.Join(a.settings.SaveDir, defaultName)
		}
		p, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
			Title:       "保存 " + filterName,
			DefaultPath: defPath,
			Filters:     []mygo.FileFilter{{Name: filterName, Extensions: []string{ext}}},
		})
		if err != nil || p == "" {
			return
		}
		if err := os.WriteFile(p, data, 0o644); err != nil {
			slog.Error("cannot save export document", "path", p, "error", err)
			a.ShowToast("保存失败: " + err.Error())
			return
		}
		a.ShowToast("已导出 " + filepath.Base(p))
	}()
}
