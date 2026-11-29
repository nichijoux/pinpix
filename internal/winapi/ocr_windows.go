//go:build windows

package winapi

import (
	"errors"
	"fmt"
	"image"
	"math"
	"runtime"
	"strings"
	"syscall"
	"time"
	"unicode"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	combase = windows.NewLazySystemDLL("combase.dll")

	procRoInitialize              = combase.NewProc("RoInitialize")
	procRoUninitialize            = combase.NewProc("RoUninitialize")
	procRoGetActivationFactory    = combase.NewProc("RoGetActivationFactory")
	procWindowsCreateString       = combase.NewProc("WindowsCreateString")
	procWindowsDeleteString       = combase.NewProc("WindowsDeleteString")
	procWindowsGetStringRawBuffer = combase.NewProc("WindowsGetStringRawBuffer")
)

const (
	roInitMultithreaded    = 1
	hrOK                   = 0
	hrFalse                = 1
	hrRPCChangedMode       = 0x80010106
	bitmapPixelFormatBgra8 = 87
	bitmapAlphaModeIgnore  = 2
	asyncStatusStarted     = 0
	asyncStatusCompleted   = 1
)

var (
	iidIBufferFactory         = windows.GUID{Data1: 0x71AF914D, Data2: 0xC10F, Data3: 0x484B, Data4: [8]byte{0xBC, 0x50, 0x14, 0xBC, 0x62, 0x3B, 0x3A, 0x27}}
	iidIBufferByteAccess      = windows.GUID{Data1: 0x905A0FEF, Data2: 0xBC53, Data3: 0x11DF, Data4: [8]byte{0x8C, 0x49, 0x00, 0x1E, 0x4F, 0xC6, 0x86, 0xDA}}
	iidISoftwareBitmapStatics = windows.GUID{Data1: 0xDF0385DB, Data2: 0x672F, Data3: 0x4A9D, Data4: [8]byte{0x80, 0x6E, 0xC2, 0x44, 0x2F, 0x34, 0x3E, 0x86}}
	iidIOcrEngineStatics      = windows.GUID{Data1: 0x5BFFA85A, Data2: 0x3384, Data3: 0x3540, Data4: [8]byte{0x99, 0x40, 0x69, 0x91, 0x20, 0xD4, 0x28, 0xA8}}
	iidIAsyncInfo             = windows.GUID{Data1: 0x00000036, Data2: 0x0000, Data3: 0x0000, Data4: [8]byte{0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}}
	iidIClosable              = windows.GUID{Data1: 0x30D5A829, Data2: 0x7FA4, Data3: 0x4026, Data4: [8]byte{0x83, 0xBB, 0xD7, 0x5B, 0xAE, 0x4E, 0xA9, 0x9E}}
)

// ErrOCRNoLanguage indicates Windows has no OCR language pack installed.
var ErrOCRNoLanguage = errors.New("未检测到可用的 Windows OCR 语言包，请在系统「设置 → 时间和语言 → 语言」中安装中文或英文语言功能")

// OCRWord represents a single recognized text token with its pixel bounding box.
type OCRWord struct {
	Text string
	Rect image.Rectangle
	Line int
}

// OCRResult holds recognized text lines and per-word bounding boxes.
type OCRResult struct {
	Text  string
	Lines []string
	Words []OCRWord
}

type winrtRectF struct {
	X, Y, W, H float32
}

type comObj struct {
	vtbl *uintptr
}

func (o *comObj) vtblSlot(slot int) uintptr {
	return *(*uintptr)(unsafe.Add(unsafe.Pointer(o.vtbl), uintptr(slot)*unsafe.Sizeof(uintptr(0))))
}

func (o *comObj) release() {
	if o == nil {
		return
	}
	syscall.SyscallN(o.vtblSlot(2), uintptr(unsafe.Pointer(o)))
}

func (o *comObj) queryInterface(iid *windows.GUID) (*comObj, uint32) {
	var out *comObj
	r, _, _ := syscall.SyscallN(o.vtblSlot(0), uintptr(unsafe.Pointer(o)), uintptr(unsafe.Pointer(iid)), uintptr(unsafe.Pointer(&out)))
	return out, uint32(r)
}

func (o *comObj) closeClosable() {
	if o == nil {
		return
	}
	if cl, hr := o.queryInterface(&iidIClosable); hr == hrOK && cl != nil {
		syscall.SyscallN(cl.vtblSlot(6), uintptr(unsafe.Pointer(cl)))
		cl.release()
	}
}

func createHString(s string) (uintptr, error) {
	u16, err := windows.UTF16FromString(s)
	if err != nil {
		return 0, err
	}
	var hs uintptr
	r, _, _ := procWindowsCreateString.Call(uintptr(unsafe.Pointer(&u16[0])), uintptr(len(u16)-1), uintptr(unsafe.Pointer(&hs)))
	if uint32(r) != hrOK {
		return 0, fmt.Errorf("WindowsCreateString(%q): 0x%08X", s, uint32(r))
	}
	return hs, nil
}

func deleteHString(hs uintptr) {
	if hs != 0 {
		procWindowsDeleteString.Call(hs)
	}
}

func hstringToGo(hs uintptr) string {
	if hs == 0 {
		return ""
	}
	var length uint32
	ptr, _, _ := procWindowsGetStringRawBuffer.Call(hs, uintptr(unsafe.Pointer(&length)))
	if ptr == 0 || length == 0 {
		return ""
	}
	u16 := make([]uint16, length)
	base := *(*unsafe.Pointer)(unsafe.Pointer(&ptr))
	copy(u16, unsafe.Slice((*uint16)(base), length))
	return windows.UTF16ToString(u16)
}

func getActivationFactory(className string, iid *windows.GUID) (*comObj, error) {
	hs, err := createHString(className)
	if err != nil {
		return nil, err
	}
	defer deleteHString(hs)
	var factory *comObj
	r, _, _ := procRoGetActivationFactory.Call(hs, uintptr(unsafe.Pointer(iid)), uintptr(unsafe.Pointer(&factory)))
	if uint32(r) != hrOK || factory == nil {
		return nil, fmt.Errorf("RoGetActivationFactory(%s): 0x%08X", className, uint32(r))
	}
	return factory, nil
}

// RecognizeImage runs offline Windows.Media.Ocr on img and returns text + word boxes.
func RecognizeImage(src *image.RGBA) (OCRResult, error) {
	if src == nil || src.Bounds().Dx() <= 0 || src.Bounds().Dy() <= 0 {
		return OCRResult{}, errors.New("winapi: empty image for OCR")
	}

	var res OCRResult
	var runErr error
	done := make(chan struct{})
	go func() {
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		defer close(done)
		res, runErr = recognizeImageOnThread(src)
	}()
	<-done
	return res, runErr
}

func recognizeImageOnThread(src *image.RGBA) (OCRResult, error) {
	rInit, _, _ := procRoInitialize.Call(roInitMultithreaded)
	if uint32(rInit) == hrOK || uint32(rInit) == hrFalse {
		defer procRoUninitialize.Call()
	} else if uint32(rInit) != hrRPCChangedMode {
		return OCRResult{}, fmt.Errorf("RoInitialize: 0x%08X", uint32(rInit))
	}

	ocrStatics, err := getActivationFactory("Windows.Media.Ocr.OcrEngine", &iidIOcrEngineStatics)
	if err != nil {
		return OCRResult{}, err
	}
	defer ocrStatics.release()

	// IOcrEngineStatics: slot 6 = get_MaxImageDimension, slot 7 = get_AvailableRecognizerLanguages,
	// slot 9 = TryCreateFromLanguage, slot 10 = TryCreateFromUserProfileLanguages
	var maxDim uint32 = 4096
	syscall.SyscallN(ocrStatics.vtblSlot(6), uintptr(unsafe.Pointer(ocrStatics)), uintptr(unsafe.Pointer(&maxDim)))

	engine := createPreferredOCREngine(ocrStatics)
	if engine == nil {
		rTry, _, _ := syscall.SyscallN(ocrStatics.vtblSlot(10), uintptr(unsafe.Pointer(ocrStatics)), uintptr(unsafe.Pointer(&engine)))
		if uint32(rTry) != hrOK || engine == nil {
			return OCRResult{}, ErrOCRNoLanguage
		}
	}
	defer engine.release()

	prep, scale, pad := prepareOCRImage(src, int(maxDim))
	w, h := prep.Bounds().Dx(), prep.Bounds().Dy()
	byteLen := uint32(w * h * 4)

	bufFactory, err := getActivationFactory("Windows.Storage.Streams.Buffer", &iidIBufferFactory)
	if err != nil {
		return OCRResult{}, err
	}
	defer bufFactory.release()

	var ibuf *comObj
	if r, _, _ := syscall.SyscallN(bufFactory.vtblSlot(6), uintptr(unsafe.Pointer(bufFactory)), uintptr(byteLen), uintptr(unsafe.Pointer(&ibuf))); uint32(r) != hrOK || ibuf == nil {
		return OCRResult{}, fmt.Errorf("IBufferFactory::Create: 0x%08X", uint32(r))
	}
	defer ibuf.release()

	// IBuffer::put_Length is slot 8
	syscall.SyscallN(ibuf.vtblSlot(8), uintptr(unsafe.Pointer(ibuf)), uintptr(byteLen))

	byteAccess, hr := ibuf.queryInterface(&iidIBufferByteAccess)
	if hr != hrOK || byteAccess == nil {
		return OCRResult{}, fmt.Errorf("QI IBufferByteAccess: 0x%08X", hr)
	}
	var rawPtr uintptr
	rBuf, _, _ := syscall.SyscallN(byteAccess.vtblSlot(3), uintptr(unsafe.Pointer(byteAccess)), uintptr(unsafe.Pointer(&rawPtr)))
	byteAccess.release()
	if uint32(rBuf) != hrOK || rawPtr == 0 {
		return OCRResult{}, fmt.Errorf("IBufferByteAccess::Buffer: 0x%08X", uint32(rBuf))
	}

	// Copy RGBA -> BGRA8 into WinRT buffer
	dst := unsafe.Slice((*byte)(*(*unsafe.Pointer)(unsafe.Pointer(&rawPtr))), byteLen)
	pix := prep.Pix
	for i := 0; i < int(byteLen); i += 4 {
		dst[i+0] = pix[i+2]
		dst[i+1] = pix[i+1]
		dst[i+2] = pix[i+0]
		dst[i+3] = 255
	}

	sbStatics, err := getActivationFactory("Windows.Graphics.Imaging.SoftwareBitmap", &iidISoftwareBitmapStatics)
	if err != nil {
		return OCRResult{}, err
	}
	defer sbStatics.release()

	// ISoftwareBitmapStatics::CreateCopyWithAlphaFromBuffer is slot 10
	var sb *comObj
	rSB, _, _ := syscall.SyscallN(
		sbStatics.vtblSlot(10),
		uintptr(unsafe.Pointer(sbStatics)),
		uintptr(unsafe.Pointer(ibuf)),
		bitmapPixelFormatBgra8,
		uintptr(w),
		uintptr(h),
		bitmapAlphaModeIgnore,
		uintptr(unsafe.Pointer(&sb)),
	)
	if uint32(rSB) != hrOK || sb == nil {
		return OCRResult{}, fmt.Errorf("SoftwareBitmap::CreateCopyWithAlphaFromBuffer: 0x%08X", uint32(rSB))
	}
	defer func() {
		sb.closeClosable()
		sb.release()
	}()

	// IOcrEngine::RecognizeAsync is slot 6
	var asyncOp *comObj
	rAsync, _, _ := syscall.SyscallN(engine.vtblSlot(6), uintptr(unsafe.Pointer(engine)), uintptr(unsafe.Pointer(sb)), uintptr(unsafe.Pointer(&asyncOp)))
	if uint32(rAsync) != hrOK || asyncOp == nil {
		return OCRResult{}, fmt.Errorf("IOcrEngine::RecognizeAsync: 0x%08X", uint32(rAsync))
	}
	defer asyncOp.release()

	asyncInfo, hrAI := asyncOp.queryInterface(&iidIAsyncInfo)
	if hrAI != hrOK || asyncInfo == nil {
		return OCRResult{}, fmt.Errorf("QI IAsyncInfo: 0x%08X", hrAI)
	}
	defer asyncInfo.release()

	deadline := time.Now().Add(15 * time.Second)
	for {
		var status uint32
		// IAsyncInfo::get_Status is slot 7
		syscall.SyscallN(asyncInfo.vtblSlot(7), uintptr(unsafe.Pointer(asyncInfo)), uintptr(unsafe.Pointer(&status)))
		if status == asyncStatusCompleted {
			break
		}
		if status != asyncStatusStarted {
			return OCRResult{}, fmt.Errorf("OCR async failed (status=%d)", status)
		}
		if time.Now().After(deadline) {
			return OCRResult{}, errors.New("OCR recognition timed out")
		}
		time.Sleep(5 * time.Millisecond)
	}

	// IAsyncOperation<OcrResult>::GetResults is slot 8
	var ocrRes *comObj
	rGet, _, _ := syscall.SyscallN(asyncOp.vtblSlot(8), uintptr(unsafe.Pointer(asyncOp)), uintptr(unsafe.Pointer(&ocrRes)))
	if uint32(rGet) != hrOK || ocrRes == nil {
		return OCRResult{}, fmt.Errorf("OcrResult GetResults: 0x%08X", uint32(rGet))
	}
	defer ocrRes.release()

	// IOcrResult: slot 6 = get_Lines (IVectorView<OcrLine>), slot 8 = get_Text
	var linesVec *comObj
	rLines, _, _ := syscall.SyscallN(ocrRes.vtblSlot(6), uintptr(unsafe.Pointer(ocrRes)), uintptr(unsafe.Pointer(&linesVec)))
	if uint32(rLines) != hrOK || linesVec == nil {
		return OCRResult{}, nil
	}
	defer linesVec.release()

	var lineCount uint32
	// IVectorView: slot 6 = GetAt, slot 7 = get_Size
	syscall.SyscallN(linesVec.vtblSlot(7), uintptr(unsafe.Pointer(linesVec)), uintptr(unsafe.Pointer(&lineCount)))

	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	out := OCRResult{
		Lines: make([]string, 0, lineCount),
	}

	for li := uint32(0); li < lineCount; li++ {
		var lineObj *comObj
		if rAt, _, _ := syscall.SyscallN(linesVec.vtblSlot(6), uintptr(unsafe.Pointer(linesVec)), uintptr(li), uintptr(unsafe.Pointer(&lineObj))); uint32(rAt) != hrOK || lineObj == nil {
			continue
		}
		// IOcrLine: slot 6 = get_Words, slot 7 = get_Text
		var lineHS uintptr
		if rTxt, _, _ := syscall.SyscallN(lineObj.vtblSlot(7), uintptr(unsafe.Pointer(lineObj)), uintptr(unsafe.Pointer(&lineHS))); uint32(rTxt) == hrOK && lineHS != 0 {
			cleaned := CleanOCRLine(hstringToGo(lineHS))
			deleteHString(lineHS)
			if cleaned != "" {
				out.Lines = append(out.Lines, cleaned)
			}
		}

		var wordsVec *comObj
		if rWV, _, _ := syscall.SyscallN(lineObj.vtblSlot(6), uintptr(unsafe.Pointer(lineObj)), uintptr(unsafe.Pointer(&wordsVec))); uint32(rWV) == hrOK && wordsVec != nil {
			var wordCount uint32
			syscall.SyscallN(wordsVec.vtblSlot(7), uintptr(unsafe.Pointer(wordsVec)), uintptr(unsafe.Pointer(&wordCount)))
			for wi := uint32(0); wi < wordCount; wi++ {
				var wordObj *comObj
				if rW, _, _ := syscall.SyscallN(wordsVec.vtblSlot(6), uintptr(unsafe.Pointer(wordsVec)), uintptr(wi), uintptr(unsafe.Pointer(&wordObj))); uint32(rW) != hrOK || wordObj == nil {
					continue
				}
				// IOcrWord: slot 6 = get_BoundingRect, slot 7 = get_Text
				var br winrtRectF
				var wHS uintptr
				syscall.SyscallN(wordObj.vtblSlot(6), uintptr(unsafe.Pointer(wordObj)), uintptr(unsafe.Pointer(&br)))
				syscall.SyscallN(wordObj.vtblSlot(7), uintptr(unsafe.Pointer(wordObj)), uintptr(unsafe.Pointer(&wHS)))
				txt := strings.TrimSpace(hstringToGo(wHS))
				deleteHString(wHS)
				wordObj.release()

				if txt == "" {
					continue
				}
				x0 := ClampInt(int(math.Floor((float64(br.X)-float64(pad))/scale)), 0, sw)
				y0 := ClampInt(int(math.Floor((float64(br.Y)-float64(pad))/scale)), 0, sh)
				x1 := ClampInt(int(math.Ceil((float64(br.X+br.W)-float64(pad))/scale)), 0, sw)
				y1 := ClampInt(int(math.Ceil((float64(br.Y+br.H)-float64(pad))/scale)), 0, sh)
				if x1 > x0 && y1 > y0 {
					out.Words = append(out.Words, OCRWord{
						Text: txt,
						Rect: image.Rect(x0, y0, x1, y1),
						Line: int(li),
					})
				}
			}
			wordsVec.release()
		}
		lineObj.release()
	}

	out.Text = strings.Join(out.Lines, "\n")
	return out, nil
}

func createPreferredOCREngine(ocrStatics *comObj) *comObj {
	var langs *comObj
	if r, _, _ := syscall.SyscallN(ocrStatics.vtblSlot(7), uintptr(unsafe.Pointer(ocrStatics)), uintptr(unsafe.Pointer(&langs))); uint32(r) != hrOK || langs == nil {
		return nil
	}
	defer langs.release()

	var count uint32
	syscall.SyscallN(langs.vtblSlot(7), uintptr(unsafe.Pointer(langs)), uintptr(unsafe.Pointer(&count)))
	bestIdx := int32(-1)
	bestPrio := -1
	for i := uint32(0); i < count; i++ {
		var lang *comObj
		if rAt, _, _ := syscall.SyscallN(langs.vtblSlot(6), uintptr(unsafe.Pointer(langs)), uintptr(i), uintptr(unsafe.Pointer(&lang))); uint32(rAt) != hrOK || lang == nil {
			continue
		}
		var hs uintptr
		tag := ""
		if rTag, _, _ := syscall.SyscallN(lang.vtblSlot(6), uintptr(unsafe.Pointer(lang)), uintptr(unsafe.Pointer(&hs))); uint32(rTag) == hrOK && hs != 0 {
			tag = strings.ToLower(hstringToGo(hs))
			deleteHString(hs)
		}
		lang.release()

		prio := 1
		switch {
		case strings.HasPrefix(tag, "zh-hans") || tag == "zh-cn":
			prio = 100
		case strings.HasPrefix(tag, "zh-hant") || tag == "zh-tw" || tag == "zh-hk":
			prio = 80
		case strings.HasPrefix(tag, "zh"):
			prio = 70
		case strings.HasPrefix(tag, "en"):
			prio = 40
		}
		if prio > bestPrio {
			bestPrio = prio
			bestIdx = int32(i)
		}
	}
	if bestIdx >= 0 {
		var lang *comObj
		if rAt, _, _ := syscall.SyscallN(langs.vtblSlot(6), uintptr(unsafe.Pointer(langs)), uintptr(bestIdx), uintptr(unsafe.Pointer(&lang))); uint32(rAt) == hrOK && lang != nil {
			var engine *comObj
			rCreate, _, _ := syscall.SyscallN(ocrStatics.vtblSlot(9), uintptr(unsafe.Pointer(ocrStatics)), uintptr(unsafe.Pointer(lang)), uintptr(unsafe.Pointer(&engine)))
			lang.release()
			if uint32(rCreate) == hrOK && engine != nil {
				return engine
			}
		}
	}
	return nil
}

func prepareOCRImage(src *image.RGBA, maxDim int) (*image.RGBA, float64, int) {
	if maxDim < 256 {
		maxDim = 4096
	}
	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	const pad = 24
	bgR, bgG, bgB := sampleEdgeColor(src)
	darkBg := (0.2126*float64(bgR) + 0.7152*float64(bgG) + 0.0722*float64(bgB)) < 115.0

	scale := 2.0
	if sw < 160 || sh < 64 {
		scale = 2.5
	}
	maxContent := float64(maxDim - pad*2)
	if float64(sw)*scale > maxContent {
		scale = maxContent / float64(sw)
	}
	if float64(sh)*scale > maxContent {
		if s := maxContent / float64(sh); s < scale {
			scale = s
		}
	}
	if scale <= 0 {
		scale = 1.0
	}

	cw := max(1, int(float64(sw)*scale+0.5))
	ch := max(1, int(float64(sh)*scale+0.5))
	dw := cw + pad*2
	dh := ch + pad*2
	dst := image.NewRGBA(image.Rect(0, 0, dw, dh))

	padR, padG, padB := bgR, bgG, bgB
	if darkBg {
		padR, padG, padB = 255-padR, 255-padG, 255-padB
	}
	for i := 0; i < len(dst.Pix); i += 4 {
		dst.Pix[i+0] = padR
		dst.Pix[i+1] = padG
		dst.Pix[i+2] = padB
		dst.Pix[i+3] = 255
	}

	invScale := 1.0 / scale
	for y := 0; y < ch; y++ {
		sy := (float64(y)+0.5)*invScale - 0.5
		y0 := ClampInt(int(sy), 0, sh-1)
		y1 := ClampInt(y0+1, 0, sh-1)
		fy := math.Max(0, sy-float64(y0))
		dRow := (y + pad) * dst.Stride
		sRow0 := y0 * src.Stride
		sRow1 := y1 * src.Stride
		for x := 0; x < cw; x++ {
			sx := (float64(x)+0.5)*invScale - 0.5
			x0 := ClampInt(int(sx), 0, sw-1)
			x1 := ClampInt(x0+1, 0, sw-1)
			fx := math.Max(0, sx-float64(x0))
			o00 := sRow0 + x0*4
			o10 := sRow0 + x1*4
			o01 := sRow1 + x0*4
			o11 := sRow1 + x1*4
			do := dRow + (x+pad)*4
			for c := 0; c < 3; c++ {
				top := float64(src.Pix[o00+c])*(1-fx) + float64(src.Pix[o10+c])*fx
				bot := float64(src.Pix[o01+c])*(1-fx) + float64(src.Pix[o11+c])*fx
				v := uint8(ClampInt(int(top*(1-fy)+bot*fy+0.5), 0, 255))
				if darkBg {
					v = 255 - v
				}
				dst.Pix[do+c] = v
			}
			dst.Pix[do+3] = 255
		}
	}
	return dst, scale, pad
}

func sampleEdgeColor(src *image.RGBA) (r, g, b uint8) {
	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	if sw <= 0 || sh <= 0 {
		return 255, 255, 255
	}
	var sr, sg, sb, n int
	stepX := max(1, sw/24)
	stepY := max(1, sh/24)
	add := func(x, y int) {
		o := y*src.Stride + x*4
		sr += int(src.Pix[o])
		sg += int(src.Pix[o+1])
		sb += int(src.Pix[o+2])
		n++
	}
	for x := 0; x < sw; x += stepX {
		add(x, 0)
		add(x, sh-1)
	}
	for y := 0; y < sh; y += stepY {
		add(0, y)
		add(sw-1, y)
	}
	if n == 0 {
		return 255, 255, 255
	}
	return uint8(sr / n), uint8(sg / n), uint8(sb / n)
}

// CleanOCRLine removes spurious spaces WinRT OCR inserts between CJK glyphs.
func CleanOCRLine(s string) string {
	s = strings.TrimSpace(s)
	if s == "" {
		return ""
	}
	runes := []rune(s)
	out := make([]rune, 0, len(runes))
	for i := 0; i < len(runes); i++ {
		r := runes[i]
		if r == ' ' && len(out) > 0 && i+1 < len(runes) {
			if isCJKOrPunct(out[len(out)-1]) && isCJKOrPunct(runes[i+1]) {
				continue
			}
		}
		out = append(out, r)
	}
	return string(out)
}

func isCJKOrPunct(r rune) bool {
	return unicode.In(r, unicode.Han, unicode.Hiragana, unicode.Katakana) ||
		(r >= 0x3000 && r <= 0x303F) ||
		(r >= 0xFF00 && r <= 0xFFEF)
}
