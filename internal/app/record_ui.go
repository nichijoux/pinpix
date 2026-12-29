package app

import (
	"fmt"
	"image"
	"log/slog"
	"math"
	"os"
	"path/filepath"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/record"
	"pinpix/internal/theme"
)

type recordSession struct {
	app        *App
	region     image.Rectangle
	scale      float64
	rec        *record.Recorder
	showInputs bool
	frameWin   *mygo.Window
	barWin     *mygo.Window
}

// StartRecordSession begins recording physRect with a minimal live HUD and post-record trimmer.
func (a *App) StartRecordSession(physRect image.Rectangle, scale float64) {
	if scale <= 0 {
		scale = 1
	}
	a.mu.Lock()
	if a.activeRecord != nil {
		a.mu.Unlock()
		return
	}
	a.mu.Unlock()

	rec, err := record.Start(record.Options{
		Region:     physRect,
		FPS:        a.settings.RecordFPS,
		ShowInputs: a.settings.RecordInputs,
		ShowCursor: true,
	})
	if err != nil {
		slog.Error("cannot start recording", "error", err)
		a.ShowToast(a.T("record.failed", err.Error()))
		return
	}

	rs := &recordSession{
		app:        a,
		region:     physRect,
		scale:      scale,
		rec:        rec,
		showInputs: a.settings.RecordInputs,
	}

	mygo.RunOnMain(func() {
		a.mu.Lock()
		a.activeRecord = rs
		a.mu.Unlock()
		rs.openHUD()
	})

	go func() {
		tk := time.NewTicker(250 * time.Millisecond)
		defer tk.Stop()
		for {
			select {
			case <-rec.Done():
				mygo.RunOnMain(rs.stopAndOpenTrimmer)
				return
			case <-tk.C:
				if rs.barWin != nil && !rs.barWin.IsDestroyed() {
					rs.barWin.Invalidate()
				}
			}
		}
	}()
}

func (rs *recordSession) openHUD() {
	dipX := int(math.Round(float64(rs.region.Min.X) / rs.scale))
	dipY := int(math.Round(float64(rs.region.Min.Y) / rs.scale))
	dipW := max(40, int(math.Round(float64(rs.region.Dx())/rs.scale)))
	dipH := max(40, int(math.Round(float64(rs.region.Dy())/rs.scale)))

	rs.frameWin = mygo.NewWindow(mygo.WindowOptions{
		Title:         "PinPix Record Frame",
		X:             dipX - 2,
		Y:             dipY - 2,
		Width:         dipW + 4,
		Height:        dipH + 4,
		Frameless:     true,
		Transparent:   true,
		AlwaysOnTop:   true,
		SkipTaskbar:   true,
		DisableResize: true,
		DisableShadow: true,
		Hidden:        true,
		Content: ui.View(func(c *ui.Context) {
			tk := rs.app.Tokens()
			c.SetTheme(tk.MyGoTheme())
			c.Root().Background(ui.Transparent)
			w, h := c.Size()
			ui.Box(c).Size(w, h).Border(2, tk.Danger).Radius(4)
		}),
	})
	rs.frameWin.SetIgnoreMouseEvents(true)
	rs.frameWin.SetContentProtection(true)
	rs.frameWin.ShowInactive()

	barW, barH := 332, 42
	barX := max(12, dipX+(dipW-barW)/2)
	barY := dipY - barH - 12
	if barY < 12 {
		barY = dipY + dipH + 12
	}
	rs.barWin = mygo.NewWindow(mygo.WindowOptions{
		Title:         "PinPix Record Bar",
		X:             barX,
		Y:             barY,
		Width:         barW,
		Height:        barH,
		Frameless:     true,
		Transparent:   true,
		AlwaysOnTop:   true,
		SkipTaskbar:   true,
		DisableResize: true,
		DisableShadow: true,
		Hidden:        true,
		Content: ui.View(func(c *ui.Context) {
			tk := rs.app.Tokens()
			c.SetTheme(tk.MyGoTheme())
			c.Root().Background(ui.Transparent)
			paused, frames, elapsed := rs.rec.Status()
			sec := int(elapsed.Seconds())

			ui.Row(c).Size(float32(barW), float32(barH)).PaddingX(12).Gap(10).
				AlignItems(ui.Center).Justify(ui.SpaceBetween).
				Background(tk.ToolbarBg).Border(1, tk.ToolbarBorder).
				InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
				Radius(21).
				Children(func() {
					ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
						dotCol := tk.Danger
						dotAlpha := float32(1.0)
						if paused {
							dotCol = tk.Warning
						} else {
							// Subtle breathing pulse while actively recording
							phase := float64(elapsed.Milliseconds()%1400) / 1400.0
							dotAlpha = float32(0.55 + 0.45*math.Sin(phase*2*math.Pi))
						}
						ui.Box(c).Size(8, 8).Radius(4).Background(dotCol.Alpha(dotAlpha))
						ui.Textf(c, "%02d:%02d", sec/60, sec%60).
							SingleLine().Font(theme.FontMono).FontSize(12.5).FontWeight(600).TextColor(tk.ToolbarText)
						ui.Textf(c, "%d×%d · %df", rs.region.Dx(), rs.region.Dy(), frames).
							SingleLine().Font(theme.FontMono).FontSize(10.5).TextColor(tk.ToolbarTextMuted)
					})
					ui.Row(c).Gap(4).AlignItems(ui.Center).Children(func() {
						pIcon := icons.Pause
						pTip := rs.app.T("record.pause")
						if paused {
							pIcon = icons.Play
							pTip = rs.app.T("record.resume")
						}
						pb := ui.Box(c).Size(28, 28).Radius(tk.RadiusSM).Justify(ui.Center).AlignItems(ui.Center).
							Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(pTip).Tooltip(pTip).
							Transition(theme.MotionColorTransition).
							Children(func() { ui.Icon(c, pIcon).Size(14, 14).TextColor(tk.ToolbarText) })
						if pb.Hovered() {
							pb.Background(tk.ToolbarHover)
						}
						pb.AnimatePose(theme.PressPose(pb.Pressed(), false), theme.MotionTap)
						if pb.Clicked() {
							rs.rec.TogglePause()
						}

						stopBtn := ui.Row(c).Height(28).PaddingX(10).Gap(5).AlignItems(ui.Center).Radius(tk.RadiusSM).
							Background(tk.Danger).InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.22)).
							Cursor(ui.CursorPointer).Role(ui.RoleButton).Label(rs.app.T("record.stop_trim")).
							Transition(theme.MotionColorTransition).
							Children(func() {
								ui.Icon(c, icons.Stop).Size(12, 12).TextColor(ui.Hex("#FFFFFF"))
								ui.Text(c, rs.app.T("ov.done")).SingleLine().FontSize(12).FontWeight(600).TextColor(ui.Hex("#FFFFFF"))
							})
						stopBtn.AnimatePose(theme.PressPose(stopBtn.Pressed(), false), theme.MotionTap)
						if stopBtn.Clicked() {
							rs.stopAndOpenTrimmer()
						}
					})
				})
		}),
	})
	rs.barWin.SetContentProtection(true)
	rs.barWin.ShowInactive()
}

func (rs *recordSession) stopAndOpenTrimmer() {
	// The stop button and automatic completion may be delivered together.
	rs.app.mu.Lock()
	if rs.app.activeRecord != rs {
		rs.app.mu.Unlock()
		return
	}
	rs.app.activeRecord = nil
	rs.app.mu.Unlock()
	for _, w := range []*mygo.Window{rs.frameWin, rs.barWin} {
		if w != nil && !w.IsDestroyed() {
			w.Close()
		}
	}
	clip := rs.rec.Stop()
	if err := rs.rec.Err(); err != nil {
		slog.Error("recording stopped", "error", err)
		rs.app.ShowToast(rs.app.T("record.storage"))
	}
	if clip.Len() == 0 {
		clip.Close()
		if rs.rec.Err() == nil {
			rs.app.ShowToast(rs.app.T("toast.no_recorded_frame"))
		}
		return
	}
	rs.app.OpenRecordTrimWindow(clip)
}

// OpenRecordTrimWindow opens PinPix's post-recording clip trimmer & multi-format exporter.
func (a *App) OpenRecordTrimWindow(clip *record.Clip) {
	if clip.Len() == 0 {
		clip.Close()
		return
	}
	startIdx := 0
	lastIdx := clip.Len() - 1
	endIdx := lastIdx
	previewIdx := -1
	fmtIdx := 0 // 0=GIF, 1=MP4, 2=WebP, 3=APNG
	exporting := false
	statusMsg := ""
	var previewBmp *ui.Bitmap

	mygo.RunOnMain(func() {
		var win *mygo.Window
		// Only keep the latest slider position while a seek is in flight.
		seeks := make(chan int, 1)
		seek := func(i int) {
			if i == previewIdx {
				return
			}
			previewIdx = i
			select {
			case <-seeks:
			default:
			}
			seeks <- i
		}
		win = mygo.NewWindow(mygo.WindowOptions{
			Title:     "PinPix · " + a.T("record.trim_title"),
			Width:     620,
			Height:    480,
			MinWidth:  540,
			MinHeight: 420,
			Vibrancy:  mygo.VibrancyMica,
			Content: ui.View(func(c *ui.Context) {
				tk := a.Tokens()
				c.SetTheme(tk.MyGoTheme())

				maxIdx := max(1, lastIdx)
				ui.Column(c).Size(c.Size()).Background(tk.Bg).Padding(20).Gap(14).Children(func() {
					trimmedCount := max(1, endIdx-startIdx+1)
					dur := float64(trimmedCount) / float64(max(1, clip.FPS))
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						ui.Row(c).Gap(9).AlignItems(ui.Center).Children(func() {
							uiIconWell(c, tk, icons.Scissors, 28, 14, false)
							ui.Text(c, a.T("record.trim_heading")).SingleLine().FontSize(15).FontWeight(600).TextColor(tk.Text)
						})
						uiBadgePill(c, tk.SurfaceSubtle, tk.TextSecondary,
							a.T("record.frames_meta", clip.Width, clip.Height, clip.FPS, dur, trimmedCount), true)
					})

					// Live frame preview
					stage := ui.Box(c).Grow(1).WidthPercent(100).Clip()
					uiStageCard(stage, tk).
						Draw(func(p *ui.Painter, r ui.Rect) {
							if previewBmp != nil {
								p.Image(previewBmp, r, ui.Contain)
							}
						})

					// Start / End trim sliders
					uiCard(c, tk, func() {
						sv := float64(startIdx)
						ev := float64(endIdx)
						ui.Row(c).AlignItems(ui.Center).Gap(12).WidthPercent(100).Padding(10, 14).Children(func() {
							ui.Textf(c, "%s #%d", a.T("record.start_frame"), startIdx+1).
								Width(76).Font(theme.FontMono).FontSize(11.5).TextColor(tk.TextSecondary)
							if ui.Slider(c, &sv, 0, float64(maxIdx)).Grow(1).Changed() {
								startIdx = min(endIdx, int(sv+0.5))
								seek(startIdx)
							}
						})
						ui.Row(c).AlignItems(ui.Center).Gap(12).WidthPercent(100).Padding(10, 14).Children(func() {
							ui.Textf(c, "%s #%d", a.T("record.end_frame"), endIdx+1).
								Width(76).Font(theme.FontMono).FontSize(11.5).TextColor(tk.TextSecondary)
							if ui.Slider(c, &ev, 0, float64(maxIdx)).Grow(1).Changed() {
								endIdx = min(lastIdx, max(startIdx, int(ev+0.5)))
								seek(endIdx)
							}
						})
					})

					// Format switcher & Export CTA
					ui.Row(c).Justify(ui.SpaceBetween).AlignItems(ui.Center).WidthPercent(100).Children(func() {
						uiSegmented(c, tk, "rec-fmt", fmtIdx, []string{"GIF", "MP4", "WebP", "APNG"}, func(idx int) {
							fmtIdx = idx
						})
						ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
							if statusMsg != "" {
								ui.Text(c, statusMsg).FontSize(12).TextColor(tk.TextMuted)
							}
							if uiPrimaryBtn(c, tk, icons.Save, ifStr(exporting, a.T("record.exporting"), a.T("record.export_save")), exporting) {
								formats := []record.Format{record.FormatGIF, record.FormatMP4, record.FormatWebP, record.FormatAPNG}
								chosenFmt := formats[fmtIdx]
								trimmed := clip.Trim(startIdx, endIdx)
								dir, title := a.settings.SaveDir, a.T("record.save_title")
								exporting = true
								statusMsg = a.T("record.exporting")
								go func() {
									defer trimmed.Close()
									defName := fmt.Sprintf("PinPix_%s.%s", time.Now().Format("20060102_150405"), string(chosenFmt))
									defPath := defName
									if dir != "" {
										_ = os.MkdirAll(dir, 0o755)
										defPath = filepath.Join(dir, defName)
									}
									outPath, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
										Title:       title,
										DefaultPath: defPath,
										Filters: []mygo.FileFilter{
											{Name: string(chosenFmt), Extensions: []string{string(chosenFmt)}},
										},
									})
									if err != nil || outPath == "" {
										mygo.RunOnMain(func() {
											if win.IsDestroyed() {
												return
											}
											exporting = false
											statusMsg = ""
											win.Invalidate()
										})
										return
									}
									encErr := trimmed.Export(outPath, chosenFmt)
									if encErr != nil {
										slog.Error("recording export failed", "format", chosenFmt, "error", encErr)
									}
									mygo.RunOnMain(func() {
										exporting = false
										if encErr != nil {
											statusMsg = a.T("toast.export_failed", encErr.Error())
											if !win.IsDestroyed() {
												win.Invalidate()
											}
										} else {
											a.ShowFileSavedToast(a.T("toast.exported_file", filepath.Base(outPath)), outPath)
											if !win.IsDestroyed() {
												win.Close()
											}
										}
									})
								}()
							}
						})
					})
				})
			}),
		})
		preview := clip.Trim(0, lastIdx)
		go func() {
			defer preview.Close()
			read := preview.NewPreviewReader()
			var shown, spare *image.RGBA
			for idx := range seeks {
				img, err := read(idx, spare)
				mygo.RunOnMain(func() {
					if win.IsDestroyed() || previewIdx != idx {
						spare = img
						return
					}
					if err != nil {
						statusMsg = a.T("record.storage")
					} else {
						if previewBmp == nil {
							previewBmp = ui.NewBitmap(img)
						} else {
							previewBmp.Update(img)
						}
						spare, shown = shown, img
					}
					win.Invalidate()
				})
			}
		}()
		seek(0)
		win.OnClosed(func() {
			close(seeks)
			clip.Close()
			previewBmp = nil
			a.scheduleMemoryTrim()
		})
	})
}
