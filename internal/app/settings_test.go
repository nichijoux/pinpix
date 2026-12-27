package app

import (
	"os"
	"path/filepath"
	"testing"

	"pinpix/internal/ocr"
	"pinpix/internal/storage"
	"pinpix/internal/updater"
)

func TestDefaultUpdateRepo(t *testing.T) {
	if got := updater.DefaultRepo; got != "nichijoux/pinpix" {
		t.Fatalf("updater.DefaultRepo = %q, want %q", got, "nichijoux/pinpix")
	}
	path := filepath.Join(t.TempDir(), "settings.json")
	if err := os.WriteFile(path, []byte(`{"language":"zh-CN","update_repo":"custom/fork"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	if got := LoadSettings(path).Language; got != "zh-CN" {
		t.Fatalf("legacy update_repo field broke settings load: language=%q", got)
	}
}

func TestDefaultDataLocations(t *testing.T) {
	paths := storage.Default()
	if got := defaultSettingsPath(); got != paths.Settings() {
		t.Fatalf("settings path = %s, want %s", got, paths.Settings())
	}
	if got := DefaultSettings().SaveDir; got != paths.Captures() {
		t.Fatalf("save directory = %s, want %s", got, paths.Captures())
	}
	if got := ocr.DefaultModelDir(); got != paths.OCR() {
		t.Fatalf("OCR directory = %s, want %s", got, paths.OCR())
	}
}

func TestLoadSettingsRelocatesOnlyOldExportDefault(t *testing.T) {
	home, err := os.UserHomeDir()
	if err != nil {
		t.Skip(err)
	}
	for _, tc := range []struct {
		name string
		save string
		want string
	}{
		{"old default", filepath.Join(home, "Pictures", "PinPix"), storage.Default().Captures()},
		{"custom directory", filepath.Join(t.TempDir(), "my-captures"), ""},
		{"empty directory", "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			s := DefaultSettings()
			s.SaveDir = tc.save
			path := filepath.Join(t.TempDir(), "settings.json")
			if err := SaveSettings(path, s); err != nil {
				t.Fatal(err)
			}
			want := tc.want
			if tc.name == "custom directory" {
				want = tc.save
			}
			if got := LoadSettings(path).SaveDir; got != want {
				t.Fatalf("save directory = %s, want %s", got, want)
			}
		})
	}
}

func TestSaveSettingsReportsSyncFailureWithoutLosingLocalSettings(t *testing.T) {
	path := filepath.Join(t.TempDir(), "settings.json")
	blocker := filepath.Join(t.TempDir(), "blocked")
	if err := os.WriteFile(blocker, []byte("file"), 0o600); err != nil {
		t.Fatal(err)
	}
	s := DefaultSettings()
	s.SyncPath = filepath.Join(blocker, "sync.json")
	s.Language = "en"
	if err := SaveSettings(path, s); err == nil {
		t.Fatal("sync failure was ignored")
	}
	if got := LoadSettings(path).Language; got != "en" {
		t.Fatalf("local settings were not retained: %s", got)
	}
}

func TestLoadSettingsInvalidJSONUsesDefaults(t *testing.T) {
	path := filepath.Join(t.TempDir(), "settings.json")
	if err := os.WriteFile(path, []byte(`{"language":"en",`), 0o600); err != nil {
		t.Fatal(err)
	}
	if got := LoadSettings(path).Language; got != DefaultSettings().Language {
		t.Fatalf("partially decoded corrupted settings used: %s", got)
	}
}
