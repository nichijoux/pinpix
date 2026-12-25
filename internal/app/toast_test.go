package app

import (
	"fmt"
	"image"
	"testing"

	"github.com/egoist/mygo/ui"
)

func assertToastShadow(t *testing.T, img *image.RGBA, scale float32) {
	t.Helper()
	bounds := img.Bounds()
	// The rectangular surface must be completely transparent at every edge;
	// clipping a live shadow here leaves a visible rectangular outline.
	for x := bounds.Min.X; x < bounds.Max.X; x++ {
		for _, y := range []int{bounds.Min.Y, bounds.Max.Y - 1} {
			if alpha := img.RGBAAt(x, y).A; alpha != 0 {
				t.Fatalf("shadow clipped at window edge (%d, %d): alpha=%d", x, y, alpha)
			}
		}
	}
	for y := bounds.Min.Y; y < bounds.Max.Y; y++ {
		for _, x := range []int{bounds.Min.X, bounds.Max.X - 1} {
			if alpha := img.RGBAAt(x, y).A; alpha != 0 {
				t.Fatalf("shadow clipped at window edge (%d, %d): alpha=%d", x, y, alpha)
			}
		}
	}

	pixel := func(dip float32) int { return int(dip * scale) }
	midY := pixel(toastShadowPadding + toastHeight/2)
	for _, x := range []int{pixel(toastShadowPadding + 10), bounds.Max.X - pixel(toastShadowPadding+10)} {
		if alpha := img.RGBAAt(x, midY).A; alpha < 200 {
			t.Fatalf("pill does not fill current window width at (%d, %d): alpha=%d", x, midY, alpha)
		}
	}
	corner := pixel(toastShadowPadding)
	if alpha := img.RGBAAt(corner, corner).A; alpha >= 100 {
		t.Fatalf("pill lost its rounded transparent corner: alpha=%d", alpha)
	}
	shadowY := pixel(toastShadowPadding + toastHeight + 8)
	if alpha := img.RGBAAt(bounds.Dx()/2, shadowY).A; alpha == 0 || alpha >= 128 {
		t.Fatalf("expected a soft shadow below the pill, got alpha=%d", alpha)
	}
}

func TestToastShadowStaysInsideTransparentWindow(t *testing.T) {
	for _, mode := range []ThemeMode{ThemeLight, ThemeDark} {
		for _, scale := range []float32{1, 1.25, 1.5, 2} {
			t.Run(fmt.Sprintf("%s/scale=%g", mode, scale), func(t *testing.T) {
				a := &App{settings: DefaultSettings(), toastMsg: "已复制到剪贴板"}
				a.SetThemeForTest(mode)
				tester := ui.NewTester(a.renderToast, 180+2*toastShadowPadding, toastHeight+2*toastShadowPadding)
				tester.SetScale(scale)
				assertToastShadow(t, tester.Image(), scale)

				// Reuse the same surface for longer and shorter notifications, as
				// ShowToast does, to catch renderers holding the initial dimensions.
				a.toastMsg = "已复制到剪贴板：较长的通知内容"
				tester.SetSize(420+2*toastShadowPadding, toastHeight+2*toastShadowPadding)
				assertToastShadow(t, tester.Image(), scale)
				if !tester.HasText(a.toastMsg) {
					t.Fatal("reused toast did not update its message")
				}

				a.toastMsg = "已复制"
				tester.SetSize(180+2*toastShadowPadding, toastHeight+2*toastShadowPadding)
				assertToastShadow(t, tester.Image(), scale)
			})
		}
	}
}
