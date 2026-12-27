package app

import (
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"unicode"

	"github.com/egoist/mygo/ui"

	"pinpix/internal/icons"
	"pinpix/internal/theme"
)

const (
	toastHeight = 40
	// Allow the 18 DIP blur (27 DIP extent) and 6 DIP downward offset to
	// fade out before reaching the transparent window's rectangular bounds.
	toastShadowPadding = 36
	toastMinWidth      = 76
	toastMaxWidth      = 480
)

func estimateToastTextWidth(s string) float32 {
	var w float32
	for _, r := range s {
		switch {
		case r > 0x7F:
			w += 12.6
		case r == ' ':
			w += 4.0
		case unicode.IsUpper(r):
			w += 7.8
		case unicode.IsDigit(r):
			w += 7.2
		case strings.ContainsRune(".,:;!'|ilIjtf()", r):
			w += 4.2
		default:
			w += 6.8
		}
	}
	return w
}

func toastPillWidth(msg, actionLabel string) int {
	w := estimateToastTextWidth(msg) + 32 // 16px horizontal padding each side
	if actionLabel != "" {
		// divider + gap + compact folder icon + action text + button padding
		w += 10 + 1 + 10 + 12 + 5 + estimateToastTextWidth(actionLabel) + 18
	}
	return max(toastMinWidth, min(toastMaxWidth, int(math.Ceil(float64(w)))))
}

func openPathInExplorer(target string) {
	clean := filepath.Clean(strings.TrimSpace(target))
	if clean == "" || runtime.GOOS != "windows" {
		return
	}
	info, err := os.Stat(clean)
	if err == nil && !info.IsDir() {
		_ = exec.Command("explorer.exe", "/select,"+clean).Start()
		return
	}
	dir := clean
	if err != nil {
		dir = filepath.Dir(clean)
	}
	_ = exec.Command("explorer.exe", dir).Start()
}

func (a *App) hideToastNow() {
	a.mu.Lock()
	a.toastSeq++
	w := a.toastWin
	a.toastWin = nil
	a.toastActionLabel = ""
	a.toastActionFn = nil
	a.mu.Unlock()
	if w != nil && !w.IsDestroyed() {
		w.Close()
		a.scheduleMemoryTrim()
	}
}

func (a *App) renderToast(c *ui.Context) {
	tk := a.Tokens()
	c.SetTheme(tk.MyGoTheme())
	c.Root().Background(ui.Transparent)

	a.mu.Lock()
	msg := a.toastMsg
	seq := a.toastSeq
	actionLabel := a.toastActionLabel
	actionFn := a.toastActionFn
	a.mu.Unlock()

	w, h := c.Size()
	pill := ui.Row(c).
		Key(seq).
		Absolute().Left(toastShadowPadding).Top(toastShadowPadding).
		Size(max(0, w-2*toastShadowPadding), max(0, h-2*toastShadowPadding)).
		Justify(ui.Center).
		AlignItems(ui.Center).
		Gap(10).
		Background(tk.ToolbarBg).
		Border(1, tk.ToolbarBorder).
		InsetShadow(0, 1, 0, 0, tk.ToolbarInnerRim).
		Shadow(0, 6, 18, 0, tk.ToolbarShadow).
		Radius(toastHeight / 2).
		PaddingX(15).
		Children(func() {
			ui.Text(c, msg).
				Shrink(1).
				SingleLine().
				Ellipsis("…").
				FontSize(12.5).
				FontWeight(500).
				TextColor(tk.ToolbarText)

			if actionLabel != "" && actionFn != nil {
				ui.Box(c).Size(1, 16).Background(tk.ToolbarDivider)
				btn := ui.Row(c).
					Height(24).
					PaddingX(9).
					Gap(5).
					AlignItems(ui.Center).
					Justify(ui.Center).
					Radius(12).
					Background(tk.AccentSoft).
					Cursor(ui.CursorPointer).
					Role(ui.RoleButton).
					Label(actionLabel).
					Transition(theme.MotionColorTransition).
					Children(func() {
						ui.Icon(c, icons.Folder).Size(12, 12).TextColor(tk.Accent)
						ui.Text(c, actionLabel).
							SingleLine().
							FontSize(11.5).
							FontWeight(600).
							TextColor(tk.Accent)
					})
				if btn.Hovered() {
					btn.Background(tk.Accent.Alpha(ifFloat(tk.Dark, 0.28, 0.18)))
				}
				btn.AnimatePose(theme.PressPose(btn.Pressed(), false), theme.MotionTap)
				if btn.Clicked() {
					fn := actionFn
					a.hideToastNow()
					go fn()
				}
			}
		})

	uiEntrancePose(c, pill, "toast-entered", ui.Pose{Y: 8, Scale: 0.96, Fade: 0.35}, theme.MotionPopover)
}
