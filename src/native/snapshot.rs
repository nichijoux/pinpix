//! A one-time native Z-order snapshot and a bounded, best-effort UIA pass.
use super::{capture, from_wide, window};
use crate::{
    geometry::{Pt, Rect, rect},
    snap::{Node, valid_pane},
};
use std::{
    collections::HashSet,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, StationsAndDesktops::*, Threading::*},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{BOOL, PWSTR},
};

fn siblings(parent: Option<HWND>) -> Vec<HWND> {
    unsafe extern "system" fn collect(h: HWND, p: LPARAM) -> BOOL {
        unsafe { (*(p.0 as *mut Vec<HWND>)).push(h) }
        true.into()
    }
    let mut list = Vec::new();
    if parent.is_none()
        && unsafe { EnumWindows(Some(collect), LPARAM(ptr::from_mut(&mut list) as isize)) }.is_ok()
    {
        return list;
    }
    list.clear();
    let mut seen = HashSet::new();
    let mut cursor = unsafe { GetTopWindow(parent) };
    while let Ok(h) = cursor {
        if h.is_invalid() || !seen.insert(h.0) || seen.len() > 4096 {
            break;
        }
        if parent.is_none() || unsafe { GetAncestor(h, GA_PARENT) } == parent.unwrap() {
            list.push(h)
        }
        cursor = unsafe { GetWindow(h, GW_HWNDNEXT) };
    }
    list
}
fn dwm<T: Default>(h: HWND, attr: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value: T = Default::default();
    unsafe {
        DwmGetWindowAttribute(
            h,
            attr,
            ptr::from_mut(&mut value).cast(),
            size_of::<T>() as u32,
        )
    }
    .ok()?;
    Some(value)
}
fn region(h: HWND, outer: Rect, bounds: Rect, rtl: bool) -> Option<Vec<Rect>> {
    struct Region(HRGN);
    impl Drop for Region {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }
    unsafe {
        let r = Region(CreateRectRgn(0, 0, 0, 0));
        if r.0.is_invalid() {
            return None;
        }
        match GetWindowRgn(h, r.0).0 {
            0 => return None,
            1 => return Some(vec![]),
            _ => (),
        }
        let bytes = GetRegionData(r.0, 0, None);
        if !(32..=65536).contains(&bytes) {
            return None;
        }
        let mut raw = vec![0i32; bytes.div_ceil(4) as usize];
        if GetRegionData(r.0, bytes, Some(raw.as_mut_ptr().cast())) != bytes {
            return None;
        }
        let count = raw[2] as usize;
        if count > (bytes as usize - 32) / 16 {
            return None;
        }
        Some(
            raw[8..]
                .as_chunks::<4>()
                .0
                .iter()
                .take(count)
                .map(|v| {
                    let part = rect(v[0], v[1], v[2], v[3]);
                    let mut local = part.shift(outer.start());
                    if rtl {
                        local.l = outer.r - part.r;
                        local.r = outer.r - part.l
                    }
                    local.intersect(bounds)
                })
                .filter(|r| !r.empty())
                .collect(),
        )
    }
}
fn class_name(h: HWND) -> String {
    let mut class = [0; 256];
    unsafe {
        GetClassNameW(h, &mut class);
    };
    from_wide(&class)
}
fn process_name(id: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut n,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(
            std::path::Path::new(&from_wide(&buf[..n as usize]))
                .file_stem()?
                .to_string_lossy()
                .into_owned(),
        )
    }
}
fn client(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        if GetClientRect(h, &mut r).is_err() {
            return Rect::default();
        }
        // Two points cause the OS to apply the mirrored-window RECT rule.
        let mut points = [
            POINT {
                x: r.left,
                y: r.top,
            },
            POINT {
                x: r.right,
                y: r.bottom,
            },
        ];
        MapWindowPoints(Some(h), None, &mut points);
        Rect::between(points[0].into(), points[1].into())
    }
}
fn node(h: HWND, clip: Rect, depth: u8) -> Option<Node> {
    let mut pid = 0;
    let top = depth == 0;
    let ex = unsafe {
        if !IsWindowVisible(h).as_bool()
            || top && IsIconic(h).as_bool()
            || dwm::<u32>(h, DWMWA_CLOAKED).unwrap_or(0) != 0
        {
            return None;
        }
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_LAYERED.0 != 0 {
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
            let mut alpha = 255;
            if ex & WS_EX_TRANSPARENT.0 != 0
                || GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                    && flags.contains(LWA_ALPHA)
                    && alpha == 0
            {
                return None;
            }
        }
        ex
    };
    let outer = window::outer(h).ok()?;
    let visible = top
        .then(|| dwm::<RECT>(h, DWMWA_EXTENDED_FRAME_BOUNDS))
        .flatten()
        .map(Rect::from)
        .filter(|r| !r.empty() && (outer.empty() || !r.intersect(outer).empty()));
    let mut bounds = visible.unwrap_or(outer).intersect(clip);
    if bounds.empty() {
        return None;
    }
    let class = class_name(h);
    if top && matches!(class.as_str(), "Progman" | "WorkerW") {
        return None;
    }
    let parts = region(h, outer, bounds, ex & WS_EX_LAYOUTRTL.0 != 0);
    let mut frame = Rect::default();
    let client = client(h);
    if let Some(pieces) = &parts {
        bounds = pieces.iter().copied().fold(Rect::default(), Rect::union);
        if bounds.empty() {
            return None;
        }
    } else if let Some(v) = visible {
        let inside = client.intersect(v);
        if !inside.empty()
            && inside != v
            && let Some(size) =
                dwm::<u32>(h, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS).filter(|n| *n > 0)
        {
            let inset = v.grow(-(size as i32));
            if !inset.empty() {
                frame = inset.union(inside).intersect(bounds)
            }
        }
    }
    let children = walk(Some(h), client.intersect(bounds), depth + 1);
    let mut buf = [0; 513];
    unsafe {
        GetWindowTextW(h, &mut buf);
    }
    let mut title = from_wide(&buf).trim().to_string();
    if title.is_empty() && top {
        if class == "ApplicationFrameWindow" {
            for child in &children {
                let c = HWND(child.id as _);
                if class_name(c) == "Windows.UI.Core.CoreWindow" {
                    unsafe {
                        GetWindowThreadProcessId(c, Some(&mut pid));
                    }
                    break;
                }
            }
        }
        title = process_name(pid).unwrap_or_default();
    }
    if title.is_empty() {
        title = class
    }
    Some(Node {
        id: h.0 as usize,
        title,
        bounds,
        frame,
        region: parts,
        children,
        panes: vec![],
    })
}
fn walk(parent: Option<HWND>, clip: Rect, depth: u8) -> Vec<Node> {
    if depth >= 32 || clip.empty() {
        return vec![];
    }
    siblings(parent)
        .into_iter()
        .filter_map(|h| node(h, clip, depth))
        .collect()
}
pub fn native() -> Vec<Node> {
    walk(None, capture::virtual_desktop(), 0)
}

static AUTOMATION: AtomicBool = AtomicBool::new(false);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        AUTOMATION.store(false, Ordering::Release)
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct Tree {
    condition: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
    deadline: Instant,
    budget: u32,
    regions: Vec<(usize, Rect)>,
}
// Some UIA grouping elements supply no geometry. Their descendants are
// still meaningful and must be clipped to the nearest nonempty ancestor.
fn child_clip(parent: Rect, child: Rect) -> Option<Rect> {
    if child.empty() {
        return Some(parent);
    }
    let clipped = parent.intersect(child);
    valid_pane(clipped).then_some(clipped)
}
impl Tree {
    fn visit(&mut self, element: &IUIAutomationElement, owner: usize, bounds: Rect, depth: u8) {
        if depth >= 8 || self.budget == 0 || Instant::now() >= self.deadline {
            return;
        }
        unsafe {
            let Ok(children) =
                element.FindAllBuildCache(TreeScope_Children, &self.condition, &self.cache)
            else {
                return;
            };
            for i in 0..children.Length().unwrap_or(0) {
                if self.budget == 0 || Instant::now() >= self.deadline {
                    break;
                }
                self.budget -= 1;
                let Ok(child) = children.GetElement(i) else {
                    continue;
                };
                if child.CachedIsOffscreen().is_ok_and(|b| b.as_bool()) {
                    continue;
                }
                let kind = child.CachedControlType().unwrap_or_default().0;
                let id = child.CachedNativeWindowHandle().unwrap_or_default().0 as usize;
                let r = Rect::from(child.CachedBoundingRectangle().unwrap_or_default());
                let Some(clip) = child_clip(bounds, r) else {
                    continue;
                };
                if !r.empty()
                    && id == 0
                    && matches!(
                        kind,
                        50008 | 50009 | 50018 | 50021 | 50023 | 50028 | 50030 | 50033 | 50036
                    )
                {
                    self.regions.push((owner, clip));
                }
                if !matches!(kind,50000..=50002|50004..=50007|50011|50012|50017|50020|50024..=50027|50029)
                {
                    self.visit(&child, if id == 0 { owner } else { id }, clip, depth + 1)
                }
            }
        }
    }
}
fn automate(
    targets: Vec<(usize, Rect)>,
    deadline: Instant,
    tx: mpsc::Sender<Vec<(usize, Rect)>>,
) -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _com = Apartment;
        let automation: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        let _ = automation.SetConnectionTimeout(40);
        let _ = automation.SetTransactionTimeout(40);
        let cache = automation.CreateCacheRequest()?;
        for id in [
            UIA_BoundingRectanglePropertyId,
            UIA_ControlTypePropertyId,
            UIA_NativeWindowHandlePropertyId,
            UIA_IsOffscreenPropertyId,
        ] {
            cache.AddProperty(id)?;
        }
        let mut tree = Tree {
            condition: automation.ControlViewCondition()?,
            cache,
            deadline,
            budget: 120,
            regions: Vec::new(),
        };
        for (owner, clip) in targets {
            if Instant::now() >= deadline {
                break;
            }
            let Ok(root) = automation.ElementFromHandle(HWND(owner as _)) else {
                continue;
            };
            tree.budget = 120;
            tree.visit(&root, owner, clip, 0);
            if !tree.regions.is_empty() && tx.send(std::mem::take(&mut tree.regions)).is_err() {
                break;
            }
        }
        Ok(())
    }
}
pub fn snapshot(cursor: Pt) -> Vec<Node> {
    enrich(native(), cursor)
}

const UIA_BUDGET: Duration = Duration::from_millis(65);
type Regions = Vec<(usize, Rect)>;

/// Refine an already frozen Z order. Scan only its visible roots, on the
/// same desktop as the caller. A slow provider never blocks another lookup.
pub fn enrich(mut roots: Vec<Node>, cursor: Pt) -> Vec<Node> {
    if let Some(query) = start_refinement(&roots, cursor) {
        let panes = query.wait();
        for root in &mut roots {
            root.attach(&panes);
        }
    }
    roots
}

/// Start on the GUI thread to capture its desktop, then wait off-thread.
/// The same deadline applies even when screen capture takes longer than UIA.
pub fn start_refinement(roots: &[Node], cursor: Pt) -> Option<PendingPanes> {
    let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.ok()?.0 as usize;
    begin(roots, cursor, move |targets, deadline, tx| {
        if unsafe { SetThreadDesktop(HDESK(desktop as _)) }.is_ok() {
            let _ = automate(targets, deadline, tx);
        }
    })
}

pub struct PendingPanes {
    deadline: Instant,
    rx: mpsc::Receiver<Regions>,
}
impl PendingPanes {
    pub fn wait(self) -> Regions {
        let mut regions = Vec::new();
        while let Some(remaining) = self.deadline.checked_duration_since(Instant::now())
            && let Ok(panes) = self.rx.recv_timeout(remaining)
        {
            regions.extend(panes);
        }
        regions
    }
}
fn begin(
    roots: &[Node],
    cursor: Pt,
    query: impl FnOnce(Regions, Instant, mpsc::Sender<Regions>) + Send + 'static,
) -> Option<PendingPanes> {
    let mut targets = vec![];
    let mut hovered = None;
    for (i, node) in roots.iter().enumerate() {
        if !valid_pane(node.bounds)
            || roots[..i]
                .iter()
                .any(|n| n.region.is_none() && node.bounds.intersect(n.bounds) == node.bounds)
        {
            continue;
        }
        if hovered.is_none() && node.contains(cursor) {
            hovered = Some(targets.len())
        }
        targets.push((node.id, node.bounds));
    }
    if targets.is_empty() || AUTOMATION.swap(true, Ordering::AcqRel) {
        return None;
    }
    if let Some(i) = hovered {
        targets[..=i].rotate_right(1);
    }
    let permit = Permit;
    let deadline = Instant::now() + UIA_BUDGET;
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("uia-snapshot".into())
        .spawn(move || {
            let _permit = permit;
            query(targets, deadline, tx);
        });
    Some(PendingPanes { deadline, rx })
}

#[cfg(test)]
mod checks;
