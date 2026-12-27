package app

import (
	"fmt"
	"strings"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

const uiControlWidth float32 = 224

type segMatchKey struct {
	group string
}

type navMatchKey struct{}

// uiViewHeader renders a calm, Apple-tight display heading with an optional right-side pill action.
func uiViewHeader(c *ui.Context, tk theme.Tokens, title string, rightFn func()) {
	ui.Row(c).
		WidthPercent(100).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Gap(12).
		Padding(0, 4, 2, 4).
		Children(func() {
			ui.Text(c, title).
				SingleLine().
				FontSize(20).
				FontWeight(600).
				LetterSpacing(-0.35).
				TextColor(tk.Text)
			if rightFn != nil {
				ui.Row(c).Gap(8).AlignItems(ui.Center).Children(rightFn)
			}
		})
}

// uiSectionHeader renders a quiet, low-contrast section caption above a ceramic card group.
func uiSectionHeader(c *ui.Context, tk theme.Tokens, title string, rightFn func()) {
	ui.Row(c).
		WidthPercent(100).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Padding(2, 6, 0, 6).
		Children(func() {
			ui.Text(c, title).
				SingleLine().
				FontSize(12).
				FontWeight(500).
				TextColor(tk.TextMuted)
			if rightFn != nil {
				rightFn()
			}
		})
}

// uiCard renders a borderless matte ceramic card (18px squircle, zero shadow, zero glossy bevel).
func uiCard(c *ui.Context, tk theme.Tokens, children func()) {
	ui.Column(c).
		WidthPercent(100).
		Background(tk.Surface).
		Radius(tk.RadiusXL).
		Clip().
		Dividers(1, tk.Divider).
		Children(children)
}

// uiSettingRow renders an airy Mi Home preference row. Meta is rendered only for live status or paths.
func uiSettingRow(c *ui.Context, tk theme.Tokens, title, meta string, monoMeta bool, control func()) {
	ui.Row(c).
		WidthPercent(100).
		Padding(14, 18).
		Gap(16).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Children(func() {
			ui.Column(c).Grow(1).Shrink(1).Gap(2).Children(func() {
				ui.Text(c, title).
					SingleLine().
					FontSize(13.5).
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

// uiPrimaryBtn renders an Apple-grammar full-pill CTA in matte Mi Home Jade (zero border, zero bevel).
func uiPrimaryBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) bool {
	bg := tk.Accent
	fg := tk.AccentText
	if disabled {
		bg = tk.SurfaceSubtle
		fg = tk.TextMuted
	}

	btn := ui.ButtonBase(c).
		Height(32).
		PaddingX(15).
		Gap(6).
		Radius(tk.RadiusPill).
		Background(bg).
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
			btn.Background(tk.AccentPressed)
		} else if btn.Hovered() {
			btn.Background(tk.AccentHover)
		}
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), disabled), theme.MotionTap)
	return btn.Clicked()
}

// uiSecondaryBtn renders a borderless matte ceramic pill button.
func uiSecondaryBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) bool {
	bg := tk.SurfaceSubtle
	fg := tk.Text
	iconCol := tk.TextSecondary
	if disabled {
		fg = tk.TextMuted
		iconCol = tk.TextMuted
	}

	btn := ui.ButtonBase(c).
		Height(32).
		PaddingX(14).
		Gap(6).
		Radius(tk.RadiusPill).
		Background(bg).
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

// uiDangerBtn renders a soft tinted borderless destructive pill.
func uiDangerBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) bool {
	bg := tk.DangerSoft
	fg := tk.Danger
	if disabled {
		bg = tk.SurfaceSubtle
		fg = tk.TextMuted
	}

	btn := ui.ButtonBase(c).
		Height(32).
		PaddingX(14).
		Gap(6).
		Radius(tk.RadiusPill).
		Background(bg).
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

	if !disabled && (btn.Hovered() || btn.Pressed()) {
		btn.Background(tk.Danger.Alpha(ifFloat(tk.Dark, 0.24, 0.16)))
	}
	btn.AnimatePose(theme.PressPose(btn.Pressed(), disabled), theme.MotionTap)
	return btn.Clicked()
}

// uiGhostBtn renders a minimal borderless pill action.
func uiGhostBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string) bool {
	btn := ui.ButtonBase(c).
		Height(28).
		PaddingX(10).
		Gap(5).
		Radius(tk.RadiusPill).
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

// uiIconWell renders Mi Home's signature circular soft-matte icon medallion (zero border).
func uiIconWell(c *ui.Context, tk theme.Tokens, ic *ui.SVG, boxSize, iconSize float32, active bool) {
	bg := tk.SurfaceSubtle
	fg := tk.Text
	if active {
		bg = tk.AccentSoft
		fg = tk.Accent
	}
	ui.Box(c).
		Size(boxSize, boxSize).
		Radius(tk.RadiusPill).
		Background(bg).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Children(func() {
			ui.Icon(c, ic).Size(iconSize, iconSize).TextColor(fg)
		})
}

// uiBrandMark renders the PinPix aperture emblem on a calm matte jade squircle.
func uiBrandMark(c *ui.Context, tk theme.Tokens, boxSize, iconSize float32) {
	ui.Box(c).
		Size(boxSize, boxSize).
		Radius(boxSize * 0.30).
		Background(tk.Accent).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Children(func() {
			ui.Icon(c, icons.BrandAperture).Size(iconSize, iconSize).TextColor(ui.Hex("#FFFFFF"))
		})
}

// uiBadgePill renders a soft borderless status pill.
func uiBadgePill(c *ui.Context, bg, fg ui.Color, text string, mono bool) {
	ui.Row(c).
		Height(24).
		PaddingX(10).
		AlignItems(ui.Center).
		Justify(ui.Center).
		Radius(tkRadiusPill).
		Background(bg).
		Children(func() {
			t := ui.Text(c, text).SingleLine().FontSize(11).FontWeight(500).TextColor(fg)
			if mono {
				t.Font(theme.FontMono).FontSize(10.5)
			}
		})
}

const tkRadiusPill float32 = 9999

// uiKeycap renders quiet, borderless matte monospace shortcut chips on a card surface.
func uiKeycap(c *ui.Context, tk theme.Tokens, accel string) {
	uiKeycapBg(c, tk, accel, tk.SurfaceSubtle)
}

// uiKeycapBg renders borderless matte monospace shortcut chips with an explicit chip surface.
func uiKeycapBg(c *ui.Context, tk theme.Tokens, accel string, chipBg ui.Color) {
	accel = strings.TrimSpace(accel)
	if accel == "" {
		return
	}
	parts := strings.Split(accel, "+")
	ui.Row(c).Gap(4).AlignItems(ui.Center).Children(func() {
		for _, raw := range parts {
			k := strings.TrimSpace(raw)
			if k == "" {
				continue
			}
			ui.Row(c).
				Height(22).
				PaddingX(6).
				AlignItems(ui.Center).
				Justify(ui.Center).
				Radius(tk.RadiusXS).
				Background(chipBg).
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

// uiSwitch renders Mi Home's soft matte capsule toggle with Oklab spring motion.
func uiSwitch(c *ui.Context, tk theme.Tokens, on *bool, label string) bool {
	trackBg := ui.RGBA(0, 0, 0, 0.12)
	if tk.Dark {
		trackBg = ui.RGBA(255, 255, 255, 0.14)
	}
	if *on {
		trackBg = tk.Accent
	}
	sw := ui.SwitchBase(c, on).
		Size(40, 22).
		Padding(3).
		Radius(tk.RadiusPill).
		Background(trackBg).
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
				Size(16, 16).
				Radius(tk.RadiusPill).
				Background(ui.Hex("#FFFFFF")).
				Transition(ui.ElementTransition{
					Animation: &theme.MotionSwitch,
					Position:  true,
				})
		})
	return sw.Changed()
}

// uiSegmented renders a borderless full-pill sliding segmented selector powered by Match springs.
func uiSegmented(c *ui.Context, tk theme.Tokens, groupID string, selected int, labels []string, onChange func(int)) {
	ui.Row(c).
		Height(32).
		Padding(3).
		Gap(2).
		Radius(tk.RadiusPill).
		Background(tk.SurfaceSubtle).
		AlignItems(ui.Center).
		Children(func() {
			for i, lbl := range labels {
				idx := i
				active := idx == selected
				btn := ui.ButtonBase(c).
					Key(idx).
					Height(26).
					Radius(tk.RadiusPill).
					Cursor(ui.CursorPointer).
					Label(lbl).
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
									Match:     segMatchKey{group: groupID},
								})
						}
						ui.Row(c).
							Height(26).
							PaddingX(12).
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

// uiTextInput renders a borderless matte recessed input that reveals an Accent ring only on focus.
func uiTextInput(c *ui.Context, tk theme.Tokens, value *string, width float32, placeholder string, mono, password bool) bool {
	in := ui.TextInputBase(c, value).
		Width(width).
		Height(34).
		Padding(6, 12).
		Radius(tk.RadiusMD).
		Background(tk.SurfaceSubtle).
		Border(1.5, ui.Transparent).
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
		in.Background(tk.SurfaceHover)
	}
	return in.Changed()
}

// uiSelect renders a borderless matte dropdown with a soft floating popup.
func uiSelect(c *ui.Context, tk theme.Tokens, selected *string, options []string, width float32, placeholder string, mono bool) bool {
	sel := ui.SelectBase(c, selected)
	display := strings.TrimSpace(*selected)
	isPlaceholder := display == ""
	if isPlaceholder {
		display = placeholder
	}

	trig := sel.Trigger.
		Width(width).
		Height(34).
		PaddingX(12).
		Gap(8).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Radius(tk.RadiusMD).
		Background(tk.SurfaceSubtle).
		Border(1.5, ui.Transparent).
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
		trig.Background(tk.SurfaceHover)
	}

	sel.Popup(func(panel ui.Element) {
		panel.
			Padding(5).
			Gap(2).
			MaxHeight(240).
			Background(tk.ToolbarBg).
			Border(1, tk.ToolbarBorder).
			Shadow(0, 8, 24, 0, tk.ToolbarShadow).
			Radius(tk.RadiusMD).
			Transition(theme.MotionPopoverTransition)
		for _, opt := range options {
			val := opt
			item := sel.Item(val).
				Height(30).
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
					FontWeight(ifInt(val == *selected, 600, 400)).
					TextColor(fg)
				if mono {
					t.Font(theme.FontMono).FontSize(12)
				}
			})
		}
	})

	return trig.Changed()
}

// uiStepper renders a borderless full-pill numeric stepper with circular step controls.
func uiStepper(c *ui.Context, tk theme.Tokens, val *int, minV, maxV, step int, unit string, onChange func()) {
	ui.Row(c).
		Height(32).
		Padding(3).
		Gap(2).
		Radius(tk.RadiusPill).
		Background(tk.SurfaceSubtle).
		AlignItems(ui.Center).
		Children(func() {
			dec := ui.ButtonBase(c).
				Size(26, 26).
				Radius(tk.RadiusPill).
				Disabled(*val <= minV).
				Cursor(ui.CursorPointer).
				Children(func() {
					ui.Text(c, "−").SingleLine().FontSize(13).FontWeight(600).
						TextColor(ifColor(*val <= minV, tk.TextMuted.Alpha(0.45), tk.Text))
				})
			if *val > minV && dec.Hovered() {
				dec.Background(tk.SurfaceElev)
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
				Size(26, 26).
				Radius(tk.RadiusPill).
				Disabled(*val >= maxV).
				Cursor(ui.CursorPointer).
				Children(func() {
					ui.Text(c, "+").SingleLine().FontSize(13).FontWeight(600).
						TextColor(ifColor(*val >= maxV, tk.TextMuted.Alpha(0.45), tk.Text))
				})
			if *val < maxV && inc.Hovered() {
				inc.Background(tk.SurfaceElev)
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

// uiProgressBar renders a smooth matte progress track.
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

// uiStageCard styles a borderless matte ceramic preview stage for OCR, Export, and Recording Trim.
func uiStageCard(el ui.Element, tk theme.Tokens) ui.Element {
	return el.
		Background(tk.Surface).
		Radius(tk.RadiusXL)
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
