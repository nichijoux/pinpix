package app

import (
	"image"
	"testing"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/canvas"
	"pinpix/internal/theme"
	"pinpix/internal/winapi"
)

func toolbarTestSession() *overlaySession {
	bounds := image.Rect(0, 0, 960, 600)
	return &overlaySession{
		app:         &App{settings: DefaultSettings()},
		hasSel:      true,
		selRect:     image.Rect(160, 100, 800, 400),
		dragHandle:  -1,
		selectedAnn: -1,
		inkColor:    theme.AnnotationSwatches[0],
		strokeWidth: 3,
		monitors: []*overlayMonitor{{
			capture: winapi.MonitorCapture{
				Monitor: winapi.Monitor{Bounds: bounds, Scale: 1},
				Image:   image.NewRGBA(bounds),
			},
			dipW: 960,
			dipH: 600,
		}},
	}
}

func TestOverlayAIMenuKeepsPressedItem(t *testing.T) {
	for _, key := range []string{"ov.ai_document", "ov.ai_translate", "ov.ai_table", "ov.ai_formula", "ov.ai_barcode"} {
		t.Run(key, func(t *testing.T) {
			s := toolbarTestSession()
			tester := ui.NewTester(func(c *ui.Context) { s.renderMonitor(c, 0) }, 960, 600)
			if err := tester.Click(s.app.T("ov.ai_suite")); err != nil {
				t.Fatal(err)
			}
			if !s.aiMenuOpen {
				t.Fatal("AI submenu did not open")
			}
			rect, ok := tester.Find(s.app.T(key))
			if !ok {
				t.Fatalf("missing AI submenu item %q", key)
			}
			tester.Press(rect.X+rect.W/2, rect.Y+rect.H/2)
			if !s.aiMenuOpen || !tester.HasText(s.app.T(key)) {
				t.Fatal("canvas dismissed the AI submenu before the button could receive its release")
			}
			// Cancel the click so this headless test doesn't create native windows
			// or send captured image data to an AI provider.
			tester.Release(950, 590)
		})
	}
}

func TestOverlayCanvasStillDismissesMenus(t *testing.T) {
	for _, menu := range []string{"ov.ai_suite", "ov.tool_more"} {
		t.Run(menu, func(t *testing.T) {
			s := toolbarTestSession()
			tester := ui.NewTester(func(c *ui.Context) { s.renderMonitor(c, 0) }, 960, 600)
			if err := tester.Click(s.app.T(menu)); err != nil {
				t.Fatal(err)
			}
			tester.ClickAt(50, 50)
			if s.aiMenuOpen || s.moreOpen {
				t.Fatal("clicking the canvas no longer dismisses the submenu")
			}
		})
	}
}

func TestOverlayToolbarDoesNotDrawOnCanvas(t *testing.T) {
	s := toolbarTestSession()
	s.tool = canvas.ToolArrow
	tester := ui.NewTester(func(c *ui.Context) { s.renderMonitor(c, 0) }, 960, 600)
	if err := tester.Click(s.app.T("ov.ai_suite")); err != nil {
		t.Fatal(err)
	}
	if !s.aiMenuOpen || s.drawing || len(s.anns) != 0 {
		t.Fatalf("toolbar click reached the canvas: menu=%v drawing=%v annotations=%d", s.aiMenuOpen, s.drawing, len(s.anns))
	}
}

func TestOverlayMoreMenuChoosesAnnotationTool(t *testing.T) {
	s := toolbarTestSession()
	tester := ui.NewTester(func(c *ui.Context) { s.renderMonitor(c, 0) }, 960, 600)
	if err := tester.Click(s.app.T("ov.tool_more")); err != nil {
		t.Fatal(err)
	}
	if err := tester.Click(s.app.T("ov.more_magnifier")); err != nil {
		t.Fatal(err)
	}
	if s.tool != canvas.ToolMagnifier || s.moreOpen || s.drawing {
		t.Fatalf("submenu did not select the magnifier: tool=%v open=%v drawing=%v", s.tool, s.moreOpen, s.drawing)
	}
}

func TestOverlayToolbarExposesDirectQRCodeButton(t *testing.T) {
	s := toolbarTestSession()
	tester := ui.NewTester(func(c *ui.Context) { s.renderMonitor(c, 0) }, 960, 600)
	if _, ok := tester.Find(s.app.T("ov.scan_qrcode")); !ok {
		t.Fatalf("QR/barcode recognition button is not directly visible on capture toolbar")
	}
	if err := tester.Click(s.app.T("ov.scan_qrcode")); err != nil {
		t.Fatal(err)
	}
	if !s.closed {
		t.Fatal("clicking QR/barcode button on capture toolbar did not finish capture for scanning")
	}
}
