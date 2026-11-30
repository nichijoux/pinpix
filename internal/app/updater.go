package app

import (
	"context"
	"fmt"
	"log/slog"
	"strings"
	"time"

	"github.com/egoist/mygo"

	"pinpix/internal/updater"
)

const appVersionFallback = "1.0.0"

// UpdateState tracks live update checking and downloading state for the UI & tray.
type UpdateState struct {
	Checking     bool
	Downloading  bool
	DownloadPct  float64
	HasUpdate    bool
	LatestVer    string
	Release      *updater.ReleaseInfo
	LastChecked  time.Time
	StatusMsg    string
	ErrorMsg     string
	DownloadedTo string
}

// AppVersion returns PinPix's running semantic version without leading "v".
func (a *App) AppVersion() string {
	v := strings.TrimPrefix(strings.TrimSpace(mygo.App.Version()), "v")
	if v == "" || v == "0.0.0" {
		return appVersionFallback
	}
	return v
}

// GetUpdateState returns a thread-safe snapshot of the current update state.
func (a *App) GetUpdateState() UpdateState {
	a.mu.Lock()
	defer a.mu.Unlock()
	return a.updateState
}

// startAutoUpdateCheckLoop performs a quiet startup check (when enabled) and periodic 12h checks.
func (a *App) startAutoUpdateCheckLoop() {
	go func() {
		// Wait briefly after startup so cold start stays instantaneous.
		time.Sleep(5 * time.Second)
		a.mu.Lock()
		auto := a.settings.AutoCheckUpdates
		repo := strings.TrimSpace(a.settings.UpdateRepo)
		if repo == "" {
			repo = strings.TrimSpace(updater.DefaultRepo)
		}
		a.mu.Unlock()
		if auto && (mygo.Updater.Enabled() || repo != "") {
			a.CheckForUpdates(true)
		}

		ticker := time.NewTicker(12 * time.Hour)
		defer ticker.Stop()
		for range ticker.C {
			a.mu.Lock()
			q := a.quitting
			on := a.settings.AutoCheckUpdates
			r := strings.TrimSpace(a.settings.UpdateRepo)
			if r == "" {
				r = strings.TrimSpace(updater.DefaultRepo)
			}
			a.mu.Unlock()
			if q {
				return
			}
			if on && (mygo.Updater.Enabled() || r != "") {
				a.CheckForUpdates(true)
			}
		}
	}()
}

// CheckForUpdates checks MyGo's native signed updater (when enabled) or GitHub Releases API.
// If silent is true, errors and "already up-to-date" toasts are suppressed.
func (a *App) CheckForUpdates(silent bool) {
	a.mu.Lock()
	if a.updateState.Checking || a.updateState.Downloading {
		a.mu.Unlock()
		return
	}
	a.updateState.Checking = true
	a.updateState.ErrorMsg = ""
	a.updateState.StatusMsg = "正在检查最新版本..."
	repo := a.settings.UpdateRepo
	a.mu.Unlock()
	a.invalidateAllWindows()

	slog.Info("update check started", "silent", silent, "native", mygo.Updater.Enabled())
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
		defer cancel()

		// 1. Prefer MyGo native signed updater when configured in mygo.json
		if mygo.Updater.Enabled() {
			upd, err := mygo.Updater.Check(ctx)
			if err != nil {
				slog.Warn("native update check failed", "error", err)
			} else {
				slog.Info("native update check completed", "update_available", upd != nil)
			}
			a.mu.Lock()
			a.updateState.Checking = false
			a.updateState.LastChecked = time.Now()
			if err != nil {
				a.updateState.ErrorMsg = err.Error()
				a.updateState.StatusMsg = ""
			} else if upd != nil {
				ver := strings.TrimPrefix(strings.TrimSpace(upd.Version), "v")
				a.updateState.HasUpdate = true
				a.updateState.LatestVer = ver
				a.updateState.StatusMsg = fmt.Sprintf("发现新版本 v%s（支持应用内直接升级）", ver)
			} else {
				a.updateState.HasUpdate = false
				a.updateState.LatestVer = a.AppVersion()
				a.updateState.StatusMsg = "当前已是最新版本"
			}
			a.mu.Unlock()
			mygo.RunOnMain(func() {
				a.rebuildTrayMenu()
				a.invalidateAllWindows()
				if err == nil && upd != nil {
					a.ShowToast(fmt.Sprintf("发现新版本 v%s，可在「关于」中一键升级", strings.TrimPrefix(upd.Version, "v")))
				} else if !silent && err == nil {
					a.ShowToast("当前已是最新版本 v" + a.AppVersion())
				}
			})
			return
		}

		// 2. Fallback / default: Pure-Go GitHub Releases semver check
		res, err := updater.CheckGitHub(ctx, repo, a.AppVersion())
		if err != nil {
			slog.Warn("GitHub update check failed", "error", err)
		} else {
			slog.Info("GitHub update check completed", "update_available", res.HasUpdate)
		}
		a.mu.Lock()
		a.updateState.Checking = false
		a.updateState.LastChecked = res.CheckedAt
		if err != nil {
			a.updateState.ErrorMsg = err.Error()
			a.updateState.StatusMsg = ""
		} else if res.HasUpdate && res.Release != nil {
			a.updateState.HasUpdate = true
			a.updateState.LatestVer = res.Release.Version
			a.updateState.Release = res.Release
			a.updateState.StatusMsg = fmt.Sprintf("发现新版本 v%s", res.Release.Version)
		} else {
			a.updateState.HasUpdate = false
			a.updateState.LatestVer = a.AppVersion()
			a.updateState.Release = res.Release
			a.updateState.StatusMsg = "当前已是最新版本"
		}
		a.mu.Unlock()

		mygo.RunOnMain(func() {
			a.rebuildTrayMenu()
			a.invalidateAllWindows()
			if err == nil && res.HasUpdate && res.Release != nil {
				a.ShowToast(fmt.Sprintf("发现新版本 v%s，可在「关于」中下载升级", res.Release.Version))
			} else if !silent && err == nil {
				a.ShowToast("当前已是最新版本 v" + a.AppVersion())
			}
		})
	}()
}

// InstallAvailableUpdate downloads and installs the pending update (via MyGo native updater or GitHub Release installer).
func (a *App) InstallAvailableUpdate() {
	a.mu.Lock()
	if a.updateState.Downloading {
		a.mu.Unlock()
		return
	}
	rel := a.updateState.Release
	a.updateState.Downloading = true
	a.updateState.DownloadPct = 0
	a.updateState.ErrorMsg = ""
	a.updateState.StatusMsg = "正在下载更新包..."
	a.mu.Unlock()
	a.invalidateAllWindows()

	slog.Info("update installation started")
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Minute)
		defer cancel()

		if mygo.Updater.Enabled() {
			upd, err := mygo.Updater.Check(ctx)
			if err == nil && upd != nil {
				if err := upd.Install(ctx, func(done, total int64) {
					if total > 0 {
						a.mu.Lock()
						a.updateState.DownloadPct = float64(done) * 100 / float64(total)
						a.mu.Unlock()
						mygo.RunOnMain(func() { a.invalidateAllWindows() })
					}
				}); err == nil {
					mygo.App.Relaunch()
					return
				} else {
					slog.Error("native update installation failed", "error", err)
					a.mu.Lock()
					a.updateState.Downloading = false
					a.updateState.ErrorMsg = "安装失败: " + err.Error()
					a.mu.Unlock()
					mygo.RunOnMain(func() { a.invalidateAllWindows() })
					return
				}
			}
		}

		if rel == nil {
			a.mu.Lock()
			a.updateState.Downloading = false
			a.updateState.ErrorMsg = "未找到可用的更新信息"
			a.mu.Unlock()
			mygo.RunOnMain(func() { a.invalidateAllWindows() })
			return
		}

		path, err := updater.DownloadAsset(ctx, rel, func(pct float64, got, total int64) {
			a.mu.Lock()
			a.updateState.DownloadPct = pct
			a.updateState.StatusMsg = fmt.Sprintf("正在下载 %s (%.0f%%)", rel.AssetName, pct)
			a.mu.Unlock()
			mygo.RunOnMain(func() { a.invalidateAllWindows() })
		})
		if err != nil {
			slog.Error("update download failed", "error", err)
			a.mu.Lock()
			a.updateState.Downloading = false
			a.updateState.ErrorMsg = err.Error()
			a.mu.Unlock()
			mygo.RunOnMain(func() { a.invalidateAllWindows() })
			return
		}

		a.mu.Lock()
		a.updateState.Downloading = false
		a.updateState.DownloadPct = 100
		a.updateState.DownloadedTo = path
		a.updateState.StatusMsg = "下载完成，正在启动安装程序..."
		a.mu.Unlock()
		mygo.RunOnMain(func() { a.invalidateAllWindows() })

		if err := updater.LaunchInstaller(path); err != nil {
			slog.Error("cannot launch update installer", "path", path, "error", err)
			a.mu.Lock()
			a.updateState.ErrorMsg = "启动安装程序失败: " + err.Error()
			a.mu.Unlock()
			mygo.RunOnMain(func() { a.invalidateAllWindows() })
			return
		}
		slog.Info("update installer launched", "path", path)
		mygo.RunOnMain(func() {
			a.ShowToast("已启动新版安装程序，即将退出当前实例")
			time.AfterFunc(800*time.Millisecond, func() { mygo.App.Quit() })
		})
	}()
}
