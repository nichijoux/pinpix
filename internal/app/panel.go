package app

import (
	"fmt"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/plugins/glass"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

const (
	tabQuickStart = 0
	tabGeneral    = 1
	tabHotkeys    = 2
	tabAI         = 3
	tabAbout      = 4
)

// ShowPanel opens or focuses PinPix's main workspace window on the requested tab.
func (a *App) ShowPanel(tab int) {
	if tab >= tabQuickStart && tab <= tabAbout {
		a.mu.Lock()
		if tab != a.panelTab {
			if tab > a.panelTab {
				a.panelTabDir = 1
			} else {
				a.panelTabDir = -1
			}
			a.panelTab = tab
		}
		a.mu.Unlock()
	}

	mygo.RunOnMain(func() {
		a.mu.Lock()
		w := a.panelWin
		a.mu.Unlock()

		if w != nil && !w.IsDestroyed() {
			w.Show()
			w.Focus()
			w.Invalidate()
			return
		}

		bgHex := "#F5F5F7"
		if a.darkMode {
			bgHex = "#121214"
		}
		win := mygo.NewWindow(mygo.WindowOptions{
			Title:           "PinPix",
			Width:           900,
			Height:          600,
			MinWidth:        760,
			MinHeight:       500,
			TitleBarStyle:   mygo.TitleBarHidden,
			TitleBarHeight:  38,
			BackgroundColor: bgHex,
			Vibrancy:        mygo.VibrancyMica,
			StateKey:        "pinpix.main.panel",
			Content:         ui.View(a.renderPanel),
		})
		win.OnClose(func(e *mygo.CloseEvent) {
			a.stopHotkeyRecording(true)
			a.mu.Lock()
			if a.panelWin == win {
				a.panelWin = nil
			}
			a.mu.Unlock()
			a.scheduleMemoryTrim()
		})

		a.mu.Lock()
		a.panelWin = win
		a.mu.Unlock()
	})
}

// RenderPanelForTest renders the full main interface inside headless UI tests.
func (a *App) RenderPanelForTest(c *ui.Context) {
	a.renderPanel(c)
}

func (a *App) renderPanel(c *ui.Context) {
	tk := a.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().
		Background(tk.Bg).
		ObserveInput(func(ev ui.InputEvent) {
			a.handleHotkeyRecorderEvent(ev)
		})

	a.mu.Lock()
	activeTab := a.panelTab
	tabDir := a.panelTabDir
	a.mu.Unlock()
	if tabDir == 0 {
		tabDir = 1
	}

	tb := c.TitleBar()
	animatePage := mygo.App.IsReady() && !c.Preferences().ReduceMotion

	ui.Row(c).Key(a.darkMode).Fill().Background(tk.Bg).Children(func() {
		a.renderSidebarNav(c, tk, activeTab)

		ui.Column(c).Grow(1).Fill().Background(tk.Bg).Children(func() {
			if tb.Height > 0 {
				ui.Box(c).WidthPercent(100).Height(tb.Height).DragWindow()
			}
			topPad := float32(18)
			if tb.Height > 0 {
				topPad = 6
			}
			stage := ui.Box(c).Grow(1).Fill().Clip()
			if animatePage {
				stage.ChildExit(ui.Motion{Y: -14 * float32(tabDir), Opacity: 0})
			}
			stage.Children(func() {
				scroller := ui.Scroll(c).
					Key(activeTab).
					Absolute().
					Fill()
				if animatePage {
					scroller.Transition(ui.ElementTransition{
						Animation:    &theme.MotionPage,
						ExitDuration: 140 * time.Millisecond,
						ExitEase:     ui.EaseIn,
						Enter:        &ui.Motion{Y: 16 * float32(tabDir), Opacity: 0},
						Exit:         &ui.Motion{Y: -14 * float32(tabDir), Opacity: 0},
					})
				}
				scroller.Children(func() {
					ui.Column(c).
						WidthPercent(100).
						Padding(topPad, 26, 28, 26).
						Gap(18).
						Children(func() {
							switch activeTab {
							case tabGeneral:
								a.renderGeneralView(c, tk)
							case tabHotkeys:
								a.renderHotkeysView(c, tk)
							case tabAI:
								a.renderAIView(c, tk)
							case tabAbout:
								a.renderAboutView(c, tk)
							default:
								a.renderQuickStartView(c, tk)
							}
						})
				})
				ui.Box(c).Absolute().Top(0).Left(0).Right(0).Height(14).ZIndex(2).PassThrough().
					Material(glass.ScrollEdge{})
			})
		})
	})
}

func (a *App) renderSidebarNav(c *ui.Context, tk theme.Tokens, activeTab int) {
	tb := c.TitleBar()
	topInset := max(float32(16), tb.Height*0.42)

	type navItem struct {
		tab   int
		icon  *ui.SVG
		label string
	}
	items := []navItem{
		{tabQuickStart, icons.Zap, a.T("nav.quick_start")},
		{tabGeneral, icons.Settings, a.T("nav.general")},
		{tabHotkeys, icons.Keyboard, a.T("nav.hotkeys")},
		{tabAI, icons.Sparkles, a.T("nav.ai")},
		{tabAbout, icons.Info, a.T("nav.about")},
	}

	ui.Column(c).
		Width(184).
		HeightPercent(100).
		Background(tk.SidebarBg).
		Children(func() {
			// Brand lockup in window-drag title region
			ui.Row(c).
				Padding(topInset, 16, 18, 16).
				Gap(10).
				AlignItems(ui.Center).
				DragWindow().
				Children(func() {
					uiBrandMark(c, tk, 28, 16)
					ui.Column(c).Gap(1).Children(func() {
						ui.Text(c, "PinPix").
							SingleLine().
							FontSize(14.5).
							FontWeight(600).
							LetterSpacing(-0.25).
							TextColor(tk.Text)
						ui.Text(c, a.T("app.version_prefix", a.AppVersion())).
							SingleLine().
							Font(theme.FontMono).
							FontSize(10).
							TextColor(tk.TextMuted)
					})
				})

			// Navigation stack with borderless full-pill Match sliding indicator
			ui.Column(c).PaddingX(12).Gap(4).Children(func() {
				for _, it := range items {
					tab := it.tab
					active := tab == activeTab
					btn := ui.ButtonBase(c).
						Key(tab).
						WidthPercent(100).
						Height(36).
						Radius(tk.RadiusPill).
						Cursor(ui.CursorPointer).
						Label(it.label).
						Children(func() {
							if active {
								ui.Box(c).
									Absolute().
									Fill().
									ZIndex(-1).
									Radius(tk.RadiusPill).
									Background(tk.SurfaceElev).
									Transition(ui.ElementTransition{
										Animation: &theme.MotionNav,
										Match:     navMatchKey{},
									})
							}
							ui.Row(c).
								Fill().
								PaddingX(12).
								Gap(10).
								Justify(ui.Start).
								AlignItems(ui.Center).
								ZIndex(1).
								Children(func() {
									ui.Icon(c, it.icon).
										Size(15, 15).
										TextColor(ifColor(active, tk.Accent, tk.TextMuted))
									ui.Text(c, it.label).
										Grow(1).
										SingleLine().
										FontSize(13).
										FontWeight(ifInt(active, 600, 400)).
										TextColor(ifColor(active, tk.Text, tk.TextSecondary))
								})
						})
					if !active && btn.Hovered() {
						btn.Background(tk.SurfaceHover)
					}
					btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
					if btn.Clicked() {
						if a.recordingHotkeyID != "" {
							a.stopHotkeyRecording(true)
						}
						a.mu.Lock()
						if tab != a.panelTab {
							if tab > a.panelTab {
								a.panelTabDir = 1
							} else {
								a.panelTabDir = -1
							}
							a.panelTab = tab
						}
						a.mu.Unlock()
					}
				}
			})

			// Draggable whitespace spacer
			ui.Box(c).Grow(1).WidthPercent(100).DragWindow()

			// Calm borderless pill theme toggle
			themeIcon := icons.Moon
			themeLabel := a.T("theme.switch_dark")
			if a.darkMode {
				themeIcon = icons.Sun
				themeLabel = a.T("theme.switch_light")
			}
			ui.Column(c).
				Padding(12, 12, 14, 12).
				Children(func() {
					tbtn := ui.ButtonBase(c).
						WidthPercent(100).
						Height(34).
						PaddingX(12).
						Gap(9).
						Justify(ui.Start).
						AlignItems(ui.Center).
						Radius(tk.RadiusPill).
						Background(tk.Surface).
						Cursor(ui.CursorPointer).
						Label(themeLabel).
						Transition(theme.MotionColorTransition).
						Children(func() {
							ui.Icon(c, themeIcon).Size(14, 14).TextColor(tk.TextSecondary)
							ui.Text(c, themeLabel).
								SingleLine().
								FontSize(12.5).
								FontWeight(500).
								TextColor(tk.Text)
						})
					if tbtn.Hovered() {
						tbtn.Background(tk.SurfaceHover)
					}
					tbtn.AnimatePose(theme.PressPose(tbtn.Pressed(), false), theme.MotionTap)
					if tbtn.Clicked() {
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
}

func (a *App) panelWindow() *mygo.Window {
	a.mu.Lock()
	w := a.panelWin
	a.mu.Unlock()
	if w != nil && w.IsDestroyed() {
		return nil
	}
	return w
}

// hidePanelAnd closes the control panel cleanly before starting an on-screen capture
// so the panel itself never obstructs the desktop snapshot or stays resident hidden.
func (a *App) hidePanelAnd(fn func()) {
	w := a.panelWindow()
	if w != nil && w.IsVisible() {
		w.Close()
		time.AfterFunc(120*time.Millisecond, func() {
			mygo.RunOnMain(fn)
		})
		return
	}
	fn()
}

func formatByteSize(b int64) string {
	if b <= 0 {
		return "0 MB"
	}
	mb := float64(b) / (1024 * 1024)
	if mb < 1 {
		return fmt.Sprintf("%.0f KB", float64(b)/1024)
	}
	return fmt.Sprintf("%.1f MB", mb)
}
