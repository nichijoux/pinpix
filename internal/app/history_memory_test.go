package app

import (
	"bytes"
	"image"
	"image/color"
	"os"
	"sync"
	"testing"

	"github.com/egoist/mygo/transfer"
	"github.com/egoist/mygo/ui"

	"pinpix/internal/winapi"
)

func TestHistoryReleasesRemovedImages(t *testing.T) {
	a := &App{}
	img := image.NewRGBA(image.Rect(0, 0, 12, 10))
	for i := 0; i < maxHistoryEntries+3; i++ {
		img.SetRGBA(0, 0, color.RGBA{R: byte(i), A: 255})
		a.RecordHistory(img, "capture")
	}
	if len(a.history) != maxHistoryEntries || a.history[len(a.history)-1].ID != 4 {
		t.Fatal("wrong history eviction order")
	}
	// A byte-limit eviction can discard many items in a single insert.
	a.recordPNG(img, "large", make([]byte, maxHistoryBytes))
	if len(a.history) != 1 {
		t.Fatalf("after byte-limit eviction got %d entries", len(a.history))
	}
	a.DeleteHistoryEntry(a.history[0].ID)
	for _, old := range a.history[:cap(a.history)] {
		if old.PNG != nil || old.Thumb != nil || old.TempPath != "" {
			t.Fatal("an invisible history slot still owns capture data")
		}
	}
	raw := make([]byte, 123, 1<<20)
	if small := compactPNG(raw); cap(small) != len(raw) || !bytes.Equal(small, raw) {
		t.Fatal("retained excess PNG capacity")
	}
}

func TestConcurrentCaptureDedupAndLazyDrag(t *testing.T) {
	dir := t.TempDir()
	for _, key := range []string{"TMP", "TEMP", "TMPDIR"} {
		t.Setenv(key, dir)
	}
	a := &App{}
	img := image.NewRGBA(image.Rect(0, 0, 32, 24))
	img.SetRGBA(7, 13, color.RGBA{R: 42, A: 255})
	raw, err := encodeCapturePNG(img)
	if err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	for range 10 {
		wg.Go(func() { a.recordPNG(img, "snapshot", raw) })
	}
	wg.Wait()
	a.RecordHistory(img, "second")
	if len(a.history) != 1 || a.history[0].Title != "snapshot" {
		t.Fatalf("unexpected duplicates or renamed capture: %d entries", len(a.history))
	}
	item := a.history[0]
	data := a.historyDragData(item).Snapshot()
	a.DeleteHistoryEntry(item.ID)
	got, err := data.Read(transfer.PNG)
	if err != nil || !bytes.Equal(got, raw) {
		t.Fatalf("drag lost its PNG after delete: %v", err)
	}
	paths, err := data.Files()
	if err != nil || len(paths) != 1 {
		t.Fatalf("drag lost its file after delete: %v", err)
	}
	defer os.Remove(paths[0])
	got, err = os.ReadFile(paths[0])
	if err != nil || !bytes.Equal(got, raw) {
		t.Fatalf("file and PNG drag representations differ: %v", err)
	}
}

func TestClosedPinSharesAndReleasesSnapshots(t *testing.T) {
	a := &App{}
	defer a.clearClosedPins()
	img := image.NewRGBA(image.Rect(0, 0, 20, 30))
	img.SetRGBA(3, 5, color.RGBA{G: 54, A: 255})
	id := a.recordCapture(img, "pinned")
	p := &PinWindow{app: a, kind: PinKindImage, historyID: id, img: img}
	p.snapshotToClosed()
	raw := a.history[0].PNG
	if &a.closedPins[0].PNG[0] != &raw[0] {
		t.Fatal("snapshot did not reuse the history PNG")
	}
	a.DeleteHistoryEntry(id)
	p.snapshotToClosed()
	for range 2 {
		snap, ok := a.popClosedPin()
		if !ok || !bytes.Equal(snap.PNG, raw) {
			t.Fatal("deleted history prevented restoring a pin")
		}
	}
	for _, old := range a.closedPins[:cap(a.closedPins)] {
		if old.PNG != nil || old.file != nil {
			t.Fatal("popped slot still holds image data")
		}
	}

	// Multiple pins of the same image use a single memory allocation.
	shared := make([]byte, len(raw), maxClosedPinBytes/2+1)
	copy(shared, raw)
	for range 3 {
		a.pushClosedPin(ClosedPinSnapshot{Kind: PinKindImage, PNG: shared})
	}
	for range 3 {
		snap, ok := a.popClosedPin()
		snap.close()
		if !ok || snap.file != nil || &snap.PNG[0] != &shared[0] {
			t.Fatal("shared PNG counted more than once")
		}
	}
	// Simulate an oversized cache entry without writing a large file.
	large := make([]byte, len(raw), maxClosedPinBytes+1)
	copy(large, raw)
	a.pushClosedPin(ClosedPinSnapshot{Kind: PinKindImage, PNG: large})
	snap, ok := a.popClosedPin()
	if !ok || snap.file == nil || snap.PNG != nil {
		t.Fatal("over-budget snapshot was not moved to temporary storage")
	}
	path := snap.file.Name()
	restored, err := snap.decode()
	snap.close()
	if err != nil || !bytes.Equal(toRGBA(restored).Pix, img.Pix) {
		t.Fatalf("restore pixels differ: %v", err)
	}
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatalf("snapshot file survived close: %v", err)
	}
	for i := 0; i < maxClosedPins+2; i++ {
		a.pushClosedPin(ClosedPinSnapshot{Kind: PinKindText, X: i})
	}
	for i := maxClosedPins + 1; i >= 2; i-- {
		if got, ok := a.popClosedPin(); !ok || got.X != i {
			t.Fatalf("restore order mismatch at %d", i)
		}
	}
	if _, ok := a.popClosedPin(); ok {
		t.Fatal("too many snapshots")
	}
}

func TestDetachedCropAndPinTransforms(t *testing.T) {
	img := image.NewRGBA(image.Rect(0, 0, 13, 10))
	img.SetRGBA(2, 2, color.RGBA{R: 222, G: 21, A: 255})
	s := &overlaySession{app: &App{}, selRect: img.Bounds(),
		monitors: []*overlayMonitor{{capture: winapi.MonitorCapture{Image: img}}}}
	crop := s.renderSelectionFinal()
	if !bytes.Equal(img.Pix, crop.Pix) || &img.Pix[0] == &crop.Pix[0] {
		t.Fatal("selection must own its pixels")
	}
	p := &PinWindow{img: crop, grayscale: true, flipH: true, rotation: 90}
	p.rebuildBitmap()
	if !bytes.Equal(crop.Pix, img.Pix) {
		t.Fatal("display transform changed the shared OCR source")
	}
}

func BenchmarkHistoryPanel(b *testing.B) {
	a := &App{settings: Settings{Language: "zh-CN", Hotkeys: DefaultHotkeys()}}
	for i := range 6 {
		a.history = append(a.history, HistoryEntry{ID: i + 1, Title: "capture", PNG: make([]byte, 4<<20)})
	}
	tt := ui.NewTesterWith(a.RenderPanelForTest, 900, 600, ui.TesterOptions{
		Preferences: ui.Preferences{ReduceMotion: true, ReduceTransparency: true},
	})
	b.ReportAllocs()
	for b.Loop() {
		tt.Frame()
	}
}
