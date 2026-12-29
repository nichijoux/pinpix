package canvas

import (
	"bytes"
	"encoding/json"
	"image"
	"image/color"
	"image/png"
	"os"
	"testing"
)

const renderFixtures = "../../testdata/behavior/"

type renderCase struct {
	Name        string
	Style       ExportStyle
	Annotations []struct {
		Kind string
		Annotation
	}
}

func renderCases(t *testing.T) []renderCase {
	t.Helper()
	f, err := os.Open(renderFixtures + "render-cases.json")
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	var cases []renderCase
	dec := json.NewDecoder(f)
	dec.DisallowUnknownFields()
	if err := dec.Decode(&cases); err != nil {
		t.Fatal(err)
	}
	if len(cases) != 20 {
		t.Fatalf("expected 20 reference tiles, got %d", len(cases))
	}
	return cases
}

func (tc renderCase) annotations(t *testing.T) []Annotation {
	t.Helper()
	tools := map[string]Tool{
		"rect": ToolRect, "ellipse": ToolEllipse, "arrow": ToolArrow, "polyline": ToolPolyline,
		"brush": ToolBrush, "highlight": ToolHighlight, "text": ToolText, "step": ToolStep,
		"mosaic": ToolMosaic, "blur": ToolBlur, "erase": ToolSmartErase, "magnifier": ToolMagnifier,
		"spotlight": ToolSpotlight, "watermark": ToolWatermark, "ruler": ToolRuler,
	}
	var anns []Annotation
	for _, in := range tc.Annotations {
		a := in.Annotation
		a.Tool = tools[in.Kind]
		if a.Tool == ToolNone {
			t.Fatalf("unknown tool %q", in.Kind)
		}
		a.Color = color.NRGBA{R: 231, G: 37, B: 91, A: 255}
		if a.StrokeWidth == 0 {
			a.StrokeWidth = 3
		}
		anns = append(anns, a)
	}
	return anns
}

func renderBase() *image.RGBA {
	img := image.NewRGBA(image.Rect(0, 0, 96, 64))
	for y := range 64 {
		for x := range 96 {
			img.SetRGBA(x, y, color.RGBA{R: byte(3*x + y), G: byte(x + 5*y), B: byte((x/6 ^ y/5) * 17), A: 255})
		}
	}
	return img
}

// Row-major, four 108x76 cells per row. Each unscaled result starts at
// the cell origin. The checked-in PNG was captured once on 1660413.
func TestRenderFinalReferencePixels(t *testing.T) {
	f, err := os.Open(renderFixtures + "render-reference.png")
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	atlas, err := png.Decode(f)
	if err != nil {
		t.Fatal(err)
	}
	if atlas.Bounds() != image.Rect(0, 0, 432, 380) {
		t.Fatalf("atlas size %v", atlas.Bounds())
	}
	for i, tc := range renderCases(t) {
		t.Run(tc.Name, func(t *testing.T) {
			base := renderBase()
			got := RenderFinal(base, tc.annotations(t), tc.Style)
			if !bytes.Equal(base.Pix, renderBase().Pix) {
				t.Fatal("modified the capture")
			}
			pad := tc.Style.ShadowSize
			if want := image.Rect(0, 0, 96+2*pad, 64+2*pad); got.Bounds() != want {
				t.Fatalf("bounds %v, want %v", got.Bounds(), want)
			}
			origin := image.Pt(i%4*108, i/4*76)
			for y := range got.Bounds().Dy() {
				for x := range got.Bounds().Dx() {
					want := color.NRGBAModel.Convert(atlas.At(origin.X+x, origin.Y+y))
					if c := color.NRGBAModel.Convert(got.RGBAAt(x, y)); c != want {
						t.Fatalf("pixel (%d,%d): %v, want %v", x, y, c, want)
					}
				}
			}
		})
	}
}

func TestCropPixelCentersOnOffsetRows(t *testing.T) {
	src := renderBase().SubImage(image.Rect(15, 9, 25, 23)).(*image.RGBA)
	// Fractional bounds extend past the left edge. The final column and
	// bottom row are inside the bounding box but outside the polygon.
	poly := []Pt{{13.9, 10.2}, {18.4, 10.2}, {18.4, 12.3}, {13.9, 12.3}}
	out := CropPolygon(src, poly)
	if out.Bounds() != image.Rect(0, 0, 4, 3) {
		t.Fatalf("bounds %v", out.Bounds())
	}
	for y := range 3 {
		for x := range 4 {
			var want color.RGBA
			if x < 3 && y < 2 {
				want = src.RGBAAt(x+15, y+10)
			}
			if got := out.RGBAAt(x, y); got != want {
				t.Fatalf("(%d,%d)=%v want %v", x, y, got, want)
			}
		}
	}
	crop := CropRGBA(src, image.Rectangle{Min: image.Pt(19, 11), Max: image.Pt(3, 8)})
	if crop.Bounds() != image.Rect(0, 0, 4, 2) || crop.RGBAAt(3, 1) != src.RGBAAt(18, 10) {
		t.Fatal("reversed crop failed")
	}
	clone := CropPolygon(src, poly[:2])
	if clone.Bounds() != image.Rect(0, 0, 10, 14) || clone.RGBAAt(0, 0) != src.RGBAAt(15, 9) || &clone.Pix[0] == &src.Pix[0] {
		t.Fatal("short contour must produce a detached copy")
	}
	for _, empty := range []*image.RGBA{CropRGBA(src, image.Rect(0, 0, 3, 3)), CropPolygon(src, []Pt{{0, 0}, {1, 0}, {0, 1}})} {
		if empty.Bounds() != image.Rect(0, 0, 1, 1) || empty.RGBAAt(0, 0).A != 0 {
			t.Fatal("expected transparent 1x1 crop")
		}
	}
}

func TestColorCardOrderingAndRounding(t *testing.T) {
	for _, tc := range []struct {
		rgb                    color.RGBA
		hex, decimal, hsv, hsl string
	}{
		{color.RGBA{0, 0, 0, 255}, "#000000", "rgb(0, 0, 0)", "hsv(0, 0%, 0%)", "hsl(0, 0%, 0%)"},
		{color.RGBA{128, 128, 128, 255}, "#808080", "rgb(128, 128, 128)", "hsv(0, 0%, 50%)", "hsl(0, 0%, 50%)"},
		{color.RGBA{255, 0, 128, 255}, "#FF0080", "rgb(255, 0, 128)", "hsv(330, 100%, 100%)", "hsl(330, 100%, 50%)"},
		{color.RGBA{37, 99, 235, 255}, "#2563EB", "rgb(37, 99, 235)", "hsv(221, 84%, 92%)", "hsl(221, 83%, 53%)"},
	} {
		want := [4][2]string{{"HEX", tc.hex}, {"RGB", tc.decimal}, {"HSV", tc.hsv}, {"HSL", tc.hsl}}
		if got := ColorDetails(tc.rgb); got != want {
			t.Errorf("%v: got %v, want %v", tc.rgb, got, want)
		}
	}
}
