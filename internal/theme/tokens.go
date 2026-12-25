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

// Tokens defines PinPix's unified Precision Studio design language:
// ceramic-neutral Light mode (#F4F4F6), deep graphite Dark mode (#111214, never pure #000),
// 1px specular top rims for physical surface hierarchy, and restrained cobalt accent.
type Tokens struct {
	Dark bool

	// Core Window & Card Surfaces
	SidebarBg      ui.Color // Translucent Mica-friendly navigation rail base
	Bg             ui.Color // Main canvas background
	Surface        ui.Color // Grouped card / primary surface
	SurfaceElev    ui.Color // Elevated control / popover / active chip
	SurfaceHover   ui.Color // Hover fill
	SurfacePressed ui.Color // Active press fill
	SurfaceSubtle  ui.Color // Recessed track / input / keycap / preview stage

	// Hairline Borders & Top Specular Rim
	Border       ui.Color // Card & control 1px hairline
	BorderStrong ui.Color // Interactive / focused hairline
	Divider      ui.Color // Hairline row separator
	InnerRim     ui.Color // 1px top specular highlight on cards & elevated surfaces

	// Typography Ink Hierarchy
	Text          ui.Color // Primary ink
	TextSecondary ui.Color // Body / secondary label
	TextMuted     ui.Color // Tertiary / metadata / keycap ink

	// Punctuation Accent (Cobalt)
	Accent        ui.Color
	AccentHover   ui.Color
	AccentPressed ui.Color
	AccentSoft    ui.Color
	AccentText    ui.Color

	// Semantic Colors (restrained saturation)
	Success      ui.Color
	SuccessSoft  ui.Color
	Warning      ui.Color
	WarningSoft  ui.Color
	Danger       ui.Color
	DangerSoft   ui.Color
	ActionOrange ui.Color

	// Floating HUD, Capture Toolbar, Context Menu & Toast Surfaces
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

	// Unified Geometry Scale
	RadiusXS   float32 // 4px: keycaps
	RadiusSM   float32 // 6px: compact buttons, menu rows, inner chips
	RadiusMD   float32 // 8px: inputs, segmented tracks, buttons
	RadiusLG   float32 // 10px: grouped cards, popovers, pin frames
	RadiusXL   float32 // 12px: floating toolbars, preview stages
	RadiusPill float32 // 9999px: capsules, switches, badges

	SpaceXS float32
	SpaceSM float32
	SpaceMD float32
	SpaceLG float32
}

// Light returns PinPix's ceramic-neutral Light tokens.
func Light() Tokens {
	return Tokens{
		Dark: false,

		SidebarBg:      ui.Hex("#ECECEF"),
		Bg:             ui.Hex("#F4F4F6"),
		Surface:        ui.Hex("#FFFFFF"),
		SurfaceElev:    ui.Hex("#FFFFFF"),
		SurfaceHover:   ui.RGBA(0, 0, 0, 0.045),
		SurfacePressed: ui.RGBA(0, 0, 0, 0.085),
		SurfaceSubtle:  ui.Hex("#EAEAEF"),

		Border:       ui.RGBA(0, 0, 0, 0.08),
		BorderStrong: ui.RGBA(0, 0, 0, 0.14),
		Divider:      ui.RGBA(0, 0, 0, 0.065),
		InnerRim:     ui.RGBA(255, 255, 255, 0.88),

		Text:          ui.Hex("#141416"),
		TextSecondary: ui.Hex("#565660"),
		TextMuted:     ui.Hex("#868692"),

		Accent:        ui.Hex("#0A7AFF"),
		AccentHover:   ui.Hex("#006AE6"),
		AccentPressed: ui.Hex("#0059C4"),
		AccentSoft:    ui.RGBA(10, 122, 255, 0.11),
		AccentText:    ui.Hex("#FFFFFF"),

		Success:      ui.Hex("#1FA35B"),
		SuccessSoft:  ui.RGBA(31, 163, 91, 0.12),
		Warning:      ui.Hex("#D9820B"),
		WarningSoft:  ui.RGBA(217, 130, 11, 0.12),
		Danger:       ui.Hex("#DF3F46"),
		DangerSoft:   ui.RGBA(223, 63, 70, 0.10),
		ActionOrange: ui.Hex("#E07A12"),

		Scrim:             ui.RGBA(8, 10, 14, 0.42),
		ToolbarBg:         ui.RGBA(252, 252, 254, 0.95),
		ToolbarBorder:     ui.RGBA(0, 0, 0, 0.11),
		ToolbarInnerRim:   ui.RGBA(255, 255, 255, 0.92),
		ToolbarText:       ui.Hex("#141416"),
		ToolbarTextMuted:  ui.Hex("#565660"),
		ToolbarHover:      ui.RGBA(0, 0, 0, 0.06),
		ToolbarActiveBg:   ui.RGBA(10, 122, 255, 0.13),
		ToolbarActiveText: ui.Hex("#0A7AFF"),
		ToolbarDivider:    ui.RGBA(0, 0, 0, 0.09),
		ToolbarShadow:     ui.RGBA(0, 0, 0, 0.16),
		BadgeBg:           ui.RGBA(252, 252, 254, 0.95),
		BadgeBorder:       ui.RGBA(0, 0, 0, 0.12),
		BadgeText:         ui.Hex("#141416"),
		ShadowColor:       ui.RGBA(0, 0, 0, 0.14),
		CardShadow:        ui.RGBA(0, 0, 0, 0.055),

		RadiusXS:   4,
		RadiusSM:   6,
		RadiusMD:   8,
		RadiusLG:   10,
		RadiusXL:   12,
		RadiusPill: 9999,

		SpaceXS: 4,
		SpaceSM: 8,
		SpaceMD: 16,
		SpaceLG: 24,
	}
}

// Dark returns PinPix's deep graphite Dark tokens (milled-aluminum layering, zero pure #000).
func Dark() Tokens {
	return Tokens{
		Dark: true,

		SidebarBg:      ui.Hex("#16171A"),
		Bg:             ui.Hex("#111214"),
		Surface:        ui.Hex("#1B1D21"),
		SurfaceElev:    ui.Hex("#23262B"),
		SurfaceHover:   ui.RGBA(255, 255, 255, 0.065),
		SurfacePressed: ui.RGBA(255, 255, 255, 0.11),
		SurfaceSubtle:  ui.Hex("#15171A"),

		Border:       ui.RGBA(255, 255, 255, 0.085),
		BorderStrong: ui.RGBA(255, 255, 255, 0.15),
		Divider:      ui.RGBA(255, 255, 255, 0.065),
		InnerRim:     ui.RGBA(255, 255, 255, 0.075),

		Text:          ui.Hex("#F2F3F5"),
		TextSecondary: ui.Hex("#A1A6B2"),
		TextMuted:     ui.Hex("#6E7380"),

		Accent:        ui.Hex("#3B93FF"),
		AccentHover:   ui.Hex("#54A3FF"),
		AccentPressed: ui.Hex("#247CE8"),
		AccentSoft:    ui.RGBA(59, 147, 255, 0.17),
		AccentText:    ui.Hex("#FFFFFF"),

		Success:      ui.Hex("#30C476"),
		SuccessSoft:  ui.RGBA(48, 196, 118, 0.15),
		Warning:      ui.Hex("#F5A524"),
		WarningSoft:  ui.RGBA(245, 165, 36, 0.15),
		Danger:       ui.Hex("#F25C62"),
		DangerSoft:   ui.RGBA(242, 92, 98, 0.15),
		ActionOrange: ui.Hex("#F5A524"),

		Scrim:             ui.RGBA(5, 6, 9, 0.58),
		ToolbarBg:         ui.RGBA(27, 29, 34, 0.95),
		ToolbarBorder:     ui.RGBA(255, 255, 255, 0.12),
		ToolbarInnerRim:   ui.RGBA(255, 255, 255, 0.085),
		ToolbarText:       ui.Hex("#F2F3F5"),
		ToolbarTextMuted:  ui.Hex("#A1A6B2"),
		ToolbarHover:      ui.RGBA(255, 255, 255, 0.095),
		ToolbarActiveBg:   ui.RGBA(59, 147, 255, 0.22),
		ToolbarActiveText: ui.Hex("#66ACFF"),
		ToolbarDivider:    ui.RGBA(255, 255, 255, 0.10),
		ToolbarShadow:     ui.RGBA(0, 0, 0, 0.44),
		BadgeBg:           ui.RGBA(24, 26, 31, 0.95),
		BadgeBorder:       ui.RGBA(255, 255, 255, 0.12),
		BadgeText:         ui.Hex("#F2F3F5"),
		ShadowColor:       ui.RGBA(0, 0, 0, 0.46),
		CardShadow:        ui.RGBA(0, 0, 0, 0.30),

		RadiusXS:   4,
		RadiusSM:   6,
		RadiusMD:   8,
		RadiusLG:   10,
		RadiusXL:   12,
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

// MyGoTheme maps PinPix Precision tokens onto MyGo's native ui.Theme.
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
	base.FocusRingWidth = 2
	base.FocusRingOffset = 1
	base.Inverse = t.BadgeBg
	base.InverseText = t.BadgeText
	base.Radius = t.RadiusSM
	base.Spacing = 4
	base.FontSize = 13
	base.Font = FontSans
	return base
}

// AnnotationSwatches are crisp high-contrast markup colors for screenshots.
var AnnotationSwatches = []ui.Color{
	ui.Hex("#EF4444"), // Crimson
	ui.Hex("#0A7AFF"), // Cobalt
	ui.Hex("#6366F1"), // Indigo
	ui.Hex("#F59E0B"), // Amber
	ui.Hex("#10B981"), // Emerald
	ui.Hex("#A855F7"), // Violet
	ui.Hex("#141416"), // Obsidian
	ui.Hex("#FFFFFF"), // Pure White
}
