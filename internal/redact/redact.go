package redact

import (
	"image"
	"regexp"
	"strings"

	"pinpix/internal/winapi"
)

// Match represents a detected sensitive text region for PixPin's Auto-Mosaic.
type Match struct {
	Category string
	Text     string
	Rect     image.Rectangle
}

var patterns = []struct {
	category string
	re       *regexp.Regexp
}{
	{"手机号", regexp.MustCompile(`(?:\+?86[-\s]?)?1[3-9]\d{9}`)},
	{"邮箱", regexp.MustCompile(`[a-zA-Z0-9._%+\-]+@[a-zA-Z0-9.\-]+\.[a-zA-Z]{2,}`)},
	{"身份证", regexp.MustCompile(`\b[1-9]\d{5}(?:19|20)\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])\d{3}[\dXx]\b`)},
	{"IP地址", regexp.MustCompile(`\b(?:(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\.){3}(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\b`)},
	{"密钥/Token", regexp.MustCompile(`(?:sk-[A-Za-z0-9_\-]{16,}|ghp_[A-Za-z0-9]{20,}|AKIA[0-9A-Z]{16}|eyJ[A-Za-z0-9_\-]{12,}\.[A-Za-z0-9_\-]{12,})`)},
	{"银行卡", regexp.MustCompile(`\b\d{4}[-\s]?\d{4}[-\s]?\d{4}[-\s]?\d{4,7}\b`)},
}

// FindSensitiveRegions scans OCR words for PII, secrets, and user-defined custom keywords.
func FindSensitiveRegions(words []winapi.OCRWord, customKeywords string) []Match {
	if len(words) == 0 {
		return nil
	}
	var kwList []string
	for _, raw := range strings.FieldsFunc(customKeywords, func(r rune) bool {
		return r == ',' || r == '，' || r == '\n' || r == ';'
	}) {
		s := strings.TrimSpace(raw)
		if s != "" {
			kwList = append(kwList, strings.ToLower(s))
		}
	}

	var matches []Match
	// Group words by OCR line so multi-token phone numbers / cards match too.
	byLine := map[int][]winapi.OCRWord{}
	var lineOrder []int
	for _, w := range words {
		if _, ok := byLine[w.Line]; !ok {
			lineOrder = append(lineOrder, w.Line)
		}
		byLine[w.Line] = append(byLine[w.Line], w)
	}

	for _, li := range lineOrder {
		lw := byLine[li]
		// Check individual words
		for _, w := range lw {
			if cat, ok := matchText(w.Text, kwList); ok {
				matches = append(matches, Match{
					Category: cat,
					Text:     w.Text,
					Rect:     expandRect(w.Rect, 3),
				})
			}
		}
		// Check adjacent sliding pairs/triples (e.g. "138 0013 8000")
		for i := 0; i < len(lw); i++ {
			joined := lw[i].Text
			box := lw[i].Rect
			for j := i + 1; j < len(lw) && j <= i+3; j++ {
				joined += lw[j].Text
				box = box.Union(lw[j].Rect)
				if cat, ok := matchText(joined, kwList); ok {
					matches = append(matches, Match{
						Category: cat,
						Text:     joined,
						Rect:     expandRect(box, 3),
					})
				}
			}
		}
	}
	return dedupeMatches(matches)
}

func matchText(s string, keywords []string) (string, bool) {
	lower := strings.ToLower(s)
	for _, kw := range keywords {
		if strings.Contains(lower, kw) {
			return "自定义关键词", true
		}
	}
	for _, p := range patterns {
		if p.re.MatchString(s) {
			return p.category, true
		}
	}
	return "", false
}

func expandRect(r image.Rectangle, pad int) image.Rectangle {
	return image.Rect(r.Min.X-pad, r.Min.Y-pad, r.Max.X+pad, r.Max.Y+pad)
}

func dedupeMatches(in []Match) []Match {
	var out []Match
	for _, m := range in {
		dup := false
		for i := range out {
			inter := out[i].Rect.Intersect(m.Rect)
			if !inter.Empty() && inter.Dx()*inter.Dy()*2 >= min(out[i].Rect.Dx()*out[i].Rect.Dy(), m.Rect.Dx()*m.Rect.Dy()) {
				out[i].Rect = out[i].Rect.Union(m.Rect)
				dup = true
				break
			}
		}
		if !dup {
			out = append(out, m)
		}
	}
	return out
}
