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
	a.recordingHotkeyID = ""
	a.recordingTarget = nil
	a.recordingPreview = ""
	a.recordingHint = ""
	if restoreHotkeys {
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

// appleHotkeyRecorder renders a macOS-style click-to-record keyboard shortcut control.
// Users click the pill and press the actual key chord directly instead of typing text.
func (a *App) appleHotkeyRecorder(c *ui.Context, tk theme.Tokens, id, label string, target *string) {
	recording := a.recordingHotkeyID == id
	bg := tk.SurfaceElev
	bdr := tk.BorderStrong
	bdrW := float32(1)
	if recording {
		bg = tk.AccentSoft
		bdr = tk.Accent
		bdrW = 1.75
	}

	box := ui.Row(c).
		Width(settingControlW).
		Height(28).
		PaddingX(10).
		Gap(6).
		AlignItems(ui.Center).
		Justify(ui.SpaceBetween).
		Radius(6).
		Background(bg).
		Border(bdrW, bdr).
		Shadow(0, 1, 1.5, 0, ui.RGBA(0, 0, 0, ifFloat(tk.Dark, 0.24, 0.05))).
		Focusable().
		Cursor(ui.CursorPointer).
		Role(ui.RoleButton).
		Label(a.T("hk.set_label", label)).
		HandleInput(func(ev ui.InputEvent) bool {
			// Key capture itself is handled once by the panel root's ObserveInput;
			// swallow focused key events here so Tab/Space don't trigger widget defaults.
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
				ui.Text(c, prompt).Grow(1).SingleLine().FontSize(11.5).FontWeight(500).TextColor(col)
				ui.Text(c, a.T("hk.esc_cancel")).SingleLine().FontSize(10.5).TextColor(tk.TextMuted)
				return
			}

			val := strings.TrimSpace(*target)
			if val == "" {
				ui.Text(c, a.T("hk.click_to_record")).Grow(1).SingleLine().FontSize(11.5).TextColor(tk.TextMuted)
			} else {
				// Render neat Apple macOS keycap chips
				parts := strings.Split(val, "+")
				ui.Row(c).Gap(3).AlignItems(ui.Center).Children(func() {
					for _, p := range parts {
						k := strings.TrimSpace(p)
						if k == "" {
							continue
						}
						ui.Row(c).
							Height(19).
							PaddingX(6).
							Justify(ui.Center).
							AlignItems(ui.Center).
							Radius(4.5).
							Background(tk.SurfaceSubtle).
							Border(1, tk.Border).
							Children(func() {
								ui.Text(c, k).SingleLine().FontSize(11).FontWeight(500).TextColor(tk.Text)
							})
					}
				})
				ui.Text(c, a.T("hk.click_to_edit")).SingleLine().FontSize(10.5).TextColor(tk.TextMuted)
			}
		})

	if recording {
		box.AutoFocus()
	} else if box.Hovered() {
		box.BorderColor(tk.Accent.Alpha(0.65))
	}
	if box.Clicked() {
		if recording {
			a.stopHotkeyRecording(true)
		} else {
			a.startHotkeyRecording(id, target)
		}
	}
}
