//! Measure only the current thread. Other tests, logging and runtime threads
//! can share this process without charging this thread for their allocations.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};
pub struct Counting;
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub struct Count {
    pub calls: u64,
    pub bytes: u64,
}
thread_local! {static ACTIVE:Cell<Option<Count>>=const{Cell::new(None)};}
fn record(bytes: usize) {
    let _ = ACTIVE.try_with(|slot| {
        if let Some(mut c) = slot.get() {
            c.calls += 1;
            c.bytes += bytes as u64;
            slot.set(Some(c));
        }
    });
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        record(n);
        unsafe { System.realloc(p, layout, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
}
#[global_allocator]
static ALLOC: Counting = Counting;
pub fn measure<T>(f: impl FnOnce() -> T) -> (T, Count) {
    ACTIVE.set(Some(Count::default()));
    let v = f();
    let c = ACTIVE.take().unwrap();
    (v, c)
}
