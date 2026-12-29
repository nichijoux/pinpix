package app

import (
	"bytes"
	"context"
	"image"
	"image/color"
	"testing"
	"time"

	"pinpix/internal/canvas"
	"pinpix/internal/export"
)

func TestPreviewCoalescesAndMatchesExport(t *testing.T) {
	base := image.NewRGBA(image.Rect(0, 0, 180, 110))
	anns := []canvas.Annotation{{Tool: canvas.ToolBrush, Color: color.NRGBA{R: 241, A: 255}, StrokeWidth: 4, Points: []canvas.Pt{{X: 7, Y: 10}, {X: 115, Y: 74}}}}
	snapshot := cloneAnnotations(anns)
	anns[0].Translate(20, 30)
	if snapshot[0].Points[0].X != 7 {
		t.Fatal("editing the pin changed the preview stroke")
	}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	q := make(previewQueue, 1)
	updates := make(chan previewUpdate, 1)
	done := make(chan struct{})
	// Submit a burst before the worker starts. Only the last change may run.
	for i := range 30 {
		q.submit(previewRequest{style: canvas.ExportStyle{CornerRadius: i}, format: export.FmtJPEG, quality: 80})
	}
	req := previewRequest{style: canvas.ExportStyle{CornerRadius: 5, ShadowSize: 4}, format: export.FmtPNG, quality: 92}
	q.submit(req)
	go func() {
		defer close(done)
		q.run(ctx, base, snapshot, func(u previewUpdate) {
			select {
			case updates <- u:
			case <-ctx.Done():
			}
		})
	}()
	for _, format := range []export.ImageFormat{export.FmtPNG, export.FmtJPEG, export.FmtWebP, export.FmtPDF, export.FmtPNG} {
		if format != req.format {
			req.format = format
			if format == export.FmtPDF {
				req.style.CornerRadius = 15
			}
			q.submit(req)
		}
		select {
		case u := <-updates:
			if u.request != req || u.err != nil {
				t.Fatalf("stale preview: %+v %v", u.request, u.err)
			}
			want, err := export.EncodeImage(base, snapshot, req.style, format, req.quality)
			if err != nil || !bytes.Equal(want.Data, u.encoded.Data) {
				t.Fatalf("preview/save divergence for %s: %v", format, err)
			}
			if !bytes.Equal(u.thumbnail.Pix, canvas.RenderFinal(base, snapshot, req.style).Pix) {
				t.Fatal("thumbnail and output differ")
			}
		case <-time.After(5 * time.Second):
			t.Fatal("missing preview")
		}
	}
	cancel()
	select {
	case <-done:
	case <-time.After(3 * time.Second):
		t.Fatal("window close did not stop preview worker")
	}
	if export.RenderImage(base, nil, canvas.ExportStyle{}) != base {
		t.Fatal("plain export copied the source")
	}
}

func TestPreviewRejectsPreviousOutputOnError(t *testing.T) {
	q := make(previewQueue, 1)
	req := previewRequest{format: export.FmtWebP}
	q.submit(req)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	got := false
	q.run(ctx, image.NewRGBA(image.Rect(0, 0, 16385, 1)), nil, func(u previewUpdate) {
		got = true
		cancel()
		if u.err == nil || len(u.encoded.Data) != 0 {
			t.Fatal("unsupported size left saveable output")
		}
	})
	if !got {
		t.Fatal("no preview error")
	}
}
