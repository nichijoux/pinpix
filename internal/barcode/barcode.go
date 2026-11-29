package barcode

import (
	"errors"
	"image"
	"image/color"

	"github.com/makiuchi-d/gozxing"
	"github.com/makiuchi-d/gozxing/oned"
	"github.com/makiuchi-d/gozxing/qrcode"
)

// Result describes a decoded QR code or industrial barcode (Code 128, EAN-13/8, UPC-A/E, etc.).
type Result struct {
	Format string
	Text   string
}

// Decode scans an image for QR codes and industrial 1D barcodes (Code 128, EAN, UPC, Code 39, ITF).
func Decode(img image.Image) (Result, error) {
	if img == nil {
		return Result{}, errors.New("barcode: nil image")
	}
	bmp, err := gozxing.NewBinaryBitmapFromImage(img)
	if err != nil {
		return Result{}, err
	}
	hints := map[gozxing.DecodeHintType]any{
		gozxing.DecodeHintType_TRY_HARDER: true,
	}

	readers := []gozxing.Reader{
		qrcode.NewQRCodeReader(),
		oned.NewMultiFormatUPCEANReader(hints),
		oned.NewCode128Reader(),
		oned.NewCode39Reader(),
		oned.NewITFReader(),
		oned.NewCodaBarReader(),
	}
	for _, r := range readers {
		if res, err := r.Decode(bmp, hints); err == nil && res != nil {
			return Result{
				Format: res.GetBarcodeFormat().String(),
				Text:   res.GetText(),
			}, nil
		}
	}
	return Result{}, errors.New("未检测到二维码或工业条码（支持 QR / Code 128 / EAN / UPC）")
}

// GenerateQR renders a crisp high-contrast QR code RGBA image for any text/URL.
func GenerateQR(content string, size int) (*image.RGBA, error) {
	if content == "" {
		return nil, errors.New("请输入要生成二维码的内容")
	}
	if size < 128 {
		size = 256
	}
	enc := qrcode.NewQRCodeWriter()
	bm, err := enc.Encode(content, gozxing.BarcodeFormat_QR_CODE, size, size, nil)
	if err != nil {
		return nil, err
	}
	out := image.NewRGBA(image.Rect(0, 0, bm.GetWidth(), bm.GetHeight()))
	ink := color.RGBA{R: 15, G: 23, B: 42, A: 255}
	bg := color.RGBA{R: 255, G: 255, B: 255, A: 255}
	for y := 0; y < bm.GetHeight(); y++ {
		for x := 0; x < bm.GetWidth(); x++ {
			if bm.Get(x, y) {
				out.SetRGBA(x, y, ink)
			} else {
				out.SetRGBA(x, y, bg)
			}
		}
	}
	return out, nil
}
