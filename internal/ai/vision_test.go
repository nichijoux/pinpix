package ai

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"image"
	"image/color"
	"image/draw"
	"image/jpeg"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"slices"
	"strings"
	"testing"
	"time"

	"pinpix/internal/logging"
)

type visionRequest struct {
	Model       string
	Temperature float64
	Messages    []struct {
		Role    string
		Content []struct {
			Type, Text string
			Image      struct{ URL string } `json:"image_url"`
		}
	}
}

func TestVisionRequestAndFirstChoice(t *testing.T) {
	var samples struct {
		Languages []string
		Tasks     []struct {
			Task           Task
			Target, Prompt string
		}
		Response json.RawMessage
		Result   string
	}
	raw, err := os.ReadFile("../../testdata/behavior/vision.json")
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(raw, &samples); err != nil {
		t.Fatal(err)
	}
	if len(samples.Tasks) != 5 || !slices.Equal(SupportedLanguages, samples.Languages) {
		t.Fatal("vision workflow list changed")
	}
	img := image.NewRGBA(image.Rect(0, 0, 32, 24))
	draw.Draw(img, img.Rect, image.NewUniform(color.RGBA{R: 202, G: 33, B: 47, A: 255}), image.Point{}, draw.Src)
	for i, tc := range samples.Tasks {
		t.Run(string(tc.Task)+tc.Target, func(t *testing.T) {
			suffix, key, auth := "/v1///", "  ", ""
			if i%2 != 0 {
				suffix, key, auth = "/v1/chat/completions/", "  local-fixture ", "Bearer local-fixture"
			}
			reqs := make(chan visionRequest, 1)
			srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.Method != "POST" || r.URL.RequestURI() != "/v1/chat/completions" ||
					r.Header.Get("Content-Type") != "application/json" || r.Header.Get("Authorization") != auth {
					t.Errorf("invalid vision request: %s %s or headers", r.Method, r.URL)
				}
				var req visionRequest
				if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
					t.Error(err)
				}
				select {
				case reqs <- req:
				default:
					t.Error("duplicate vision POST")
				}
				_, _ = w.Write(samples.Response)
			}))
			defer srv.Close()
			cfg := Config{BaseURL: " " + srv.URL + suffix + " ", APIKey: key, Model: "fixture-vision"}
			got, err := RunVisionTask(t.Context(), cfg, img, tc.Task, tc.Target)
			if err != nil || got != samples.Result {
				t.Fatalf("result %q, err=%v", got, err)
			}
			req := <-reqs
			if req.Model != "fixture-vision" || req.Temperature != .1 || len(req.Messages) != 1 || req.Messages[0].Role != "user" {
				t.Fatal("model, temperature or user message changed")
			}
			parts := req.Messages[0].Content
			if len(parts) != 2 || parts[0].Type != "text" || parts[0].Text != tc.Prompt || parts[1].Type != "image_url" {
				t.Fatalf("unexpected multimodal content or prompt for %s", tc.Task)
			}
			payload, ok := strings.CutPrefix(parts[1].Image.URL, "data:image/jpeg;base64,")
			jpg, err := base64.StdEncoding.DecodeString(payload)
			if !ok || err != nil {
				t.Fatal("missing base64 JPEG")
			}
			decoded, err := jpeg.Decode(bytes.NewReader(jpg))
			if err != nil || decoded.Bounds() != img.Bounds() {
				t.Fatalf("JPEG size: %v", err)
			}
			if c := color.RGBAModel.Convert(decoded.At(12, 8)).(color.RGBA); c.R < 198 || c.G > 37 || c.B > 51 {
				t.Fatalf("wrong JPEG content: %v", c)
			}
			var ref bytes.Buffer
			if err := jpeg.Encode(&ref, img, &jpeg.Options{Quality: 88}); err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(jpg, ref.Bytes()) {
				t.Fatal("baseline JPEG encoding is not quality 88")
			}
		})
	}
}

func TestVisionFailureAndLogBoundary(t *testing.T) {
	img := image.NewRGBA(image.Rect(0, 0, 8, 8))
	for _, tc := range []struct {
		name      string
		status    int
		body, err string
	}{
		{"no choices", 200, `{"choices":[]}`, "未返回识别内容"},
		{"malformed", 200, `<html>invalid</html>`, "解析 AI 响应失败"},
		{"wrong shape", 200, `{"choices":[{"message":{"content":[1]}}]}`, "解析 AI 响应失败"},
		{"over limit", 200, strings.Repeat(" ", 4<<20) + `{"choices":[{"message":{"content":"late"}}]}`, "解析 AI 响应失败"},
		{"provider error", 429, " response-only-sentinel ", "HTTP 429: response-only-sentinel"},
		{"empty content", 200, `{"choices":[{"message":{"content":"  "}}]}`, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				w.WriteHeader(tc.status)
				_, _ = io.WriteString(w, tc.body)
			}))
			defer srv.Close()
			cfg := Config{BaseURL: srv.URL, Model: "fixture", APIKey: "request-only-sentinel"}
			got, err := RunVisionTask(t.Context(), cfg, img, TaskTable, "")
			if got != "" || (err != nil) != (tc.err != "") || (err != nil && !strings.Contains(err.Error(), tc.err)) {
				t.Fatalf("response %q, error %v", got, err)
			}
			log := logging.RemoteError(err)
			if strings.Contains(log, "sentinel") || (tc.status == 429 && log != "HTTP 429") {
				t.Fatalf("unsafe log summary: %q", log)
			}
		})
	}
	cfg := Config{BaseURL: "http://127.0.0.1:1/v1", Model: "fixture"}
	if _, err := RunVisionTask(t.Context(), Config{BaseURL: cfg.BaseURL}, img, TaskFormula, ""); err == nil || !strings.Contains(err.Error(), "配置") {
		t.Fatalf("missing model: %v", err)
	}
	if _, err := RunVisionTask(t.Context(), cfg, nil, TaskFormula, ""); err == nil || !strings.Contains(err.Error(), "nil image") {
		t.Fatalf("nil image: %v", err)
	}
	cancelled, cancel := context.WithCancel(t.Context())
	cancel()
	expired, stop := context.WithDeadline(t.Context(), time.Unix(1, 0))
	defer stop()
	for _, ctx := range []context.Context{cancelled, expired} {
		if _, err := RunVisionTask(ctx, cfg, img, TaskDocument, ""); !errors.Is(err, ctx.Err()) {
			t.Fatalf("lost cancellation: %v", err)
		}
	}
}
