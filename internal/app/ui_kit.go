package app

import (
	"fmt"
	"strings"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

const uiControlWidth float32 = 220

type segMatchKey struct {
	group string
}

type navMatchKey struct{}

// uiViewHeader renders a clean, zero-fluff page heading with an optional right-side action.
func uiViewHeader(c *ui.Context, tk theme.Tokens, title string, rightFn func()) {
	ui.Row(c).
		WidthPercent(100).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Gap(12).
		Children(func() {
			ui.Text(c, title).
				SingleLine().
				FontSize(18).
				FontWeight(600).
				LetterSpacing(-0.25).
				TextColor(tk.Text)
			if rightFn != nil {
				ui.Row(c).Gap(8).AlignItems(ui.Center).Children(rightFn)
			}
		})
}

// uiSectionHeader renders a restrained section caption above a grouped card.
func uiSectionHeader(c *ui.Context, tk theme.Tokens, title string, rightFn func()) {
	ui.Row(c).
		WidthPercent(100).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Padding(2, 2, 0, 2).
		Children(func() {
			ui.Text(c, title).
				SingleLine().
				FontSize(11.5).
				FontWeight(600).
				LetterSpacing(0.2).
				TextColor(tk.TextMuted)
			if rightFn != nil {
				rightFn()
			}
		})
}

// uiCard renders a grouped surface card with 1px hairline border, top specular rim, and row dividers.
func uiCard(c *ui.Context, tk theme.Tokens, children func()) {
	ui.Column(c).
		WidthPercent(100).
		Background(tk.Surface).
		Border(1, tk.Border).
		InsetShadow(0, 1, 0, 0, tk.InnerRim).
		Shadow(0, 1, 3, 0, tk.CardShadow).
		Radius(tk.RadiusLG).
		Clip().
		Dividers(1, tk.Divider).
		Children(children)
}

// uiSettingRow renders a compact preference row. Subtitle is rendered only when it carries live state or path data.
func uiSettingRow(c *ui.Context, tk theme.Tokens, title, meta string, monoMeta bool, control func()) {
	ui.Row(c).
		WidthPercent(100).
		Padding(11, 14).
		Gap(14).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Children(func() {
			ui.Column(c).Grow(1).Shrink(1).Gap(2).Children(func() {
				ui.Text(c, title).
					SingleLine().
					FontSize(13).
					FontWeight(500).
					TextColor(tk.Text)
				if meta != "" {
					t := ui.Text(c, meta).
						SingleLine().
						Ellipsis("…").
						FontSize(11.5).
						TextColor(tk.TextMuted)
					if monoMeta {
						t.Font(theme.FontMono).FontSize(11)
					}
				}
			})
			if control != nil {
				ui.Row(c).AlignItems(ui.Center).Gap(8).Children(control)
			}
		})
}

// uiPrimaryBtn renders a high-contrast Cobalt CTA button with tactile spring compression.
func uiPrimaryBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) bool {
	bg := tk.Accent
	fg := tk.AccentText
	bdr := ui.RGBA(0, 0, 0, 0.08)
	if tk.Dark {
		bdr = ui.RGBA(255, 255, 255, 0.14)
	}
	if disabled {
		bg = tk.SurfaceSubtle
		fg = tk.TextMuted
		bdr = tk.Border
	}

	btn := ui.ButtonBase(c).
		Height(30).
		PaddingX(12).
		Gap(6).
		Radius(tk.RadiusMD).
		Background(bg).
		Border(1, bdr).
		Disabled(disabled).
		Cursor(ui.CursorPointer).
		Label(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(13.5, 13.5).TextColor(fg)
			}
			ui.Text(c, label).SingleLine().FontSize(12.5).FontWeight(500).TextColor(fg)
		})

	if !disabled {
		btn.InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.22))
		if btn.Pressed() {
			btn.Background(tk.AccentPressed)
		} else if btn.Hovered() {
			btn.Background(tk.AccentHover)
		}
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), disabled), theme.MotionTap)
	return btn.Clicked()
}

// uiSecondaryBtn renders a neutral hairline surface button with tactile spring compression.
func uiSecondaryBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) bool {
	bg := tk.SurfaceElev
	fg := tk.Text
	iconCol := tk.TextSecondary
	bdr := tk.BorderStrong
	if disabled {
		bg = tk.SurfaceSubtle
		fg = tk.TextMuted
		iconCol = tk.TextMuted
		bdr = tk.Border
	}

	btn := ui.ButtonBase(c).
		Height(30).
		PaddingX(11).
		Gap(6).
		Radius(tk.RadiusMD).
		Background(bg).
		Border(1, bdr).
		InsetShadow(0, 1, 0, 0, tk.InnerRim).
		Disabled(disabled).
		Cursor(ui.CursorPointer).
		Label(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(13.5, 13.5).TextColor(iconCol)
			}
			ui.Text(c, label).SingleLine().FontSize(12.5).FontWeight(500).TextColor(fg)
		})

	if !disabled {
		if btn.Pressed() {
			btn.Background(tk.SurfacePressed)
		} else if btn.Hovered() {
			btn.Background(tk.SurfaceHover)
		}
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), disabled), theme.MotionTap)
	return btn.Clicked()
}

// uiDangerBtn renders a restrained destructive button: neutral face at rest, danger wash on hover.
func uiDangerBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) bool {
	bg := tk.SurfaceElev
	fg := tk.Danger
	bdr := tk.Danger.Alpha(0.28)
	if disabled {
		bg = tk.SurfaceSubtle
		fg = tk.TextMuted
		bdr = tk.Border
	}

	btn := ui.ButtonBase(c).
		Height(30).
		PaddingX(11).
		Gap(6).
		Radius(tk.RadiusMD).
		Background(bg).
		Border(1, bdr).
		Disabled(disabled).
		Cursor(ui.CursorPointer).
		Label(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(13.5, 13.5).TextColor(fg)
			}
			ui.Text(c, label).SingleLine().FontSize(12.5).FontWeight(500).TextColor(fg)
		})

	if !disabled {
		if btn.Pressed() {
			btn.Background(tk.DangerSoft)
		} else if btn.Hovered() {
			btn.Background(tk.DangerSoft).BorderColor(tk.Danger.Alpha(0.5))
		}
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), disabled), theme.MotionTap)
	return btn.Clicked()
}

// uiGhostBtn renders a minimal inline action button.
func uiGhostBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string) bool {
	btn := ui.ButtonBase(c).
		Height(26).
		PaddingX(8).
		Gap(5).
		Radius(tk.RadiusSM).
		Cursor(ui.CursorPointer).
		Label(label).
		Transition(theme.MotionColorTransition).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(12.5, 12.5).TextColor(tk.TextSecondary)
			}
			ui.Text(c, label).SingleLine().FontSize(12).FontWeight(500).TextColor(tk.TextSecondary)
		})
	if btn.Pressed() {
		btn.Background(tk.SurfacePressed)
	} else if btn.Hovered() {
		btn.Background(tk.SurfaceHover)
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
	return btn.Clicked()
}

// uiIconWell renders a monochrome recessed icon tile for tool window headers.
func uiIconWell(c *ui.Context, tk theme.Tokens, ic *ui.SVG, boxSize, iconSize float32, active bool) {
	bg := tk.SurfaceSubtle
	bdr := tk.Border
	fg := tk.Text
	if active {
		bg = tk.AccentSoft
		bdr = tk.Accent.Alpha(0.28)
		fg = tk.Accent
	}
	ui.Box(c).
		Size(boxSize, boxSize).
		Radius(tk.RadiusMD).
		Background(bg).
		Border(1, bdr).
		InsetShadow(0, 1, 0, 0, tk.InnerRim).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Children(func() {
			ui.Icon(c, ic).Size(iconSize, iconSize).TextColor(fg)
		})
}

// uiBrandMark renders the PinPix aperture emblem on a Cobalt squircle.
func uiBrandMark(c *ui.Context, tk theme.Tokens, boxSize, iconSize float32) {
	ui.Box(c).
		Size(boxSize, boxSize).
		Radius(boxSize*0.27).
		Background(tk.Accent).
		InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.28)).
		Shadow(0, 2, 8, 0, tk.Accent.Alpha(ifFloat(tk.Dark, 0.30, 0.22))).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Children(func() {
			ui.Icon(c, icons.BrandAperture).Size(iconSize, iconSize).TextColor(ui.Hex("#FFFFFF"))
		})
}

// uiBadgePill renders a compact rounded status badge.
func uiBadgePill(c *ui.Context, bg, fg ui.Color, text string, mono bool) {
	ui.Row(c).
		Height(22).
		PaddingX(8).
		AlignItems(ui.Center).
		Justify(ui.Center).
		Radius(tkRadiusPill).
		Background(bg).
		Children(func() {
			t := ui.Text(c, text).SingleLine().FontSize(11).FontWeight(600).TextColor(fg)
			if mono {
				t.Font(theme.FontMono).FontSize(10.5)
			}
		})
}

const tkRadiusPill float32 = 9999

// uiKeycap renders a crisp monospace keycap group (Raycast/Linear precision style).
func uiKeycap(c *ui.Context, tk theme.Tokens, accel string) {
	accel = strings.TrimSpace(accel)
	if accel == "" {
		return
	}
	parts := strings.Split(accel, "+")
	ui.Row(c).Gap(3).AlignItems(ui.Center).Children(func() {
		for _, raw := range parts {
			k := strings.TrimSpace(raw)
			if k == "" {
				continue
			}
			ui.Row(c).
				Height(20).
				PaddingX(5).
				AlignItems(ui.Center).
				Justify(ui.Center).
				Radius(tk.RadiusXS).
				Background(tk.SurfaceSubtle).
				Border(1, tk.BorderStrong).
				InsetShadow(0, 1, 0, 0, tk.InnerRim).
				Children(func() {
					ui.Text(c, k).
						SingleLine().
						Font(theme.FontMono).
						FontSize(10.5).
						FontWeight(500).
						TextColor(tk.TextSecondary)
				})
		}
	})
}

// uiSwitch renders a physics-driven pill switch with Oklab color blend and sliding knob.
func uiSwitch(c *ui.Context, tk theme.Tokens, on *bool, label string) bool {
	trackBg := tk.SurfaceSubtle
	trackBdr := tk.BorderStrong
	if *on {
		trackBg = tk.Accent
		trackBdr = tk.Accent
	}
	sw := ui.SwitchBase(c, on).
		Size(36, 20).
		Padding(2).
		Radius(tk.RadiusPill).
		Background(trackBg).
		Border(1, trackBdr).
		AlignItems(ui.Center).
		Justify(ifAlign(*on, ui.End, ui.Start)).
		Cursor(ui.CursorPointer).
		Label(label).
		Transition(ui.ElementTransition{
			Animation: &theme.MotionSwitch,
			Colors:    true,
		}).
		Children(func() {
			ui.Box(c).
				Key("knob").
				Size(14, 14).
				Radius(tk.RadiusPill).
				Background(ui.Hex("#FFFFFF")).
				Shadow(0, 1, 3, 0, ui.RGBA(0, 0, 0, 0.22)).
				Transition(ui.ElementTransition{
					Animation: &theme.MotionSwitch,
					Position:  true,
				})
		})
	return sw.Changed()
}

// uiSegmented renders a sliding-pill segmented selector powered by MyGo's Match geometry transition.
func uiSegmented(c *ui.Context, tk theme.Tokens, groupID string, selected int, labels []string, onChange func(int)) {
	ui.Row(c).
		Height(30).
		Padding(2).
		Gap(2).
		Radius(tk.RadiusMD).
		Background(tk.SurfaceSubtle).
		Border(1, tk.Border).
		AlignItems(ui.Center).
		Children(func() {
			for i, lbl := range labels {
				idx := i
				active := idx == selected
				btn := ui.ButtonBase(c).
					Key(idx).
					Height(24).
					Radius(tk.RadiusSM).
					Cursor(ui.CursorPointer).
					Label(lbl).
					Children(func() {
						if active {
							ui.Box(c).
								Absolute().
								Fill().
								ZIndex(-1).
								Radius(tk.RadiusSM).
								Background(tk.SurfaceElev).
								Border(1, tk.Border).
								InsetShadow(0, 1, 0, 0, tk.InnerRim).
								Shadow(0, 1, 2, 0, tk.CardShadow).
								Transition(ui.ElementTransition{
									Animation: &theme.MotionNav,
									Match:     segMatchKey{group: groupID},
								})
						}
						ui.Row(c).
							Height(24).
							PaddingX(10).
							AlignItems(ui.Center).
							Justify(ui.Center).
							ZIndex(1).
							Children(func() {
								ui.Text(c, lbl).
									SingleLine().
									FontSize(12).
									FontWeight(ifInt(active, 600, 400)).
									TextColor(ifColor(active, tk.Text, tk.TextSecondary))
							})
					})
				if !active && btn.Hovered() {
					btn.Background(tk.SurfaceHover)
				}
				if btn.Clicked() && idx != selected && onChange != nil {
					onChange(idx)
				}
			}
		})
}

// uiTextInput renders a single-line recessed input with clean focus highlight.
func uiTextInput(c *ui.Context, tk theme.Tokens, value *string, width float32, placeholder string, mono, password bool) bool {
	in := ui.TextInputBase(c, value).
		Width(width).
		Height(30).
		Padding(5, 10).
		Radius(tk.RadiusMD).
		Background(tk.SurfaceSubtle).
		Border(1, tk.Border).
		FontSize(12.5).
		TextColor(tk.Text).
		Placeholder(placeholder).
		PlaceholderColor(tk.TextMuted).
		Transition(theme.MotionColorTransition)
	if placeholder != "" {
		in.Label(placeholder)
	}
	if mono {
		in.Font(theme.FontMono).FontSize(12)
	}
	if password {
		in.Password()
	}
	if in.Focused() {
		in.Background(tk.SurfaceElev).BorderColor(tk.Accent)
	} else if in.Hovered() {
		in.BorderColor(tk.BorderStrong)
	}
	return in.Changed()
}

// uiSelect renders a unified dropdown control with animated popup panel.
func uiSelect(c *ui.Context, tk theme.Tokens, selected *string, options []string, width float32, placeholder string, mono bool) bool {
	sel := ui.SelectBase(c, selected)
	display := strings.TrimSpace(*selected)
	isPlaceholder := display == ""
	if isPlaceholder {
		display = placeholder
	}

	trig := sel.Trigger.
		Width(width).
		Height(30).
		PaddingX(10).
		Gap(8).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Radius(tk.RadiusMD).
		Background(tk.SurfaceSubtle).
		Border(1, tk.Border).
		Cursor(ui.CursorPointer).
		Transition(theme.MotionColorTransition).
		Children(func() {
			t := ui.Text(c, display).
				Grow(1).
				Shrink(1).
				SingleLine().
				Ellipsis("…").
				FontSize(12.5).
				TextColor(ifColor(isPlaceholder, tk.TextMuted, tk.Text))
			if mono && !isPlaceholder {
				t.Font(theme.FontMono).FontSize(12)
			}
			ui.Text(c, "▾").SingleLine().FontSize(11).TextColor(tk.TextMuted)
		})
	if trig.Focused() || sel.Open() {
		trig.Background(tk.SurfaceElev).BorderColor(tk.Accent)
	} else if trig.Hovered() {
		trig.BorderColor(tk.BorderStrong)
	}

	sel.Popup(func(panel ui.Element) {
		panel.
			Padding(4).
			Gap(2).
			MaxHeight(240).
			Background(tk.SurfaceElev).
			Border(1, tk.BorderStrong).
			InsetShadow(0, 1, 0, 0, tk.InnerRim).
			Shadow(0, 8, 22, 0, tk.ToolbarShadow).
			Radius(tk.RadiusMD).
			Transition(theme.MotionPopoverTransition)
		for _, opt := range options {
			val := opt
			item := sel.Item(val).
				Height(28).
				PaddingX(10).
				AlignItems(ui.Center).
				Radius(tk.RadiusSM).
				Cursor(ui.CursorPointer)
			fg := tk.Text
			if item.Highlighted() {
				item.Background(tk.Accent)
				fg = tk.AccentText
			} else if val == *selected {
				item.Background(tk.SurfaceHover)
			}
			item.Children(func() {
				t := ui.Text(c, val).
					SingleLine().
					Ellipsis("…").
					FontSize(12.5).
					FontWeight(ifInt(val == *selected, 500, 400)).
					TextColor(fg)
				if mono {
					t.Font(theme.FontMono).FontSize(12)
				}
			})
		}
	})

	return trig.Changed()
}

// uiStepper renders an inline numeric stepper with monospace value readout.
func uiStepper(c *ui.Context, tk theme.Tokens, val *int, minV, maxV, step int, unit string, onChange func()) {
	ui.Row(c).
		Height(30).
		Padding(2).
		Gap(2).
		Radius(tk.RadiusMD).
		Background(tk.SurfaceSubtle).
		Border(1, tk.Border).
		AlignItems(ui.Center).
		Children(func() {
			dec := ui.ButtonBase(c).
				Size(24, 24).
				Radius(tk.RadiusSM).
				Disabled(*val <= minV).
				Cursor(ui.CursorPointer).
				Children(func() {
					ui.Text(c, "−").SingleLine().FontSize(13).FontWeight(600).
						TextColor(ifColor(*val <= minV, tk.TextMuted.Alpha(0.45), tk.Text))
				})
			if *val > minV && dec.Hovered() {
				dec.Background(tk.SurfaceHover)
			}
			dec.AnimatePose(theme.PressPose(dec.Pressed(), *val <= minV), theme.MotionTap)
			if dec.Clicked() && *val > minV {
				*val = max(minV, *val-step)
				if onChange != nil {
					onChange()
				}
			}

			ui.Row(c).
				MinWidth(56).
				PaddingX(6).
				Justify(ui.Center).
				AlignItems(ui.Center).
				Children(func() {
					ui.Text(c, fmt.Sprintf("%d%s", *val, unit)).
						SingleLine().
						Font(theme.FontMono).
						FontSize(12).
						FontWeight(500).
						TextColor(tk.Text)
				})

			inc := ui.ButtonBase(c).
				Size(24, 24).
				Radius(tk.RadiusSM).
				Disabled(*val >= maxV).
				Cursor(ui.CursorPointer).
				Children(func() {
					ui.Text(c, "+").SingleLine().FontSize(13).FontWeight(600).
						TextColor(ifColor(*val >= maxV, tk.TextMuted.Alpha(0.45), tk.Text))
				})
			if *val < maxV && inc.Hovered() {
				inc.Background(tk.SurfaceHover)
			}
			inc.AnimatePose(theme.PressPose(inc.Pressed(), *val >= maxV), theme.MotionTap)
			if inc.Clicked() && *val < maxV {
				*val = min(maxV, *val+step)
				if onChange != nil {
					onChange()
				}
			}
		})
}

// uiProgressBar renders a smooth animated linear progress bar.
func uiProgressBar(c *ui.Context, tk theme.Tokens, pct float64) {
	if pct < 0 {
		pct = 0
	}
	if pct > 100 {
		pct = 100
	}
	ui.Row(c).
		WidthPercent(100).
		Height(4).
		Radius(tk.RadiusPill).
		Background(tk.SurfaceSubtle).
		Clip().
		Children(func() {
			if pct > 0 {
				ui.Box(c).
					WidthPercent(float32(pct)).
					Height(4).
					Radius(tk.RadiusPill).
					Background(tk.Accent).
					Transition(ui.ElementTransition{
						Animation: &theme.MotionSurface,
						Width:     true,
					})
			}
		})
}

// uiStageCard styles a recessed preview stage card for OCR, Export Preview, and Recording Trim.
func uiStageCard(el ui.Element, tk theme.Tokens) ui.Element {
	return el.
		Background(tk.Surface).
		Border(1, tk.Border).
		InsetShadow(0, 1, 0, 0, tk.InnerRim).
		Shadow(0, 1, 3, 0, tk.CardShadow).
		Radius(tk.RadiusLG)
}

// uiEntrancePose applies a smooth first-appearance spring in live desktop windows
// while keeping headless single-frame renders and ReduceMotion crisp on frame 1.
func uiEntrancePose(c *ui.Context, el ui.Element, key string, from ui.Pose, anim ui.Animation) {
	if !mygo.App.IsReady() || c.Preferences().ReduceMotion {
		return
	}
	entered := ui.Local(el, key, func() bool { return false })
	pose := ui.Pose{}
	if !*entered {
		pose, *entered = from, true
		c.Invalidate()
	}
	el.AnimatePose(pose, anim)
}

func ifAlign(cond bool, a, b ui.Align) ui.Align {
	if cond {
		return a
	}
	return b
}

func ifInt(cond bool, a, b int) int {
	if cond {
		return a
	}
	return b
}
