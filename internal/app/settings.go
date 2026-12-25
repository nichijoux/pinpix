package app

import (
	"encoding/json"
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"strings"
	"time"

	"pinpix/internal/ai"
	"pinpix/internal/i18n"
	"pinpix/internal/storage"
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

// DefaultAIProfiles returns starter multi-provider AI Vision profiles.
func DefaultAIProfiles() []ai.Profile {
	return []ai.Profile{
		{
			ID:      "openai-default",
			Name:    "OpenAI GPT-4o",
			BaseURL: "https://api.openai.com/v1",
			Model:   "gpt-4o-mini",
		},
		{
			ID:      "ollama-local",
			Name:    "Ollama Local",
			BaseURL: "http://127.0.0.1:11434/v1",
			Model:   "qwen2.5vl:7b",
		},
	}
}

// Settings persists all PinPix user preferences, language, hotkeys, export presets, and multi-AI configs.
type Settings struct {
	Theme             ThemeMode    `json:"theme"`
	Language          string       `json:"language"` // "auto", "zh-CN", "en"
	LaunchAtStartup   bool         `json:"launch_at_startup"`
	SaveDir           string       `json:"save_dir"`
	DefaultFormat     string       `json:"default_format"` // png, jpg, webp, pdf
	JPEGQuality       int          `json:"jpeg_quality"`
	CornerRadius      int          `json:"corner_radius"`
	ShadowSize        int          `json:"shadow_size"`
	WatermarkText     string       `json:"watermark_text"`
	DelaySeconds      int          `json:"delay_seconds"`
	RecordFPS         int          `json:"record_fps"`
	RecordInputs      bool         `json:"record_inputs"`
	AutoCropScroll    bool         `json:"auto_crop_scroll"`
	AutoCheckUpdates  bool         `json:"auto_check_updates"`
	UpdateRepo        string       `json:"update_repo"` // GitHub owner/repo for release update checks
	OCREngine         string       `json:"ocr_engine"`  // "system" or "ppocrv6"
	RedactKeywords    string       `json:"redact_keywords"`
	SyncPath          string       `json:"sync_path"`
	TargetLang        string       `json:"target_lang"`
	Hotkeys           Hotkeys      `json:"hotkeys"`
	AI                ai.Config    `json:"ai,omitempty"` // Legacy single config kept synced for backward compat
	AIProfiles        []ai.Profile `json:"ai_profiles"`
	ActiveAIProfileID string       `json:"active_ai_profile_id"`
}

// DefaultSettings returns crisp, sensible out-of-the-box defaults.
func DefaultSettings() Settings {
	picDir := storage.Default().Captures()
	profiles := DefaultAIProfiles()
	return Settings{
		Theme:             ThemeSystem,
		Language:          string(i18n.LocaleAuto),
		SaveDir:           picDir,
		DefaultFormat:     "png",
		JPEGQuality:       92,
		CornerRadius:      0,
		ShadowSize:        0,
		DelaySeconds:      3,
		RecordFPS:         15,
		RecordInputs:      true,
		AutoCropScroll:    true,
		AutoCheckUpdates:  true,
		OCREngine:         "system",
		TargetLang:        "简体中文",
		Hotkeys:           DefaultHotkeys(),
		AI:                profiles[0].Config(),
		AIProfiles:        profiles,
		ActiveAIProfileID: profiles[0].ID,
	}
}

// EnsureAIProfiles guarantees at least one valid AI profile and keeps ActiveAIProfileID & legacy AI synced.
func (s *Settings) EnsureAIProfiles() {
	if len(s.AIProfiles) == 0 {
		profiles := DefaultAIProfiles()
		if strings.TrimSpace(s.AI.BaseURL) != "" || strings.TrimSpace(s.AI.APIKey) != "" || strings.TrimSpace(s.AI.Model) != "" {
			profiles[0].BaseURL = s.AI.BaseURL
			profiles[0].APIKey = s.AI.APIKey
			profiles[0].Model = s.AI.Model
		}
		s.AIProfiles = profiles
	}
	found := false
	for i := range s.AIProfiles {
		if strings.TrimSpace(s.AIProfiles[i].ID) == "" {
			s.AIProfiles[i].ID = fmt.Sprintf("ai-%d", i+1)
		}
		if strings.TrimSpace(s.AIProfiles[i].Name) == "" {
			s.AIProfiles[i].Name = fmt.Sprintf("AI %d", i+1)
		}
		if s.AIProfiles[i].ID == s.ActiveAIProfileID {
			found = true
		}
	}
	if !found {
		s.ActiveAIProfileID = s.AIProfiles[0].ID
	}
	if p := s.ActiveAIProfile(); p != nil {
		s.AI = p.Config()
	}
}

// ActiveAIProfile returns a mutable pointer to the currently active AI profile.
func (s *Settings) ActiveAIProfile() *ai.Profile {
	if len(s.AIProfiles) == 0 {
		s.EnsureAIProfiles()
	}
	for i := range s.AIProfiles {
		if s.AIProfiles[i].ID == s.ActiveAIProfileID {
			return &s.AIProfiles[i]
		}
	}
	s.ActiveAIProfileID = s.AIProfiles[0].ID
	return &s.AIProfiles[0]
}

// ActiveAIConfig returns the executable ai.Config for the active profile.
func (s *Settings) ActiveAIConfig() ai.Config {
	p := s.ActiveAIProfile()
	if p == nil {
		return s.AI
	}
	return p.Config()
}

// AddAIProfile appends a new named OpenAI-compatible AI profile and activates it.
func (s *Settings) AddAIProfile(name string) *ai.Profile {
	s.EnsureAIProfiles()
	id := fmt.Sprintf("ai-%d", time.Now().UnixNano())
	p := ai.Profile{
		ID:      id,
		Name:    strings.TrimSpace(name),
		BaseURL: "https://api.openai.com/v1",
		Model:   "gpt-4o-mini",
	}
	if p.Name == "" {
		p.Name = fmt.Sprintf("AI %d", len(s.AIProfiles)+1)
	}
	s.AIProfiles = append(s.AIProfiles, p)
	s.ActiveAIProfileID = id
	s.AI = p.Config()
	return &s.AIProfiles[len(s.AIProfiles)-1]
}

// DeleteAIProfile removes the profile matching id when more than 1 profile exists.
func (s *Settings) DeleteAIProfile(id string) bool {
	s.EnsureAIProfiles()
	if len(s.AIProfiles) <= 1 {
		return false
	}
	for i := range s.AIProfiles {
		if s.AIProfiles[i].ID == id {
			s.AIProfiles = append(s.AIProfiles[:i], s.AIProfiles[i+1:]...)
			if s.ActiveAIProfileID == id {
				s.ActiveAIProfileID = s.AIProfiles[0].ID
			}
			s.EnsureAIProfiles()
			return true
		}
	}
	return false
}

func defaultSettingsPath() string {
	return storage.Default().Settings()
}

// LoadSettings reads settings from path, filling any missing fields with defaults.
func LoadSettings(path string) Settings {
	s := DefaultSettings()
	raw, err := os.ReadFile(path)
	if err != nil {
		if !os.IsNotExist(err) {
			slog.Error("cannot read settings", "path", path, "error", err)
		}
		return s
	}
	// Clear default profiles before unmarshaling so saved profiles don't merge strangely.
	s.AIProfiles = nil
	if err := json.Unmarshal(raw, &s); err != nil {
		slog.Error("invalid settings JSON; using defaults", "path", path, "error", err)
		return DefaultSettings()
	}
	// Relocate only the old built-in export default, never a custom directory.
	if home, err := os.UserHomeDir(); err == nil &&
		filepath.Clean(s.SaveDir) == filepath.Join(home, "Pictures", "PinPix") {
		s.SaveDir = storage.Default().Captures()
	}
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
	s.Language = string(i18n.Normalize(s.Language))
	s.EnsureAIProfiles()
	return s
}

// SaveSettings writes settings atomically to path (and mirrors to SyncPath when configured).
func SaveSettings(path string, s Settings) error {
	s.EnsureAIProfiles()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(s, "", "  ")
	if err != nil {
		return err
	}
	if err := storage.WriteFile(path, data); err != nil {
		return err
	}
	if syncP := strings.TrimSpace(s.SyncPath); syncP != "" && syncP != path {
		target := syncP
		if st, err := os.Stat(syncP); err == nil && st.IsDir() {
			target = filepath.Join(syncP, "pinpix-settings.json")
		} else if filepath.Ext(syncP) == "" {
			target = filepath.Join(syncP, "pinpix-settings.json")
		}
		if err := storage.WriteFile(target, data); err != nil {
			return fmt.Errorf("settings saved locally but sync failed: %w", err)
		}
	}
	return nil
}
