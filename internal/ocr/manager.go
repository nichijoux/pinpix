package ocr

import (
	"archive/zip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	"pinpix/internal/storage"
)

// Engine identifies which offline OCR backend PinPix uses.
type Engine string

const (
	EngineSystem  Engine = "system"
	EnginePPOCRv6 Engine = "ppocrv6"
)

// NormalizeEngine canonicalizes a stored engine preference string.
func NormalizeEngine(s string) Engine {
	switch strings.ToLower(strings.TrimSpace(s)) {
	case string(EnginePPOCRv6):
		return EnginePPOCRv6
	default:
		return EngineSystem
	}
}

// DisplayName returns a concise Chinese UI label for the OCR engine.
func (e Engine) DisplayName() string {
	if e == EnginePPOCRv6 {
		return "PP-OCRv6 高精度离线引擎"
	}
	return "Windows 系统原生 OCR"
}

const (
	detModelFile = "PP-OCRv6_det_small.onnx"
	recModelFile = "PP-OCRv6_rec_small.onnx"
	ortDLLFile   = "onnxruntime.dll"
	ortProvFile  = "onnxruntime_providers_shared.dll"
)

type modelAsset struct {
	Name   string
	Label  string
	URL    string
	SHA256 string
	IsWhl  bool
}

func ppocrAssets() ([]modelAsset, error) {
	if runtime.GOOS != "windows" {
		return nil, errors.New("PP-OCRv6 本地引擎目前仅支持 Windows")
	}
	var ort modelAsset
	switch runtime.GOARCH {
	case "amd64":
		ort = modelAsset{
			Name:   "onnxruntime-1.32.0-win_amd64.whl",
			Label:  "ONNX Runtime 推理引擎",
			URL:    "https://files.pythonhosted.org/packages/a9/3e/27039badc39a1b01628b6b40b1ff1bf4a886e6dfb2f311c483606b7c86f7/onnxruntime-1.32.0-cp312-cp312-win_amd64.whl",
			SHA256: "efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40",
			IsWhl:  true,
		}
	case "arm64":
		ort = modelAsset{
			Name:   "onnxruntime-1.32.0-win_arm64.whl",
			Label:  "ONNX Runtime 推理引擎",
			URL:    "https://files.pythonhosted.org/packages/5d/e1/2ee4e15cebe7c2868e1d9ef391450db0951e6bbb2f01b2eb926722e19397/onnxruntime-1.32.0-cp312-cp312-win_arm64.whl",
			SHA256: "64d394c69d561af3efd4d4f49dcac8f11d0ce135a20701c16d53b74056cd4cf8",
			IsWhl:  true,
		}
	default:
		return nil, fmt.Errorf("不支持的系统架构: %s", runtime.GOARCH)
	}

	return []modelAsset{
		{
			Name:   detModelFile,
			Label:  "PP-OCRv6 文本检测模型",
			URL:    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/det/PP-OCRv6_det_small.onnx",
			SHA256: "090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f",
		},
		{
			Name:   recModelFile,
			Label:  "PP-OCRv6 中文识别模型",
			URL:    "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/rec/PP-OCRv6_rec_small.onnx",
			SHA256: "6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884",
		},
		ort,
	}, nil
}

// DownloadProgress reports live progress while fetching PP-OCRv6 models and runtime.
type DownloadProgress struct {
	Stage      string
	Percent    float64 // 0..100
	ItemIndex  int
	ItemTotal  int
	Downloaded int64
	Total      int64
}

// DefaultModelDir returns the OCR directory in the selected application data root.
func DefaultModelDir() string {
	return storage.Default().OCR()
}

// Installed reports whether all required PP-OCRv6 model and ONNX Runtime files exist.
func Installed(dir string) bool {
	if dir == "" {
		return false
	}
	for _, f := range []string{detModelFile, recModelFile, ortDLLFile} {
		info, err := os.Stat(filepath.Join(dir, f))
		if err != nil || info.IsDir() || info.Size() < 1024 {
			return false
		}
	}
	return true
}

// DiskUsageBytes returns total installed size of PP-OCRv6 files on disk.
func DiskUsageBytes(dir string) int64 {
	if dir == "" {
		return 0
	}
	var total int64
	for _, f := range []string{detModelFile, recModelFile, ortDLLFile, ortProvFile} {
		if info, err := os.Stat(filepath.Join(dir, f)); err == nil && !info.IsDir() {
			total += info.Size()
		}
	}
	return total
}

// Uninstall removes downloaded PP-OCRv6 models and ONNX Runtime DLLs.
func Uninstall(dir string) error {
	if dir == "" {
		return nil
	}
	var firstErr error
	for _, f := range []string{detModelFile, recModelFile, ortDLLFile, ortProvFile} {
		p := filepath.Join(dir, f)
		if err := os.Remove(p); err != nil && !os.IsNotExist(err) && firstErr == nil {
			firstErr = err
		}
	}
	return firstErr
}

// DownloadPPOCRv6 fetches, SHA256-verifies, and atomically installs PP-OCRv6
// ONNX models and ONNX Runtime Windows DLLs into dir.
func DownloadPPOCRv6(ctx context.Context, dir string, onProgress func(DownloadProgress)) error {
	if dir == "" {
		return errors.New("未配置模型存储目录")
	}
	assets, err := ppocrAssets()
	if err != nil {
		return err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return fmt.Errorf("创建模型目录失败: %w", err)
	}

	// Keep the default transport's proxy, dial timeouts and HTTP/2 support.
	transport := http.DefaultTransport.(*http.Transport).Clone()
	transport.ResponseHeaderTimeout = 30 * time.Second
	transport.TLSHandshakeTimeout = 20 * time.Second
	defer transport.CloseIdleConnections()
	client := &http.Client{
		Timeout:   5 * time.Minute,
		Transport: transport,
	}

	totalItems := len(assets)
	for i, asset := range assets {
		if ctx.Err() != nil {
			return ctx.Err()
		}
		// Skip already installed non-wheel models
		if !asset.IsWhl {
			if info, err := os.Stat(filepath.Join(dir, asset.Name)); err == nil && info.Size() > 1024 {
				if onProgress != nil {
					onProgress(DownloadProgress{
						Stage:     fmt.Sprintf("%s 已就绪", asset.Label),
						Percent:   float64(i+1) * 100 / float64(totalItems),
						ItemIndex: i + 1,
						ItemTotal: totalItems,
					})
				}
				continue
			}
		}

		tmpPath := filepath.Join(dir, asset.Name+".download")
		if err := downloadAsset(ctx, client, asset, tmpPath, func(got, total int64) {
			if onProgress == nil {
				return
			}
			itemFrac := 0.0
			if total > 0 {
				itemFrac = float64(got) / float64(total)
			}
			pct := (float64(i) + itemFrac) * 100.0 / float64(totalItems)
			onProgress(DownloadProgress{
				Stage:      fmt.Sprintf("正在下载 %s (%d/%d)", asset.Label, i+1, totalItems),
				Percent:    pct,
				ItemIndex:  i + 1,
				ItemTotal:  totalItems,
				Downloaded: got,
				Total:      total,
			})
		}); err != nil {
			_ = os.Remove(tmpPath)
			return err
		}

		if asset.IsWhl {
			if onProgress != nil {
				onProgress(DownloadProgress{
					Stage:     "正在解压 ONNX Runtime 引擎...",
					Percent:   96,
					ItemIndex: i + 1,
					ItemTotal: totalItems,
				})
			}
			err := extractORTFromWhl(tmpPath, dir)
			_ = os.Remove(tmpPath)
			if err != nil {
				return err
			}
		} else {
			finalPath := filepath.Join(dir, asset.Name)
			_ = os.Remove(finalPath)
			if err := os.Rename(tmpPath, finalPath); err != nil {
				_ = os.Remove(tmpPath)
				return err
			}
		}
	}

	if onProgress != nil {
		onProgress(DownloadProgress{
			Stage:     "PP-OCRv6 离线引擎安装完成",
			Percent:   100,
			ItemIndex: totalItems,
			ItemTotal: totalItems,
		})
	}
	return nil
}

// retryableDownloadError distinguishes interrupted transfers and temporary
// server errors from permanent failures such as a bad URL or an unwritable file.
type retryableDownloadError struct{ error }

func (e *retryableDownloadError) Unwrap() error { return e.error }

func downloadAsset(ctx context.Context, client *http.Client, asset modelAsset, dstPath string, onBytes func(got, total int64)) error {
	const attempts = 3
	var err error
	for attempt := 0; attempt < attempts; attempt++ {
		if ctx.Err() != nil {
			err = ctx.Err()
			break
		}
		if onBytes != nil {
			onBytes(0, 0)
		}
		err = downloadAssetAttempt(ctx, client, asset, dstPath, onBytes)
		if err == nil {
			return nil
		}
		if ctx.Err() != nil {
			err = ctx.Err()
			break
		}
		slog.Warn("OCR asset download attempt failed", "asset", asset.Name, "attempt", attempt+1, "error", err)
		var retryable *retryableDownloadError
		if !errors.As(err, &retryable) {
			break
		}
		if attempt == attempts-1 {
			err = fmt.Errorf("%w（自动重试 %d 次后仍失败，请检查网络后重试）", err, attempts-1)
			break
		}
		timer := time.NewTimer(time.Duration(1<<attempt) * 500 * time.Millisecond)
		select {
		case <-ctx.Done():
			timer.Stop()
			err = ctx.Err()
		case <-timer.C:
			continue
		}
		break
	}
	_ = os.Remove(dstPath)
	return err
}

func downloadAssetAttempt(ctx context.Context, client *http.Client, asset modelAsset, dstPath string, onBytes func(got, total int64)) error {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, asset.URL, nil)
	if err != nil {
		return err
	}
	req.Header.Set("User-Agent", "PinPix/1.0")
	resp, err := client.Do(req)
	if err != nil {
		return &retryableDownloadError{fmt.Errorf("下载 %s 失败: %w", asset.Label, err)}
	}
	defer resp.Body.Close()

	if resp.StatusCode != http.StatusOK {
		err := fmt.Errorf("下载 %s 返回状态 %d", asset.Label, resp.StatusCode)
		if resp.StatusCode == http.StatusRequestTimeout || resp.StatusCode == http.StatusTooManyRequests || resp.StatusCode >= 500 {
			return &retryableDownloadError{err}
		}
		return err
	}

	f, err := os.Create(dstPath)
	if err != nil {
		return err
	}

	h := sha256.New()
	buf := make([]byte, 64*1024)
	var written int64
	lastReport := time.Now()
	for {
		if ctx.Err() != nil {
			f.Close()
			return ctx.Err()
		}
		n, rErr := resp.Body.Read(buf)
		if n > 0 {
			if _, wErr := f.Write(buf[:n]); wErr != nil {
				f.Close()
				return wErr
			}
			_, _ = h.Write(buf[:n])
			written += int64(n)
			if onBytes != nil && time.Since(lastReport) >= 80*time.Millisecond {
				onBytes(written, resp.ContentLength)
				lastReport = time.Now()
			}
		}
		if rErr == io.EOF {
			break
		}
		if rErr != nil {
			f.Close()
			return &retryableDownloadError{fmt.Errorf("读取 %s 失败（网络连接中断）: %w", asset.Label, rErr)}
		}
	}
	if err := f.Close(); err != nil {
		return err
	}
	if onBytes != nil {
		onBytes(written, resp.ContentLength)
	}

	if asset.SHA256 != "" {
		gotHex := hex.EncodeToString(h.Sum(nil))
		if !strings.EqualFold(gotHex, asset.SHA256) {
			return &retryableDownloadError{fmt.Errorf("%s 校验失败 (SHA256 不匹配)", asset.Label)}
		}
	}
	return nil
}

func extractORTFromWhl(whlPath, destDir string) error {
	zr, err := zip.OpenReader(whlPath)
	if err != nil {
		return err
	}
	defer zr.Close()

	want := map[string]string{
		"onnxruntime/capi/onnxruntime.dll":                  ortDLLFile,
		"onnxruntime/capi/onnxruntime_providers_shared.dll": ortProvFile,
	}
	foundMain := false

	for _, f := range zr.File {
		targetName, ok := want[f.Name]
		if !ok {
			continue
		}
		rc, err := f.Open()
		if err != nil {
			return err
		}
		tmpOut := filepath.Join(destDir, targetName+".tmp")
		out, err := os.Create(tmpOut)
		if err != nil {
			rc.Close()
			return err
		}
		_, copyErr := io.Copy(out, rc)
		closeErr := out.Close()
		rc.Close()
		if copyErr != nil || closeErr != nil {
			_ = os.Remove(tmpOut)
			if copyErr != nil {
				return copyErr
			}
			return closeErr
		}
		finalPath := filepath.Join(destDir, targetName)
		_ = os.Remove(finalPath)
		if err := os.Rename(tmpOut, finalPath); err != nil {
			_ = os.Remove(tmpOut)
			return err
		}
		if targetName == ortDLLFile {
			foundMain = true
		}
	}

	if !foundMain {
		return errors.New("安装包中未找到 onnxruntime.dll")
	}
	return nil
}
