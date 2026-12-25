package theme

import (
	"time"

	"github.com/egoist/mygo/ui"
)

// Physics-tuned motion presets calibrated to PinPix's Delight-Impact budget:
// frequent actions stay crisp and zero-overshoot; transient surfaces and state
// transitions carry subtle spring momentum. MyGo automatically honors ReduceMotion.
var (
	// MotionTap drives tactile press compression (scale 0.97) with instant recovery.
	MotionTap = ui.Animation{
		Spring: ui.SpringOptions{
			Duration: 130 * time.Millisecond,
			Bounce:   0,
		},
	}

	// MotionNav drives sliding selection indicators (sidebar rail, segmented controls).
	MotionNav = ui.Animation{
		Spring: ui.SpringOptions{
			Duration: 210 * time.Millisecond,
			Bounce:   0.06,
		},
		Oklab: true,
	}

	// MotionSwitch drives toggle knobs and track color blends.
	MotionSwitch = ui.Animation{
		Spring: ui.SpringOptions{
			Duration: 190 * time.Millisecond,
			Bounce:   0.12,
		},
		Oklab: true,
	}

	// MotionPopover drives capture sub-bars, menus, and dropdown panels.
	MotionPopover = ui.Animation{
		Spring: ui.SpringOptions{
			Duration: 200 * time.Millisecond,
			Bounce:   0.08,
		},
	}

	// MotionSurface drives list reflows, collapsible status bars, and color transitions.
	MotionSurface = ui.Animation{
		Spring: ui.SpringOptions{
			Duration: 230 * time.Millisecond,
			Bounce:   0.02,
		},
		Oklab: true,
	}

	// MotionFade drives non-spatial opacity crossfades (still animates under ReduceMotion).
	MotionFade = ui.Animation{
		Duration:  160 * time.Millisecond,
		Ease:      ui.EaseOut,
		NonMotion: true,
	}

	// MotionPage drives directional tab view transitions inside the main panel.
	MotionPage = ui.Animation{
		Spring: ui.SpringOptions{
			Duration: 250 * time.Millisecond,
			Bounce:   0.04,
		},
	}

	// MotionPageEnter settles tab content cleanly without heavy sliding.
	MotionPageEnter = ui.ElementTransition{
		Duration: 160 * time.Millisecond,
		Ease:     ui.EaseOut,
		Enter:    &ui.Motion{Y: 5, Opacity: 0},
	}

	// MotionPopoverTransition animates floating sub-bars appearing below/above anchors.
	MotionPopoverTransition = ui.ElementTransition{
		Animation:    &MotionPopover,
		ExitDuration: 110 * time.Millisecond,
		ExitEase:     ui.EaseIn,
		Enter:        &ui.Motion{Y: -6, Scale: 0.97, Opacity: 0},
		Exit:         &ui.Motion{Y: -4, Scale: 0.98, Opacity: 0},
	}

	// MotionCollapseTransition smoothly reveals/hides status banners and list rows.
	MotionCollapseTransition = ui.ElementTransition{
		Animation:    &MotionSurface,
		ExitDuration: 140 * time.Millisecond,
		ExitEase:     ui.EaseIn,
		Enter:        &ui.Motion{Collapse: true, Opacity: 0},
		Exit:         &ui.Motion{Collapse: true, Opacity: 0},
	}

	// MotionColorTransition smooths interactive hover/active background and border states.
	MotionColorTransition = ui.ElementTransition{
		Duration: 120 * time.Millisecond,
		Ease:     ui.EaseOut,
		Colors:   true,
	}
)

// PressPose returns a restrained tactile press scale for buttons and cards.
func PressPose(pressed bool, disabled bool) ui.Pose {
	if pressed && !disabled {
		return ui.Pose{Scale: 0.975}
	}
	return ui.Pose{Scale: 1}
}

// LiftPose returns a subtle micro-lift on hover and compression on press for cards.
func LiftPose(hovered, pressed bool) ui.Pose {
	if pressed {
		return ui.Pose{Scale: 0.985}
	}
	if hovered {
		return ui.Pose{Y: -1.5, Scale: 1}
	}
	return ui.Pose{Scale: 1}
}
