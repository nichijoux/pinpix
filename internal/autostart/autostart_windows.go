//go:build windows

// Package autostart manages the current user's login startup registration.
package autostart

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"

	"golang.org/x/sys/windows/registry"
)

const (
	runKeyPath = `Software\Microsoft\Windows\CurrentVersion\Run`
	valueName  = "PinPix"
)

// Enabled reports whether PinPix has a nonempty startup command in HKCU's Run key.
// A missing key or value is treated as disabled. It does not change the registry.
func Enabled() (bool, error) {
	return enabledAt(runKeyPath)
}

// SetEnabled registers the quoted absolute path of the current executable as a
// REG_SZ startup command, or removes only PinPix's value. Disabling is idempotent.
func SetEnabled(enabled bool) error {
	if !enabled {
		return setEnabledAt(runKeyPath, "", false)
	}
	executable, err := os.Executable()
	if err != nil {
		return fmt.Errorf("autostart: locate current executable: %w", err)
	}
	return setEnabledAt(runKeyPath, executable, true)
}

// The key path is injectable so tests can use isolated HKCU keys instead of Run.
func enabledAt(keyPath string) (bool, error) {
	key, err := registry.OpenKey(registry.CURRENT_USER, keyPath, registry.QUERY_VALUE)
	if errors.Is(err, registry.ErrNotExist) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("autostart: open HKCU\\%s: %w", keyPath, err)
	}
	defer key.Close()

	command, _, err := key.GetStringValue(valueName)
	if errors.Is(err, registry.ErrNotExist) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("autostart: read %s: %w", valueName, err)
	}
	return command != "", nil
}

func setEnabledAt(keyPath, executable string, enabled bool) error {
	if !enabled {
		key, err := registry.OpenKey(registry.CURRENT_USER, keyPath, registry.SET_VALUE)
		if errors.Is(err, registry.ErrNotExist) {
			return nil
		}
		if err != nil {
			return fmt.Errorf("autostart: open HKCU\\%s: %w", keyPath, err)
		}
		defer key.Close()

		if err := key.DeleteValue(valueName); err != nil && !errors.Is(err, registry.ErrNotExist) {
			return fmt.Errorf("autostart: remove %s: %w", valueName, err)
		}
		return nil
	}

	absolute, err := filepath.Abs(executable)
	if err != nil {
		return fmt.Errorf("autostart: resolve executable path: %w", err)
	}
	key, _, err := registry.CreateKey(registry.CURRENT_USER, keyPath, registry.SET_VALUE)
	if err != nil {
		return fmt.Errorf("autostart: create HKCU\\%s: %w", keyPath, err)
	}
	defer key.Close()

	// Executable filenames on Windows cannot contain quotes. Always quote the
	// whole path so spaces and Unicode survive without adding any arguments.
	if err := key.SetStringValue(valueName, `"`+absolute+`"`); err != nil {
		return fmt.Errorf("autostart: write %s: %w", valueName, err)
	}
	return nil
}
