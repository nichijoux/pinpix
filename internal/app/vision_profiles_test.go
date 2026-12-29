package app

import (
	"context"
	"encoding/json"
	"fmt"
	"image"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"pinpix/internal/ai"
)

// The vision client returns both results even after changing the active
// profile. This covers the service boundary, not which result a window shows.
func TestVisionProfilesCompleteOutOfOrder(t *testing.T) {
	started := make(chan struct{}, 1)
	release := make(chan struct{})
	ctx, cancel := context.WithTimeout(t.Context(), 10*time.Second)
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Model    string
			Messages []struct{ Content []struct{ Text string } }
		}
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil || len(req.Messages) != 1 || len(req.Messages[0].Content) != 2 {
			t.Error("invalid request")
			http.Error(w, "invalid", 400)
			return
		}
		if r.URL.Path != "/"+req.Model+"/chat/completions" || r.Header.Get("Authorization") != "Bearer fixture-"+req.Model {
			t.Error("profile mixed credentials or URL with a different request")
		}
		prompt := req.Messages[0].Content[0].Text
		switch req.Model {
		case "first":
			if !strings.Contains(prompt, "Deutsch") {
				t.Error("first target changed")
			}
			started <- struct{}{}
			select {
			case <-release:
			case <-ctx.Done():
				return
			}
		case "second":
			if !strings.Contains(prompt, "日本語") {
				t.Error("second target changed")
			}
		default:
			t.Error("unexpected model")
		}
		fmt.Fprintf(w, `{"choices":[{"message":{"content":%q}}]}`, req.Model)
	}))
	defer srv.Close()
	defer cancel()
	s := Settings{ActiveAIProfileID: "one", AIProfiles: []ai.Profile{
		{ID: "one", BaseURL: srv.URL + "/first", Model: "first", APIKey: "fixture-first"},
		{ID: "two", BaseURL: srv.URL + "/second", Model: "second", APIKey: "fixture-second"},
	}}
	img := image.NewRGBA(image.Rect(0, 0, 8, 8))
	type result struct {
		text string
		err  error
	}
	delayed := make(chan result, 1)
	go func(cfg ai.Config) {
		text, err := ai.RunVisionTask(ctx, cfg, img, ai.TaskTranslate, "Deutsch")
		delayed <- result{text, err}
	}(s.ActiveAIConfig())
	select {
	case <-started:
	case <-ctx.Done():
		t.Fatal("first request did not arrive")
	}
	s.ActiveAIProfileID = "two"
	s.EnsureAIProfiles()
	got, err := ai.RunVisionTask(ctx, s.ActiveAIConfig(), img, ai.TaskTranslate, "日本語")
	if err != nil || got != "second" {
		t.Fatalf("second: %q %v", got, err)
	}
	close(release)
	select {
	case late := <-delayed:
		if late.err != nil || late.text != "first" || s.ActiveAIConfig().Model != "second" || s.AI.Model != "second" {
			t.Fatalf("late first request: %+v, active=%q", late, s.AI.Model)
		}
	case <-ctx.Done():
		t.Fatal("first request did not finish")
	}
}
