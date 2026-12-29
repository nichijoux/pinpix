package app

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"testing"

	"pinpix/internal/storage"
)

// Compare the on-disk schema as JSON values. Decoding both sides into Settings
// would silently accept misspelled keys, omitted false values or new defaults.
func settingsObject(t *testing.T, path string) map[string]any {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var obj map[string]any
	if err := json.Unmarshal(data, &obj); err != nil {
		t.Fatal(err)
	}
	return obj
}

func loadSyntheticSettings(t *testing.T, raw string) Settings {
	t.Helper()
	path := filepath.Join(t.TempDir(), "settings.json")
	if err := os.WriteFile(path, []byte(raw), 0600); err != nil {
		t.Fatal(err)
	}
	return LoadSettings(path)
}

func TestSettingsDefaultWireFormat(t *testing.T) {
	path := filepath.Join(t.TempDir(), "settings.json")
	s := LoadSettings(path)
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatalf("reading a missing file created it: %v", err)
	}
	if err := SaveSettings(path, s); err != nil {
		t.Fatal(err)
	}
	want := settingsObject(t, "../../testdata/behavior/default-settings.json")
	want["save_dir"] = filepath.Join(storage.Default().Root, "captures")
	if got := settingsObject(t, path); !reflect.DeepEqual(got, want) {
		t.Fatalf("default settings = %#v, want %#v", got, want)
	}
}

func TestLegacySettingsAndMirrors(t *testing.T) {
	for _, tc := range []struct {
		name, sync, target string
	}{
		{"file", "mirror.json", "mirror.json"},
		{"new directory", "sync", "sync/pinpix-settings.json"},
		{"existing directory with suffix", "sync.dir", "sync.dir/pinpix-settings.json"},
		{"same file", "settings.json", "settings.json"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			path := filepath.Join(root, "settings.json")
			syncPath := filepath.Join(root, tc.sync)
			if tc.sync == "sync.dir" {
				if err := os.Mkdir(syncPath, 0700); err != nil {
					t.Fatal(err)
				}
			}
			old := settingsObject(t, "../../testdata/behavior/legacy-settings.json")
			old["save_dir"], old["sync_path"] = filepath.Join(root, "保存 位置"), syncPath
			raw, err := json.Marshal(old)
			if err != nil {
				t.Fatal(err)
			}
			s := loadSyntheticSettings(t, string(raw))
			if s.Language != "zh-CN" || len(s.AIProfiles) != 2 || s.ActiveAIProfileID != "openai-default" ||
				s.AI.Model != "fixture-vision" || s.AI.APIKey != "synthetic-only" || s.ActiveAIConfig() != s.AI {
				t.Fatalf("legacy profile or language lost during load: %+v", s)
			}
			if err := SaveSettings(path, s); err != nil {
				t.Fatal(err)
			}
			// Only the legacy profile, language and missing shortcuts are expanded.
			want := settingsObject(t, "../../testdata/behavior/default-settings.json")
			for k, v := range old {
				switch k {
				case "hotkeys":
					for name, value := range v.(map[string]any) {
						want[k].(map[string]any)[name] = value
					}
				case "update_repo":
					// Removed setting.
				default:
					want[k] = v
				}
			}
			want["language"] = "zh-CN"
			first := want["ai_profiles"].([]any)[0].(map[string]any)
			for k, v := range old["ai"].(map[string]any) {
				first[k] = v
			}
			if got := settingsObject(t, path); !reflect.DeepEqual(got, want) {
				t.Fatalf("saved settings = %#v, want %#v", got, want)
			}
			local, err := os.ReadFile(path)
			if err != nil {
				t.Fatal(err)
			}
			target := filepath.Join(root, tc.target)
			mirror, err := os.ReadFile(target)
			if err != nil || !bytes.Equal(mirror, local) || !reflect.DeepEqual(LoadSettings(target), s) {
				t.Fatalf("mirror %q differs from local save: %v", target, err)
			}
		})
	}
}

func TestSettingsLoadBoundaries(t *testing.T) {
	for _, tc := range []struct{ q, delay, fps, wantQ, wantDelay, wantFPS int }{
		{19, 0, 4, 92, 3, 15},
		{20, 1, 5, 20, 1, 5},
		{100, 15, 30, 100, 15, 30},
		{101, 16, 31, 92, 3, 15},
		{57, 8, 7, 57, 8, 7},
	} {
		raw := fmt.Sprintf(`{"jpeg_quality":%d,"delay_seconds":%d,"record_fps":%d}`, tc.q, tc.delay, tc.fps)
		s := loadSyntheticSettings(t, raw)
		if s.JPEGQuality != tc.wantQ || s.DelaySeconds != tc.wantDelay || s.RecordFPS != tc.wantFPS {
			t.Errorf("%s yielded %d, %d, %d", raw, s.JPEGQuality, s.DelaySeconds, s.RecordFPS)
		}
	}
	for _, tc := range []struct {
		raw, format, lang, capture, pin string
	}{
		{`{"default_format":"  ","target_lang":"\t","hotkeys":{"capture":" ","pin_clipboard":"F6"}}`, "png", "简体中文", "Ctrl+1", "Ctrl+2"},
		{`{"default_format":"future","target_lang":"日本語","hotkeys":{"capture":"F1","pin_clipboard":""}}`, "future", "日本語", "F1", ""},
		{`{"hotkeys":{"pin_clipboard":"F7"}}`, "png", "简体中文", "Ctrl+1", "F7"},
		{`{"target_lang":"English","record_fps":"bad"}`, "png", "简体中文", "Ctrl+1", "Ctrl+2"},
	} {
		s := loadSyntheticSettings(t, tc.raw)
		if s.DefaultFormat != tc.format || s.TargetLang != tc.lang || s.Hotkeys.Capture != tc.capture || s.Hotkeys.PinClipboard != tc.pin {
			t.Errorf("load %s gave %q, %q, %+v", tc.raw, s.DefaultFormat, s.TargetLang, s.Hotkeys)
		}
	}
}

func TestProfileRepairSelectionAndDeletion(t *testing.T) {
	s := loadSyntheticSettings(t, `{
		"ai":{"model":"stale"},"active_ai_profile_id":"missing",
		"ai_profiles":[{"id":" ","name":"","model":"first"},
			{"id":"b","name":"Same","model":"second"},
			{"id":"c","name":" Same ","model":"third"}]}`)
	if len(s.AIProfiles) != 3 || s.AIProfiles[0].ID != "ai-1" || s.AIProfiles[0].Name != "AI 1" ||
		s.ActiveAIProfileID != "ai-1" || s.AI.Model != "first" {
		t.Fatalf("invalid profile repair: %+v", s)
	}
	labels, ids, selected := buildAIProfileOptions(s.AIProfiles, "c")
	if !slices.Equal(labels, []string{"AI 1", "Same", "Same (2)"}) || ids["Same"] != "b" || ids[selected] != "c" {
		t.Fatalf("ambiguous selector: %v %v %q", labels, ids, selected)
	}
	s.ActiveAIProfileID = "c"
	s.ActiveAIProfile().Model = "edited"
	path := filepath.Join(t.TempDir(), "settings.json")
	if err := SaveSettings(path, s); err != nil {
		t.Fatal(err)
	}
	if saved := settingsObject(t, path)["ai"].(map[string]any); saved["model"] != "edited" {
		t.Fatalf("legacy config did not follow the active profile: %+v", saved)
	}
	s = LoadSettings(path)
	if s.DeleteAIProfile("missing") || !s.DeleteAIProfile("b") || s.ActiveAIProfileID != "c" ||
		!s.DeleteAIProfile("c") || s.AI.Model != "first" || s.DeleteAIProfile("ai-1") || len(s.AIProfiles) != 1 {
		t.Fatalf("wrong profile after deletion: %+v", s)
	}
}
