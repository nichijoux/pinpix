package ai

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"reflect"
	"strings"
	"testing"
)

func TestListModels(t *testing.T) {
	for _, tc := range []struct {
		name, suffix, key string
	}{
		{"authenticated", "/v1", "secret"},
		{"local without key", "/v1/", ""},
		{"completion URL", "/v1/chat/completions/", "secret"},
		{"models URL", "/v1/models", "secret"},
		{"query preserved", "/v1?tenant=demo", "secret"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.Method != http.MethodGet || r.URL.Path != "/v1/models" {
					t.Errorf("unexpected request: %s %s", r.Method, r.URL)
				}
				wantAuth := ""
				if tc.key != "" {
					wantAuth = "Bearer " + tc.key
				}
				if got := r.Header.Get("Authorization"); got != wantAuth {
					t.Errorf("Authorization = %q, want %q", got, wantAuth)
				}
				if strings.Contains(tc.suffix, "tenant=") && r.URL.Query().Get("tenant") != "demo" {
					t.Error("query parameter was lost")
				}
				fmt.Fprint(w, `{"data":[{"id":"z-vision"},{"id":" a-vision "},{"id":"z-vision"},{"id":""},{"id":"   "}]}`)
			}))
			defer server.Close()
			got, err := ListModels(context.Background(), Config{BaseURL: " " + server.URL + tc.suffix + " ", APIKey: " " + tc.key + " "})
			if err != nil || !reflect.DeepEqual(got, []string{"a-vision", "z-vision"}) {
				t.Fatalf("ListModels = %v, %v", got, err)
			}
		})
	}
}

func TestListModelsResponses(t *testing.T) {
	for _, tc := range []struct {
		name    string
		status  int
		body    string
		wantErr string
	}{
		{"empty list", 200, `{"data":[]}`, ""},
		{"missing list", 200, `{}`, "missing the data array"},
		{"null list", 200, `{"data":null}`, "missing the data array"},
		{"invalid JSON", 200, `<html>bad gateway</html>`, "parse model list"},
		{"unauthorized", 401, `{"error":{"message":"invalid API key"}}`, "HTTP 401"},
		{"unsupported", 404, `not found`, "HTTP 404"},
		{"unavailable", 503, `unavailable`, "HTTP 503"},
		{"oversized", 200, strings.Repeat(" ", (4<<20)+1), "too large"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				w.WriteHeader(tc.status)
				fmt.Fprint(w, tc.body)
			}))
			defer server.Close()
			models, err := ListModels(context.Background(), Config{BaseURL: server.URL})
			if tc.wantErr == "" {
				if err != nil || len(models) != 0 {
					t.Fatalf("expected empty model list, got %v, %v", models, err)
				}
			} else if err == nil || !strings.Contains(err.Error(), tc.wantErr) {
				t.Fatalf("error = %v, want %q", err, tc.wantErr)
			}
		})
	}
}

func TestListModelsInvalidURLAndCancellation(t *testing.T) {
	for _, base := range []string{"", "localhost:11434/v1", "ftp://example.com/v1", "://bad"} {
		if _, err := ListModels(context.Background(), Config{BaseURL: base}); err == nil {
			t.Errorf("expected invalid URL error for %q", base)
		}
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := ListModels(ctx, Config{BaseURL: "http://127.0.0.1:1/v1"}); err == nil {
		t.Error("expected cancellation error")
	}
}
