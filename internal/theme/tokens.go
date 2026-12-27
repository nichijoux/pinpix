package theme

import (
	"github.com/egoist/mygo/ui"
)

const (
	// FontSans pairs clean system UI faces on Windows with macOS fallbacks.
	FontSans = "Segoe UI Variable Text, Segoe UI, SF Pro Text, Microsoft YaHei UI"
	// FontMono is used for shortcuts, pixel dimensions, paths, versions, and timers.
	FontMono = "Cascadia Mono, Consolas, ui-monospace"
)

// Tokens defines PinPix's warm ceramic design language fusing Apple DESIGN.md
// (tonal surface hierarchy, zero chrome shadows, generous 18px squircles, pill CTAs)
// with Mi Home's calm matte porcelain feel and signature jade-teal accent.
type Tokens struct {
	Dark bool

	// Core Matte Surfaces (depth via tonal separation, never glossy bevels)
	SidebarBg      ui.Color // Soft tonal navigation rail
	Bg             ui.Color // Window canvas (Apple parchment / deep matte obsidian)
	Surface        ui.Color // Borderless matte ceramic card
	SurfaceElev    ui.Color // Active pill / popover / focused input
	SurfaceHover   ui.Color // Gentle hover wash
	SurfacePressed ui.Color // Tactile press wash
	SurfaceSubtle  ui.Color // Recessed matte fill (tracks, chips, icon circles, preview stages)

	// Quiet Dividers & Popover Hairlines
	Border       ui.Color // Subtle hairline for floating overlays / focus transitions
	BorderStrong ui.Color // Stronger hairline for overlays
	Divider      ui.Color // Whisper-soft row divider (Apple divider-soft)
	InnerRim     ui.Color // Subtle edge catch reserved for true floating HUDs only

	// Typography Ink Hierarchy
	Text          ui.Color // Primary ink (#1D1D1F / #F5F5F7)
	TextSecondary ui.Color // Secondary label
	TextMuted     ui.Color // Tertiary / metadata ink

	// Single Restrained Accent (Mi Home Matte Jade-Teal)
	Accent        ui.Color
	AccentHover   ui.Color
	AccentPressed ui.Color
	AccentSoft    ui.Color
	AccentText    ui.Color

	// Semantic Colors
	Success      ui.Color
	SuccessSoft  ui.Color
	Warning      ui.Color
	WarningSoft  ui.Color
	Danger       ui.Color
	DangerSoft   ui.Color
	ActionOrange ui.Color

	// Floating Desktop Overlays (Capture Toolbar, Context Menu, HUDs, Toast)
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
	CardShadow        ui.Color

	// Continuous Squircle Geometry Scale (Apple DESIGN.md + Mi Home)
	RadiusXS   float32 // 6px: quiet keycaps
	RadiusSM   float32 // 8px: menu rows, compact chips
	RadiusMD   float32 // 12px: inputs, inner previews
	RadiusLG   float32 // 16px: secondary cards, popovers
	RadiusXL   float32 // 18px: primary ceramic cards, floating toolbars
	RadiusPill float32 // 9999px: buttons, segmented pills, icon circles, switches

	SpaceXS float32
	SpaceSM float32
	SpaceMD float32
	SpaceLG float32
}

// Light returns warm porcelain matte Light tokens (zero plastic chrome).
func Light() Tokens {
	return Tokens{
		Dark: false,

		SidebarBg:      ui.Hex("#EFEFF2"),
		Bg:             ui.Hex("#F5F5F7"),
		Surface:        ui.Hex("#FFFFFF"),
		SurfaceElev:    ui.Hex("#FFFFFF"),
		SurfaceHover:   ui.RGBA(0, 0, 0, 0.04),
		SurfacePressed: ui.RGBA(0, 0, 0, 0.075),
		SurfaceSubtle:  ui.Hex("#F0F0F3"),

		Border:       ui.RGBA(0, 0, 0, 0.065),
		BorderStrong: ui.RGBA(0, 0, 0, 0.12),
		Divider:      ui.RGBA(0, 0, 0, 0.048),
		InnerRim:     ui.RGBA(255, 255, 255, 0.72),

		Text:          ui.Hex("#1D1D1F"),
		TextSecondary: ui.Hex("#58585E"),
		TextMuted:     ui.Hex("#8E8E96"),

		Accent:        ui.Hex("#24AD8B"),
		AccentHover:   ui.Hex("#1E9B7C"),
		AccentPressed: ui.Hex("#18876B"),
		AccentSoft:    ui.RGBA(36, 173, 139, 0.11),
		AccentText:    ui.Hex("#FFFFFF"),

		Success:      ui.Hex("#24AD8B"),
		SuccessSoft:  ui.RGBA(36, 173, 139, 0.12),
		Warning:      ui.Hex("#D9820B"),
		WarningSoft:  ui.RGBA(217, 130, 11, 0.11),
		Danger:       ui.Hex("#E0484D"),
		DangerSoft:   ui.RGBA(224, 72, 77, 0.10),
		ActionOrange: ui.Hex("#E07A12"),

		Scrim:             ui.RGBA(10, 12, 14, 0.40),
		ToolbarBg:         ui.RGBA(253, 253, 254, 0.96),
		ToolbarBorder:     ui.RGBA(0, 0, 0, 0.08),
		ToolbarInnerRim:   ui.RGBA(255, 255, 255, 0.75),
		ToolbarText:       ui.Hex("#1D1D1F"),
		ToolbarTextMuted:  ui.Hex("#58585E"),
		ToolbarHover:      ui.RGBA(0, 0, 0, 0.055),
		ToolbarActiveBg:   ui.RGBA(36, 173, 139, 0.13),
		ToolbarActiveText: ui.Hex("#1E9B7C"),
		ToolbarDivider:    ui.RGBA(0, 0, 0, 0.075),
		ToolbarShadow:     ui.RGBA(0, 0, 0, 0.14),
		BadgeBg:           ui.RGBA(253, 253, 254, 0.96),
		BadgeBorder:       ui.RGBA(0, 0, 0, 0.09),
		BadgeText:         ui.Hex("#1D1D1F"),
		ShadowColor:       ui.RGBA(0, 0, 0, 0.12),
		CardShadow:        ui.RGBA(0, 0, 0, 0.0),

		RadiusXS:   6,
		RadiusSM:   8,
		RadiusMD:   12,
		RadiusLG:   16,
		RadiusXL:   18,
		RadiusPill: 9999,

		SpaceXS: 4,
		SpaceSM: 8,
		SpaceMD: 16,
		SpaceLG: 24,
	}
}

// Dark returns warm matte obsidian ceramic Dark tokens (Apple tile ladder, zero pure #000).
func Dark() Tokens {
	return Tokens{
		Dark: true,

		SidebarBg:      ui.Hex("#17171A"),
		Bg:             ui.Hex("#121214"),
		Surface:        ui.Hex("#1E1E22"),
		SurfaceElev:    ui.Hex("#28282D"),
		SurfaceHover:   ui.RGBA(255, 255, 255, 0.055),
		SurfacePressed: ui.RGBA(255, 255, 255, 0.095),
		SurfaceSubtle:  ui.Hex("#25252A"),

		Border:       ui.RGBA(255, 255, 255, 0.07),
		BorderStrong: ui.RGBA(255, 255, 255, 0.13),
		Divider:      ui.RGBA(255, 255, 255, 0.055),
		InnerRim:     ui.RGBA(255, 255, 255, 0.06),

		Text:          ui.Hex("#F5F5F7"),
		TextSecondary: ui.Hex("#A8A8B2"),
		TextMuted:     ui.Hex("#73737C"),

		Accent:        ui.Hex("#32C49E"),
		AccentHover:   ui.Hex("#42D1AC"),
		AccentPressed: ui.Hex("#27AE8B"),
		AccentSoft:    ui.RGBA(50, 196, 158, 0.16),
		AccentText:    ui.Hex("#0F1715"),

		Success:      ui.Hex("#32C49E"),
		SuccessSoft:  ui.RGBA(50, 196, 158, 0.16),
		Warning:      ui.Hex("#F5A524"),
		WarningSoft:  ui.RGBA(245, 165, 36, 0.15),
		Danger:       ui.Hex("#F26368"),
		DangerSoft:   ui.RGBA(242, 99, 104, 0.15),
		ActionOrange: ui.Hex("#F5A524"),

		Scrim:             ui.RGBA(6, 7, 9, 0.56),
		ToolbarBg:         ui.RGBA(30, 30, 34, 0.96),
		ToolbarBorder:     ui.RGBA(255, 255, 255, 0.10),
		ToolbarInnerRim:   ui.RGBA(255, 255, 255, 0.07),
		ToolbarText:       ui.Hex("#F5F5F7"),
		ToolbarTextMuted:  ui.Hex("#A8A8B2"),
		ToolbarHover:      ui.RGBA(255, 255, 255, 0.085),
		ToolbarActiveBg:   ui.RGBA(50, 196, 158, 0.20),
		ToolbarActiveText: ui.Hex("#4CD8B4"),
		ToolbarDivider:    ui.RGBA(255, 255, 255, 0.085),
		ToolbarShadow:     ui.RGBA(0, 0, 0, 0.42),
		BadgeBg:           ui.RGBA(26, 26, 30, 0.96),
		BadgeBorder:       ui.RGBA(255, 255, 255, 0.10),
		BadgeText:         ui.Hex("#F5F5F7"),
		ShadowColor:       ui.RGBA(0, 0, 0, 0.44),
		CardShadow:        ui.RGBA(0, 0, 0, 0.0),

		RadiusXS:   6,
		RadiusSM:   8,
		RadiusMD:   12,
		RadiusLG:   16,
		RadiusXL:   18,
		RadiusPill: 9999,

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

// MyGoTheme maps PinPix Ceramic tokens onto MyGo's native ui.Theme.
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
	base.Border = t.Border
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
	base.FocusRingWidth = 2
	base.FocusRingOffset = 1
	base.Inverse = t.BadgeBg
	base.InverseText = t.BadgeText
	base.Radius = t.RadiusMD
	base.Spacing = 4
	base.FontSize = 13
	base.Font = FontSans
	return base
}

// AnnotationSwatches are crisp high-contrast markup colors for screenshots.
var AnnotationSwatches = []ui.Color{
	ui.Hex("#EF4444"), // Crimson
	ui.Hex("#24AD8B"), // Mi Jade
	ui.Hex("#0A7AFF"), // Cobalt
	ui.Hex("#F59E0B"), // Amber
	ui.Hex("#6366F1"), // Indigo
	ui.Hex("#A855F7"), // Violet
	ui.Hex("#1D1D1F"), // Ink
	ui.Hex("#FFFFFF"), // Pure White
}
