package updater

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"
)

// CheckGitHub constructs a fixed HTTPS URL and its own Client. Intercept the
// transport, never resolving a host or contacting a real release service.
type releaseTransport func(*http.Request) (*http.Response, error)

func (fn releaseTransport) RoundTrip(r *http.Request) (*http.Response, error) { return fn(r) }

func mockLatest(t *testing.T, status int, body string) {
	t.Helper()
	prev := http.DefaultTransport
	t.Cleanup(func() { http.DefaultTransport = prev })
	http.DefaultTransport = releaseTransport(func(r *http.Request) (*http.Response, error) {
		if r.Method != "GET" || r.URL.String() != "https://api.github.com/repos/nichijoux/pinpix/releases/latest" ||
			r.Header.Get("Accept") != "application/vnd.github+json" || r.UserAgent() != "PinPix-Updater/1.1.1" {
			t.Errorf("unexpected release request: %s %s %v", r.Method, r.URL, r.Header)
		}
		return &http.Response{StatusCode: status, Header: make(http.Header), Body: io.NopCloser(strings.NewReader(body)), Request: r}, nil
	})
}

func TestReleaseAssetPreference(t *testing.T) {
	type sample struct {
		Name   string
		Assets []string
		Pick   int
	}
	var cases []sample
	data, err := os.ReadFile("../../testdata/behavior/releases.json")
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(data, &cases); err != nil || len(cases) != 8 {
		t.Fatalf("release fixtures: %v (%d)", err, len(cases))
	}
	other, plain := "arm64", 1
	if runtime.GOARCH != "amd64" {
		other, plain = "amd64", 0
	}
	cases = append(cases, sample{"unqualified PinPix.exe", []string{"setup.exe", "PinPix.exe"}, plain})
	for _, tc := range cases {
		t.Run(tc.Name, func(t *testing.T) {
			var assets []map[string]any
			for i, name := range tc.Assets {
				name = strings.NewReplacer("$ARCH", runtime.GOARCH, "$OTHER", other).Replace(name)
				assets = append(assets, map[string]any{"name": name, "size": 123 + i, "browser_download_url": fmt.Sprintf("https://example.invalid/%d", i)})
			}
			body, err := json.Marshal(map[string]any{
				"tag_name": "v1.2.0", "name": "Title", "body": "  notes \n", "html_url": "https://example.invalid/release",
				"published_at": "2025-01-02T03:04:05Z", "assets": assets,
			})
			if err != nil {
				t.Fatal(err)
			}
			mockLatest(t, 200, string(body))
			got, err := CheckGitHub(t.Context(), "", "v1.1.1")
			if err != nil || !got.HasUpdate || got.Release == nil || got.CurrentVersion != "1.1.1" || got.CheckedAt.IsZero() {
				t.Fatalf("result=%+v %v", got, err)
			}
			rel := got.Release
			if rel.Title != "Title" || rel.Version != "1.2.0" || rel.TagName != "v1.2.0" || rel.Notes != "notes" ||
				rel.HTMLURL != "https://example.invalid/release" || !rel.PublishedAt.Equal(time.Date(2025, 1, 2, 3, 4, 5, 0, time.UTC)) {
				t.Fatalf("release=%+v", rel)
			}
			if tc.Pick < 0 {
				if rel.AssetName != "" || rel.DownloadURL != "" || rel.AssetSize != 0 {
					t.Fatalf("unexpected package %+v", rel)
				}
				if _, err := downloadAssetTo(t.Context(), rel, t.TempDir(), nil); err == nil {
					t.Fatal("missing download URL accepted")
				}
				return
			}
			want := assets[tc.Pick]
			if rel.AssetName != want["name"] || rel.DownloadURL != want["browser_download_url"] || rel.AssetSize != int64(123+tc.Pick) {
				t.Fatalf("selected %+v, want %v", rel, want)
			}
		})
	}
}

func TestReleaseStatusAndVersionComparison(t *testing.T) {
	for _, tc := range []struct {
		a, b   string
		result int
	}{
		{" v1.2 ", "1.2.0", 0}, {"v1.10.0", "1.9.99", 1}, {"1.2.0-rc.1", "1.2.0", -1},
		// The legacy pre-release suffix is compared lexically.
		{"1.2.0-beta.10", "1.2.0-beta.2", -1}, {"1.0.0.4", "1", 0}, {"1.bad.2", "1.0.2", 0},
	} {
		if got := CompareSemver(tc.a, tc.b); got != tc.result || CompareSemver(tc.b, tc.a) != -tc.result {
			t.Errorf("%s vs %s = %d", tc.a, tc.b, got)
		}
	}
	for _, tc := range []struct {
		name                string
		status              int
		body, fail, current string
		release             bool
	}{
		{"not found", 404, "", "", "v1.1.1", false},
		{"rate limited", 429, "", "HTTP 429", "", false},
		{"bad JSON", 200, "{", "解析更新信息失败", "", false},
		{"empty tag", 200, `{"tag_name":" v "}`, "", "1.1.1", false},
		{"equal tag", 200, `{"tag_name":"v1.1.1"}`, "", "1.1.1", true},
		{"old tag", 200, `{"tag_name":"v1.1.0"}`, "", "1.1.1", true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			mockLatest(t, tc.status, tc.body)
			got, err := CheckGitHub(t.Context(), " /nichijoux/pinpix/ ", "v1.1.1")
			if (err != nil) != (tc.fail != "") || (err != nil && !strings.Contains(err.Error(), tc.fail)) ||
				got.HasUpdate || (got.Release != nil) != tc.release || got.CurrentVersion != tc.current {
				t.Fatalf("status %d: %+v %v", tc.status, got, err)
			}
		})
	}
}

func TestUpdateDownloadProgressAndCancellation(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.UserAgent() != "PinPix-Updater" {
			t.Error("missing updater user agent")
		}
		w.(http.Flusher).Flush() // chunked response, size must come from release metadata
		_, _ = io.WriteString(w, "synthetic")
	}))
	defer srv.Close()
	dir := t.TempDir()
	rel := &ReleaseInfo{DownloadURL: srv.URL, AssetSize: 9}
	var progress float64
	var received, total int64
	path, err := downloadAssetTo(t.Context(), rel, dir, func(p float64, n, size int64) { progress, received, total = p, n, size })
	if err != nil || path != filepath.Join(dir, "PinPix-update.exe") || progress != 100 || received != 9 || total != 9 {
		t.Fatalf("download %q %g%% %d/%d err=%v", path, progress, received, total, err)
	}
	ctx, cancel := context.WithCancel(t.Context())
	cancel()
	if _, err := downloadAssetTo(ctx, rel, dir, nil); !errors.Is(err, context.Canceled) {
		t.Fatalf("cancellation lost: %v", err)
	}
	if b, err := os.ReadFile(path); err != nil || string(b) != "synthetic" {
		t.Fatalf("previous package lost: %v", err)
	}
	if entries, err := os.ReadDir(dir); err != nil || len(entries) != 1 {
		t.Fatalf("leftover partial %v %v", entries, err)
	}
}
