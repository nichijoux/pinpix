package app

import (
	"context"
	"image"
	"slices"

	"pinpix/internal/canvas"
	"pinpix/internal/export"
)

func cloneAnnotations(src []canvas.Annotation) []canvas.Annotation {
	dst := slices.Clone(src)
	for i := range dst {
		dst[i].Points = slices.Clone(dst[i].Points)
	}
	return dst
}

type previewRequest struct {
	style   canvas.ExportStyle
	format  export.ImageFormat
	quality int
}

type previewUpdate struct {
	request   previewRequest
	thumbnail *image.RGBA
	encoded   export.PreviewResult
	err       error
}

// The UI thread is the only producer. Keep one running render and at most
// one pending change, even if the user drags a slider across its full range.
type previewQueue chan previewRequest

func (q previewQueue) submit(req previewRequest) {
	select {
	case <-q:
	default:
	}
	q <- req
}

func (q previewQueue) run(ctx context.Context, base *image.RGBA, anns []canvas.Annotation, deliver func(previewUpdate)) {
	var cached *image.RGBA
	var style canvas.ExportStyle
	for {
		var req previewRequest
		select {
		case <-ctx.Done():
			return
		case req = <-q:
		}
		if ctx.Err() != nil {
			return
		}
		img := cached
		if img == nil || style != req.style {
			cached = nil
			img = export.RenderImage(base, anns, req.style)
			// Format and JPEG quality changes do not change the pixels. Don't
			// keep a second very large bitmap alive between preview updates.
			if img == base || len(img.Pix) <= 16<<20 {
				cached, style = img, req.style
			}
		}
		if ctx.Err() != nil || len(q) != 0 {
			continue
		}
		encoded, err := export.EncodeRendered(img, req.format, req.quality)
		if ctx.Err() != nil || len(q) != 0 {
			continue
		}
		deliver(previewUpdate{request: req, thumbnail: makeThumbnail(img, 460, 280), encoded: encoded, err: err})
	}
}
