# PinPix Design System — Precision Studio

> **Single Source of Truth**: `internal/theme/tokens.go`, `internal/theme/motion.go`, `internal/app/ui_kit.go`.

## 1. Philosophy
- **Audience**: Developers, designers, and keyboard-first power users.
- **Visual Direction**: Native precision instrument (CleanShot X / Raycast / Linear / Things 3).
- **Copy Discipline**: Zero fluff, zero decorative English eyebrows, zero redundant explanatory subtitles under self-evident labels. Subtitles carry live state, paths, or counts only.

## 2. Surfaces & Color Tokens

| Token | Light | Dark | Role |
|---|---|---|---|
| `Bg` | `#F4F4F6` | `#111214` | Main canvas (never pure `#000000`) |
| `SidebarBg` | `#ECECEF` | `#16171A` | Left navigation rail (Windows 11 Mica) |
| `Surface` | `#FFFFFF` | `#1B1D21` | Grouped cards & primary containers |
| `SurfaceElev` | `#FFFFFF` | `#23262B` | Active segmented chip, popovers, controls |
| `SurfaceSubtle` | `#EAEAEF` | `#15171A` | Recessed tracks, inputs, keycaps, preview stages |
| `Border` | `rgba(0,0,0,0.08)` | `rgba(255,255,255,0.085)` | 1px hairline border |
| `InnerRim` | `rgba(255,255,255,0.88)` | `rgba(255,255,255,0.075)` | 1px top specular edge |
| `Text` | `#141416` | `#F2F3F5` | Primary ink |
| `TextSecondary` | `#565660` | `#A1A6B2` | Secondary label |
| `TextMuted` | `#868692` | `#6E7380` | Metadata & tertiary ink |
| `Accent` | `#0A7AFF` | `#3B93FF` | Primary CTA, active indicators, selection frame |
| `Success` | `#1FA35B` | `#30C476` | Ready / success states |
| `Warning` | `#D9820B` | `#F5A524` | Pass-through / pause states |
| `Danger` | `#DF3F46` | `#F25C62` | Destructive actions & recording state |

## 3. Materials & Motion Budget
- **Main & Tool Windows**: Windows 11 `VibrancyMica` + `glass.ScrollEdge` fade.
- **Capture Overlay Toolbars**: `plugins/glass` Liquid Glass over frozen screen capture (auto-degrades under `ReduceTransparency`).
- **Springs**:
  - `MotionTap` (130ms, bounce 0): tactile `scale(0.975)` press compression.
  - `MotionNav` (210ms, bounce 0.06, Oklab): `Match` sliding indicator for sidebar & segmented controls.
  - `MotionSwitch` (190ms, bounce 0.12, Oklab): pill toggle knob & track transition.
  - `MotionPopover` (200ms, bounce 0.08): capture sub-bars, menus, dropdowns, toasts.
- **Zero-Latency Guarantee**: Capture freeze, marquee drag, annotation strokes, pin dragging, and direct OCR text selection never wait on transitions.
