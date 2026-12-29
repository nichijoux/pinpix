use windows::Win32::System::{ProcessStatus::*, Threading::*};
#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    pub handles: u32,
    pub gdi: u32,
    pub user: u32,
    pub private: usize,
    pub working_set: usize,
}
impl Snapshot {
    pub fn read() -> Self {
        unsafe {
            let p = GetCurrentProcess();
            let mut handles = 0;
            GetProcessHandleCount(p, &mut handles).unwrap();
            let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            mem.cb = size;
            GetProcessMemoryInfo(
                p,
                (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size,
            )
            .unwrap();
            Self {
                handles,
                gdi: GetGuiResources(p, GR_GDIOBJECTS),
                user: GetGuiResources(p, GR_USEROBJECTS),
                private: mem.PrivateUsage,
                working_set: mem.WorkingSetSize,
            }
        }
    }
    pub fn show(self, n: usize) {
        println!(
            "{n} handles={} GDI={} USER={} private={} KiB WS={} KiB",
            self.handles,
            self.gdi,
            self.user,
            self.private / 1024,
            self.working_set / 1024
        );
    }
}
