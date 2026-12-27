# PinPix Design System — Ceramic Matte (Apple DESIGN.md × Mi Home)

> **Single Source of Truth**: `internal/theme/tokens.go`, `internal/theme/motion.go`, `internal/app/ui_kit.go`.

## 1. Philosophy
- **Reference Baseline**: `awesome-design-md/apple` (`DESIGN.md` — tonal surface separation, zero chrome shadows/bevels, 18px squircles, full-pill CTAs, `#0071E3`/`#2997FF` blue accent, `scale(0.96)` tactile press) fused with **Mi Home (米家)** warm matte porcelain cards, circular soft-tinted icon medallions, and generous breathing room.
- **Anti-Plastic Rule**: Main window cards, buttons, icon wells, keycaps, switches, and segmented controls use **0 drop shadows, 0 glossy inner bevels, and 0 hard borders at rest**. Hierarchy comes from calm tonal surface contrast alone.

## 2. Surfaces & Color Tokens

| Token | Light (Porcelain) | Dark (Obsidian Ceramic) | Role |
|---|---|---|---|
| `Bg` | `#F5F5F7` | `#121214` | Main canvas (Apple parchment / matte obsidian) |
| `SidebarBg` | `#EFEFF2` | `#17171A` | Borderless tonal navigation rail |
| `Surface` | `#FFFFFF` | `#1E1E22` | Borderless 18px matte ceramic cards |
| `SurfaceElev` | `#FFFFFF` | `#28282D` | Active pill, focused input, popovers |
| `SurfaceSubtle` | `#F0F0F3` | `#25252A` | Recessed tracks, circular icon wells, keycaps, stages |
| `Divider` | `rgba(0,0,0,0.048)` | `rgba(255,255,255,0.055)` | Whisper-thin row separator |
| `Text` | `#1D1D1F` | `#F5F5F7` | Primary ink |
| `TextSecondary` | `#58585E` | `#A8A8B2` | Secondary label |
| `TextMuted` | `#8E8E96` | `#73737C` | Metadata & tertiary ink |
| `Accent` | `#0071E3` | `#2997FF` | Single Apple ceramic blue accent |
| `Warning` | `#D9820B` | `#F5A524` | Pass-through / pause states |
| `Danger` | `#E0484D` | `#F26368` | Destructive actions & recording state |

## 3. Geometry & Motion
- **Radii**: `18px` ceramic cards, `16px` secondary cards, `12px` inputs & inner stages, `9999px` buttons, segmented pills, switches, and circular icon wells.
- **Floating Overlays Only**: Capture Liquid Glass toolbar (`plugins/glass`), context menus, HUDs, and toasts retain soft ambient elevation because they physically float above the desktop.
- **Zero-Latency Guarantee**: Capture freeze, marquee drag, annotation strokes, pin dragging, and OCR text selection remain instantaneous.
