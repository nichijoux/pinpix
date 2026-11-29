package app

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"

	"pinpix/internal/ai"
)

// ThemeMode controls light, dark, or system-adaptive appearance.
type ThemeMode string

const (
	ThemeSystem ThemeMode = "system"
	ThemeLight  ThemeMode = "light"
	ThemeDark   ThemeMode = "dark"
)

// Hotkeys holds customizable global shortcuts (PixPin-inspired defaults).
type Hotkeys struct {
	Capture      string `json:"capture"`
	PinClipboard string `json:"pin_clipboard"`
	RestorePin   string `json:"restore_pin"`
	Scroll       string `json:"scroll"`
	Record       string `json:"record"`
	Fullscreen   string `json:"fullscreen"`
	DelayCapture string `json:"delay_capture"`
}

// DefaultHotkeys returns PixPin-friendly, non-conflicting Windows global shortcuts.
func DefaultHotkeys() Hotkeys {
	return Hotkeys{
		Capture:      "Ctrl+1",
		PinClipboard: "Ctrl+2",
		RestorePin:   "Ctrl+3",
		Scroll:       "Ctrl+Shift+L",
		Record:       "Ctrl+Shift+G",
		Fullscreen:   "Ctrl+Shift+S",
		DelayCapture: "Ctrl+Shift+D",
	}
}

// Settings persists all PinPix user preferences, hotkeys, export presets, and AI BYOK config.
type Settings struct {
	Theme          ThemeMode `json:"theme"`
	SaveDir        string    `json:"save_dir"`
	DefaultFormat  string    `json:"default_format"` // png, jpg, webp, pdf
	JPEGQuality    int       `json:"jpeg_quality"`
	CornerRadius   int       `json:"corner_radius"`
	ShadowSize     int       `json:"shadow_size"`
	WatermarkText  string    `json:"watermark_text"`
	DelaySeconds   int       `json:"delay_seconds"`
	RecordFPS      int       `json:"record_fps"`
	RecordInputs   bool      `json:"record_inputs"`
	AutoCropScroll   bool      `json:"auto_crop_scroll"`
	AutoCheckUpdates bool      `json:"auto_check_updates"`
	UpdateRepo       string    `json:"update_repo"` // GitHub owner/repo for release update checks
	OCREngine        string    `json:"ocr_engine"`  // "system" or "ppocrv6"
	RedactKeywords   string    `json:"redact_keywords"`
	SyncPath       string    `json:"sync_path"`
	TargetLang     string    `json:"target_lang"`
	Hotkeys        Hotkeys   `json:"hotkeys"`
	AI             ai.Config `json:"ai"`
}

// DefaultSettings returns crisp, sensible out-of-the-box defaults.
func DefaultSettings() Settings {
	picDir := ""
	if home, err := os.UserHomeDir(); err == nil {
		picDir = filepath.Join(home, "Pictures", "PinPix")
	}
	return Settings{
		Theme:          ThemeSystem,
		SaveDir:        picDir,
		DefaultFormat:  "png",
		JPEGQuality:    92,
		CornerRadius:   0,
		ShadowSize:     0,
		DelaySeconds:   3,
		RecordFPS:      15,
		RecordInputs:     true,
		AutoCropScroll:   true,
		AutoCheckUpdates: true,
		OCREngine:        "system",
		TargetLang:       "简体中文",
		Hotkeys:        DefaultHotkeys(),
		AI: ai.Config{
			BaseURL: "https://api.openai.com/v1",
			Model:   "gpt-4o-mini",
		},
	}
}

func defaultSettingsPath() string {
	dir, err := os.UserConfigDir()
	if err != nil || dir == "" {
		dir = "."
	}
	return filepath.Join(dir, "PinPix", "settings.json")
}

// LoadSettings reads settings from path, filling any missing fields with defaults.
func LoadSettings(path string) Settings {
	s := DefaultSettings()
	raw, err := os.ReadFile(path)
	if err != nil {
		return s
	}
	_ = json.Unmarshal(raw, &s)
	if s.JPEGQuality < 20 || s.JPEGQuality > 100 {
		s.JPEGQuality = 92
	}
	if s.DelaySeconds < 1 || s.DelaySeconds > 15 {
		s.DelaySeconds = 3
	}
	if s.RecordFPS < 5 || s.RecordFPS > 30 {
		s.RecordFPS = 15
	}
	if strings.TrimSpace(s.DefaultFormat) == "" {
		s.DefaultFormat = "png"
	}
	if strings.TrimSpace(s.TargetLang) == "" {
		s.TargetLang = "简体中文"
	}
	if strings.TrimSpace(s.Hotkeys.Capture) == "" {
		s.Hotkeys = DefaultHotkeys()
	}
	return s
}

// SaveSettings writes settings atomically to path (and mirrors to SyncPath when configured).
func SaveSettings(path string, s Settings) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(s, "", "  ")
	if err != nil {
		return err
	}
	if err := os.WriteFile(path, data, 0o644); err != nil {
		return err
	}
	if syncP := strings.TrimSpace(s.SyncPath); syncP != "" && syncP != path {
		_ = os.MkdirAll(filepath.Dir(syncP), 0o755)
		_ = os.WriteFile(syncP, data, 0o644)
	}
	return nil
}
