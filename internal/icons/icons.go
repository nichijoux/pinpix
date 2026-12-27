package icons

import (
	"bytes"
	"image"
	"image/color"
	"image/png"
	"math"

	"github.com/egoist/mygo/ui"
)

func mustSVG(body string) *ui.SVG {
	src := `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">` + body + `</svg>`
	return ui.MustParseSVG([]byte(src))
}

func mustRawSVG(svg string) *ui.SVG {
	return ui.MustParseSVG([]byte(svg))
}

// Crisp Lucide-style 24x24 geometric vector icons + custom Swiss SVG illustrations.
var (
	// Brand & Rich Illustrations (custom vector graphics to elevate UI polish)
	BrandAperture = mustRawSVG(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
		<path d="M5 9.5V6a1 1 0 0 1 1-1h3.5M19 9.5V6a1 1 0 0 0-1-1h-3.5M5 14.5V18a1 1 0 0 0 1 1h3.5M19 14.5V18a1 1 0 0 1-1 1h-3.5"/>
		<circle cx="12" cy="12" r="2.7" fill="currentColor" stroke="none"/>
	</svg>`)

	EmptyHistoryIllust = mustRawSVG(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 64" fill="none">
		<rect x="14" y="10" width="68" height="44" rx="8" stroke="currentColor" stroke-width="1.5" stroke-dasharray="4 3" opacity="0.38"/>
		<path d="M24 22v-4a2 2 0 0 1 2-2h4M72 22v-4a2 2 0 0 0-2-2h-4M24 42v4a2 2 0 0 0 2 2h4M72 42v4a2 2 0 0 1-2 2h-4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
		<rect x="33" y="23" width="30" height="18" rx="3.5" fill="currentColor" opacity="0.12" stroke="currentColor" stroke-width="1.5"/>
		<circle cx="42" cy="30" r="2.2" fill="currentColor" opacity="0.65"/>
		<path d="M36 39l7-6 5 4 4-3 7 5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" opacity="0.7"/>
	</svg>`)

	AboutHeroIllust = mustRawSVG(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 140 88" fill="none">
		<rect x="8" y="12" width="84" height="58" rx="10" fill="currentColor" opacity="0.08" stroke="currentColor" stroke-width="1.5" opacity="0.35"/>
		<circle cx="20" cy="22" r="2.2" fill="currentColor" opacity="0.4"/>
		<circle cx="28" cy="22" r="2.2" fill="currentColor" opacity="0.4"/>
		<circle cx="36" cy="22" r="2.2" fill="currentColor" opacity="0.4"/>
		<rect x="20" y="32" width="44" height="6" rx="3" fill="currentColor" opacity="0.22"/>
		<rect x="20" y="43" width="32" height="5" rx="2.5" fill="currentColor" opacity="0.14"/>
		<rect x="20" y="53" width="38" height="5" rx="2.5" fill="currentColor" opacity="0.14"/>
		<rect x="64" y="24" width="66" height="52" rx="10" fill="currentColor" opacity="0.14" stroke="currentColor" stroke-width="1.75"/>
		<path d="M76 40v-4a2 2 0 0 1 2-2h4M118 40v-4a2 2 0 0 0-2-2h-4M76 60v4a2 2 0 0 0 2 2h4M118 60v4a2 2 0 0 1-2 2h-4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
		<circle cx="97" cy="50" r="5" fill="currentColor"/>
		<circle cx="118" cy="18" r="5" fill="currentColor" opacity="0.2"/>
		<path d="M118 14v8M114 18h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
	</svg>`)

	// Capture modes
	CaptureRect   = mustSVG(`<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M9 2v2M15 2v2M9 20v2M15 20v2M2 9h2M2 15h2M20 9h2M20 15h2"/>`)
	CaptureFree   = mustSVG(`<path d="M5 17c-1.5-2.5-.5-7 2.5-9.5s7.5-3 10.5-1 2.5 6.5 0 9.5-7 4-10.5 3L5 17z" stroke-dasharray="3 2.5"/>`)
	CapturePoly   = mustSVG(`<polygon points="12 3 20 8.5 17.5 19 6.5 19 4 8.5"/>`)
	CaptureFull   = mustSVG(`<path d="M4 9V5a1 1 0 0 1 1-1h4M20 9V5a1 1 0 0 0-1-1h-4M4 15v4a1 1 0 0 0 1 1h4M20 15v4a1 1 0 0 1-1 1h-4"/>`)
	CaptureScroll = mustSVG(`<rect x="5" y="3" width="14" height="18" rx="2"/><path d="M12 7v10M9 14l3 3 3-3"/>`)
	CaptureRecord = mustSVG(`<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.5" fill="currentColor" stroke="none"/>`)
	CaptureDelay  = mustSVG(`<circle cx="12" cy="13" r="8"/><path d="M12 9v4l2.5 1.5M9 2h6"/>`)

	// Annotation tools (14 PixPin tools)
	ToolSelect     = mustSVG(`<path d="M5 3l13 8-6 1.5L9.5 19 5 3z"/>`)
	ToolRect       = mustSVG(`<rect x="4" y="5" width="16" height="14" rx="1.5"/>`)
	ToolEllipse    = mustSVG(`<ellipse cx="12" cy="12" rx="8.5" ry="6.5"/>`)
	ToolSpotlight  = mustSVG(`<circle cx="12" cy="12" r="9" opacity=".35"/><circle cx="12" cy="12" r="4.5"/>`)
	ToolArrow      = mustSVG(`<path d="M5 19L19 5M11 5h8v8"/>`)
	ToolPolyline   = mustSVG(`<polyline points="4 17 9 8 15 15 20 6"/><circle cx="4" cy="17" r="1.2" fill="currentColor"/><circle cx="20" cy="6" r="1.2" fill="currentColor"/>`)
	ToolBrush      = mustSVG(`<path d="M4 20c2 0 4-1 5-3l10-10a2.1 2.1 0 0 0-3-3L6 14c-2 1-2 4-2 6z"/>`)
	ToolHighlight  = mustSVG(`<path d="M9 11l-6 6v3h3l6-6M22 12l-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4"/>`)
	ToolMagnifier  = mustSVG(`<circle cx="10.5" cy="10.5" r="6.5"/><path d="M20 20l-4.5-4.5M10.5 7.5v6M7.5 10.5h6"/>`)
	ToolText       = mustSVG(`<path d="M5 6V4h14v2M12 4v16M9 20h6"/>`)
	ToolWatermark  = mustSVG(`<path d="M4 16l4-8 4 8M5.2 13.5h5.6M15 9l5 5M20 9l-5 5" opacity=".85"/><rect x="3" y="4" width="18" height="16" rx="2" stroke-dasharray="2.5 2.5"/>`)
	ToolStep       = mustSVG(`<circle cx="12" cy="12" r="9"/><path d="M10.5 9.5L12 8v8M10 16h4"/>`)
	ToolMosaic     = mustSVG(`<rect x="4" y="4" width="5" height="5" fill="currentColor" stroke="none"/><rect x="14" y="4" width="5" height="5" fill="currentColor" stroke="none"/><rect x="9" y="9" width="5" height="5" fill="currentColor" stroke="none"/><rect x="4" y="14" width="5" height="5" fill="currentColor" stroke="none"/><rect x="14" y="14" width="5" height="5" fill="currentColor" stroke="none"/><rect x="3.5" y="3.5" width="17" height="17" rx="2"/>`)
	ToolAutoMosaic = mustSVG(`<path d="M12 3l1.8 4.2L18 9l-4.2 1.8L12 15l-1.8-4.2L6 9l4.2-1.8L12 3z"/><path d="M5 19h14M7 16h3M14 16h3"/>`)
	ToolEraser     = mustSVG(`<path d="M7 20h13M4.5 15.5l8-8a2.1 2.1 0 0 1 3 0l4 4a2.1 2.1 0 0 1 0 3l-5.5 5.5H8.5l-4-4.5z"/>`)
	ToolRuler      = mustSVG(`<path d="M3 16L16 3l5 5L8 21 3 16zM9 10l2 2M12 7l2 2M6 13l2 2"/>`)

	// Actions, Navigation & Architecture Icons
	Undo        = mustSVG(`<path d="M9 14L4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>`)
	Redo        = mustSVG(`<path d="M15 14l5-5-5-5"/><path d="M20 9H9.5a5.5 5.5 0 0 0 0 11H13"/>`)
	Pin         = mustSVG(`<path d="M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V17h14v-1.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6a1 1 0 0 1 1-1h.5V3h-9v2H8a1 1 0 0 1 1 1v4.76z"/>`)
	Copy        = mustSVG(`<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>`)
	Save        = mustSVG(`<path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"/><polyline points="17 21 17 13 7 13 7 21"/><polyline points="7 3 7 8 15 8"/>`)
	Check       = mustSVG(`<polyline points="20 6 9 17 4 12"/>`)
	Close       = mustSVG(`<path d="M18 6L6 18M6 6l12 12"/>`)
	OCR         = mustSVG(`<path d="M4 7V5a1 1 0 0 1 1-1h2M17 4h2a1 1 0 0 1 1 1v2M20 17v2a1 1 0 0 1-1 1h-2M7 20H5a1 1 0 0 1-1-1v-2M8 9h8M12 9v7"/>`)
	Translate   = mustSVG(`<path d="M4 5h9M8.5 3v2M11 5c0 4.5-3 8-7 9.5M6 8.5c1.2 2.2 3 4 5.5 5.2M13.5 20l4-10 4 10M14.8 17h5.4"/>`)
	QRCode      = mustSVG(`<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><path d="M14 14h3v3h-3zM18 18h3v3h-3zM14 20h2M20 14h1"/>`)
	Table       = mustSVG(`<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 10h18M3 15h18M9 4v16M15 4v16"/>`)
	Formula     = mustSVG(`<path d="M18 4H6l6 8-6 8h12"/>`)
	Document    = mustSVG(`<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><path d="M8 13h8M8 17h5"/>`)
	ColorDrop   = mustSVG(`<path d="M12 2.69l5.66 5.66a8 8 0 1 1-11.31 0z"/>`)
	Settings    = mustSVG(`<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>`)
	History     = mustSVG(`<path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5M12 7v5l3 2"/>`)
	Keyboard    = mustSVG(`<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h.01M10 9h.01M14 9h.01M18 9h.01M6 13h.01M18 13h.01M9 15h6"/>`)
	Sparkles    = mustSVG(`<path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/><path d="M19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8L19 16z"/>`)
	Info        = mustSVG(`<circle cx="12" cy="12" r="9"/><path d="M12 16v-4M12 8h.01"/>`)
	Cpu         = mustSVG(`<rect x="5" y="5" width="14" height="14" rx="2"/><rect x="9" y="9" width="6" height="6" rx="1"/><path d="M9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"/>`)
	ShieldCheck = mustSVG(`<path d="M12 3l7 3v5c0 4.5-3 8.2-7 10-4-1.8-7-5.5-7-10V6l7-3z"/><path d="M9 12l2 2 4-4"/>`)
	Zap         = mustSVG(`<polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/>`)
	Layers      = mustSVG(`<polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 12 12 17 22 12"/><polyline points="2 17 12 22 22 17"/>`)
	Folder      = mustSVG(`<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z"/>`)
	Sun         = mustSVG(`<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/>`)
	Moon        = mustSVG(`<path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/>`)
	Rotate      = mustSVG(`<path d="M21 12a9 9 0 1 1-2.64-6.36L21 8"/><path d="M21 3v5h-5"/>`)
	FlipH       = mustSVG(`<path d="M12 3v18M8 7L3 12l5 5V7zM16 7l5 5-5 5V7z"/>`)
	Ghost       = mustSVG(`<path d="M9 10h.01M15 10h.01M12 2a8 8 0 0 0-8 8v12l3-3 2.5 2.5L12 19l2.5 2.5L17 19l3 3V10a8 8 0 0 0-8-8z"/>`)
	Eye         = mustSVG(`<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z"/><circle cx="12" cy="12" r="3"/>`)
	Pause       = mustSVG(`<rect x="6" y="4" width="4" height="16" rx="1"/><rect x="14" y="4" width="4" height="16" rx="1"/>`)
	Play        = mustSVG(`<polygon points="6 4 20 12 6 20 6 4"/>`)
	Stop        = mustSVG(`<rect x="5" y="5" width="14" height="14" rx="2"/>`)
	Scissors    = mustSVG(`<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M20 4L8.12 15.88M14.47 14.48L20 20M8.12 8.12L12 12"/>`)
	Trash       = mustSVG(`<path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6"/>`)
	Upload      = mustSVG(`<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12"/>`)
	Download    = mustSVG(`<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3"/>`)
	More        = mustSVG(`<circle cx="5" cy="12" r="1.5" fill="currentColor"/><circle cx="12" cy="12" r="1.5" fill="currentColor"/><circle cx="19" cy="12" r="1.5" fill="currentColor"/>`)
	Plus        = mustSVG(`<path d="M12 5v14M5 12h14"/>`)
	Globe       = mustSVG(`<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14.5 14.5 0 0 1 0 18M12 3a14.5 14.5 0 0 0 0 18"/>`)
)

// AppIconPNG procedurally generates PinPix's crisp Swiss Cobalt-Indigo brand icon
// (rounded squircle + 4-corner viewfinder aperture + central pin dot) using straight-alpha NRGBA.
func AppIconPNG(size int) []byte {
	if size < 16 {
		size = 64
	}
	img := image.NewNRGBA(image.Rect(0, 0, size, size))
	fs := float64(size)
	cx, cy := fs/2, fs/2
	rad := fs * 0.23
	pad := fs * 0.06
	inner := fs/2 - pad

	// Matte Mi Home Jade-Teal ceramic squircle (#32C49E -> #1E9B7C)
	for y := 0; y < size; y++ {
		for x := 0; x < size; x++ {
			px := float64(x) + 0.5
			py := float64(y) + 0.5
			d := roundedBoxSDF(px-cx, py-cy, inner, inner, rad)
			if d > 1.0 {
				continue
			}
			alpha := clamp01(0.5 - d)
			t := clamp01(py / fs)
			r := lerp(50, 28, t)
			g := lerp(196, 152, t)
			b := lerp(158, 122, t)

			// Draw clean white 4-corner viewfinder aperture + central precision pin dot
			nx := (px - cx) / (fs * 0.32)
			ny := (py - cy) / (fs * 0.32)
			stroke := 0.17
			ax, ay := math.Abs(nx), math.Abs(ny)
			inCorner := ax <= 1.0 && ay <= 1.0 &&
				((ax >= 1.0-stroke && ay >= 0.44) || (ay >= 1.0-stroke && ax >= 0.44))
			dotDist := math.Hypot(nx, ny)
			if inCorner || dotDist <= 0.25 {
				r, g, b = 255, 255, 255
			}
			img.SetNRGBA(x, y, color.NRGBA{
				R: uint8(r + 0.5),
				G: uint8(g + 0.5),
				B: uint8(b + 0.5),
				A: uint8(alpha*255 + 0.5),
			})
		}
	}
	var buf bytes.Buffer
	_ = png.Encode(&buf, img)
	return buf.Bytes()
}

func roundedBoxSDF(x, y, bx, by, r float64) float64 {
	qx := math.Abs(x) - bx + r
	qy := math.Abs(y) - by + r
	return math.Hypot(math.Max(qx, 0), math.Max(qy, 0)) + math.Min(math.Max(qx, qy), 0) - r
}

func clamp01(v float64) float64 {
	if v < 0 {
		return 0
	}
	if v > 1 {
		return 1
	}
	return v
}

func lerp(a, b, t float64) float64 {
	return a + (b-a)*t
}
