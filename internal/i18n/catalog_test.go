package i18n

import (
	"encoding/json"
	"os"
	"regexp"
	"slices"
	"testing"
)

func TestLocaleNormalizationAndFallback(t *testing.T) {
	for code, want := range map[string]Locale{
		" ": LocaleAuto, " SYSTEM ": LocaleAuto, "Auto": LocaleAuto, "zh": LocaleZhCN,
		"zh-Hant": LocaleZhCN, " ZH_cn ": LocaleZhCN, "eN-US": LocaleEn, "fr": LocaleEn,
	} {
		if got := Normalize(code); got != want {
			t.Errorf("Normalize(%q)=%q want %q", code, got, want)
		}
	}
	if got := T(LocaleEn, "missing.example"); got != "missing.example" {
		t.Fatalf("missing key=%q", got)
	}
	if got := T("zh-Hant", "record.frames_meta", 320, 240, 24, 1.25, 30); got != "320×240 · 24 FPS · 1.2s (30 帧)" {
		t.Fatalf("localized metadata=%q", got)
	}
	if got := T("de", "toast.saved_file", "图.png", "12 B"); got != "Saved 图.png (12 B)" {
		t.Fatalf("unknown language=%q", got)
	}
}

func TestBilingualCatalog(t *testing.T) {
	raw, err := os.ReadFile("../../testdata/behavior/catalog.json")
	if err != nil {
		t.Fatal(err)
	}
	var want map[string][2]string
	if err := json.Unmarshal(raw, &want); err != nil {
		t.Fatal(err)
	}
	if len(want) != 315 || len(catalogZhCN) != len(want) || len(catalogEn) != len(want) {
		t.Fatalf("catalog sizes zh=%d en=%d baseline=%d", len(catalogZhCN), len(catalogEn), len(want))
	}
	format := regexp.MustCompile(`%[.0-9]*[dfs]`)
	for key, pair := range want {
		zh, okZH := catalogZhCN[key]
		en, okEN := catalogEn[key]
		if !okZH || !okEN || T(LocaleZhCN, key) != pair[0] || T(LocaleEn, key) != pair[1] {
			t.Errorf("%s: got %q / %q, want %q / %q", key, zh, en, pair[0], pair[1])
		}
		if !slices.Equal(format.FindAllString(zh, -1), format.FindAllString(en, -1)) {
			t.Errorf("mismatched arguments: %s", key)
		}
	}
}
