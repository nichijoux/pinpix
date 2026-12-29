//go:build windows

package winapi

import (
	"fmt"
	"image"
	"runtime"
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	mfplatDLL      = windows.NewLazySystemDLL("mfplat.dll")
	mfreadwriteDLL = windows.NewLazySystemDLL("mfreadwrite.dll")
	ole32DLL       = windows.NewLazySystemDLL("ole32.dll")

	procCoInitializeEx            = ole32DLL.NewProc("CoInitializeEx")
	procCoUninitialize            = ole32DLL.NewProc("CoUninitialize")
	procMFStartup                 = mfplatDLL.NewProc("MFStartup")
	procMFShutdown                = mfplatDLL.NewProc("MFShutdown")
	procMFCreateMediaType         = mfplatDLL.NewProc("MFCreateMediaType")
	procMFCreateSample            = mfplatDLL.NewProc("MFCreateSample")
	procMFCreateMemoryBuffer      = mfplatDLL.NewProc("MFCreateMemoryBuffer")
	procMFCreateSinkWriterFromURL = mfreadwriteDLL.NewProc("MFCreateSinkWriterFromURL")
)

const (
	mfVersion           = 0x00020070 // MF_VERSION for Windows 7+
	coinitMultithreaded = 0x0

	// IMFAttributes vtable slots (after IUnknown 0..2)
	vtAttrSetUINT32 = 21
	vtAttrSetUINT64 = 22
	vtAttrSetGUID   = 24

	// IMFSinkWriter vtable slots
	vtSWAddStream    = 3
	vtSWSetInputType = 4
	vtSWBeginWriting = 5
	vtSWWriteSample  = 6
	vtSWFinalize     = 11

	// IMFSample vtable slots (inherits IMFAttributes 0..32)
	vtSampleSetSampleTime     = 36
	vtSampleSetSampleDuration = 38
	vtSampleAddBuffer         = 42

	// IMFMediaBuffer vtable slots
	vtBufLock             = 3
	vtBufUnlock           = 4
	vtBufSetCurrentLength = 6
)

var (
	mfMTMajorType        = windows.GUID{Data1: 0x48eba18e, Data2: 0xf8c9, Data3: 0x4687, Data4: [8]byte{0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f}}
	mfMTSubtype          = windows.GUID{Data1: 0xf7e34c9a, Data2: 0x42e8, Data3: 0x4714, Data4: [8]byte{0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5}}
	mfMTAvgBitrate       = windows.GUID{Data1: 0x20332624, Data2: 0xfb0d, Data3: 0x4d9e, Data4: [8]byte{0xbd, 0x0d, 0xcb, 0xf6, 0x78, 0x6c, 0x10, 0x2e}}
	mfMTInterlaceMode    = windows.GUID{Data1: 0xe2724bb8, Data2: 0xe676, Data3: 0x4806, Data4: [8]byte{0xb4, 0xb2, 0xa8, 0xd6, 0xef, 0xb4, 0x4c, 0xcd}}
	mfMTFrameSize        = windows.GUID{Data1: 0x1652c33d, Data2: 0xd6b2, Data3: 0x4012, Data4: [8]byte{0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d}}
	mfMTFrameRate        = windows.GUID{Data1: 0xc459a2e8, Data2: 0x3d2c, Data3: 0x4e44, Data4: [8]byte{0xb1, 0x32, 0xfe, 0xe5, 0x15, 0x6c, 0x7b, 0xb0}}
	mfMTPixelAspectRatio = windows.GUID{Data1: 0xc6376a1e, Data2: 0x8d0a, Data3: 0x4027, Data4: [8]byte{0xbe, 0x45, 0x6d, 0x9a, 0x0a, 0xd3, 0x9b, 0xb6}}

	mfMediaTypeVideo   = windows.GUID{Data1: 0x73646976, Data2: 0x0000, Data3: 0x0010, Data4: [8]byte{0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}}
	mfVideoFormatH264  = windows.GUID{Data1: 0x34363248, Data2: 0x0000, Data3: 0x0010, Data4: [8]byte{0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}}
	mfVideoFormatRGB32 = windows.GUID{Data1: 0x00000016, Data2: 0x0000, Data3: 0x0010, Data4: [8]byte{0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}}
)

func packUint64(hi, lo uint32) uint64 {
	return (uint64(hi) << 32) | uint64(lo)
}

func mfSetGUID(obj *comObj, key *windows.GUID, val *windows.GUID) error {
	r, _, _ := syscall.SyscallN(obj.vtblSlot(vtAttrSetGUID), uintptr(unsafe.Pointer(obj)), uintptr(unsafe.Pointer(key)), uintptr(unsafe.Pointer(val)))
	if int32(uint32(r)) < 0 {
		return fmt.Errorf("SetGUID: 0x%08X", uint32(r))
	}
	return nil
}

func mfSetUINT32(obj *comObj, key *windows.GUID, val uint32) error {
	r, _, _ := syscall.SyscallN(obj.vtblSlot(vtAttrSetUINT32), uintptr(unsafe.Pointer(obj)), uintptr(unsafe.Pointer(key)), uintptr(val))
	if int32(uint32(r)) < 0 {
		return fmt.Errorf("SetUINT32: 0x%08X", uint32(r))
	}
	return nil
}

func mfSetUINT64(obj *comObj, key *windows.GUID, val uint64) error {
	r, _, _ := syscall.SyscallN(obj.vtblSlot(vtAttrSetUINT64), uintptr(unsafe.Pointer(obj)), uintptr(unsafe.Pointer(key)), uintptr(val))
	if int32(uint32(r)) < 0 {
		return fmt.Errorf("SetUINT64: 0x%08X", uint32(r))
	}
	return nil
}

// EncodeMP4H264 encodes a slice of RGBA frames into a native hardware-accelerated
// H.264 MP4 file using Windows Media Foundation (zero external ffmpeg required).
func EncodeMP4H264(outPath string, frames []*image.RGBA, fps int) error {
	return EncodeMP4Frames(outPath, len(frames), fps, func(i int) (*image.RGBA, error) {
		return frames[i], nil
	})
}

// EncodeMP4Frames reads one frame at a time. The source may reuse its image
// as soon as the next frame is requested.
func EncodeMP4Frames(outPath string, count, fps int, read func(int) (*image.RGBA, error)) error {
	if count <= 0 {
		return fmt.Errorf("winapi: no frames to encode")
	}
	if fps <= 0 {
		fps = 15
	}
	first, err := read(0)
	if err != nil {
		return err
	}
	if first == nil {
		return fmt.Errorf("winapi: empty first frame")
	}
	srcW := first.Bounds().Dx()
	srcH := first.Bounds().Dy()
	// H.264 requires even dimensions.
	w := srcW &^ 1
	h := srcH &^ 1
	if w < 16 || h < 16 {
		return fmt.Errorf("winapi: frame too small (%dx%d) for H.264", srcW, srcH)
	}

	var encErr error
	done := make(chan struct{})
	go func() {
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		defer close(done)
		encErr = encodeMP4OnThread(outPath, first, count, read, w, h, fps)
	}()
	<-done
	return encErr
}

func encodeMP4OnThread(outPath string, first *image.RGBA, count int, read func(int) (*image.RGBA, error), w, h, fps int) error {
	rCo, _, _ := procCoInitializeEx.Call(0, coinitMultithreaded)
	if uint32(rCo) == hrOK || uint32(rCo) == hrFalse {
		defer procCoUninitialize.Call()
	}

	if r, _, _ := procMFStartup.Call(mfVersion, 0); int32(uint32(r)) < 0 {
		return fmt.Errorf("MFStartup failed: 0x%08X", uint32(r))
	}
	defer procMFShutdown.Call()

	u16Path, err := windows.UTF16PtrFromString(outPath)
	if err != nil {
		return err
	}

	var writer *comObj
	rSW, _, _ := procMFCreateSinkWriterFromURL.Call(uintptr(unsafe.Pointer(u16Path)), 0, 0, uintptr(unsafe.Pointer(&writer)))
	if int32(uint32(rSW)) < 0 || writer == nil {
		return fmt.Errorf("MFCreateSinkWriterFromURL failed: 0x%08X", uint32(rSW))
	}
	defer writer.release()

	// Configure H.264 output media type
	var outType *comObj
	if r, _, _ := procMFCreateMediaType.Call(uintptr(unsafe.Pointer(&outType))); int32(uint32(r)) < 0 || outType == nil {
		return fmt.Errorf("MFCreateMediaType(out): 0x%08X", uint32(r))
	}
	defer outType.release()

	bitrate := uint32(max(1500000, w*h*fps/3))
	_ = mfSetGUID(outType, &mfMTMajorType, &mfMediaTypeVideo)
	_ = mfSetGUID(outType, &mfMTSubtype, &mfVideoFormatH264)
	_ = mfSetUINT32(outType, &mfMTAvgBitrate, bitrate)
	_ = mfSetUINT32(outType, &mfMTInterlaceMode, 2) // MFVideoInterlace_Progressive
	_ = mfSetUINT64(outType, &mfMTFrameSize, packUint64(uint32(w), uint32(h)))
	_ = mfSetUINT64(outType, &mfMTFrameRate, packUint64(uint32(fps), 1))
	_ = mfSetUINT64(outType, &mfMTPixelAspectRatio, packUint64(1, 1))

	var streamIdx uint32
	rAdd, _, _ := syscall.SyscallN(writer.vtblSlot(vtSWAddStream), uintptr(unsafe.Pointer(writer)), uintptr(unsafe.Pointer(outType)), uintptr(unsafe.Pointer(&streamIdx)))
	if int32(uint32(rAdd)) < 0 {
		return fmt.Errorf("IMFSinkWriter::AddStream: 0x%08X", uint32(rAdd))
	}

	// Configure RGB32 input media type (bottom-up BGRA as expected by MF RGB32)
	var inType *comObj
	if r, _, _ := procMFCreateMediaType.Call(uintptr(unsafe.Pointer(&inType))); int32(uint32(r)) < 0 || inType == nil {
		return fmt.Errorf("MFCreateMediaType(in): 0x%08X", uint32(r))
	}
	defer inType.release()

	_ = mfSetGUID(inType, &mfMTMajorType, &mfMediaTypeVideo)
	_ = mfSetGUID(inType, &mfMTSubtype, &mfVideoFormatRGB32)
	_ = mfSetUINT32(inType, &mfMTInterlaceMode, 2)
	_ = mfSetUINT64(inType, &mfMTFrameSize, packUint64(uint32(w), uint32(h)))
	_ = mfSetUINT64(inType, &mfMTFrameRate, packUint64(uint32(fps), 1))
	_ = mfSetUINT64(inType, &mfMTPixelAspectRatio, packUint64(1, 1))

	rSetIn, _, _ := syscall.SyscallN(writer.vtblSlot(vtSWSetInputType), uintptr(unsafe.Pointer(writer)), uintptr(streamIdx), uintptr(unsafe.Pointer(inType)), 0)
	if int32(uint32(rSetIn)) < 0 {
		return fmt.Errorf("IMFSinkWriter::SetInputMediaType: 0x%08X", uint32(rSetIn))
	}

	rBegin, _, _ := syscall.SyscallN(writer.vtblSlot(vtSWBeginWriting), uintptr(unsafe.Pointer(writer)))
	if int32(uint32(rBegin)) < 0 {
		return fmt.Errorf("IMFSinkWriter::BeginWriting: 0x%08X", uint32(rBegin))
	}

	frameDur := int64(10_000_000) / int64(fps) // 100-nanosecond units
	byteLen := uint32(w * h * 4)

	for i := range count {
		img := first
		if i != 0 {
			img, err = read(i)
			if err != nil {
				return err
			}
		}
		if img == nil || img.Rect.Dx() < w || img.Rect.Dy() < h {
			return fmt.Errorf("winapi: invalid video frame %d", i)
		}
		var buf *comObj
		if r, _, _ := procMFCreateMemoryBuffer.Call(uintptr(byteLen), uintptr(unsafe.Pointer(&buf))); int32(uint32(r)) < 0 || buf == nil {
			return fmt.Errorf("MFCreateMemoryBuffer: 0x%08X", uint32(r))
		}
		var rawPtr uintptr
		rLock, _, _ := syscall.SyscallN(buf.vtblSlot(vtBufLock), uintptr(unsafe.Pointer(buf)), uintptr(unsafe.Pointer(&rawPtr)), 0, 0)
		if int32(uint32(rLock)) < 0 || rawPtr == 0 {
			buf.release()
			return fmt.Errorf("IMFMediaBuffer::Lock: 0x%08X", uint32(rLock))
		}
		dst := unsafe.Slice((*byte)(*(*unsafe.Pointer)(unsafe.Pointer(&rawPtr))), byteLen)
		// MF RGB32 expects bottom-up BGRA scanlines.
		for y := 0; y < h; y++ {
			srcY := (h - 1 - y)
			sRow := srcY * img.Stride
			dRow := y * w * 4
			for x := 0; x < w; x++ {
				so := sRow + x*4
				do := dRow + x*4
				dst[do+0] = img.Pix[so+2]
				dst[do+1] = img.Pix[so+1]
				dst[do+2] = img.Pix[so+0]
				dst[do+3] = 255
			}
		}
		syscall.SyscallN(buf.vtblSlot(vtBufUnlock), uintptr(unsafe.Pointer(buf)))
		syscall.SyscallN(buf.vtblSlot(vtBufSetCurrentLength), uintptr(unsafe.Pointer(buf)), uintptr(byteLen))

		var sample *comObj
		if r, _, _ := procMFCreateSample.Call(uintptr(unsafe.Pointer(&sample))); int32(uint32(r)) < 0 || sample == nil {
			buf.release()
			return fmt.Errorf("MFCreateSample: 0x%08X", uint32(r))
		}
		syscall.SyscallN(sample.vtblSlot(vtSampleAddBuffer), uintptr(unsafe.Pointer(sample)), uintptr(unsafe.Pointer(buf)))
		syscall.SyscallN(sample.vtblSlot(vtSampleSetSampleTime), uintptr(unsafe.Pointer(sample)), uintptr(int64(i)*frameDur))
		syscall.SyscallN(sample.vtblSlot(vtSampleSetSampleDuration), uintptr(unsafe.Pointer(sample)), uintptr(frameDur))

		rWr, _, _ := syscall.SyscallN(writer.vtblSlot(vtSWWriteSample), uintptr(unsafe.Pointer(writer)), uintptr(streamIdx), uintptr(unsafe.Pointer(sample)))
		sample.release()
		buf.release()
		if int32(uint32(rWr)) < 0 {
			return fmt.Errorf("IMFSinkWriter::WriteSample: 0x%08X", uint32(rWr))
		}
	}

	rFin, _, _ := syscall.SyscallN(writer.vtblSlot(vtSWFinalize), uintptr(unsafe.Pointer(writer)))
	if int32(uint32(rFin)) < 0 {
		return fmt.Errorf("IMFSinkWriter::Finalize: 0x%08X", uint32(rFin))
	}
	return nil
}
