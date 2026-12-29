package export

import (
	"bytes"
	"fmt"
	"image"
	"image/jpeg"
	"image/png"
	"strings"

	"pinpix/internal/canvas"
	"pinpix/internal/record"
)

// ImageFormat lists static image export formats supported by PinPix's Export Preview.
type ImageFormat string

const (
	FmtPNG  ImageFormat = "png"
	FmtJPEG ImageFormat = "jpg"
	FmtWebP ImageFormat = "webp"
	FmtPDF  ImageFormat = "pdf"
)

// PreviewResult contains encoded bytes and human-readable size metrics for live Export Preview.
type PreviewResult struct {
	Format  ImageFormat
	Data    []byte
	SizeStr string
	Width   int
	Height  int
}

// EncodeImage encodes img with optional rounded-corner/shadow styling into PNG, JPEG, WebP, or PDF.
func EncodeImage(base *image.RGBA, anns []canvas.Annotation, style canvas.ExportStyle, format ImageFormat, quality int) (PreviewResult, error) {
	return EncodeRendered(RenderImage(base, anns, style), format, quality)
}

// RenderImage returns a read-only image suitable for both thumbnailing and
// encoding. Without edits it can borrow the original pixels.
func RenderImage(base *image.RGBA, anns []canvas.Annotation, style canvas.ExportStyle) *image.RGBA {
	if len(anns) == 0 && style == (canvas.ExportStyle{}) {
		return base
	}
	return canvas.RenderFinal(base, anns, style)
}

// EncodeRendered performs no painting and never changes rendered.
func EncodeRendered(rendered *image.RGBA, format ImageFormat, quality int) (PreviewResult, error) {
	if rendered == nil {
		return PreviewResult{}, fmt.Errorf("export: nil image")
	}
	if quality <= 0 || quality > 100 {
		quality = 90
	}
	var data []byte
	var err error
	switch ImageFormat(strings.ToLower(string(format))) {
	case FmtJPEG:
		var buf bytes.Buffer
		err = jpeg.Encode(&buf, rendered, &jpeg.Options{Quality: quality})
		data = buf.Bytes()
	case FmtWebP:
		data, err = record.EncodeWebPStatic(rendered)
	case FmtPDF:
		data, err = EncodeImagePDF(rendered, quality)
	default:
		var buf bytes.Buffer
		err = png.Encode(&buf, rendered)
		data = buf.Bytes()
	}
	if err != nil {
		return PreviewResult{}, err
	}
	return PreviewResult{
		Format:  format,
		Data:    data,
		SizeStr: FormatBytes(len(data)),
		Width:   rendered.Bounds().Dx(),
		Height:  rendered.Bounds().Dy(),
	}, nil
}

// FormatBytes formats byte count cleanly for tabular display (e.g. "248.4 KB").
func FormatBytes(n int) string {
	switch {
	case n < 1024:
		return fmt.Sprintf("%d B", n)
	case n < 1024*1024:
		return fmt.Sprintf("%.1f KB", float64(n)/1024.0)
	default:
		return fmt.Sprintf("%.2f MB", float64(n)/(1024.0*1024.0))
	}
}
