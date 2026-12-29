package export

import (
	"bytes"
	"fmt"
	"image"
	"image/color"
	"image/draw"
	"image/jpeg"
	"image/png"
	"strconv"
	"strings"
	"testing"

	"golang.org/x/image/webp"

	"pinpix/internal/canvas"
)

// Parse object references and the declared stream length, then use a JPEG
// decoder rather than comparing the writer to another call to itself.
func pdfPageImage(t *testing.T, data []byte) image.Image {
	t.Helper()
	marker := bytes.LastIndex(data, []byte("startxref\n"))
	if marker < 0 || !bytes.HasSuffix(data, []byte("%%EOF\n")) {
		t.Fatal("missing PDF trailer")
	}
	var xref int
	if _, err := fmt.Sscanf(string(data[marker:]), "startxref\n%d", &xref); err != nil || xref <= 0 || xref >= marker {
		t.Fatalf("bad xref pointer: %v", err)
	}
	lines := strings.Split(string(data[xref:marker]), "\n")
	if len(lines) < 9 || lines[0] != "xref" || lines[1] != "0 6" {
		t.Fatal("missing cross references")
	}
	for id := 1; id <= 5; id++ {
		offset, err := strconv.Atoi(strings.Fields(lines[id+2])[0])
		if err != nil || offset < 0 || offset >= xref || !bytes.HasPrefix(data[offset:], []byte(fmt.Sprintf("%d 0 obj\n", id))) {
			t.Fatalf("bad object %d offset %d", id, offset)
		}
	}
	for _, part := range []string{"/Count 1 ", "/MediaBox [0 0 72.00 36.00]", "/Width 96 /Height 48", "/ColorSpace /DeviceRGB", "72.00 0 0 36.00 0 0 cm\n/Im0 Do"} {
		if !bytes.Contains(data, []byte(part)) {
			t.Fatalf("missing %s", part)
		}
	}
	_, stream, ok := bytes.Cut(data, []byte("/Filter /DCTDecode /Length "))
	if !ok {
		t.Fatal("missing DCT stream")
	}
	length, body, ok := bytes.Cut(stream, []byte(" >>\nstream\n"))
	n, err := strconv.Atoi(string(length))
	if !ok || err != nil || n < 1 || n >= len(body) || !bytes.HasPrefix(body[n:], []byte("\nendstream")) {
		t.Fatal("wrong JPEG length")
	}
	img, err := jpeg.Decode(bytes.NewReader(body[:n]))
	if err != nil {
		t.Fatal(err)
	}
	return img
}

func TestStaticImageFormatsDecoded(t *testing.T) {
	base := image.NewRGBA(image.Rect(0, 0, 96, 48))
	bg := color.RGBA{R: 20, G: 60, B: 184, A: 255}
	fg := color.RGBA{R: 202, G: 33, B: 47, A: 255}
	draw.Draw(base, base.Rect, image.NewUniform(bg), image.Point{}, draw.Src)
	anns := []canvas.Annotation{{Tool: canvas.ToolRect, Filled: true, Color: color.NRGBA(fg), Start: canvas.Pt{X: 48, Y: 0}, End: canvas.Pt{X: 96, Y: 48}}}
	if RenderImage(base, nil, canvas.ExportStyle{}) != base {
		t.Fatal("unchanged preview copied the base")
	}
	for _, format := range []ImageFormat{FmtPNG, FmtJPEG, FmtWebP, FmtPDF, "JPG", "unknown"} {
		t.Run(string(format), func(t *testing.T) {
			res, err := EncodeImage(base, anns, canvas.ExportStyle{}, format, 92)
			if err != nil || res.Width != 96 || res.Height != 48 || res.Format != format || res.SizeStr != FormatBytes(len(res.Data)) {
				t.Fatalf("wrong metadata for %s: %dx%d %q %v", format, res.Width, res.Height, res.SizeStr, err)
			}
			r := bytes.NewReader(res.Data)
			var img image.Image
			switch format {
			case FmtWebP:
				img, err = webp.Decode(r)
			case FmtJPEG, "JPG":
				img, err = jpeg.Decode(r)
			case FmtPDF:
				img = pdfPageImage(t, res.Data)
			default:
				img, err = png.Decode(r)
			}
			if err != nil || img.Bounds() != base.Rect {
				t.Fatalf("decode: %v", err)
			}
			for y := range 48 {
				for x := range 96 {
					want := bg
					if x >= 48 {
						want = fg
					}
					c := color.RGBAModel.Convert(img.At(x, y)).(color.RGBA)
					if format == FmtJPEG || format == "JPG" || format == FmtPDF {
						// Sample the flat interiors, away from chroma transitions.
						if x >= 40 && x < 56 {
							continue
						}
						if diff(c.R, want.R) <= 3 && diff(c.G, want.G) <= 3 && diff(c.B, want.B) <= 3 && c.A == 255 {
							continue
						}
					}
					if c != want {
						t.Fatalf("pixel %d,%d = %v, want %v", x, y, c, want)
					}
				}
			}
			if base.RGBAAt(91, 42) != bg {
				t.Fatal("render changed base")
			}
		})
	}
}

func diff(a, b byte) int { return max(int(a)-int(b), int(b)-int(a)) }

func TestStaticTransparencyAndQualityFallback(t *testing.T) {
	img := image.NewRGBA(image.Rect(0, 0, 24, 19))
	img.SetRGBA(3, 2, color.RGBA{G: 128, A: 128})
	img.SetRGBA(20, 17, color.RGBA{R: 240, A: 255})
	for _, f := range []ImageFormat{FmtPNG, FmtWebP, FmtJPEG, FmtPDF} {
		if _, err := EncodeRendered(nil, f, 50); err == nil {
			t.Fatalf("nil %s accepted", f)
		}
		ref, err := EncodeRendered(img, f, 90)
		if err != nil {
			t.Fatal(err)
		}
		for _, q := range []int{-1, 0, 101} {
			got, err := EncodeRendered(img, f, q)
			if err != nil || !bytes.Equal(ref.Data, got.Data) {
				t.Fatalf("%s quality %d: %v", f, q, err)
			}
		}
		if f == FmtPNG || f == FmtWebP {
			decoded, _, err := image.Decode(bytes.NewReader(ref.Data))
			if err != nil {
				t.Fatal(err)
			}
			pixels := image.NewRGBA(decoded.Bounds())
			draw.Draw(pixels, pixels.Rect, decoded, image.Point{}, draw.Src)
			if !bytes.Equal(pixels.Pix, img.Pix) {
				t.Fatalf("%s changed transparency", f)
			}
		}
	}
	for size, want := range map[int]string{0: "0 B", 1023: "1023 B", 1024: "1.0 KB", 1536: "1.5 KB", 1048576: "1.00 MB"} {
		if got := FormatBytes(size); got != want {
			t.Errorf("FormatBytes(%d)=%q, want %q", size, got, want)
		}
	}
}
