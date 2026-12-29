package app

import (
	"bytes"
	"errors"
	"image"
	"image/color"
	"log/slog"
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"testing/synctest"
	"time"

	"github.com/egoist/mygo/transfer"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/canvas"
	"pinpix/internal/storage"
)

func TestPinWheelBoundsAndThumbnail(t *testing.T) {
	// Use a private clock so the transient readout cannot dispatch to a
	// native event loop after this headless test returns.
	synctest.Test(t, func(t *testing.T) {
		p := &PinWindow{kind: PinKindImage, scale: 1, opacity: 1}
		wheel := func(mods ui.Modifiers, dy float32, scale, opacity float64, label string) {
			t.Helper()
			if !p.handleRootInput(ui.InputEvent{Kind: ui.InputScroll, Mods: mods, DY: dy}, 600, 240) ||
				math.Abs(p.scale-scale) > 1e-9 || math.Abs(p.opacity-opacity) > 1e-9 || p.hudText != label ||
				time.Until(p.hudUntil) != 900*time.Millisecond {
				t.Fatalf("wheel: scale=%v opacity=%v HUD=%q", p.scale, p.opacity, p.hudText)
			}
		}
		wheel(0, -1, 1.08, 1, "108%")
		wheel(0, 1, 1, 1, "100%")
		p.scale = 3.9
		wheel(0, -1, 4, 1, "400%")
		p.scale = .26
		wheel(0, 1, .25, 1, "25%")
		wheel(ui.Ctrl, 1, .25, .92, "92%")
		p.opacity = .21
		wheel(ui.Ctrl, 1, .25, .2, "20%")
		p.opacity = .98
		wheel(ui.Ctrl, -1, .25, 1, "100%")
		p.toggleThumbnail()
		if p.handleRootInput(ui.InputEvent{Kind: ui.InputScroll, DY: -1}, 76, 76) || p.scale != .25 {
			t.Fatal("thumbnail zoomed")
		}
		wheel(ui.Ctrl, 1, .25, .92, "92%")
	})
}

func TestPinKeyboardAndRestoreSnapshot(t *testing.T) {
	p := selectableTestPin()
	p.app.settings.Language = "en"
	p.position = image.Pt(-1120, -31)
	p.scale, p.opacity = 1.5, .68
	tt := ui.NewTester(p.render, 600, 240)
	for _, key := range []ui.Key{ui.KeyR, ui.KeyH, ui.KeyG, ui.KeyT, ui.KeyM} {
		tt.Key(0, key)
	}
	if !p.clickThrough || !p.thumbnail || p.imageDisplaySize() != image.Pt(76, 76) {
		t.Fatal("thumbnail or passthrough did not activate")
	}
	p.anns = []canvas.Annotation{{Tool: canvas.ToolRect, Start: canvas.Pt{X: 12, Y: 9}, End: canvas.Pt{X: 77, Y: 51},
		Color: color.NRGBA{R: 252, A: 255}, Filled: true}}
	p.textMarks = []TextMark{{Style: MarkStrike, Rect: p.ocrWords[0].Rect}}
	p.snapshotToClosed()
	snap, ok := p.app.popClosedPin()
	defer snap.close()
	if !ok || snap.Kind != PinKindImage || snap.X != -1120 || snap.Y != -31 || snap.Scale != 1.5 ||
		snap.Opacity != .68 || snap.Rotation != 90 || !snap.FlipH || !snap.Grayscale {
		t.Fatalf("lost restore metadata: pos=%d,%d scale=%v opacity=%v rotation=%d flip=%v gray=%v",
			snap.X, snap.Y, snap.Scale, snap.Opacity, snap.Rotation, snap.FlipH, snap.Grayscale)
	}
	img, err := snap.decode()
	if err != nil || img.Bounds() != p.img.Bounds() || !bytes.Equal(toRGBA(img).Pix, p.img.Pix) {
		t.Fatalf("restored image includes display transforms or annotations: %v", err)
	}
	tt.Key(0, ui.Key0)
	if p.thumbnail || p.scale != 1 || p.imageDisplaySize() != image.Pt(240, 600) || p.opacity != .68 {
		t.Fatal("0 should restore actual size and retain rotation and opacity")
	}
	tt.Key(0, ui.KeyT)
	p.annotateMode = true
	tt.Key(ui.Ctrl, ui.KeyZ)
	if len(p.anns) != 0 {
		t.Fatal("Ctrl+Z did not remove the annotation")
	}
	tt.Key(0, ui.KeyEscape)
	if p.annotateMode {
		t.Fatal("Esc did not leave annotation mode")
	}
	p.selectedWord = map[int]bool{0: true}
	tt.Key(0, ui.KeyEscape)
	if len(p.selectedWord) != 0 {
		t.Fatal("Esc did not clear selection")
	}
}

func TestCardRestoreOrderAndColorRecognition(t *testing.T) {
	a := &App{settings: Settings{Language: "en"}}
	defer a.clearClosedPins()
	for _, p := range []*PinWindow{
		{app: a, kind: PinKindText, textContent: "一行\nSecond line"},
		{app: a, kind: PinKindColor, colorValue: color.RGBA{R: 17, G: 255, B: 2, A: 255}},
		{app: a, kind: PinKindFile, filePath: filepath.Join("目录", "文件 1.txt")},
	} {
		p.snapshotToClosed()
	}
	file, ok1 := a.popClosedPin()
	swatch, ok2 := a.popClosedPin()
	text, ok3 := a.popClosedPin()
	if !ok1 || !ok2 || !ok3 || file.Kind != PinKindFile || file.FilePath != filepath.Join("目录", "文件 1.txt") ||
		swatch.Kind != PinKindColor || swatch.ColorHex != "#11FF02" || text.Kind != PinKindText || text.Text != "一行\nSecond line" {
		t.Fatalf("card snapshots: %+v %+v %+v", file, swatch, text)
	}
	a.RestoreLastClosedPin()
	if len(a.pins) != 0 || len(a.history) != 0 {
		t.Fatal("empty restore created a pin or capture")
	}
	for text, want := range map[string]bool{"#11ff02": true, "Ac09F0": true, "#abc": false, "#112233ff": false, "zzzzzz": false} {
		if hexColorRe.MatchString(text) != want {
			t.Errorf("hex recognition: %q", text)
		}
	}
}

func TestClosedPinFileEvictionAndExit(t *testing.T) {
	a := &App{}
	defer a.clearClosedPins()
	dir := t.TempDir()
	spill := func() *os.File {
		snap := ClosedPinSnapshot{Kind: PinKindImage, PNG: []byte("invalid PNG")}
		if err := snap.spill(dir); err != nil {
			t.Fatal(err)
		}
		a.pushClosedPin(snap)
		return snap.file
	}
	closed := func(f *os.File) {
		t.Helper()
		// Windows Stat may report ERROR_INVALID_HANDLE after Close.
		if fd := f.Fd(); fd != ^uintptr(0) {
			t.Fatalf("handle is still live: %d", fd)
		}
		if _, err := os.Stat(f.Name()); !os.IsNotExist(err) {
			t.Fatalf("scratch path still exists: %v", err)
		}
	}
	first := spill()
	for range 11 {
		a.pushClosedPin(ClosedPinSnapshot{Kind: PinKindText})
	}
	if _, err := first.Stat(); err != nil {
		t.Fatalf("evicted before the thirteenth pin: %v", err)
	}
	last := spill()
	closed(first)
	a.RestoreLastClosedPin() // A decode error must release the popped file too.
	closed(last)
	if len(a.closedPins) != 11 || len(a.pins) != 0 {
		t.Fatal("invalid PNG reopened or removed another pin")
	}
	f := spill()
	a.clearClosedPins()
	closed(f)
	if len(a.closedPins) != 0 {
		t.Fatal("exit kept snapshots")
	}
}

func TestRestoreFallsBackToRAMWhenTempIsBlocked(t *testing.T) {
	// storage.Initialize caches the root once per process. Only the child
	// sees the test root with an ordinary file in place of its temp folder.
	if os.Getenv("PINPIX_TEST_BLOCK_SPILL") != "1" {
		cmd := exec.CommandContext(t.Context(), os.Args[0], "-test.run=^TestRestoreFallsBackToRAMWhenTempIsBlocked$")
		cmd.Env = append(os.Environ(), "PINPIX_TEST_BLOCK_SPILL=1")
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("isolated restore: %v\n%s", err, out)
		}
		return
	}
	root := t.TempDir()
	t.Setenv("PINPIX_DATA_DIR", root)
	dir := storage.Default().Temp()
	if dir != filepath.Join(root, "temp") {
		t.Fatalf("unexpected temporary directory: %q", dir)
	}
	f, err := os.OpenFile(dir, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if err != nil {
		t.Fatal(err)
	}
	if err := f.Close(); err != nil {
		t.Fatal(err)
	}
	raw, err := encodeCapturePNG(image.NewRGBA(image.Rect(0, 0, 4, 3)))
	if err != nil {
		t.Fatal(err)
	}
	buf := make([]byte, len(raw), 28<<20+1)
	copy(buf, raw)
	a := &App{}
	var log bytes.Buffer
	slog.SetDefault(slog.New(slog.NewTextHandler(&log, nil)))
	a.pushClosedPin(ClosedPinSnapshot{Kind: PinKindImage, PNG: buf})
	if !bytes.Contains(log.Bytes(), []byte("cannot move restore snapshot")) {
		t.Fatal("no warning for an unavailable spill directory")
	}
	snap, ok := a.popClosedPin()
	defer snap.close()
	if !ok || snap.file != nil || !bytes.Equal(snap.PNG, raw) {
		t.Fatal("unavailable temp storage lost the snapshot")
	}
	if img, err := snap.decode(); err != nil || img.Bounds() != image.Rect(0, 0, 4, 3) {
		t.Fatalf("cannot recover in-memory snapshot: %v", err)
	}
}

func TestHistoryPromotionAndDragMaterialization(t *testing.T) {
	dir := t.TempDir()
	for _, key := range []string{"TMP", "TEMP", "TMPDIR"} {
		t.Setenv(key, dir)
	}
	a := &App{}
	img := image.NewRGBA(image.Rect(0, 0, 300, 20))
	id := a.recordCapture(img, "")
	old := a.history[0]
	a.history[0].CapturedAt = time.Unix(0, 0)
	next := a.recordCapture(image.NewRGBA(image.Rect(0, 0, 3, 5)), "other")
	if a.recordCapture(img, "title") != id || len(a.history) != 2 || a.history[1].ID != next ||
		a.history[0].Thumb != old.Thumb || a.history[0].Title != "title" || !a.history[0].CapturedAt.After(time.Unix(0, 0)) {
		t.Fatal("duplicate did not promote the existing card")
	}
	a.history[0].CapturedAt = time.Date(2025, 4, 3, 2, 1, 0, 0, time.UTC)
	data := a.historyDragData(a.history[0]).Snapshot()
	dragDir := filepath.Join(dir, "PinPix-Drag")
	raw, err := data.Read(transfer.PNG)
	if err != nil || !bytes.Equal(raw, old.PNG) {
		t.Fatalf("PNG drag: %v", err)
	}
	if _, err := os.Stat(dragDir); !os.IsNotExist(err) {
		t.Fatalf("asking for PNG materialized a file: %v", err)
	}
	files, err := data.Files()
	want := filepath.Join(dragDir, "PinPix_20250403_020100_1.png")
	if err != nil || len(files) != 1 || files[0] != want || a.history[0].TempPath != want {
		t.Fatalf("file drag: %q %v", files, err)
	}
	// Existing files are reused even if the card was later promoted.
	a.recordCapture(img, "other title")
	again, err := a.historyDragData(a.history[0]).Files()
	if err != nil || len(again) != 1 || again[0] != want {
		t.Fatalf("repeated drag: %q %v", again, err)
	}
	if err := os.Remove(want); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(dragDir); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(dragDir, []byte("blocked"), 0600); err != nil {
		t.Fatal(err)
	}
	data = a.historyDragData(a.history[0]).Snapshot()
	if _, err := data.Files(); err == nil {
		t.Fatal("blocked drag directory accepted")
	}
	if raw, err := data.Read(transfer.PNG); err != nil || !bytes.Equal(raw, old.PNG) {
		t.Fatal("file failure broke PNG drag")
	}
	a.DeleteHistoryEntry(id)
	if _, err := a.EnsureHistoryTempFile(id); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("missing card: %v", err)
	}
}

func TestClearHistoryPreservesActiveAndClosedPins(t *testing.T) {
	p := selectableTestPin()
	a := p.app
	a.settings.Language = "en"
	a.pins = []*PinWindow{p}
	p.historyID = a.recordCapture(p.img, "sample")
	p.snapshotToClosed()
	defer a.clearClosedPins()
	snapshot := a.historyDragData(a.history[0]).Snapshot()
	tt := ui.NewTester(a.RenderPanelForTest, 900, 600)
	if err := tt.Click(a.T("home.clear")); err != nil {
		t.Fatal(err)
	}
	if len(a.history) != 0 || len(a.pins) != 1 || p.img == nil || len(a.closedPins) != 1 {
		t.Fatal("history clear affected pin ownership")
	}
	raw, err := snapshot.Read(transfer.PNG)
	if err != nil || !bytes.Equal(raw, a.closedPins[0].PNG) {
		t.Fatalf("lost drag or restore data: %v", err)
	}
}

func TestHistoryLimitsAndThumbnailBounds(t *testing.T) {
	a := &App{}
	for range 19 {
		a.insertHistoryLocked(HistoryEntry{PNG: []byte{1}})
	}
	if len(a.history) != 18 || a.history[17].ID != 2 {
		t.Fatalf("history count: %d", len(a.history))
	}
	// Retained capacity counts even if the visible PNG is very small.
	buf := make([]byte, 1, (28<<20)+1)
	a.insertHistoryLocked(HistoryEntry{PNG: buf[: 1 : (28<<20)-1]})
	if len(a.history) != 2 || a.history[1].ID != 19 {
		t.Fatal("wrong eviction at 28 MiB")
	}
	a.insertHistoryLocked(HistoryEntry{PNG: buf})
	if len(a.history) != 1 || a.history[0].ID != 21 {
		t.Fatal("did not retain one oversized newest item")
	}
	for src, want := range map[image.Point]image.Point{
		image.Pt(480, 160): image.Pt(240, 80), image.Pt(600, 600): image.Pt(140, 140),
		image.Pt(18, 11): image.Pt(18, 11), image.Pt(1, 600): image.Pt(1, 140),
	} {
		if got := makeThumbnail(image.NewRGBA(image.Rectangle{Max: src}), 240, 140).Bounds().Size(); got != want {
			t.Errorf("thumbnail %v = %v, want %v", src, got, want)
		}
	}
}
