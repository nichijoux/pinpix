package app

import (
	"strings"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/theme"
)

// primaryBtn renders an authentic Apple macOS bordered-prominent push button
// (compact 26px height, 6px radius, official #007AFF top-lit luminance, quiet shadow — zero web glow).
func primaryBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) ui.Element {
	from := ui.Hex("#1A88FF")
	to := ui.Hex("#007AFF")
	bdr := ui.RGBA(0, 0, 0, 0.14)
	if tk.Dark {
		from = ui.Hex("#1E8EFF")
		to = ui.Hex("#0A84FF")
		bdr = ui.RGBA(255, 255, 255, 0.16)
	}

	b := ui.Row(c).
		Height(26).
		PaddingX(12).
		Gap(5).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Radius(6).
		Gradient(from, to, 180).
		Border(1, bdr).
		InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.22)).
		Shadow(0, 1, 2, 0, ui.RGBA(0, 0, 0, 0.14)).
		Cursor(ui.CursorPointer).
		Role(ui.RoleButton).
		Label(label).
		Disabled(disabled).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(12.5, 12.5).TextColor(ui.Hex("#FFFFFF"))
			}
			ui.Text(c, label).SingleLine().FontSize(12).FontWeight(500).TextColor(ui.Hex("#FFFFFF"))
		})

	if !disabled {
		if b.Pressed() {
			b.Background(tk.AccentPressed)
		} else if b.Hovered() {
			b.Gradient(ui.Hex("#3396FF"), ui.Hex("#007AFF"), 180)
		}
	}
	return b
}

// secondaryBtn renders an authentic Apple macOS standard push button (NSButton):
// compact 26px height, 6px radius, crisp white / graphite bezel with hairline edge & subtle bottom lip.
func secondaryBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) ui.Element {
	bg := ui.Hex("#FFFFFF")
	bdr := ui.RGBA(0, 0, 0, 0.14)
	rim := ui.RGBA(255, 255, 255, 0.90)
	sh := ui.RGBA(0, 0, 0, 0.06)
	fg := tk.Text
	icFg := tk.TextSecondary
	if tk.Dark {
		bg = ui.Hex("#3A3A3D")
		bdr = ui.RGBA(255, 255, 255, 0.13)
		rim = ui.RGBA(255, 255, 255, 0.10)
		sh = ui.RGBA(0, 0, 0, 0.28)
	}

	b := ui.Row(c).
		Height(26).
		PaddingX(11).
		Gap(5).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Radius(6).
		Background(bg).
		Border(1, bdr).
		InsetShadow(0, 1, 0, 0, rim).
		Shadow(0, 1, 1.5, 0, sh).
		Cursor(ui.CursorPointer).
		Role(ui.RoleButton).
		Label(label).
		Disabled(disabled).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(12.5, 12.5).TextColor(icFg)
			}
			ui.Text(c, label).SingleLine().FontSize(12).FontWeight(500).TextColor(fg)
		})

	if !disabled {
		if b.Pressed() {
			b.Background(ifColor(tk.Dark, ui.Hex("#48484C"), ui.Hex("#EBEBEF")))
		} else if b.Hovered() {
			b.Background(ifColor(tk.Dark, ui.Hex("#434347"), ui.Hex("#FAFAFC")))
		}
	}
	return b
}

// dangerBtn renders a quiet Apple HIG destructive push button (standard bezel + Apple Red label).
func dangerBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string, disabled bool) ui.Element {
	bg := ui.Hex("#FFFFFF")
	bdr := ui.RGBA(0, 0, 0, 0.14)
	sh := ui.RGBA(0, 0, 0, 0.06)
	if tk.Dark {
		bg = ui.Hex("#3A3A3D")
		bdr = ui.RGBA(255, 255, 255, 0.13)
		sh = ui.RGBA(0, 0, 0, 0.28)
	}

	b := ui.Row(c).
		Height(26).
		PaddingX(11).
		Gap(5).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Radius(6).
		Background(bg).
		Border(1, bdr).
		Shadow(0, 1, 1.5, 0, sh).
		Cursor(ui.CursorPointer).
		Role(ui.RoleButton).
		Label(label).
		Disabled(disabled).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(12.5, 12.5).TextColor(tk.Danger)
			}
			ui.Text(c, label).SingleLine().FontSize(12).FontWeight(500).TextColor(tk.Danger)
		})
	if !disabled && b.Hovered() {
		b.Background(tk.DangerSoft).BorderColor(tk.Danger.Alpha(0.35))
	}
	return b
}

// ghostBtn renders a quiet macOS toolbar / inline link button.
func ghostBtn(c *ui.Context, tk theme.Tokens, ic *ui.SVG, label string) ui.Element {
	b := ui.Row(c).
		Height(24).
		PaddingX(8).
		Gap(4).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Radius(6).
		Cursor(ui.CursorPointer).
		Role(ui.RoleButton).
		Label(label).
		Children(func() {
			if ic != nil {
				ui.Icon(c, ic).Size(12.5, 12.5).TextColor(tk.TextMuted)
			}
			ui.Text(c, label).SingleLine().FontSize(11.5).FontWeight(500).TextColor(tk.TextSecondary)
		})
	if b.Hovered() {
		b.Background(tk.SurfaceHover)
	}
	return b
}

// appleSquircleIcon renders the signature macOS System Settings colored squircle icon badge.
func appleSquircleIcon(c *ui.Context, bg ui.Color, ic *ui.SVG, boxSize, iconSize, radius float32) {
	ui.Box(c).
		Size(boxSize, boxSize).
		Radius(radius).
		Background(bg).
		InsetShadow(0, 1, 0, 0, ui.RGBA(255, 255, 255, 0.24)).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Children(func() {
			ui.Icon(c, ic).Size(iconSize, iconSize).TextColor(ui.Hex("#FFFFFF"))
		})
}

// appleShortcutLabel formats shortcuts cleanly in Apple's understated quiet key style.
func appleShortcutLabel(c *ui.Context, tk theme.Tokens, shortcut string) {
	parts := strings.Split(strings.TrimSpace(shortcut), "+")
	if len(parts) == 0 || parts[0] == "" {
		return
	}
	txt := strings.Join(parts, " ")
	ui.Row(c).
		Height(20).
		PaddingX(7).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Radius(5).
		Background(tk.SurfaceSubtle).
		Children(func() {
			ui.Text(c, txt).SingleLine().FontSize(10.5).FontWeight(500).TextColor(tk.TextMuted)
		})
}

// valueBadge renders an understated macOS numeric readout beside sliders.
func valueBadge(c *ui.Context, tk theme.Tokens, text string, w float32) {
	ui.Text(c, text).Width(w).TextAlign(ui.End).FontSize(12).FontWeight(400).TextColor(tk.TextMuted)
}

// appleBentoTile renders a calm, uniform macOS System-style action tile on grouped white/graphite
// surface with an authentic Apple System Color icon squircle and quiet right-aligned shortcut.
func appleBentoTile(c *ui.Context, tk theme.Tokens, badgeBg ui.Color, ic *ui.SVG, title, subtitle, shortcut string) ui.Element {
	card := ui.Row(c).
		Grow(1).
		Height(66).
		PaddingX(14).
		Gap(12).
		AlignItems(ui.Center).
		Radius(tk.RadiusXL).
		Background(tk.Surface).
		Border(1, tk.Border).
		Shadow(0, 1, 2, 0, ui.RGBA(0, 0, 0, ifFloat(tk.Dark, 0.22, 0.04))).
		Cursor(ui.CursorPointer).
		Role(ui.RoleButton).
		Label(title).
		Children(func() {
			appleSquircleIcon(c, badgeBg, ic, 34, 17, 8.5)
			ui.Column(c).Grow(1).Gap(1.5).Children(func() {
				ui.Text(c, title).SingleLine().FontSize(13).FontWeight(600).TextColor(tk.Text)
				ui.Text(c, subtitle).SingleLine().FontSize(11).TextColor(tk.TextMuted)
			})
			appleShortcutLabel(c, tk, shortcut)
		})
	if card.Pressed() {
		card.Background(ifColor(tk.Dark, ui.Hex("#323236"), ui.Hex("#F2F2F5")))
	} else if card.Hovered() {
		card.Background(ifColor(tk.Dark, ui.Hex("#2E2E32"), ui.Hex("#FCFCFE"))).
			BorderColor(tk.BorderStrong)
	}
	return card
}

// appleGroupedSection renders macOS System Settings' signature grouped inset form section:
// quiet 12px title above a crisp rounded white/graphite container with 1px hairline edge.
func appleGroupedSection(c *ui.Context, tk theme.Tokens, title string, body func()) {
	ui.Column(c).WidthPercent(100).Gap(6).Children(func() {
		if title != "" {
			ui.Text(c, title).PaddingX(10).FontSize(11.5).FontWeight(600).TextColor(tk.TextMuted)
		}
		ui.Column(c).
			WidthPercent(100).
			Radius(tk.RadiusLG).
			Background(tk.Surface).
			Border(1, tk.Border).
			Shadow(0, 1, 1.5, 0, ui.RGBA(0, 0, 0, ifFloat(tk.Dark, 0.18, 0.03))).
			Children(body)
	})
}

// appleFormRow renders a single macOS System Settings inset row with optional hairline separator below.
func appleFormRow(c *ui.Context, tk theme.Tokens, label, subtitle string, dividerBelow bool, control func()) {
	ui.Column(c).WidthPercent(100).Children(func() {
		ui.Row(c).
			WidthPercent(100).
			MinHeight(42).
			Padding(8, 14, 8, 14).
			AlignItems(ui.Center).
			Justify(ui.SpaceBetween).
			Gap(12).
			Children(func() {
				ui.Column(c).Grow(1).Gap(1).Children(func() {
					ui.Text(c, label).FontSize(13).FontWeight(400).TextColor(tk.Text)
					if subtitle != "" {
						ui.Text(c, subtitle).FontSize(11).TextColor(tk.TextMuted)
					}
				})
				control()
			})
		if dividerBelow {
			ui.Box(c).Height(1).WidthPercent(100).PaddingX(14).Children(func() {
				ui.Box(c).Height(1).WidthPercent(100).Background(tk.Divider)
			})
		}
	})
}

// appleSegmented renders an authentic macOS NSSegmentedControl:
// 26px compact recessed track with floating white/graphite thumb and neutral high-contrast label.
func appleSegmented(c *ui.Context, tk theme.Tokens, selected *int, w float32, labels ...string) bool {
	changed := false
	trackBg := ui.RGBA(0, 0, 0, 0.06)
	thumbBg := ui.Hex("#FFFFFF")
	thumbBdr := ui.RGBA(0, 0, 0, 0.08)
	thumbSh := ui.RGBA(0, 0, 0, 0.11)
	if tk.Dark {
		trackBg = ui.RGBA(255, 255, 255, 0.08)
		thumbBg = ui.Hex("#4A4A4E")
		thumbBdr = ui.RGBA(255, 255, 255, 0.10)
		thumbSh = ui.RGBA(0, 0, 0, 0.32)
	}

	ui.Row(c).
		Width(w).
		Height(26).
		Padding(2).
		Gap(2).
		Radius(7).
		Background(trackBg).
		Children(func() {
			for i, lbl := range labels {
				idx := i
				active := *selected == idx
				fg := tk.TextSecondary
				if active {
					fg = tk.Text
				}
				seg := ui.Row(c).
					Grow(1).
					HeightPercent(100).
					Justify(ui.Center).
					AlignItems(ui.Center).
					Radius(5.5).
					Cursor(ui.CursorPointer).
					Role(ui.RoleButton).
					Label(lbl).
					Children(func() {
						ui.Text(c, lbl).SingleLine().FontSize(11.5).FontWeight(ifInt(active, 600, 400)).TextColor(fg)
					})
				if active {
					seg.Background(thumbBg).
						Border(1, thumbBdr).
						Shadow(0, 1, 2, 0, thumbSh)
				} else if seg.Hovered() {
					seg.Background(tk.SurfaceHover)
				}
				if seg.Clicked() && !active {
					*selected = idx
					changed = true
				}
			}
		})
	return changed
}
