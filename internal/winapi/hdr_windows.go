//go:build windows

package winapi

import (
	"fmt"
	"syscall"
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	dxgiDLL  = windows.NewLazySystemDLL("dxgi.dll")
	d3d11DLL = windows.NewLazySystemDLL("d3d11.dll")

	procGetDisplayConfigBufferSizes = user32.NewProc("GetDisplayConfigBufferSizes")
	procQueryDisplayConfig          = user32.NewProc("QueryDisplayConfig")
	procDisplayConfigGetDeviceInfo  = user32.NewProc("DisplayConfigGetDeviceInfo")
	procCreateDXGIFactory1          = dxgiDLL.NewProc("CreateDXGIFactory1")
	procD3D11CreateDevice           = d3d11DLL.NewProc("D3D11CreateDevice")
)

const (
	qdcOnlyActivePaths                = 2
	displayConfigDeviceInfoGetSource  = 1
	displayConfigDeviceInfoGetColor   = 9
	displayConfigDeviceInfoGetSDR     = 11
	dxgiFormatR16G16B16A16Float       = 10
	dxgiErrorWaitTimeout              = 0x887A0027
	d3dDriverTypeUnknown              = 0
	d3d11SDKVersion                   = 7
	d3d11UsageStaging                 = 3
	d3d11CPUAccessRead                = 0x20000
	d3d11MapRead                      = 1

	vtFactoryEnumAdapters1 = 12
	vtAdapterEnumOutputs   = 7
	vtOutputGetDesc        = 7
	vtOutput1DuplicateOut  = 22
	vtDuplAcquireNextFrame = 8
	vtDuplReleaseFrame     = 14
	vtDeviceCreateTex2D    = 5
	vtCtxMap               = 14
	vtCtxUnmap             = 15
	vtCtxCopyResource      = 47
	vtTex2DGetDesc         = 10
)

var (
	iidIDXGIFactory1    = windows.GUID{Data1: 0x770aae78, Data2: 0xf26f, Data3: 0x4dba, Data4: [8]byte{0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87}}
	iidIDXGIOutput1     = windows.GUID{Data1: 0x00cddea8, Data2: 0x939b, Data3: 0x4b83, Data4: [8]byte{0xa3, 0x40, 0xa6, 0x85, 0x22, 0x66, 0x66, 0xcc}}
	iidID3D11Texture2D  = windows.GUID{Data1: 0x6f15aaf2, Data2: 0xd208, Data3: 0x4e89, Data4: [8]byte{0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c}}
)

type luid struct {
	LowPart  uint32
	HighPart int32
}

type displayConfigDeviceInfoHeader struct {
	Type      uint32
	Size      uint32
	AdapterID luid
	ID        uint32
}

type displayConfigPathSourceInfo struct {
	AdapterID   luid
	ID          uint32
	ModeInfoIdx uint32
	StatusFlags uint32
}

type displayConfigRational struct {
	Numerator   uint32
	Denominator uint32
}

type displayConfigPathTargetInfo struct {
	AdapterID        luid
	ID               uint32
	ModeInfoIdx      uint32
	OutputTechnology uint32
	Rotation         uint32
	Scaling          uint32
	RefreshRate      displayConfigRational
	ScanLineOrdering uint32
	TargetAvailable  int32
	StatusFlags      uint32
}

type displayConfigPathInfo struct {
	SourceInfo displayConfigPathSourceInfo
	TargetInfo displayConfigPathTargetInfo
	Flags      uint32
}

type displayConfigModeInfo struct {
	InfoType  uint32
	ID        uint32
	AdapterID luid
	Pad       [48]byte
}

type displayConfigSourceDeviceName struct {
	Header            displayConfigDeviceInfoHeader
	ViewGdiDeviceName [32]uint16
}

type displayConfigGetAdvancedColorInfo struct {
	Header         displayConfigDeviceInfoHeader
	Value          uint32
	ColorEncoding  uint32
	BitsPerChannel uint32
}

type displayConfigSDRWhiteLevel struct {
	Header        displayConfigDeviceInfoHeader
	SDRWhiteLevel uint32
}

type dxgiOutputDesc struct {
	DeviceName         [32]uint16
	DesktopCoordinates winRect
	AttachedToDesktop  int32
	Rotation           uint32
	Monitor            uintptr
}

type dxgiOutDuplFrameInfo struct {
	LastPresentTime           int64
	LastMouseUpdateTime       int64
	AccumulatedFrames         uint32
	RectsCoalesced            int32
	ProtectedContentMaskedOut int32
	PointerPosition           [12]byte
	TotalMetadataBufferSize   uint32
	PointerShapeBufferSize    uint32
}

type d3d11Texture2DDesc struct {
	Width          uint32
	Height         uint32
	MipLevels      uint32
	ArraySize      uint32
	Format         uint32
	SampleCount    uint32
	SampleQuality  uint32
	Usage          uint32
	BindFlags      uint32
	CPUAccessFlags uint32
	MiscFlags      uint32
}

type d3d11MappedSubresource struct {
	Data       uintptr
	RowPitch   uint32
	DepthPitch uint32
}

// PopulateMonitorHDRInfo queries Windows DisplayConfig to detect HDR state and SDR white level.
func PopulateMonitorHDRInfo(mons []Monitor) {
	if len(mons) == 0 {
		return
	}
	var numPaths, numModes uint32
	r, _, _ := procGetDisplayConfigBufferSizes.Call(qdcOnlyActivePaths, uintptr(unsafe.Pointer(&numPaths)), uintptr(unsafe.Pointer(&numModes)))
	if r != 0 || numPaths == 0 {
		return
	}
	paths := make([]displayConfigPathInfo, numPaths)
	modes := make([]displayConfigModeInfo, numModes)
	r, _, _ = procQueryDisplayConfig.Call(
		qdcOnlyActivePaths,
		uintptr(unsafe.Pointer(&numPaths)),
		uintptr(unsafe.Pointer(&paths[0])),
		uintptr(unsafe.Pointer(&numModes)),
		uintptr(unsafe.Pointer(&modes[0])),
		0,
	)
	if r != 0 {
		return
	}
	for i := uint32(0); i < numPaths; i++ {
		p := paths[i]
		var srcName displayConfigSourceDeviceName
		srcName.Header = displayConfigDeviceInfoHeader{
			Type:      displayConfigDeviceInfoGetSource,
			Size:      uint32(unsafe.Sizeof(srcName)),
			AdapterID: p.SourceInfo.AdapterID,
			ID:        p.SourceInfo.ID,
		}
		if r2, _, _ := procDisplayConfigGetDeviceInfo.Call(uintptr(unsafe.Pointer(&srcName))); r2 != 0 {
			continue
		}
		devName := windows.UTF16ToString(srcName.ViewGdiDeviceName[:])

		var colorInfo displayConfigGetAdvancedColorInfo
		colorInfo.Header = displayConfigDeviceInfoHeader{
			Type:      displayConfigDeviceInfoGetColor,
			Size:      uint32(unsafe.Sizeof(colorInfo)),
			AdapterID: p.TargetInfo.AdapterID,
			ID:        p.TargetInfo.ID,
		}
		hdrOn := false
		if r3, _, _ := procDisplayConfigGetDeviceInfo.Call(uintptr(unsafe.Pointer(&colorInfo))); r3 == 0 {
			// Bit 1 (0x2) indicates advancedColorEnabled.
			hdrOn = (colorInfo.Value & 0x2) != 0
		}

		sdrNits := float32(80.0)
		if hdrOn {
			var sdr displayConfigSDRWhiteLevel
			sdr.Header = displayConfigDeviceInfoHeader{
				Type:      displayConfigDeviceInfoGetSDR,
				Size:      uint32(unsafe.Sizeof(sdr)),
				AdapterID: p.TargetInfo.AdapterID,
				ID:        p.TargetInfo.ID,
			}
			if r4, _, _ := procDisplayConfigGetDeviceInfo.Call(uintptr(unsafe.Pointer(&sdr))); r4 == 0 && sdr.SDRWhiteLevel > 0 {
				sdrNits = float32(sdr.SDRWhiteLevel) * 80.0 / 1000.0
			}
		}

		for idx := range mons {
			if mons[idx].DeviceName == devName {
				mons[idx].HDREnabled = hdrOn
				if hdrOn {
					mons[idx].SDRWhiteNits = effectiveSDRWhiteNits(sdrNits)
				}
			}
		}
	}
}

// CaptureMonitorHDRDXGI captures a raw scRGB FP16 frame from an HDR monitor via DXGI OutputDuplication.
func CaptureMonitorHDRDXGI(mon Monitor) (*HDRFrame, error) {
	var factory *comObj
	r, _, _ := procCreateDXGIFactory1.Call(uintptr(unsafe.Pointer(&iidIDXGIFactory1)), uintptr(unsafe.Pointer(&factory)))
	if int32(uint32(r)) < 0 || factory == nil {
		return nil, fmt.Errorf("winapi: CreateDXGIFactory1 failed: 0x%08X", uint32(r))
	}
	defer factory.release()

	for ai := uint32(0); ai < 8; ai++ {
		var adapter *comObj
		ra, _, _ := syscall.SyscallN(factory.vtblSlot(vtFactoryEnumAdapters1), uintptr(unsafe.Pointer(factory)), uintptr(ai), uintptr(unsafe.Pointer(&adapter)))
		if int32(uint32(ra)) < 0 || adapter == nil {
			break
		}
		frame, found, err := tryCaptureAdapterHDR(adapter, mon)
		adapter.release()
		if found {
			return frame, err
		}
	}
	return nil, fmt.Errorf("winapi: monitor %s not found in DXGI", mon.DeviceName)
}

func tryCaptureAdapterHDR(adapter *comObj, mon Monitor) (*HDRFrame, bool, error) {
	for oi := uint32(0); oi < 8; oi++ {
		var output *comObj
		ro, _, _ := syscall.SyscallN(adapter.vtblSlot(vtAdapterEnumOutputs), uintptr(unsafe.Pointer(adapter)), uintptr(oi), uintptr(unsafe.Pointer(&output)))
		if int32(uint32(ro)) < 0 || output == nil {
			break
		}
		var odesc dxgiOutputDesc
		syscall.SyscallN(output.vtblSlot(vtOutputGetDesc), uintptr(unsafe.Pointer(output)), uintptr(unsafe.Pointer(&odesc)))
		name := windows.UTF16ToString(odesc.DeviceName[:])
		if name != mon.DeviceName {
			output.release()
			continue
		}
		out1, hr := output.queryInterface(&iidIDXGIOutput1)
		output.release()
		if int32(hr) < 0 || out1 == nil {
			return nil, true, fmt.Errorf("winapi: QueryInterface(IDXGIOutput1) failed")
		}
		defer out1.release()

		var device, ctx *comObj
		rd, _, _ := procD3D11CreateDevice.Call(
			uintptr(unsafe.Pointer(adapter)),
			d3dDriverTypeUnknown,
			0, 0, 0, 0,
			d3d11SDKVersion,
			uintptr(unsafe.Pointer(&device)),
			0,
			uintptr(unsafe.Pointer(&ctx)),
		)
		if int32(uint32(rd)) < 0 || device == nil || ctx == nil {
			if device != nil {
				device.release()
			}
			if ctx != nil {
				ctx.release()
			}
			return nil, true, fmt.Errorf("winapi: D3D11CreateDevice failed: 0x%08X", uint32(rd))
		}
		defer device.release()
		defer ctx.release()

		var dupl *comObj
		rdup, _, _ := syscall.SyscallN(out1.vtblSlot(vtOutput1DuplicateOut), uintptr(unsafe.Pointer(out1)), uintptr(unsafe.Pointer(device)), uintptr(unsafe.Pointer(&dupl)))
		if int32(uint32(rdup)) < 0 || dupl == nil {
			return nil, true, fmt.Errorf("winapi: DuplicateOutput failed: 0x%08X", uint32(rdup))
		}
		defer dupl.release()

		var staging *comObj
		var desc d3d11Texture2DDesc
		have := false
		for attempt := 0; attempt < 3; attempt++ {
			var info dxgiOutDuplFrameInfo
			var res *comObj
			timeout := uintptr(80)
			if attempt > 0 {
				timeout = 25
			}
			ra, _, _ := syscall.SyscallN(dupl.vtblSlot(vtDuplAcquireNextFrame), uintptr(unsafe.Pointer(dupl)), timeout, uintptr(unsafe.Pointer(&info)), uintptr(unsafe.Pointer(&res)))
			if uint32(ra) == dxgiErrorWaitTimeout {
				if have {
					break
				}
				time.Sleep(10 * time.Millisecond)
				continue
			}
			if int32(uint32(ra)) < 0 || res == nil {
				break
			}
			srcTex, thr := res.queryInterface(&iidID3D11Texture2D)
			if int32(thr) >= 0 && srcTex != nil {
				syscall.SyscallN(srcTex.vtblSlot(vtTex2DGetDesc), uintptr(unsafe.Pointer(srcTex)), uintptr(unsafe.Pointer(&desc)))
				if staging == nil && desc.Width > 0 && desc.Height > 0 {
					sd := d3d11Texture2DDesc{
						Width:          desc.Width,
						Height:         desc.Height,
						MipLevels:      1,
						ArraySize:      1,
						Format:         desc.Format,
						SampleCount:    1,
						Usage:          d3d11UsageStaging,
						CPUAccessFlags: d3d11CPUAccessRead,
					}
					syscall.SyscallN(device.vtblSlot(vtDeviceCreateTex2D), uintptr(unsafe.Pointer(device)), uintptr(unsafe.Pointer(&sd)), 0, uintptr(unsafe.Pointer(&staging)))
				}
				if staging != nil {
					syscall.SyscallN(ctx.vtblSlot(vtCtxCopyResource), uintptr(unsafe.Pointer(ctx)), uintptr(unsafe.Pointer(staging)), uintptr(unsafe.Pointer(srcTex)))
					have = true
				}
				srcTex.release()
			}
			res.release()
			syscall.SyscallN(dupl.vtblSlot(vtDuplReleaseFrame), uintptr(unsafe.Pointer(dupl)))
			if info.LastPresentTime != 0 || info.AccumulatedFrames > 0 {
				break
			}
		}
		if !have || staging == nil {
			if staging != nil {
				staging.release()
			}
			return nil, true, fmt.Errorf("winapi: no DXGI frame acquired")
		}
		defer staging.release()

		if desc.Format != dxgiFormatR16G16B16A16Float {
			return nil, true, nil
		}

		var mapped d3d11MappedSubresource
		rm, _, _ := syscall.SyscallN(ctx.vtblSlot(vtCtxMap), uintptr(unsafe.Pointer(ctx)), uintptr(unsafe.Pointer(staging)), 0, d3d11MapRead, 0, uintptr(unsafe.Pointer(&mapped)))
		if int32(uint32(rm)) < 0 || mapped.Data == 0 {
			return nil, true, fmt.Errorf("winapi: Map failed")
		}
		defer syscall.SyscallN(ctx.vtblSlot(vtCtxUnmap), uintptr(unsafe.Pointer(ctx)), uintptr(unsafe.Pointer(staging)), 0)

		w, h := int(desc.Width), int(desc.Height)
		rowElems := w * 4
		out := make([]uint16, w*h*4)
		base := *(*unsafe.Pointer)(unsafe.Pointer(&mapped.Data))
		for y := 0; y < h; y++ {
			rowPtr := unsafe.Add(base, uintptr(y)*uintptr(mapped.RowPitch))
			copy(out[y*rowElems:(y+1)*rowElems], unsafe.Slice((*uint16)(rowPtr), rowElems))
		}
		return &HDRFrame{
			Width:        w,
			Height:       h,
			SDRWhiteNits: effectiveSDRWhiteNits(mon.SDRWhiteNits),
			Float16:      out,
		}, true, nil
	}
	return nil, false, nil
}
