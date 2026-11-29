//go:build windows

package winapi

import (
	"image"
	"slices"
	"syscall"
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	procCoCreateInstance = ole32DLL.NewProc("CoCreateInstance")
	clsidCUIAutomation8  = windows.GUID{Data1: 0xe22ad333, Data2: 0xb25f, Data3: 0x460c, Data4: [8]byte{0x83, 0xd0, 0x05, 0x81, 0x10, 0x73, 0x95, 0xc9}}
	iidIUIAutomation2    = windows.GUID{Data1: 0x34723aff, Data2: 0x0c9d, Data3: 0x49d0, Data4: [8]byte{0x98, 0x96, 0x7a, 0xb5, 0x2d, 0xf8, 0xcd, 0x8a}}
	automationWorker     = make(chan struct{}, 1)
)

// COM slots and property IDs from UIAutomationClient.h.
const (
	uiaElementFromHandle     = 6
	uiaControlViewCondition  = 18
	uiaCreateCacheRequest    = 20
	uiaPutConnectionTimeout  = 61
	uiaPutTransactionTimeout = 63
	uiaAddProperty           = 3
	uiaFindAllBuildCache     = 8
	uiaCachedControlType     = 53
	uiaCachedHandle          = 68
	uiaCachedIsOffscreen     = 70
	uiaCachedBounds          = 75
	uiaArrayLength           = 3
	uiaArrayElement          = 4
	uiaTreeScopeChildren     = 2
	uiaPropertyBounds        = 30001
	uiaPropertyControlType   = 30003
	uiaPropertyHandle        = 30020
	uiaPropertyIsOffscreen   = 30022
	automationSnapshotBudget = 65 * time.Millisecond
)

type automationTarget struct {
	handle uintptr
	bounds image.Rectangle
}

// snapshotAutomation is best effort. Provider calls can cross processes and
// stall, so the overlay only waits for the frozen results within its budget.
func snapshotAutomation(roots []WindowInfo, cursor image.Point) {
	var targets []automationTarget
	hovered := -1
	for i, w := range roots {
		if !snapPaneSize(w.Bounds) {
			continue
		}
		covered := false
		for _, front := range roots[:i] {
			if front.region == nil && w.Bounds.In(front.Bounds) {
				covered = true
				break
			}
		}
		if covered {
			continue
		}
		target := automationTarget{w.Handle, w.Bounds}
		if hovered < 0 && w.contains(cursor) {
			hovered = len(targets)
		}
		targets = append(targets, target)
	}
	if len(targets) == 0 {
		return
	}
	if hovered > 0 {
		target := targets[hovered]
		copy(targets[1:hovered+1], targets[:hovered])
		targets[0] = target
	}
	select {
	case automationWorker <- struct{}{}:
	default:
		return
	}
	deadline := time.Now().Add(automationSnapshotBudget)
	results := make(chan map[uintptr][]image.Rectangle, len(targets))
	go func() {
		defer func() { <-automationWorker }()
		defer close(results)
		collectAutomation(targets, deadline, results)
	}()
	timer := time.NewTimer(time.Until(deadline))
	defer timer.Stop()
	for {
		select {
		case panes, ok := <-results:
			if !ok {
				return
			}
			attachAutomation(roots, panes)
		case <-timer.C:
			return
		}
	}
}

func attachAutomation(windows []WindowInfo, panes map[uintptr][]image.Rectangle) {
	for i := range windows {
		w := &windows[i]
		for _, pane := range panes[w.Handle] {
			if r := pane.Intersect(w.Bounds); r != w.Bounds && snapPaneSize(r) && !slices.Contains(w.panes, r) {
				w.panes = append(w.panes, r)
			}
		}
		attachAutomation(w.Children, panes)
	}
}

//go:uintptrescapes
func automationCall(o *comObj, slot int, args ...uintptr) bool {
	params := append([]uintptr{uintptr(unsafe.Pointer(o))}, args...)
	hr, _, _ := syscall.SyscallN(o.vtblSlot(slot), params...)
	return int32(hr) >= 0
}

func collectAutomation(targets []automationTarget, deadline time.Time, results chan<- map[uintptr][]image.Rectangle) {
	defer physicalPixels()()
	if hr, _, _ := procCoInitializeEx.Call(0, 0); int32(hr) < 0 { // multithreaded apartment
		return
	}
	defer procCoUninitialize.Call()
	var uia *comObj
	hr, _, _ := procCoCreateInstance.Call(
		uintptr(unsafe.Pointer(&clsidCUIAutomation8)), 0, 1, // CLSCTX_INPROC_SERVER
		uintptr(unsafe.Pointer(&iidIUIAutomation2)), uintptr(unsafe.Pointer(&uia)),
	)
	if int32(hr) < 0 || uia == nil {
		return
	}
	defer uia.release()
	automationCall(uia, uiaPutConnectionTimeout, 40)
	automationCall(uia, uiaPutTransactionTimeout, 40)
	var condition, cache *comObj
	if !automationCall(uia, uiaControlViewCondition, uintptr(unsafe.Pointer(&condition))) || condition == nil {
		return
	}
	defer condition.release()
	if !automationCall(uia, uiaCreateCacheRequest, uintptr(unsafe.Pointer(&cache))) || cache == nil {
		return
	}
	defer cache.release()
	for _, id := range []uintptr{uiaPropertyBounds, uiaPropertyControlType, uiaPropertyHandle, uiaPropertyIsOffscreen} {
		if !automationCall(cache, uiaAddProperty, id) {
			return
		}
	}
	for _, target := range targets {
		if !time.Now().Before(deadline) {
			break
		}
		var root *comObj
		if !automationCall(uia, uiaElementFromHandle, target.handle, uintptr(unsafe.Pointer(&root))) || root == nil {
			continue
		}
		panes := make(map[uintptr][]image.Rectangle)
		budget := 120
		readAutomationChildren(root, condition, cache, target, deadline, &budget, 0, panes)
		root.release()
		if len(panes) > 0 {
			results <- panes
		}
	}
}

func readAutomationChildren(root, condition, cache *comObj, owner automationTarget, deadline time.Time, budget *int, depth int, panes map[uintptr][]image.Rectangle) {
	if depth >= 8 || *budget <= 0 || !time.Now().Before(deadline) {
		return
	}
	var children *comObj
	if !automationCall(root, uiaFindAllBuildCache, uiaTreeScopeChildren, uintptr(unsafe.Pointer(condition)), uintptr(unsafe.Pointer(cache)), uintptr(unsafe.Pointer(&children))) || children == nil {
		return
	}
	defer children.release()
	var n int32
	if !automationCall(children, uiaArrayLength, uintptr(unsafe.Pointer(&n))) {
		return
	}
	for i := int32(0); i < n && *budget > 0 && time.Now().Before(deadline); i++ {
		*budget -= 1
		var elem *comObj
		if !automationCall(children, uiaArrayElement, uintptr(i), uintptr(unsafe.Pointer(&elem))) || elem == nil {
			continue
		}
		readAutomationElement(elem, condition, cache, owner, deadline, budget, depth, panes)
		elem.release()
	}
}

func readAutomationElement(elem, condition, cache *comObj, owner automationTarget, deadline time.Time, budget *int, depth int, panes map[uintptr][]image.Rectangle) {
	var offscreen int32
	if automationCall(elem, uiaCachedIsOffscreen, uintptr(unsafe.Pointer(&offscreen))) && offscreen != 0 {
		return
	}
	var r winRect
	var kind int32
	automationCall(elem, uiaCachedBounds, uintptr(unsafe.Pointer(&r)))
	automationCall(elem, uiaCachedControlType, uintptr(unsafe.Pointer(&kind)))
	var handle uintptr
	automationCall(elem, uiaCachedHandle, uintptr(unsafe.Pointer(&handle)))
	clip := owner.bounds
	if b := r.rectangle(); !b.Empty() {
		clip = b.Intersect(clip)
		if !snapPaneSize(clip) {
			return
		}
		if handle == 0 && automationPane(kind) {
			panes[owner.handle] = append(panes[owner.handle], clip)
		}
	}
	if handle != 0 {
		owner.handle = handle
	}
	owner.bounds = clip
	switch kind {
	case 50000, 50001, 50002, 50004, 50005, 50006, 50007, 50011, 50012, 50017, 50020, 50024, 50025, 50026, 50027, 50029:
		// Leaf controls and repeated items contribute no pane boundaries.
		return
	}
	readAutomationChildren(elem, condition, cache, owner, deadline, budget, depth+1, panes)
}

func automationPane(kind int32) bool {
	switch kind {
	case 50008, 50009, 50018, 50021, 50023, 50028, 50030, 50033, 50036: // list, menu, tab, toolbar, tree, grid, document, pane, table
		return true
	default:
		return false
	}
}
