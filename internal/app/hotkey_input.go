package app

import (
	"fmt"
	"strings"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/theme"
)

// formatKeyEvent maps a MyGo ui.InputEvent keydown into a canonical accelerator string
// accepted by mygo.GlobalShortcut.Register (e.g. "Ctrl+Shift+A", "Alt+1", "F1").
// Returns ("", preview, false) when only modifier keys are held.
func formatKeyEvent(ev ui.InputEvent) (accel string, preview string, complete bool, errHint string) {
	var mods []string
	if (ev.Mods & ui.Ctrl) != 0 {
		mods = append(mods, "Ctrl")
	}
	if (ev.Mods & ui.Alt) != 0 {
		mods = append(mods, "Alt")
	}
	if (ev.Mods & ui.Shift) != 0 {
		mods = append(mods, "Shift")
	}
	if (ev.Mods & ui.Super) != 0 {
		mods = append(mods, "Super")
	}

	keyName, isFnKey := keyToAcceleratorName(ev.Key)
	if keyName == "" {
		if len(mods) > 0 {
			return "", strings.Join(mods, " + ") + " + …", false, ""
		}
		return "", "", false, ""
	}

	if len(mods) == 0 && !isFnKey {
		return "", "", false, "hk.need_mod_hint"
	}

	parts := append(mods, keyName)
	return strings.Join(parts, "+"), "", true, ""
}

func keyToAcceleratorName(k ui.Key) (name string, isFunctionKey bool) {
	switch {
	case k >= ui.KeyA && k <= ui.KeyZ:
		return string(rune('A' + (k - ui.KeyA))), false
	case k >= ui.Key0 && k <= ui.Key9:
		return string(rune('0' + (k - ui.Key0))), false
	case k >= ui.KeyF1 && k <= ui.KeyF12:
		return fmt.Sprintf("F%d", int(k-ui.KeyF1)+1), true
	}
	switch k {
	case ui.KeySpace:
		return "Space", false
	case ui.KeyTab:
		return "Tab", false
	case ui.KeyEnter:
		return "Enter", false
	case ui.KeyInsert:
		return "Insert", false
	case ui.KeyHome:
		return "Home", false
	case ui.KeyEnd:
		return "End", false
	case ui.KeyPageUp:
		return "PageUp", false
	case ui.KeyPageDown:
		return "PageDown", false
	case ui.KeyUp:
		return "Up", false
	case ui.KeyDown:
		return "Down", false
	case ui.KeyLeft:
		return "Left", false
	case ui.KeyRight:
		return "Right", false
	case ui.KeyMinus:
		return "-", false
	case ui.KeyEqual:
		return "=", false
	case ui.KeyBracketLeft:
		return "[", false
	case ui.KeyBracketRight:
		return "]", false
	case ui.KeyBackslash:
		return "\\", false
	case ui.KeySemicolon:
		return ";", false
	case ui.KeyQuote:
		return "'", false
	case ui.KeyComma:
		return ",", false
	case ui.KeyPeriod:
		return ".", false
	case ui.KeySlash:
		return "/", false
	case ui.KeyBackquote:
		return "`", false
	default:
		return "", false
	}
}

func (a *App) startHotkeyRecording(id string, target *string) {
	a.recordingHotkeyID = id
	a.recordingTarget = target
	a.recordingPreview = ""
	a.recordingHint = ""
	// Temporarily unregister global hotkeys so pressing existing bindings records cleanly.
	if mygo.App.IsReady() {
		mygo.GlobalShortcut.UnregisterAll()
	}
}

func (a *App) stopHotkeyRecording(restoreHotkeys bool) {
	wasRecording := a.recordingHotkeyID != "" || a.recordingTarget != nil
	a.recordingHotkeyID = ""
	a.recordingTarget = nil
	a.recordingPreview = ""
	a.recordingHint = ""
	if restoreHotkeys && wasRecording {
		a.registerHotkeys()
	}
}

// handleHotkeyRecorderEvent processes real key presses when a hotkey recorder slot is active.
func (a *App) handleHotkeyRecorderEvent(ev ui.InputEvent) bool {
	if a.recordingHotkeyID == "" || a.recordingTarget == nil {
		return false
	}
	switch ev.Kind {
	case ui.InputKeyDown:
		if ev.Key == ui.KeyEscape {
			a.stopHotkeyRecording(true)
			return true
		}
		if (ev.Key == ui.KeyBackspace || ev.Key == ui.KeyDelete) && ev.Mods == 0 {
			*a.recordingTarget = ""
			a.stopHotkeyRecording(false)
			a.saveSettings()
			a.registerHotkeys()
			a.rebuildTrayMenu()
			a.ShowToast(a.T("toast.hk_cleared"))
			return true
		}
		accel, preview, complete, hintKey := formatKeyEvent(ev)
		if hintKey != "" {
			a.recordingHint = a.T(hintKey)
			a.recordingPreview = ""
			return true
		}
		if !complete {
			if preview != "" {
				a.recordingPreview = preview
				a.recordingHint = ""
			}
			return true
		}
		*a.recordingTarget = accel
		a.stopHotkeyRecording(false)
		a.saveSettings()
		a.registerHotkeys()
		a.rebuildTrayMenu()
		a.ShowToast(a.T("toast.hk_bound", accel))
		return true

	case ui.InputKeyUp:
		// Reset live modifier preview when user releases modifiers without finishing
		if ev.Mods == 0 && a.recordingPreview != "" {
			a.recordingPreview = ""
		}
		return true
	}
	return false
}

// renderHotkeyRecorder renders a borderless matte click-to-record shortcut pill
// that reveals an Accent ring only while actively recording.
func (a *App) renderHotkeyRecorder(c *ui.Context, tk theme.Tokens, id, label string, target *string) {
	recording := a.recordingHotkeyID == id
	bg := tk.SurfaceSubtle
	bdr := ui.Transparent
	if recording {
		bg = tk.AccentSoft
		bdr = tk.Accent
	}

	box := ui.Row(c).
		Width(uiControlWidth).
		Height(34).
		PaddingX(12).
		Gap(8).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Radius(tk.RadiusMD).
		Background(bg).
		Border(1.5, bdr).
		Focusable().
		Cursor(ui.CursorPointer).
		Role(ui.RoleButton).
		Label(a.T("hk.set_label", label)).
		Transition(theme.MotionColorTransition).
		HandleInput(func(ev ui.InputEvent) bool {
			if a.recordingHotkeyID == id && (ev.Kind == ui.InputKeyDown || ev.Kind == ui.InputKeyUp) {
				return true
			}
			return false
		}).
		Children(func() {
			if recording {
				prompt := a.T("hk.press_prompt")
				col := tk.Accent
				if a.recordingHint != "" {
					prompt = a.recordingHint
					col = tk.Danger
				} else if a.recordingPreview != "" {
					prompt = a.recordingPreview
				}
				t := ui.Text(c, prompt).Grow(1).Shrink(1).SingleLine().FontSize(11.5).FontWeight(500).TextColor(col)
				if a.recordingPreview != "" {
					t.Font(theme.FontMono)
				}
				ui.Row(c).
					Height(20).
					PaddingX(6).
					AlignItems(ui.Center).
					Radius(tk.RadiusPill).
					Background(tk.SurfaceElev).
					Children(func() {
						ui.Text(c, a.T("hk.esc_cancel")).SingleLine().Font(theme.FontMono).FontSize(10).TextColor(tk.TextMuted)
					})
				return
			}

			val := strings.TrimSpace(*target)
			if val == "" {
				ui.Text(c, a.T("hk.click_to_record")).Grow(1).SingleLine().FontSize(12).TextColor(tk.TextMuted)
			} else {
				uiKeycapBg(c, tk, val, tk.SurfaceElev)
				ui.Text(c, a.T("hk.click_to_edit")).SingleLine().FontSize(11.5).TextColor(tk.TextMuted)
			}
		})

	if recording {
		box.AutoFocus()
	} else if box.Hovered() {
		box.Background(tk.SurfaceHover)
	}
	box.AnimatePose(theme.PressPose(box.Pressed(), false), theme.MotionTap)
	if box.Clicked() {
		if recording {
			a.stopHotkeyRecording(true)
		} else {
			a.startHotkeyRecording(id, target)
		}
	}
}
