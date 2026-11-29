//go:build !windows

package i18n

import (
	"os"
	"strings"
)

// DetectSystemLocale inspects standard POSIX locale environment variables.
func DetectSystemLocale() Locale {
	for _, k := range []string{"LC_ALL", "LC_MESSAGES", "LANG"} {
		v := strings.ToLower(strings.TrimSpace(os.Getenv(k)))
		if v == "" {
			continue
		}
		if strings.HasPrefix(v, "zh") {
			return LocaleZhCN
		}
		return LocaleEn
	}
	return LocaleEn
}
