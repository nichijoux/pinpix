//go:build windows

package i18n

import (
	"strings"
	"syscall"
	"unsafe"
)

var (
	kernel32Locale            = syscall.NewLazyDLL("kernel32.dll")
	procGetUserDefaultLocale  = kernel32Locale.NewProc("GetUserDefaultLocaleName")
	procGetUserDefaultUILang  = kernel32Locale.NewProc("GetUserDefaultUILanguage")
)

// DetectSystemLocale inspects the Windows user UI locale and maps it to a supported catalog locale.
func DetectSystemLocale() Locale {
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
