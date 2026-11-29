//go:build windows

package i18n

import (
	"strings"
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows/registry"
)

var (
	kernel32Locale           = syscall.NewLazyDLL("kernel32.dll")
	procGetUserDefaultLocale = kernel32Locale.NewProc("GetUserDefaultLocaleName")
	procGetUserDefaultUILang = kernel32Locale.NewProc("GetUserDefaultUILanguage")
)

// DetectSystemLocale resolves the preferred display locale on Windows:
// 1. User's explicit choice recorded by the PinPix NSIS installer (HKCU\Software\PinPix\InstallerLocale)
// 2. Windows user UI language (GetUserDefaultUILanguage / GetUserDefaultLocaleName)
func DetectSystemLocale() Locale {
	if loc, ok := readInstallerLocale(); ok {
		return loc
	}
	// Primary check: Windows UI Language ID (0x0004 = Chinese primary language)
	if r, _, _ := procGetUserDefaultUILang.Call(); r != 0 {
		primary := uint16(r) & 0x03FF
		if primary == 0x04 {
			return LocaleZhCN
		}
		return LocaleEn
	}
	// Fallback: GetUserDefaultLocaleName (e.g. "zh-CN", "en-US")
	buf := make([]uint16, 85)
	if n, _, _ := procGetUserDefaultLocale.Call(uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf))); n > 0 {
		name := strings.ToLower(syscall.UTF16ToString(buf))
		if strings.HasPrefix(name, "zh") {
			return LocaleZhCN
		}
	}
	return LocaleEn
}

func readInstallerLocale() (Locale, bool) {
	k, err := registry.OpenKey(registry.CURRENT_USER, `Software\PinPix`, registry.QUERY_VALUE)
	if err != nil {
		return "", false
	}
	defer k.Close()
	val, _, err := k.GetStringValue("InstallerLocale")
	if err != nil {
		return "", false
	}
	val = strings.TrimSpace(val)
	if val == "" {
		return "", false
	}
	norm := Normalize(val)
	if norm == LocaleZhCN || norm == LocaleEn {
		return norm, true
	}
	return "", false
}
