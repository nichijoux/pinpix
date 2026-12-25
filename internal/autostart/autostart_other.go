//go:build !windows

// Package autostart manages the current user's login startup registration.
package autostart

import (
	"errors"
	"fmt"
)

// Enabled reports false on platforms without Windows startup registration.
func Enabled() (bool, error) {
	return false, nil
}

// SetEnabled is a no-op when disabling on non-Windows platforms. Enabling
// returns an error wrapping errors.ErrUnsupported.
func SetEnabled(enabled bool) error {
	if enabled {
		return fmt.Errorf("autostart: enabling login startup requires Windows: %w", errors.ErrUnsupported)
	}
	return nil
}
