package app

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/egoist/mygo/ui"
)

func TestAcceleratorSpelling(t *testing.T) {
	for _, tc := range []struct {
		key  ui.Key
		mods ui.Modifiers
		want string
	}{
		{ui.KeyZ, ui.Super | ui.Shift | ui.Ctrl | ui.Alt, "Ctrl+Alt+Shift+Super+Z"},
		{ui.KeyF1, 0, "F1"}, {ui.KeyF12, 0, "F12"}, {ui.KeyF5, ui.Alt, "Alt+F5"},
		{ui.Key0, ui.Ctrl, "Ctrl+0"}, {ui.Key9, ui.Super, "Super+9"},
		{ui.KeySpace, ui.Ctrl, "Ctrl+Space"}, {ui.KeyPageDown, ui.Alt, "Alt+PageDown"},
		{ui.KeyLeft, ui.Shift, "Shift+Left"}, {ui.KeyBracketRight, ui.Ctrl, "Ctrl+]"},
		{ui.KeyBackslash, ui.Alt, "Alt+\\"}, {ui.KeyMinus, ui.Ctrl, "Ctrl+-"},
	} {
		got, preview, complete, hint := formatKeyEvent(ui.InputEvent{Key: tc.key, Mods: tc.mods})
		if !complete || got != tc.want || preview != "" || hint != "" {
			t.Errorf("%q: got %q preview=%q complete=%v hint=%q", tc.want, got, preview, complete, hint)
		}
	}
}

func TestHotkeyRecorderCancelClearAndPersist(t *testing.T) {
	a := NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
	a.SetLanguageForTest("en")
	key := func(k ui.Key, mods ui.Modifiers) bool {
		return a.handleHotkeyRecorderEvent(ui.InputEvent{Kind: ui.InputKeyDown, Key: k, Mods: mods})
	}
	start := func() { a.startHotkeyRecording("restore_pin", &a.settings.Hotkeys.RestorePin) }
	if key(ui.KeyF1, 0) {
		t.Fatal("idle recorder consumed a key")
	}
	start()
	if !key(ui.KeyZ, 0) || a.recordingHint != "Use Ctrl / Alt / Shift or F1–F12" {
		t.Fatal("unmodified character should leave a hint")
	}
	if !key(ui.KeyUnknown, ui.Alt|ui.Ctrl) || a.recordingPreview != "Ctrl + Alt + …" || a.recordingHint != "" {
		t.Fatalf("modifier preview %q, hint %q", a.recordingPreview, a.recordingHint)
	}
	if !a.handleHotkeyRecorderEvent(ui.InputEvent{Kind: ui.InputKeyUp}) || a.recordingPreview != "" {
		t.Fatal("modifier release kept the preview")
	}
	if !key(ui.KeyDelete, ui.Ctrl) || a.recordingTarget == nil || !key(ui.KeyEscape, ui.Ctrl) ||
		a.recordingTarget != nil || a.recordingHotkeyID != "" || a.settings.Hotkeys.RestorePin != "Ctrl+3" {
		t.Fatal("modified delete or escape changed a binding")
	}
	if _, err := os.Stat(a.settingsPath); !os.IsNotExist(err) {
		t.Fatalf("cancelling wrote settings: %v", err)
	}
	for _, clearKey := range []ui.Key{ui.KeyDelete, ui.KeyBackspace} {
		start()
		if !key(ui.KeyF12, 0) || key(ui.KeyF2, 0) || LoadSettings(a.settingsPath).Hotkeys.RestorePin != "F12" {
			t.Fatal("F12 did not finish and persist")
		}
		start()
		if !key(clearKey, 0) || a.recordingTarget != nil || LoadSettings(a.settingsPath).Hotkeys.RestorePin != "" {
			t.Fatalf("clear failed for key %v", clearKey)
		}
	}
	a.panelTab = tabHotkeys
	tt := ui.NewTester(a.RenderPanelForTest, 900, 600)
	start()
	tt.Frame()
	if err := tt.Click("General"); err != nil {
		t.Fatal(err)
	}
	if a.panelTab != tabGeneral || a.recordingTarget != nil || key(ui.KeyF7, 0) {
		t.Fatal("recorder survived tab change")
	}
}

func TestTrayCommandsFollowSettingsAndPins(t *testing.T) {
	a := &App{settings: DefaultSettings()}
	a.settings.Language = "en"
	a.settings.Hotkeys.RestorePin = "Alt+7"
	a.settings.DelaySeconds = 11
	var commands []string
	for _, entry := range a.buildTrayMenuItems() {
		if entry.Sep {
			continue
		}
		if entry.Action == nil || entry.Disabled {
			t.Fatalf("inactive tray command: %s", entry.Label)
		}
		commands = append(commands, strings.TrimSpace(entry.Label+" "+entry.Shortcut))
	}
	const want = "Area Capture Ctrl+1|Scroll Capture Ctrl+Shift+L|Record Ctrl+Shift+G|Fullscreen Ctrl+Shift+S|11s Delay Capture Ctrl+Shift+D|Pin Clipboard Ctrl+2|Restore Pin Alt+7|QR Code…|Workspace|Settings…|Check Updates…|Quit"
	if got := strings.Join(commands, "|"); got != want {
		t.Fatalf("tray commands: %s", got)
	}
	a.settings.Language = "zh-CN"
	a.updateState = UpdateState{HasUpdate: true, LatestVer: "1.2.3"}
	a.pins = []*PinWindow{{app: a, clickThrough: true}, nil, {app: a}}
	byLabel := func() map[string]pinMenuItem {
		items := map[string]pinMenuItem{}
		for _, item := range a.buildTrayMenuItems() {
			items[item.Label] = item
		}
		return items
	}
	items := byLabel()
	recoverPin := items["取消贴图穿透 (1)"]
	closeAll := items["关闭全部贴图 (2)"]
	if !recoverPin.Checked || !closeAll.Danger || items["更新至 v1.2.3…"].Action == nil ||
		recoverPin.Action == nil || closeAll.Action == nil {
		t.Fatal("missing dynamic tray commands")
	}
	recoverPin.Action()
	if _, exists := byLabel()[recoverPin.Label]; exists || a.pins[0].clickThrough {
		t.Fatal("passthrough recovery left a stale menu")
	}
	closeAll.Action()
	if _, exists := byLabel()[closeAll.Label]; exists {
		t.Fatal("empty pin list left a close-all command")
	}
}

func TestKeyboardMenuNavigationAndDismissal(t *testing.T) {
	for _, kind := range []string{"tray", "pin"} {
		t.Run(kind, func(t *testing.T) {
			a := &App{settings: Settings{Language: "en"}}
			var calls string
			closeMenu := func() { calls += "close " }
			items := []pinMenuItem{
				{Sep: true}, {Label: "one", Action: func() { calls += "one" }},
				{Label: "disabled", Disabled: true, Action: func() { calls += "disabled" }},
				{Sep: true}, {Label: "two", Action: func() { calls += "two" }},
			}
			tray := &trayMenuSession{app: a, items: items, highlighted: -1, onClose: closeMenu}
			pin := &pinMenuSession{pin: &PinWindow{app: a}, items: items, highlighted: -1, onClose: closeMenu}
			render, trigger, highlighted := tray.render, tray.trigger, &tray.highlighted
			if kind == "pin" {
				render, trigger, highlighted = pin.render, pin.trigger, &pin.highlighted
			}
			trigger(items[0])
			trigger(items[2])
			tt := ui.NewTester(render, 300, 250)
			for _, tc := range []struct {
				key  ui.Key
				want int
			}{
				{ui.KeyUp, 4}, {ui.KeyDown, 1}, {ui.KeyDown, 4}, {ui.KeyUp, 1},
			} {
				tt.Key(0, tc.key)
				if *highlighted != tc.want || calls != "" {
					t.Fatalf("key %v highlight=%d calls=%q", tc.key, *highlighted, calls)
				}
			}
			tt.Key(0, ui.KeyEnter)
			if calls != "close one" {
				t.Fatalf("enter: %q", calls)
			}
			calls = ""
			tt.Key(0, ui.KeyDown)
			tt.Key(0, ui.KeySpace)
			if calls != "close two" {
				t.Fatalf("space: %q", calls)
			}
			calls = ""
			tt.Key(0, ui.KeyEscape)
			if calls != "close " {
				t.Fatalf("escape: %q", calls)
			}
		})
	}
}

func TestSystemAndExplicitTheme(t *testing.T) {
	for _, tc := range []struct {
		mode             ThemeMode
		systemDark, dark bool
	}{
		{ThemeSystem, false, false}, {ThemeSystem, true, true}, {ThemeLight, true, false}, {ThemeDark, false, true},
	} {
		a := &App{systemDark: tc.systemDark}
		a.SetThemeForTest(tc.mode)
		got := a.Tokens()
		want := ui.Hex("#0071E3")
		if tc.dark {
			want = ui.Hex("#2997FF")
		}
		if got.Dark != tc.dark || got.Accent != want || got.MyGoTheme().Dark != tc.dark {
			t.Errorf("theme=%s systemDark=%v: dark=%v accent=%v", tc.mode, tc.systemDark, got.Dark, got.Accent)
		}
	}
}
