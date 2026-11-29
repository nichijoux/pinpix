package app

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"testing"
	"time"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/ai"
)

func waitForModelList(t *testing.T, a *App, profile ai.Profile) aiModelListState {
	t.Helper()
	deadline := time.Now().Add(3 * time.Second)
	for time.Now().Before(deadline) {
		state := a.aiModelList(profile)
		if !state.loading && (state.fetched || state.err != "") {
			return state
		}
		time.Sleep(5 * time.Millisecond)
	}
	t.Fatal("timed out waiting for remote models")
	return aiModelListState{}
}

func TestAIModelsManualInputAndRemoteSelection(t *testing.T) {
	started, release := make(chan struct{}), make(chan struct{})
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		close(started)
		<-release
		fmt.Fprint(w, `{"data":[{"id":"remote-vision"},{"id":"other-vision"}]}`)
	}))
	defer server.Close()
	defer close(release)
	a := NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
	a.SetLanguageForTest("en")
	a.settings.ActiveAIProfile().BaseURL = server.URL + "/v1"
	profile := *a.settings.ActiveAIProfile()
	tester := ui.NewTester(func(c *ui.Context) { a.renderAITab(c, a.Tokens()) }, 700, 1200)

	if err := tester.Click("Enter vision model name"); err != nil {
		t.Fatal(err)
	}
	tester.Key(ui.Ctrl, ui.KeyA)
	tester.Type("custom-manual-model")
	if got := LoadSettings(a.settingsPath).AI.Model; got != "custom-manual-model" {
		t.Fatalf("manual model was not persisted: %q", got)
	}
	if err := tester.Click("Fetch Models"); err != nil {
		t.Fatal(err)
	}
	<-started
	if !a.aiModelList(profile).loading {
		t.Fatal("expected loading state")
	}
	tester.Frame()
	if !tester.HasText("Fetching…") {
		t.Fatal("missing loading feedback")
	}
	release <- struct{}{}
	state := waitForModelList(t, a, profile)
	if state.err != "" || len(state.models) != 2 {
		t.Fatalf("unexpected models: %+v", state)
	}
	tester.Frame()
	if got := a.settings.ActiveAIConfig().Model; got != "custom-manual-model" {
		t.Fatalf("fetch replaced manually entered model with %q", got)
	}
	if err := tester.Click("Choose a model…"); err != nil {
		t.Fatal(err)
	}
	if err := tester.Click("remote-vision"); err != nil {
		t.Fatal(err)
	}
	if got := LoadSettings(a.settingsPath).AI.Model; got != "remote-vision" {
		t.Fatalf("selected model was not persisted: %q", got)
	}
	if err := tester.Click("Enter vision model name"); err != nil {
		t.Fatal(err)
	}
	tester.Key(ui.Ctrl, ui.KeyA)
	tester.Type("another-custom-model")
	if got := LoadSettings(a.settingsPath).AI.Model; got != "another-custom-model" {
		t.Fatalf("manual entry after remote selection failed: %q", got)
	}
}

func TestAIModelListsAreScopedToSource(t *testing.T) {
	started, release := make(chan struct{}), make(chan struct{})
	oldServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		close(started)
		<-release
		fmt.Fprint(w, `{"data":[{"id":"old-model"}]}`)
	}))
	defer oldServer.Close()
	defer close(release)
	newServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprint(w, `{"data":[{"id":"new-model"}]}`)
	}))
	defer newServer.Close()
	a := &App{}
	oldProfile := ai.Profile{ID: "profile-1", BaseURL: oldServer.URL}
	a.fetchAIModels(oldProfile)
	<-started
	a.mu.Lock()
	oldState := a.aiModelLists[oldProfile.ID]
	a.mu.Unlock()
	// A duplicate click must not start a second request.
	a.fetchAIModels(oldProfile)
	newProfile := oldProfile
	newProfile.BaseURL = newServer.URL
	if state := a.aiModelList(newProfile); state.loading || len(state.models) != 0 {
		t.Fatalf("new endpoint inherited old state: %+v", state)
	}
	a.fetchAIModels(newProfile)
	state := waitForModelList(t, a, newProfile)
	if state.err != "" || len(state.models) != 1 || state.models[0] != "new-model" {
		t.Fatalf("unexpected models from new endpoint: %+v", state)
	}
	otherProfile := newProfile
	otherProfile.ID = "profile-2"
	if state := a.aiModelList(otherProfile); state.fetched || len(state.models) != 0 {
		t.Fatalf("another profile inherited model list: %+v", state)
	}
	newKey := newProfile
	newKey.APIKey = "changed-key"
	if state := a.aiModelList(newKey); state.fetched || len(state.models) != 0 {
		t.Fatalf("new credentials inherited model list: %+v", state)
	}
	// Wait for the old request to complete after the new request.
	release <- struct{}{}
	deadline := time.Now().Add(3 * time.Second)
	for {
		a.mu.Lock()
		loading := oldState.loading
		a.mu.Unlock()
		if !loading {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("old request did not complete")
		}
		time.Sleep(5 * time.Millisecond)
	}
	if state := a.aiModelList(newProfile); len(state.models) != 1 || state.models[0] != "new-model" {
		t.Fatalf("stale response replaced the new list: %+v", state)
	}
}

func TestAIModelFetchFailureKeepsManualModel(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Error(w, "invalid API key", http.StatusUnauthorized)
	}))
	defer server.Close()
	a := NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
	a.SetLanguageForTest("en")
	profile := a.settings.ActiveAIProfile()
	profile.BaseURL = server.URL
	profile.Model = "manual-vision"
	a.fetchAIModels(*profile)
	state := waitForModelList(t, a, *profile)
	if state.err == "" || state.loading {
		t.Fatalf("expected fetch error: %+v", state)
	}
	tester := ui.NewTester(func(c *ui.Context) { a.renderAITab(c, a.Tokens()) }, 700, 1200)
	if !tester.HasText(a.T("ai.models_error", state.err)) || !tester.HasText("Fetch Models") {
		t.Fatalf("missing error or retry control: %v", tester.Texts())
	}
	if got := a.settings.ActiveAIConfig().Model; got != "manual-vision" {
		t.Fatalf("fetch failure changed model to %q", got)
	}
}
