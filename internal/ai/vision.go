package ai

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"image"
	"image/jpeg"
	"io"
	"net/http"
	"strings"
	"time"
)

// Task defines PixPin's four AI Vision workflows (BYOK OpenAI-compatible Vision API).
type Task string

const (
	TaskTranslate Task = "translate"
	TaskDocument  Task = "document"
	TaskTable     Task = "table"
	TaskFormula   Task = "formula"
)

// SupportedLanguages lists PixPin's 17+ translation target languages.
var SupportedLanguages = []string{
	"简体中文", "繁体中文", "English", "日本語", "한국어",
	"Français", "Deutsch", "Español", "Русский", "Português",
	"Italiano", "Nederlands", "Polski", "Türkçe", "العربية",
	"ไทย", "Tiếng Việt",
}

// Config holds user-configured OpenAI-compatible API credentials (OpenAI / DeepSeek / Gemini / Qwen-VL / local Ollama).
type Config struct {
	BaseURL string `json:"base_url"`
	APIKey  string `json:"api_key"`
	Model   string `json:"model"`
}

// Profile represents a named OpenAI-compatible Vision API configuration so users
// can maintain and switch between multiple providers (e.g. OpenAI, Qwen-VL, Gemini, Ollama).
type Profile struct {
	ID      string `json:"id"`
	Name    string `json:"name"`
	BaseURL string `json:"base_url"`
	APIKey  string `json:"api_key"`
	Model   string `json:"model"`
}

// Config converts a Profile into an executable Vision Config.
func (p Profile) Config() Config {
	return Config{
		BaseURL: p.BaseURL,
		APIKey:  p.APIKey,
		Model:   p.Model,
	}
}

// Configured reports whether the user has set up an AI Vision endpoint.
func (c Config) Configured() bool {
	return strings.TrimSpace(c.BaseURL) != "" && strings.TrimSpace(c.Model) != ""
}

// RunVisionTask sends an image + task prompt to any OpenAI-compatible `/chat/completions` Vision API.
func RunVisionTask(ctx context.Context, cfg Config, img image.Image, task Task, targetLang string) (string, error) {
	if !cfg.Configured() {
		return "", errors.New("请先在「设置 → 识别与 AI」配置 OpenAI 兼容视觉接口（支持 OpenAI / Gemini / Qwen-VL / 本地 Ollama）")
	}
	if img == nil {
		return "", errors.New("ai: nil image")
	}
	var jpg bytes.Buffer
	if err := jpeg.Encode(&jpg, img, &jpeg.Options{Quality: 88}); err != nil {
		return "", err
	}
	dataURL := "data:image/jpeg;base64," + base64.StdEncoding.EncodeToString(jpg.Bytes())
	prompt := promptForTask(task, targetLang)

	reqBody := map[string]any{
		"model": cfg.Model,
		"messages": []map[string]any{
			{
				"role": "user",
				"content": []map[string]any{
					{"type": "text", "text": prompt},
					{"type": "image_url", "image_url": map[string]string{"url": dataURL}},
				},
			},
		},
		"temperature": 0.1,
	}
	payload, err := json.Marshal(reqBody)
	if err != nil {
		return "", err
	}

	endpoint := strings.TrimRight(strings.TrimSpace(cfg.BaseURL), "/")
	if !strings.HasSuffix(endpoint, "/chat/completions") {
		endpoint += "/chat/completions"
	}

	req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewReader(payload))
	if err != nil {
		return "", err
	}
	req.Header.Set("Content-Type", "application/json")
	if strings.TrimSpace(cfg.APIKey) != "" {
		req.Header.Set("Authorization", "Bearer "+strings.TrimSpace(cfg.APIKey))
	}

	client := &http.Client{Timeout: 60 * time.Second}
	resp, err := client.Do(req)
	if err != nil {
		return "", fmt.Errorf("AI 请求失败: %w", err)
	}
	defer resp.Body.Close()

	raw, err := io.ReadAll(io.LimitReader(resp.Body, 4<<20))
	if err != nil {
		return "", err
	}
	if resp.StatusCode >= 300 {
		return "", fmt.Errorf("AI 接口返回 HTTP %d: %s", resp.StatusCode, strings.TrimSpace(string(raw)))
	}

	var parsed struct {
		Choices []struct {
			Message struct {
				Content string `json:"content"`
			} `json:"message"`
		} `json:"choices"`
	}
	if err := json.Unmarshal(raw, &parsed); err != nil {
		return "", fmt.Errorf("解析 AI 响应失败: %w", err)
	}
	if len(parsed.Choices) == 0 {
		return "", errors.New("AI 未返回识别内容")
	}
	return strings.TrimSpace(parsed.Choices[0].Message.Content), nil
}

func promptForTask(task Task, targetLang string) string {
	switch task {
	case TaskTranslate:
		if targetLang == "" {
			targetLang = "简体中文"
		}
		return fmt.Sprintf("请准确识别图片中的全部文字，并翻译为地道自然的%s。保持原有的段落换行与条目结构，仅输出译文内容，不要添加多余解释。", targetLang)
	case TaskDocument:
		return "请完整识别图片中的文档内容，精准还原标题层级（使用 Markdown #/##/###）、段落、列表与表格结构。仅输出整理后的 Markdown 文档内容，不要包裹在多余说明中。"
	case TaskTable:
		return "请精准识别图片中的表格数据，完整还原所有行与列。严格输出标准 Markdown 表格（使用 | 列1 | 列2 | 格式），不要添加任何前后解释文字。"
	case TaskFormula:
		return "请精准识别图片中的数学/物理公式，并直接输出标准 LaTeX 公式代码（如 \\int_{0}^{\\tau} v_x(t)\\,dt）。仅输出纯净 LaTeX 代码，不要包含 $$ 定界符或多余解释。"
	default:
		return "请准确提取图片中的全部文字。"
	}
}
