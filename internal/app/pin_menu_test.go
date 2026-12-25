package app

import (
	"image/color"
	"testing"

	"github.com/egoist/mygo/ui"
)

func TestPinMenuHighlightsOnlyCurrentPointerItem(t *testing.T) {
	for _, mode := range []ThemeMode{ThemeLight, ThemeDark} {
		t.Run(string(mode), func(t *testing.T) {
			p := selectableTestPin()
			p.app.SetThemeForTest(mode)
			p.app.SetLanguageForTest("en")
			s := &pinMenuSession{pin: p, items: p.buildContextMenuItems(), highlighted: -1}
			cardW, cardH := pinMenuCardSize(s.items)
			tester := ui.NewTester(s.render, int(cardW+2*pinMenuOuterPad), int(cardH+2*pinMenuOuterPad))

			baseline := tester.Image()
			backgrounds := make(map[string]color.RGBA)
			rows := make(map[string]ui.Rect)
			for _, item := range s.items {
				if item.Sep {
					continue
				}
				row, ok := tester.AccessByRole(ui.RoleMenuItem, item.Label)
				if !ok {
					t.Fatalf("missing menu row %q", item.Label)
				}
				rows[item.Label] = row.Bounds
				backgrounds[item.Label] = baseline.RGBAAt(int(row.Bounds.X+3), int(row.Bounds.Y+row.Bounds.H/2))
			}
			assertHighlight := func(want string) {
				t.Helper()
				img := tester.Image()
				for label, bounds := range rows {
					changed := img.RGBAAt(int(bounds.X+3), int(bounds.Y+bounds.H/2)) != backgrounds[label]
					if changed != (label == want) {
						t.Errorf("menu row %q highlighted=%v; only %q should be highlighted", label, changed, want)
					}
				}
			}
			moveTo := func(label string) {
				t.Helper()
				r := rows[label]
				tester.Move(r.X+r.W/2, r.Y+r.H/2)
				assertHighlight(label)
			}

			// Moving down used to paint the previous row before the new row
			// changed the active index, leaving both visibly highlighted.
			copyLabel := p.app.T("pin.menu_copy_image")
			exportLabel := p.app.T("pin.menu_export")
			rotateLabel := p.app.T("pin.menu_rotate")
			moveTo(copyLabel)
			moveTo(exportLabel)
			moveTo(rotateLabel)
			moveTo(p.app.T("pin.menu_close"))
			moveTo(exportLabel)
			moveTo(copyLabel)

			// Arrow keys must take over even with the pointer resting on a row.
			tester.Key(0, ui.KeyDown)
			assertHighlight(exportLabel)
			tester.Key(0, ui.KeyUp)
			assertHighlight(copyLabel)

			// A pointer move on the same row returns control to the mouse.
			tester.Key(0, ui.KeyDown)
			r := rows[copyLabel]
			tester.Move(r.X+r.W/2+1, r.Y+r.H/2)
			assertHighlight(copyLabel)
		})
	}
}
