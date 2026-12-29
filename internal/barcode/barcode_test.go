package barcode

import (
	"encoding/json"
	"image"
	"image/color"
	"image/draw"
	"os"
	"strings"
	"testing"
)

func TestLinearBarcodeFixtures(t *testing.T) {
	// A row of fixed modules, including quiet zones. There is no writer in
	// this test. In particular, the baseline reports UPC-A as EAN-13.
	var samples []struct{ Source, Bits, Format, Text string }
	data, err := os.ReadFile("../../testdata/behavior/barcodes.json")
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(data, &samples); err != nil || len(samples) != 8 {
		t.Fatalf("barcode samples: %d %v", len(samples), err)
	}
	for _, tc := range samples {
		t.Run(tc.Source, func(t *testing.T) {
			img := image.NewGray(image.Rect(0, 0, 3*len(tc.Bits), 96))
			draw.Draw(img, img.Rect, image.White, image.Point{}, draw.Src)
			for i, bit := range tc.Bits {
				if bit == '1' {
					draw.Draw(img, image.Rect(3*i, 0, 3*i+3, 96), image.Black, image.Point{}, draw.Src)
				} else if bit != '0' {
					t.Fatalf("invalid module %q", bit)
				}
			}
			res, err := Decode(img)
			if err != nil || res.Format != tc.Format || res.Text != tc.Text {
				t.Fatalf("decoded %+v %v, want %s %q", res, err, tc.Format, tc.Text)
			}
		})
	}
}

func TestQRContentPaletteAndErrors(t *testing.T) {
	for _, tc := range []struct {
		size, want int
		text       string
	}{{127, 256, "abc"}, {128, 128, "  0123  "}, {220, 220, "截图 PinPix 2026"}} {
		img, err := GenerateQR(tc.text, tc.size)
		if err != nil || img.Bounds() != image.Rect(0, 0, tc.want, tc.want) {
			t.Fatalf("QR size %d: %v", tc.size, err)
		}
		for y := range tc.want {
			for x := range tc.want {
				c := img.RGBAAt(x, y)
				if c != (color.RGBA{255, 255, 255, 255}) && c != (color.RGBA{15, 23, 42, 255}) {
					t.Fatalf("unexpected QR color %v", c)
				}
			}
		}
		res, err := Decode(img)
		if err != nil || res.Format != "QR_CODE" || res.Text != tc.text {
			t.Fatalf("QR %+v, err=%v", res, err)
		}
	}
	if img, err := GenerateQR("", 220); img != nil || err == nil || !strings.Contains(err.Error(), "请输入") {
		t.Fatalf("empty QR: %v", err)
	}
	if _, err := Decode(nil); err == nil || !strings.Contains(err.Error(), "nil image") {
		t.Fatalf("nil image: %v", err)
	}
	if _, err := Decode(image.NewGray(image.Rect(0, 0, 128, 100))); err == nil || !strings.Contains(err.Error(), "未检测到") {
		t.Fatalf("blank image: %v", err)
	}
}
