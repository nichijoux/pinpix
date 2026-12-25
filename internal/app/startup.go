package app

import (
	"log/slog"

	"pinpix/internal/autostart"
)

// The Windows registration is authoritative; reading settings never enables it.
func (a *App) refreshLaunchAtStartup() {
	enabled, err := autostart.Enabled()
	if err != nil {
		slog.Warn("cannot read startup registration", "error", err)
		return
	}
	a.settings.LaunchAtStartup = enabled
}

// Only update the preference after Windows has accepted the change.
func (a *App) setLaunchAtStartup(enabled bool) bool {
	if err := autostart.SetEnabled(enabled); err != nil {
		slog.Error("cannot change startup registration", "enabled", enabled, "error", err)
		a.ShowToast(a.T("toast.startup_failed", err.Error()))
		return false
	}
	a.settings.LaunchAtStartup = enabled
	return true
}
