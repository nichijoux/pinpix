package updater

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"time"

	"pinpix/internal/storage"
)

// DefaultRepo is the official GitHub repository checked for PinPix releases.
// It can still be overridden at build time via:
// -ldflags "-X pinpix/internal/updater.DefaultRepo=owner/repo"
var DefaultRepo = "nichijoux/pinpix"

// ReleaseInfo describes a newer GitHub Release discovered by the auto-updater.
type ReleaseInfo struct {
	Version     string
	TagName     string
	Title       string
	Notes       string
	HTMLURL     string
	AssetName   string
	DownloadURL string
	AssetSize   int64
	PublishedAt time.Time
}

// CheckResult summarizes an update check against GitHub Releases.
type CheckResult struct {
	CurrentVersion string
	HasUpdate      bool
	Release        *ReleaseInfo
	CheckedAt      time.Time
}

// CheckGitHub queries GitHub's latest release API for repo ("owner/name")
// and compares the published semantic version against currentVersion.
func CheckGitHub(ctx context.Context, repo, currentVersion string) (CheckResult, error) {
	repo = strings.Trim(strings.TrimSpace(repo), "/")
	if repo == "" {
		repo = strings.Trim(strings.TrimSpace(DefaultRepo), "/")
	}
	if repo == "" || !strings.Contains(repo, "/") {
		return CheckResult{CurrentVersion: currentVersion, CheckedAt: time.Now()},
			errors.New("更新仓库配置无效")
	}

	url := fmt.Sprintf("https://api.github.com/repos/%s/releases/latest", repo)
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return CheckResult{}, err
	}
	req.Header.Set("Accept", "application/vnd.github+json")
	req.Header.Set("User-Agent", "PinPix-Updater/"+strings.TrimPrefix(currentVersion, "v"))

	client := &http.Client{Timeout: 15 * time.Second}
	resp, err := client.Do(req)
	if err != nil {
		return CheckResult{}, fmt.Errorf("检查更新网络失败: %w", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode == http.StatusNotFound {
		return CheckResult{CurrentVersion: currentVersion, CheckedAt: time.Now()}, nil
	}
	if resp.StatusCode >= 300 {
		return CheckResult{}, fmt.Errorf("GitHub API 返回 HTTP %d", resp.StatusCode)
	}

	var gh struct {
		TagName     string    `json:"tag_name"`
		Name        string    `json:"name"`
		Body        string    `json:"body"`
		HTMLURL     string    `json:"html_url"`
		PublishedAt time.Time `json:"published_at"`
		Assets      []struct {
			Name               string `json:"name"`
			Size               int64  `json:"size"`
			BrowserDownloadURL string `json:"browser_download_url"`
		} `json:"assets"`
	}
	if err := json.NewDecoder(io.LimitReader(resp.Body, 2<<20)).Decode(&gh); err != nil {
		return CheckResult{}, fmt.Errorf("解析更新信息失败: %w", err)
	}

	latestVer := strings.TrimPrefix(strings.TrimSpace(gh.TagName), "v")
	curVer := strings.TrimPrefix(strings.TrimSpace(currentVersion), "v")
	if latestVer == "" {
		return CheckResult{CurrentVersion: curVer, CheckedAt: time.Now()}, nil
	}

	info := &ReleaseInfo{
		Version:     latestVer,
		TagName:     gh.TagName,
		Title:       gh.Name,
		Notes:       strings.TrimSpace(gh.Body),
		HTMLURL:     gh.HTMLURL,
		PublishedAt: gh.PublishedAt,
	}

	// Pick best Windows asset matching current architecture (installer preferred, then portable exe)
	arch := runtime.GOARCH
	bestPrio := -1
	for _, asset := range gh.Assets {
		lower := strings.ToLower(asset.Name)
		if !strings.HasSuffix(lower, ".exe") {
			continue
		}
		prio := 0
		if strings.Contains(lower, "setup") && strings.Contains(lower, arch) {
			prio = 100
		} else if strings.Contains(lower, "portable") && strings.Contains(lower, arch) {
			prio = 80
		} else if lower == "pinpix.exe" && arch == "amd64" {
			prio = 70
		} else if strings.Contains(lower, "setup") {
			prio = 50
		}
		if prio > bestPrio {
			bestPrio = prio
			info.AssetName = asset.Name
			info.DownloadURL = asset.BrowserDownloadURL
			info.AssetSize = asset.Size
		}
	}

	return CheckResult{
		CurrentVersion: curVer,
		HasUpdate:      CompareSemver(latestVer, curVer) > 0,
		Release:        info,
		CheckedAt:      time.Now(),
	}, nil
}

// DownloadAsset downloads a release into the application data update cache.
func DownloadAsset(ctx context.Context, rel *ReleaseInfo, onProgress func(pct float64, got, total int64)) (string, error) {
	return downloadAssetTo(ctx, rel, storage.Default().Updates(), onProgress)
}

func downloadAssetTo(ctx context.Context, rel *ReleaseInfo, dir string, onProgress func(pct float64, got, total int64)) (string, error) {
	if rel == nil || strings.TrimSpace(rel.DownloadURL) == "" {
		return "", errors.New("当前发行版未提供可下载的 Windows 安装包")
	}
	name := rel.AssetName
	if name == "" {
		name = "PinPix-update.exe"
	}
	if name == "." || name == ".." || strings.ContainsAny(name, `/\:`) {
		return "", errors.New("invalid update asset filename")
	}
	storage.CleanupUpdates(dir, time.Now())
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	dst := filepath.Join(dir, name)
	tmp := dst + ".part"

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, rel.DownloadURL, nil)
	if err != nil {
		return "", err
	}
	req.Header.Set("User-Agent", "PinPix-Updater")

	client := &http.Client{Timeout: 0}
	resp, err := client.Do(req)
	if err != nil {
		return "", err
	}
	defer resp.Body.Close()

	if resp.StatusCode != http.StatusOK {
		return "", fmt.Errorf("下载更新失败 (HTTP %d)", resp.StatusCode)
	}

	f, err := os.Create(tmp)
	if err != nil {
		return "", err
	}
	defer func() {
		_ = f.Close()
		_ = os.Remove(tmp)
	}()
	total := resp.ContentLength
	if total <= 0 {
		total = rel.AssetSize
	}
	buf := make([]byte, 64*1024)
	var written int64
	last := time.Now()
	for {
		if ctx.Err() != nil {
			f.Close()
			_ = os.Remove(tmp)
			return "", ctx.Err()
		}
		n, rErr := resp.Body.Read(buf)
		if n > 0 {
			if _, wErr := f.Write(buf[:n]); wErr != nil {
				f.Close()
				_ = os.Remove(tmp)
				return "", wErr
			}
			written += int64(n)
			if onProgress != nil && time.Since(last) >= 80*time.Millisecond {
				pct := 0.0
				if total > 0 {
					pct = float64(written) * 100.0 / float64(total)
				}
				onProgress(pct, written, total)
				last = time.Now()
			}
		}
		if rErr == io.EOF {
			break
		}
		if rErr != nil {
			f.Close()
			_ = os.Remove(tmp)
			return "", rErr
		}
	}
	if err := f.Close(); err != nil {
		_ = os.Remove(tmp)
		return "", err
	}
	_ = os.Remove(dst)
	if err := os.Rename(tmp, dst); err != nil {
		_ = os.Remove(tmp)
		return "", err
	}
	if onProgress != nil {
		onProgress(100, written, total)
	}
	return dst, nil
}

// LaunchInstaller starts the downloaded Windows installer or portable binary.
func LaunchInstaller(path string) error {
	cmd := exec.Command(path)
	return cmd.Start()
}

// CompareSemver returns 1 if a > b, -1 if a < b, 0 if equal.
// Handles leading "v" and prerelease suffixes (e.g. "1.2.0-beta.1" < "1.2.0").
func CompareSemver(a, b string) int {
	pa, preA := splitSemver(a)
	pb, preB := splitSemver(b)
	for i := 0; i < 3; i++ {
		if pa[i] > pb[i] {
			return 1
		}
		if pa[i] < pb[i] {
			return -1
		}
	}
	if preA == "" && preB != "" {
		return 1
	}
	if preA != "" && preB == "" {
		return -1
	}
	if preA > preB {
		return 1
	}
	if preA < preB {
		return -1
	}
	return 0
}

func splitSemver(s string) ([3]int, string) {
	s = strings.TrimPrefix(strings.TrimSpace(s), "v")
	var pre string
	if idx := strings.IndexByte(s, '-'); idx >= 0 {
		pre = s[idx+1:]
		s = s[:idx]
	}
	parts := strings.Split(s, ".")
	var nums [3]int
	for i := 0; i < 3 && i < len(parts); i++ {
		nums[i], _ = strconv.Atoi(parts[i])
	}
	return nums, pre
}
