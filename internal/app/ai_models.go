package app

import (
	"context"
	"log/slog"

	"github.com/egoist/mygo"

	"pinpix/internal/ai"
	"pinpix/internal/logging"
)

// Model is excluded from the source identity: editing it doesn't invalidate a list.
type aiModelListState struct {
	baseURL string
	apiKey  string
	loading bool
	fetched bool
	models  []string
	err     string
}

func (a *App) aiModelList(profile ai.Profile) aiModelListState {
	a.mu.Lock()
	defer a.mu.Unlock()
	if state := a.aiModelLists[profile.ID]; state != nil &&
		state.baseURL == profile.BaseURL && state.apiKey == profile.APIKey {
		return *state
	}
	return aiModelListState{}
}

// fetchAIModels uses a profile snapshot so switching or deleting profiles while
// loading cannot overwrite the active profile or another endpoint's results.
func (a *App) fetchAIModels(profile ai.Profile) {
	a.mu.Lock()
	if a.aiModelLists == nil {
		a.aiModelLists = make(map[string]*aiModelListState)
	}
	previous := a.aiModelLists[profile.ID]
	if previous != nil && previous.baseURL == profile.BaseURL && previous.apiKey == profile.APIKey && previous.loading {
		a.mu.Unlock()
		return
	}
	state := &aiModelListState{
		baseURL: profile.BaseURL,
		apiKey:  profile.APIKey,
		loading: true,
	}
	if previous != nil && previous.baseURL == profile.BaseURL && previous.apiKey == profile.APIKey {
		state.models = previous.models
		state.fetched = previous.fetched
	}
	a.aiModelLists[profile.ID] = state
	a.mu.Unlock()

	go func() {
		models, err := ai.ListModels(context.Background(), profile.Config())
		if err != nil {
			slog.Warn("AI model list request failed", "error", logging.RemoteError(err))
		} else {
			slog.Info("AI model list loaded", "model_count", len(models))
		}
		a.mu.Lock()
		state.loading = false
		if err != nil {
			state.err = err.Error()
		} else {
			state.models = models
			state.fetched = true
		}
		a.mu.Unlock()
		mygo.RunOnMain(func() { a.invalidateAllWindows() })
	}()
}
