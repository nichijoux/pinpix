//go:build windows

package autostart

import (
	"crypto/rand"
	"errors"
	"os"
	"path/filepath"
	"testing"

	"golang.org/x/sys/windows/registry"
)

// No test calls SetEnabled or uses runKeyPath: every registry operation targets
// a random, isolated HKCU key that is removed when the test finishes.
func testKeyPath(t *testing.T) string {
	t.Helper()
	path := `Software\PinPix-Autostart-Test-` + rand.Text()
	t.Cleanup(func() {
		if err := registry.DeleteKey(registry.CURRENT_USER, path); err != nil && !errors.Is(err, registry.ErrNotExist) {
			t.Errorf("remove test registry key: %v", err)
		}
	})
	return path
}

func assertEnabledAt(t *testing.T, keyPath string, want bool) {
	t.Helper()
	got, err := enabledAt(keyPath)
	if err != nil || got != want {
		t.Fatalf("enabledAt() = (%v, %v), want (%v, nil)", got, err, want)
	}
}

func assertCommand(t *testing.T, key registry.Key, executable string) {
	t.Helper()
	absolute, err := filepath.Abs(executable)
	if err != nil {
		t.Fatal(err)
	}
	want := `"` + absolute + `"`
	got, valueType, err := key.GetStringValue(valueName)
	if err != nil || got != want || valueType != registry.SZ {
		t.Fatalf("startup value = (%q, type %d, %v), want (%q, REG_SZ, nil)", got, valueType, err, want)
	}
}

func TestSetEnabledAt(t *testing.T) {
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	for _, tt := range []struct {
		name string
		path string
	}{
		{"current executable", executable},
		{"plain", `C:\PinPix\PinPix.exe`},
		{"spaces", `C:\Program Files\PinPix\PinPix.exe`},
		{"unicode", `C:\用户\截图 工具\PinPix.exe`},
		{"UNC", `\\server\共享 文件夹\PinPix.exe`},
		{"relative", filepath.Join("app folder", "截图工具.exe")},
	} {
		t.Run(tt.name, func(t *testing.T) {
			keyPath := testKeyPath(t)
			if err := setEnabledAt(keyPath, tt.path, true); err != nil {
				t.Fatalf("enable: %v", err)
			}
			assertEnabledAt(t, keyPath, true)

			key, err := registry.OpenKey(registry.CURRENT_USER, keyPath, registry.QUERY_VALUE|registry.SET_VALUE)
			if err != nil {
				t.Fatal(err)
			}
			defer key.Close()
			assertCommand(t, key, tt.path)
			if err := key.SetStringValue("OtherApp", "leave this alone"); err != nil {
				t.Fatal(err)
			}
			// An existing value of another string type is replaced with REG_SZ.
			if err := key.SetExpandStringValue(valueName, `%LOCALAPPDATA%\Old PinPix.exe`); err != nil {
				t.Fatal(err)
			}
			const updated = `D:\更新 应用\PinPix.exe`
			for range 2 {
				if err := setEnabledAt(keyPath, updated, true); err != nil {
					t.Fatalf("update: %v", err)
				}
				assertEnabledAt(t, keyPath, true)
				assertCommand(t, key, updated)
			}
			for range 2 {
				if err := setEnabledAt(keyPath, "", false); err != nil {
					t.Fatalf("disable: %v", err)
				}
				assertEnabledAt(t, keyPath, false)
				if _, _, err := key.GetStringValue(valueName); !errors.Is(err, registry.ErrNotExist) {
					t.Fatalf("PinPix value after disable: %v, want ErrNotExist", err)
				}
				if got, _, err := key.GetStringValue("OtherApp"); err != nil || got != "leave this alone" {
					t.Fatalf("unrelated value after disable = (%q, %v)", got, err)
				}
			}
			remaining, err := registry.OpenKey(registry.CURRENT_USER, keyPath, registry.QUERY_VALUE)
			if err != nil {
				t.Fatalf("disable removed the key: %v", err)
			}
			remaining.Close()
		})
	}
}

func TestMissingKey(t *testing.T) {
	keyPath := testKeyPath(t)
	assertEnabledAt(t, keyPath, false)
	for range 2 {
		if err := setEnabledAt(keyPath, "", false); err != nil {
			t.Fatalf("disable missing key: %v", err)
		}
	}
	key, err := registry.OpenKey(registry.CURRENT_USER, keyPath, registry.QUERY_VALUE)
	if err == nil {
		key.Close()
		t.Fatal("reading or disabling created the missing key")
	}
	if !errors.Is(err, registry.ErrNotExist) {
		t.Fatalf("open missing key: %v, want ErrNotExist", err)
	}
}

func TestMissingValue(t *testing.T) {
	keyPath := testKeyPath(t)
	key, _, err := registry.CreateKey(registry.CURRENT_USER, keyPath, registry.QUERY_VALUE|registry.SET_VALUE)
	if err != nil {
		t.Fatal(err)
	}
	defer key.Close()
	if err := key.SetStringValue("OtherApp", "preserve me"); err != nil {
		t.Fatal(err)
	}
	assertEnabledAt(t, keyPath, false)
	for range 2 {
		if err := setEnabledAt(keyPath, "", false); err != nil {
			t.Fatalf("disable missing value: %v", err)
		}
	}
	if got, _, err := key.GetStringValue("OtherApp"); err != nil || got != "preserve me" {
		t.Fatalf("unrelated value = (%q, %v)", got, err)
	}
	if _, _, err := key.GetStringValue(valueName); !errors.Is(err, registry.ErrNotExist) {
		t.Fatalf("missing PinPix value: %v, want ErrNotExist", err)
	}
}

func TestEnabledAtEmptyValue(t *testing.T) {
	keyPath := testKeyPath(t)
	key, _, err := registry.CreateKey(registry.CURRENT_USER, keyPath, registry.SET_VALUE)
	if err != nil {
		t.Fatal(err)
	}
	defer key.Close()
	if err := key.SetStringValue(valueName, ""); err != nil {
		t.Fatal(err)
	}
	assertEnabledAt(t, keyPath, false)
}

func TestEnabledAtUnexpectedType(t *testing.T) {
	keyPath := testKeyPath(t)
	key, _, err := registry.CreateKey(registry.CURRENT_USER, keyPath, registry.SET_VALUE)
	if err != nil {
		t.Fatal(err)
	}
	defer key.Close()
	if err := key.SetDWordValue(valueName, 1); err != nil {
		t.Fatal(err)
	}
	if got, err := enabledAt(keyPath); got || !errors.Is(err, registry.ErrUnexpectedType) {
		t.Fatalf("enabledAt() = (%v, %v), want (false, ErrUnexpectedType)", got, err)
	}
	if err := setEnabledAt(keyPath, "", false); err != nil {
		t.Fatalf("disable non-string value: %v", err)
	}
	assertEnabledAt(t, keyPath, false)
}
