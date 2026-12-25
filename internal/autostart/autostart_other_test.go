//go:build !windows

package autostart

import (
	"errors"
	"testing"
)

func TestUnsupported(t *testing.T) {
	if got, err := Enabled(); got || err != nil {
		t.Fatalf("Enabled() = (%v, %v), want (false, nil)", got, err)
	}
	if err := SetEnabled(false); err != nil {
		t.Fatalf("SetEnabled(false): %v", err)
	}
	if err := SetEnabled(true); !errors.Is(err, errors.ErrUnsupported) {
		t.Fatalf("SetEnabled(true) = %v, want ErrUnsupported", err)
	}
	if got, err := Enabled(); got || err != nil {
		t.Fatalf("Enabled() after unsupported enable = (%v, %v), want (false, nil)", got, err)
	}
	if err := SetEnabled(false); err != nil {
		t.Fatalf("SetEnabled(false) after unsupported enable: %v", err)
	}
}
