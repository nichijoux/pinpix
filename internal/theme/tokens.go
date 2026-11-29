package theme

import (
	"github.com/egoist/mygo/ui"
)

// Tokens defines PinPix's official Apple macOS Human Interface Guidelines (HIG)
// semantic color & geometry system: pure neutral Apple grays (zero blue-slate tint),
// official NSColor.systemBlue (#007AFF / #0A84FF), and macOS grouped inset surfaces.
type Tokens struct {
	Dark bool

	// Apple macOS Semantic Surfaces
	SidebarBg      ui.Color // macOS sidebar vibrancy base (#EFEFF2 / #232325)
	Bg             ui.Color // windowBackgroundColor (#F5F5F7 / #1C1C1E)
	Surface        ui.Color // grouped inset card (#FFFFFF / #28282B)
	SurfaceElev    ui.Color // popover / control face (#FFFFFF / #323236)
	SurfaceHover   ui.Color // subtle hover fill
	SurfacePressed ui.Color // subtle press fill
	SurfaceSubtle  ui.Color // recessed track / quaternarySystemFill

	// Hairline Separators
	Border       ui.Color // grouped card hairline
	BorderStrong ui.Color // button bezel hairline
	Divider      ui.Color // inset list row separator

	// Apple Label Hierarchy
	Text          ui.Color // labelColor (#1D1D1F / #F5F5F7)
	TextSecondary ui.Color // secondaryLabelColor (#515154 / #C7C7CC)
	TextMuted     ui.Color // tertiaryLabelColor (#86868B / #8E8E93)

	// Official Apple System Colors
	Accent        ui.Color // systemBlue (#007AFF / #0A84FF)
	AccentHover   ui.Color
	AccentPressed ui.Color
	AccentSoft    ui.Color
	AccentText    ui.Color

	SystemBlue   ui.Color
	SystemIndigo ui.Color
	SystemPurple ui.Color
	SystemRed    ui.Color
	SystemOrange ui.Color
	SystemGreen  ui.Color
	SystemGray   ui.Color

	ActionOrange ui.Color
	Success      ui.Color
	Warning      ui.Color
	Danger       ui.Color
	DangerSoft   ui.Color

	// HUD & Floating Toolbar (dynamically adapts to Light or Dark UI theme)
	Scrim             ui.Color
	ToolbarBg         ui.Color
	ToolbarBorder     ui.Color
	ToolbarInnerRim   ui.Color
	ToolbarText       ui.Color
	ToolbarTextMuted  ui.Color
	ToolbarHover      ui.Color
	ToolbarActiveBg   ui.Color
	ToolbarActiveText ui.Color
	ToolbarDivider    ui.Color
	ToolbarShadow     ui.Color
	BadgeBg           ui.Color
	BadgeBorder       ui.Color
	BadgeText         ui.Color
	ShadowColor       ui.Color

	// Apple macOS Geometry
	RadiusSM float32 // 6px: macOS push button / sidebar icon squircle
	RadiusMD float32 // 8px: macOS segmented / input
	RadiusLG float32 // 10px: macOS System Settings grouped inset card
	RadiusXL float32 // 12px: bento tile / HUD capsule

	SpaceXS float32
	SpaceSM float32
	SpaceMD float32
	SpaceLG float32
}

// Light returns official Apple macOS Sequoia Light semantic tokens.
func Light() Tokens {
	return Tokens{
		Dark: false,

		SidebarBg:      ui.Hex("#EFEFF2"),
		Bg:             ui.Hex("#F5F5F7"),
		Surface:        ui.Hex("#FFFFFF"),
		SurfaceElev:    ui.Hex("#FFFFFF"),
		SurfaceHover:   ui.RGBA(0, 0, 0, 0.045),
		SurfacePressed: ui.RGBA(0, 0, 0, 0.085),
		SurfaceSubtle:  ui.RGBA(0, 0, 0, 0.045),

		Border:       ui.RGBA(0, 0, 0, 0.085),
		BorderStrong: ui.RGBA(0, 0, 0, 0.14),
		Divider:      ui.RGBA(0, 0, 0, 0.075),

		Text:          ui.Hex("#1D1D1F"),
		TextSecondary: ui.Hex("#515154"),
		TextMuted:     ui.Hex("#86868B"),

		Accent:        ui.Hex("#007AFF"),
		AccentHover:   ui.Hex("#006AE0"),
		AccentPressed: ui.Hex("#005AC2"),
		AccentSoft:    ui.RGBA(0, 122, 255, 0.12),
		AccentText:    ui.Hex("#FFFFFF"),

		SystemBlue:   ui.Hex("#007AFF"),
		SystemIndigo: ui.Hex("#5856D6"),
		SystemPurple: ui.Hex("#AF52DE"),
		SystemRed:    ui.Hex("#FF3B30"),
		SystemOrange: ui.Hex("#FF9500"),
		SystemGreen:  ui.Hex("#34C759"),
		SystemGray:   ui.Hex("#8E8E93"),

		ActionOrange: ui.Hex("#FF9500"),
		Success:      ui.Hex("#34C759"),
		Warning:      ui.Hex("#FF9500"),
		Danger:       ui.Hex("#FF3B30"),
		DangerSoft:   ui.RGBA(255, 59, 48, 0.10),

		Scrim:             ui.RGBA(0, 0, 0, 0.38),
		ToolbarBg:         ui.RGBA(252, 252, 254, 0.96),
		ToolbarBorder:     ui.RGBA(0, 0, 0, 0.13),
		ToolbarInnerRim:   ui.RGBA(255, 255, 255, 0.92),
		ToolbarText:       ui.Hex("#1D1D1F"),
		ToolbarTextMuted:  ui.Hex("#515154"),
		ToolbarHover:      ui.RGBA(0, 0, 0, 0.065),
		ToolbarActiveBg:   ui.RGBA(0, 122, 255, 0.14),
		ToolbarActiveText: ui.Hex("#007AFF"),
		ToolbarDivider:    ui.RGBA(0, 0, 0, 0.10),
		ToolbarShadow:     ui.RGBA(0, 0, 0, 0.18),
		BadgeBg:           ui.RGBA(252, 252, 254, 0.95),
		BadgeBorder:       ui.RGBA(0, 0, 0, 0.13),
		BadgeText:         ui.Hex("#1D1D1F"),
		ShadowColor:       ui.RGBA(0, 0, 0, 0.16),

		RadiusSM: 6,
		RadiusMD: 8,
		RadiusLG: 10,
		RadiusXL: 12,

		SpaceXS: 4,
		SpaceSM: 8,
		SpaceMD: 16,
		SpaceLG: 24,
	}
}

// Dark returns official Apple macOS Sequoia Dark semantic tokens (pure neutral graphite).
func Dark() Tokens {
	return Tokens{
		Dark: true,

		SidebarBg:      ui.Hex("#232325"),
		Bg:             ui.Hex("#1C1C1E"),
		Surface:        ui.Hex("#28282B"),
		SurfaceElev:    ui.Hex("#323236"),
		SurfaceHover:   ui.RGBA(255, 255, 255, 0.065),
		SurfacePressed: ui.RGBA(255, 255, 255, 0.12),
		SurfaceSubtle:  ui.RGBA(255, 255, 255, 0.075),

		Border:       ui.RGBA(255, 255, 255, 0.095),
		BorderStrong: ui.RGBA(255, 255, 255, 0.15),
		Divider:      ui.RGBA(255, 255, 255, 0.08),

		Text:          ui.Hex("#F5F5F7"),
		TextSecondary: ui.Hex("#C7C7CC"),
		TextMuted:     ui.Hex("#8E8E93"),

		Accent:        ui.Hex("#0A84FF"),
		AccentHover:   ui.Hex("#3096FF"),
		AccentPressed: ui.Hex("#0070E0"),
		AccentSoft:    ui.RGBA(10, 132, 255, 0.18),
		AccentText:    ui.Hex("#FFFFFF"),

		SystemBlue:   ui.Hex("#0A84FF"),
		SystemIndigo: ui.Hex("#5E5CE6"),
		SystemPurple: ui.Hex("#BF5AF2"),
		SystemRed:    ui.Hex("#FF453A"),
		SystemOrange: ui.Hex("#FF9F0A"),
		SystemGreen:  ui.Hex("#30D158"),
		SystemGray:   ui.Hex("#8E8E93"),

		ActionOrange: ui.Hex("#FF9F0A"),
		Success:      ui.Hex("#30D158"),
		Warning:      ui.Hex("#FF9F0A"),
		Danger:       ui.Hex("#FF453A"),
		DangerSoft:   ui.RGBA(255, 69, 58, 0.16),

		Scrim:             ui.RGBA(0, 0, 0, 0.56),
		ToolbarBg:         ui.RGBA(32, 32, 35, 0.95),
		ToolbarBorder:     ui.RGBA(255, 255, 255, 0.14),
		ToolbarInnerRim:   ui.RGBA(255, 255, 255, 0.10),
		ToolbarText:       ui.Hex("#F5F5F7"),
		ToolbarTextMuted:  ui.RGBA(245, 245, 247, 0.78),
		ToolbarHover:      ui.RGBA(255, 255, 255, 0.11),
		ToolbarActiveBg:   ui.RGBA(255, 255, 255, 0.20),
		ToolbarActiveText: ui.Hex("#FFFFFF"),
		ToolbarDivider:    ui.RGBA(255, 255, 255, 0.14),
		ToolbarShadow:     ui.RGBA(0, 0, 0, 0.42),
		BadgeBg:           ui.RGBA(28, 28, 30, 0.94),
		BadgeBorder:       ui.RGBA(255, 255, 255, 0.14),
		BadgeText:         ui.Hex("#F5F5F7"),
		ShadowColor:       ui.RGBA(0, 0, 0, 0.44),

		RadiusSM: 6,
		RadiusMD: 8,
		RadiusLG: 10,
		RadiusXL: 12,

		SpaceXS: 4,
		SpaceSM: 8,
		SpaceMD: 16,
		SpaceLG: 24,
	}
}

// For returns Dark() or Light() tokens.
func For(dark bool) Tokens {
	if dark {
		return Dark()
	}
	return Light()
}

// MyGoTheme converts Apple HIG tokens into a native MyGo ui.Theme.
func (t Tokens) MyGoTheme() *ui.Theme {
	base := ui.LightTheme()
	if t.Dark {
		base = ui.DarkTheme()
	}
	base.Dark = t.Dark
	base.Background = t.Bg
	base.Surface = t.SurfaceElev
	base.SurfaceHover = t.SurfaceHover
	base.SurfacePressed = t.SurfacePressed
	base.Border = t.BorderStrong
	base.Text = t.Text
	base.TextMuted = t.TextMuted
	base.Accent = t.Accent
	base.AccentHover = t.AccentHover
	base.AccentPressed = t.AccentPressed
	base.AccentText = t.AccentText
	base.InactiveAccent = t.Accent
	base.Danger = t.Danger
	base.Warning = t.Warning
	base.Success = t.Success
	base.Selection = t.AccentSoft
	base.Focus = t.Accent
	base.FocusRingWidth = 2.5
	base.FocusRingOffset = 1
	base.Inverse = t.BadgeBg
	base.InverseText = t.BadgeText
	base.Radius = t.RadiusSM
	base.Spacing = 4
	base.FontSize = 13
	base.Font = "SF Pro Text, Segoe UI Variable Text, Segoe UI, Microsoft YaHei UI"
	return base
}

// AnnotationSwatches are official Apple System markup colors (matching macOS Preview / Markup).
var AnnotationSwatches = []ui.Color{
	ui.Hex("#FF3B30"), // Apple Red
	ui.Hex("#007AFF"), // Apple Blue
	ui.Hex("#5856D6"), // Apple Indigo
	ui.Hex("#FF9500"), // Apple Orange
	ui.Hex("#34C759"), // Apple Green
	ui.Hex("#AF52DE"), // Apple Purple
	ui.Hex("#1D1D1F"), // Apple Ink
	ui.Hex("#FFFFFF"), // Pure White
}
