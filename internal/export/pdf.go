package export

import (
	"bytes"
	"fmt"
	"image"
	"image/jpeg"
)

// EncodeImagePDF embeds img into a clean, standards-compliant single-page PDF 1.4
// sized directly to the image's point dimensions (72pt per 96px).
func EncodeImagePDF(img image.Image, quality int) ([]byte, error) {
	if img == nil {
		return nil, fmt.Errorf("export: nil image for PDF")
	}
	if quality <= 0 || quality > 100 {
		quality = 92
	}
	var jpg bytes.Buffer
	if err := jpeg.Encode(&jpg, img, &jpeg.Options{Quality: quality}); err != nil {
		return nil, err
	}
	b := img.Bounds()
	pxW, pxH := b.Dx(), b.Dy()
	ptW := float64(pxW) * 72.0 / 96.0
	ptH := float64(pxH) * 72.0 / 96.0

	var pdf bytes.Buffer
	pdf.WriteString("%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")
	offsets := make([]int, 6)

	writeObj := func(id int, body string) {
		offsets[id] = pdf.Len()
		fmt.Fprintf(&pdf, "%d 0 obj\n%s\nendobj\n", id, body)
	}

	writeObj(1, "<< /Type /Catalog /Pages 2 0 R >>")
	writeObj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
	writeObj(3, fmt.Sprintf("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %.2f %.2f] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>", ptW, ptH))

	offsets[4] = pdf.Len()
	fmt.Fprintf(&pdf, "4 0 obj\n<< /Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length %d >>\nstream\n", pxW, pxH, jpg.Len())
	pdf.Write(jpg.Bytes())
	pdf.WriteString("\nendstream\nendobj\n")

	content := fmt.Sprintf("q\n%.2f 0 0 %.2f 0 0 cm\n/Im0 Do\nQ\n", ptW, ptH)
	writeObj(5, fmt.Sprintf("<< /Length %d >>\nstream\n%sendstream", len(content), content))

	xrefPos := pdf.Len()
	pdf.WriteString("xref\n0 6\n0000000000 65535 f \n")
	for i := 1; i <= 5; i++ {
		fmt.Fprintf(&pdf, "%010d 00000 n \n", offsets[i])
	}
	fmt.Fprintf(&pdf, "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", xrefPos)
	return pdf.Bytes(), nil
}
