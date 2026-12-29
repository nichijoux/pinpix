//go:build windows && pinpix_native

package app

import (
	"bytes"
	"encoding/json"
	"fmt"
	"image"
	"image/png"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"
	"time"
	"unsafe"

	"github.com/egoist/mygo"
	"golang.org/x/sys/windows"

	"pinpix/internal/ai"
)

// Exercise the private window's actual select widget. Messages go only
// to this test's child surface, never to the system input queue.
func switchVisionProfile(t *testing.T, w *mygo.Window) {
	t.Helper()
	user32 := windows.NewLazySystemDLL("user32.dll")
	class, err := windows.UTF16PtrFromString("MyGoSurface")
	if err != nil {
		t.Fatal(err)
	}
	var surface uintptr
	mygo.RunOnMain(func() {
		if hwnd := w.NativeHandle(); hwnd != 0 {
			surface, _, _ = user32.NewProc("FindWindowExW").Call(hwnd, 0, uintptr(unsafe.Pointer(class)), 0)
		}
	})
	if surface == 0 {
		t.Fatal("vision surface not found")
	}
	send := user32.NewProc("SendMessageW")
	dpi, _, _ := user32.NewProc("GetDpiForWindow").Call(surface)
	if dpi == 0 {
		t.Fatal("missing surface DPI")
	}
	px := func(dip int) int { return dip * int(dpi) / 96 }
	// For a Document task the only selector is 150×34 DIP, 20 DIP
	// from the right and top. Open it, then choose End and Enter.
	mygo.RunOnMain(func() {
		width, _ := w.ContentSize()
		pos := uintptr(px(width-95) | px(37)<<16)
		send.Call(surface, 0x0200, 0, pos) // WM_MOUSEMOVE
		send.Call(surface, 0x0201, 1, pos) // WM_LBUTTONDOWN
		send.Call(surface, 0x0202, 0, pos) // WM_LBUTTONUP
	})
	for row, vk := range []uintptr{0x23, 0x0d} {
		// Wait for the highlighted row before sending the next key.
		// The open and highlight events can fall on different frames.
		waitVisionContent(t, w, fmt.Sprintf("highlight on row %d", row), func(img image.Image) bool {
			r, _, b, _ := img.At(img.Bounds().Dx()-px(45), px(75+32*row)).RGBA()
			return r < 0x4800 && b > 0xc000
		})
		mygo.RunOnMain(func() {
			send.Call(surface, 0x0100, vk, 1)
			send.Call(surface, 0x0101, vk, 0xc0000001)
		})
	}
}

// Read only MyGo's in-memory Content rendering of the synthetic document.
func waitVisionContent(t *testing.T, w *mygo.Window, state string, matches func(image.Image) bool) {
	t.Helper()
	deadline := time.Now().Add(6 * time.Second)
	for {
		raw, err := w.CapturePage()
		if err != nil {
			t.Fatal(err)
		}
		img, err := png.Decode(bytes.NewReader(raw))
		if err != nil {
			t.Fatal(err)
		}
		if matches(img) {
			return
		}
		if time.Now().After(deadline) {
			t.Fatalf("missing %s in vision window %v", state, img.Bounds())
		}
		time.Sleep(25 * time.Millisecond)
	}
}

// Distinguish a single line and a block of lines without matching glyphs.
func waitVisionText(t *testing.T, w *mygo.Window, multiline bool) {
	t.Helper()
	waitVisionContent(t, w, fmt.Sprintf("multiline=%t", multiline), func(img image.Image) bool {
		width, height := img.Bounds().Dx(), img.Bounds().Dy()
		var top, lower int
		for y := height / 6; y < height*2/3; y++ {
			for x := width / 20; x < width/3; x++ {
				r, g, b, _ := img.At(x, y).RGBA()
				if r < 0x8888 && g < 0x8888 && b < 0x8888 {
					if y < height/3 {
						top++
					} else {
						lower++
					}
				}
			}
		}
		return top > 60 && ((multiline && lower > 100) || (!multiline && lower == 0))
	})
}

func TestNativeVisionLateResponse(t *testing.T) {
	if !inWindowHost() {
		launchWindowTest(t, t.TempDir())
		return
	}
	started := make(chan string, 2)
	unblock := make(chan struct{})
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var body struct{ Model string }
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			t.Error(err)
			return
		}
		select {
		case started <- body.Model:
		default:
			t.Error("extra visual request")
		}
		text := "SECOND RESULT"
		if body.Model == "one" {
			<-unblock
			text = strings.Repeat("FIRST RESULT\n", 12)
		}
		fmt.Fprintf(w, `{"choices":[{"message":{"content":%q}}]}`, text)
	}))
	defer srv.Close()
	release := func() {
		select {
		case <-unblock:
		default:
			close(unblock)
		}
	}
	defer release()
	a := NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
	a.SetThemeForTest(ThemeLight)
	a.SetLanguageForTest("en")
	a.settings.AIProfiles = []ai.Profile{
		{ID: "one", Name: "First", Model: "one", BaseURL: srv.URL},
		{ID: "two", Name: "Second", Model: "two", BaseURL: srv.URL},
	}
	a.settings.ActiveAIProfileID = "one"
	a.settings.EnsureAIProfiles()
	a.OpenAIWindow(image.NewRGBA(image.Rect(0, 0, 64, 48)), ai.TaskDocument)
	receive := func(want string) {
		t.Helper()
		select {
		case got := <-started:
			if got != want {
				t.Fatalf("profile %q, want %q", got, want)
			}
		case <-time.After(6 * time.Second):
			t.Fatalf("missing request from %q", want)
		}
	}
	receive("one")
	wins := mygo.Windows()
	if len(wins) != 1 {
		t.Fatalf("vision windows: %d", len(wins))
	}
	win := wins[0]
	defer win.Close()
	if _, err := win.CapturePage(); err != nil {
		t.Fatal(err)
	}
	switchVisionProfile(t, win)
	receive("two")
	waitVisionText(t, win, false)
	release()
	waitVisionText(t, win, true)
	// 1660413 displays the late result from one, even though the active
	// and persisted profile is two. Review any change to this behaviour.
	mygo.RunOnMain(func() {
		if a.settings.ActiveAIProfileID != "two" || a.settings.ActiveAIConfig().Model != "two" {
			t.Error("late response changed the active profile")
		}
	})
	if saved := LoadSettings(a.settingsPath); saved.ActiveAIProfileID != "two" || saved.AI.Model != "two" {
		t.Fatalf("wrong profile after the late response: %q", saved.ActiveAIProfileID)
	}
}
