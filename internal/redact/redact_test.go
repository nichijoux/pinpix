package redact

import (
	"encoding/json"
	"image"
	"os"
	"slices"
	"testing"

	"pinpix/internal/winapi"
)

func TestCategoriesAndUnclippedPadding(t *testing.T) {
	var cases []struct{ Text, Category string }
	raw, err := os.ReadFile("../../testdata/behavior/redaction.json")
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(raw, &cases); err != nil || len(cases) != 11 {
		t.Fatalf("redaction cases: %v (%d)", err, len(cases))
	}
	for _, tc := range cases {
		word := winapi.OCRWord{Text: tc.Text, Rect: image.Rect(1, 0, 33, 16)}
		got := FindSensitiveRegions([]winapi.OCRWord{word}, "other; \n projectx ，内部,")
		var want []Match
		if tc.Category != "" {
			want = []Match{{Category: tc.Category, Text: tc.Text, Rect: image.Rect(-2, -3, 36, 19)}}
		}
		if !slices.Equal(got, want) {
			t.Errorf("%q: %+v, want %+v", tc.Text, got, want)
		}
	}
}

func TestRedactionLineGroupingAndWindowSize(t *testing.T) {
	words := []winapi.OCRWord{
		{Text: "0000", Line: 8, Rect: image.Rect(2, 50, 32, 65)},
		{Text: "test@", Line: 3, Rect: image.Rect(0, 3, 15, 19)},
		{Text: "0000", Line: 8, Rect: image.Rect(34, 50, 64, 65)},
		{Text: "example.invalid", Line: 3, Rect: image.Rect(16, 3, 94, 19)},
		{Text: "0000", Line: 8, Rect: image.Rect(66, 50, 96, 65)},
		{Text: "0000", Line: 8, Rect: image.Rect(98, 50, 128, 65)},
	}
	want := []Match{{"银行卡", "0000000000000000", image.Rect(-1, 47, 131, 68)},
		{"自定义关键词", "test@example.invalid", image.Rect(-3, 0, 97, 22)}}
	if got := FindSensitiveRegions(words, "TEST@"); !slices.Equal(got, []Match{want[0], {"自定义关键词", "test@", want[1].Rect}}) {
		t.Fatalf("first category and text should survive union: %+v", got)
	}
	if got := FindSensitiveRegions(words, "test@example.invalid"); !slices.Equal(got, want) {
		t.Fatalf("joined words: %+v", got)
	}
	words[3].Line = 5
	words[5].Line = 6
	if got := FindSensitiveRegions(words, ""); len(got) != 0 {
		t.Fatalf("crossed line boundaries: %+v", got)
	}
	var split []winapi.OCRWord
	for i, r := range "abcde" {
		split = append(split, winapi.OCRWord{Text: string(r), Rect: image.Rect(10*i, 0, 10*i+8, 10)})
	}
	if len(FindSensitiveRegions(split, "abcde")) != 0 {
		t.Fatal("joined more than four words")
	}
}

func TestRedactionMergeAtHalfOverlap(t *testing.T) {
	first := Match{"A", "one", image.Rect(0, 0, 20, 20)}
	second := Match{"B", "two", image.Rect(10, 0, 30, 20)}
	if got := dedupeMatches([]Match{first, second}); !slices.Equal(got, []Match{{"A", "one", image.Rect(0, 0, 30, 20)}}) {
		t.Fatalf("half overlap did not merge: %v", got)
	}
	second.Rect = second.Rect.Add(image.Pt(1, 0))
	if got := dedupeMatches([]Match{first, second}); len(got) != 2 {
		t.Fatalf("less than half merged: %v", got)
	}
}
