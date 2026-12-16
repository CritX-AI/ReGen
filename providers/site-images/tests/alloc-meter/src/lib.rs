// SPDX-License-Identifier: Apache-2.0
//! Test-only process-wide live requested bytes, including worker allocations.
#![cfg_attr(
    test,
    expect(
        dead_code_pub_in_binary,
        reason = "The standalone harness has no consumers; the helper tests exercise the public API."
    )
)]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

#[derive(Debug)]
pub struct Meter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: pointers and layouts are forwarded unchanged to System. Default
// realloc counts the overlap of the old and new allocations.
#[expect(unsafe_code, reason = "J-TEST: counts allocations forwarded to System")]
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: caller supplies a valid allocation layout.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            let live = LIVE.fetch_add(layout.size(), SeqCst) + layout.size();
            PEAK.fetch_max(live, SeqCst);
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), SeqCst);
        // SAFETY: caller supplies the original pointer and layout.
        unsafe { System.dealloc(ptr, layout) };
    }
}

/// Call only from an isolated test process with this allocator installed.
#[must_use]
pub fn peak<T>(run: impl FnOnce() -> T) -> (usize, T) {
    let start = LIVE.load(SeqCst);
    PEAK.store(start, SeqCst);
    let result = run();
    (PEAK.load(SeqCst).saturating_sub(start), result)
}
