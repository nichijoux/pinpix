//go:build windows

package winapi

import (
	"fmt"
	"strings"
)

// InputSnapshot represents live keyboard & mouse state for screen-recording HUD overlays.
type InputSnapshot struct {
	CursorX     int
	CursorY     int
	LeftDown    bool
	RightDown   bool
	MiddleDown  bool
	ActiveCombo string
}

type vkLabel struct {
	vk    uintptr
	label string
}

var trackedKeys = []vkLabel{
	{0x08, "Backspace"}, {0x09, "Tab"}, {0x0D, "Enter"}, {0x1B, "Esc"},
	{0x20, "Space"}, {0x25, "←"}, {0x26, "↑"}, {0x27, "→"}, {0x28, "↓"},
	{0x2E, "Del"}, {0x24, "Home"}, {0x23, "End"}, {0x21, "PgUp"}, {0x22, "PgDn"},
	{0x70, "F1"}, {0x71, "F2"}, {0x72, "F3"}, {0x73, "F4"},
	{0x74, "F5"}, {0x75, "F6"}, {0x76, "F7"}, {0x77, "F8"},
	{0x78, "F9"}, {0x79, "F10"}, {0x7A, "F11"}, {0x7B, "F12"},
}

func keyDown(vk uintptr) bool {
	s, _, _ := procGetAsyncKeyState.Call(vk)
	return (uint16(s) & 0x8000) != 0
}

// PollInputState polls current mouse buttons, cursor coordinates, and active keystroke chord.
func PollInputState() InputSnapshot {
	cx, cy := CursorPos()
	snap := InputSnapshot{
		CursorX:    cx,
		CursorY:    cy,
		LeftDown:   keyDown(0x01),
		RightDown:  keyDown(0x02),
		MiddleDown: keyDown(0x04),
	}

	var parts []string
	if keyDown(0x11) {
		parts = append(parts, "Ctrl")
	}
	if keyDown(0x12) {
		parts = append(parts, "Alt")
	}
	if keyDown(0x10) {
		parts = append(parts, "Shift")
	}
	if keyDown(0x5B) || keyDown(0x5C) {
		parts = append(parts, "Win")
	}

	foundPrimary := false
	for vk := uintptr('A'); vk <= 'Z'; vk++ {
		if keyDown(vk) {
			parts = append(parts, string(rune(vk)))
			foundPrimary = true
			break
		}
	}
	if !foundPrimary {
		for vk := uintptr('0'); vk <= '9'; vk++ {
			if keyDown(vk) {
				parts = append(parts, string(rune(vk)))
				foundPrimary = true
				break
			}
		}
	}
	if !foundPrimary {
		for _, k := range trackedKeys {
			if keyDown(k.vk) {
				parts = append(parts, k.label)
				foundPrimary = true
				break
			}
		}
	}

	if len(parts) > 0 {
		snap.ActiveCombo = strings.Join(parts, " + ")
	}
	return snap
}

// FormatMouseButton returns a concise label for mouse click badges.
func FormatMouseButton(left, right, middle bool) string {
	switch {
	case left:
		return "LMB"
	case right:
		return "RMB"
	case middle:
		return "MMB"
	default:
		return fmt.Sprintf("")
	}
}
