package app

import (
	"image"
	"testing"
)

func TestImagePinDisplaySize(t *testing.T) {
	for _, tc := range []struct {
		name      string
		original  image.Point
		scale     float64
		rotation  int
		thumbnail bool
		want      image.Point
	}{
		{"large screenshot", image.Pt(2560, 1440), 1, 0, false, image.Pt(2560, 1440)},
		{"small screenshot", image.Pt(37, 23), 1, 0, false, image.Pt(37, 23)},
		{"rotated and zoomed", image.Pt(160, 90), 0.5, 90, false, image.Pt(45, 80)},
		{"minimum pixel size", image.Pt(1, 1), 0.25, 0, false, image.Pt(1, 1)},
		{"thumbnail", image.Pt(2560, 1440), 1, 0, true, image.Pt(76, 76)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			p := PinWindow{
				baseW:     tc.original.X,
				baseH:     tc.original.Y,
				scale:     tc.scale,
				rotation:  tc.rotation,
				thumbnail: tc.thumbnail,
			}
			if got := p.imageDisplaySize(); got != tc.want {
				t.Fatalf("display size = %v, want %v", got, tc.want)
			}
		})
	}
}
