//! Sample this process only. GPU usage is DXGI's per-process accounting
//! across adapters, independent of the global Windows memory budget.
#[path = "resources.rs"]
mod resources;
use resources::Snapshot;
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_NO_MORE_FILES},
        Graphics::Dxgi::*,
        System::{Diagnostics::ToolHelp::*, Threading::GetCurrentProcessId},
    },
    core::Interface,
};

fn threads() -> u32 {
    unsafe {
        let pid = GetCurrentProcessId();
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap();
        let mut info = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut n = 0;
        let mut read = Thread32First(handle, &mut info);
        while read.is_ok() {
            n += u32::from(info.th32OwnerProcessID == pid);
            info.dwSize = size_of::<THREADENTRY32>() as u32;
            read = Thread32Next(handle, &mut info);
        }
        CloseHandle(handle).unwrap();
        assert_eq!(read.unwrap_err().code(), ERROR_NO_MORE_FILES.to_hresult());
        assert!(n > 0);
        n
    }
}

pub struct Counters(Vec<IDXGIAdapter3>);

#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub process: Snapshot,
    pub threads: u32,
    pub local: u64,
    pub shared: u64,
}

impl Counters {
    pub fn open() -> Self {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            let mut adapters = Vec::new();
            let mut index = 0;
            while let Ok(adapter) = factory.EnumAdapters1(index) {
                index += 1;
                if adapter.GetDesc1().unwrap().Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                    adapters.push(adapter.cast::<IDXGIAdapter3>().unwrap());
                }
            }
            assert!(!adapters.is_empty(), "no DXGI hardware adapter to monitor");
            Self(adapters)
        }
    }

    pub fn sample(&self, name: &str, step: usize) -> Reading {
        let gpu = |segment| {
            self.0
                .iter()
                .map(|adapter| unsafe {
                    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                    adapter.QueryVideoMemoryInfo(0, segment, &mut info).unwrap();
                    info.CurrentUsage
                })
                .sum::<u64>()
        };
        let local = gpu(DXGI_MEMORY_SEGMENT_GROUP_LOCAL);
        let shared = gpu(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL);
        let threads = threads();
        let p = Snapshot::read();
        p.show(step);
        println!(
            "RESOURCE,{name},{step},{},{},{},{threads},{},{},{local},{shared}",
            p.handles, p.gdi, p.user, p.private, p.working_set
        );
        Reading {
            process: p,
            threads,
            local,
            shared,
        }
    }
}

/// Pin the post-warmup ceiling well below one additional resource per cycle.
/// Caches and worker pools can allocate during initial use. These checks are
/// in addition to exact object, file and job lifetime assertions.
pub fn bounded(warm: Reading, end: Reading) {
    assert!(
        end.process.gdi <= warm.process.gdi + 5,
        "GDI {warm:?} -> {end:?}"
    );
    assert!(
        end.process.user <= warm.process.user + 5,
        "USER {warm:?} -> {end:?}"
    );
    assert!(
        end.threads <= warm.threads + 8,
        "threads {warm:?} -> {end:?}"
    );
    assert!(
        end.process.handles <= warm.process.handles + 24,
        "handles {warm:?} -> {end:?}"
    );
    assert!(
        end.process.private <= warm.process.private + (48 << 20),
        "private {warm:?} -> {end:?}"
    );
    assert!(
        end.local + end.shared <= warm.local + warm.shared + (48 << 20),
        "GPU {warm:?} -> {end:?}"
    );
}
