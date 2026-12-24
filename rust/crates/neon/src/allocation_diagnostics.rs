//! Research-only requested Rust allocation sizes, including dependencies
//! using the binary's global allocator. No allocator substitution beyond
//! forwarding to System, no stack/address collection, no file logging.
//! Not equivalent to process PrivateUsage or native COM/GDI allocations.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

const FIELDS: usize = 8;
struct Counters {
    writers: AtomicUsize,
    epoch: AtomicUsize,
    live: AtomicUsize,
    blocks: AtomicUsize,
    allocations: AtomicUsize,
    deallocations: AtomicUsize,
    reallocations: AtomicUsize,
    total_allocated: AtomicUsize,
    total_freed: AtomicUsize,
    peak: AtomicUsize,
}

impl Counters {
    const fn new() -> Self {
        Self {
            writers: AtomicUsize::new(0),
            epoch: AtomicUsize::new(0),
            live: AtomicUsize::new(0),
            blocks: AtomicUsize::new(0),
            allocations: AtomicUsize::new(0),
            deallocations: AtomicUsize::new(0),
            reallocations: AtomicUsize::new(0),
            total_allocated: AtomicUsize::new(0),
            total_freed: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }

    fn begin(&self) {
        self.writers.fetch_add(1, SeqCst);
    }
    fn end(&self) {
        self.epoch.fetch_add(1, SeqCst);
        self.writers.fetch_sub(1, SeqCst);
    }
    fn allocate(&self, bytes: usize) {
        self.begin();
        self.allocations.fetch_add(1, SeqCst);
        self.blocks.fetch_add(1, SeqCst);
        self.total_allocated.fetch_add(bytes, SeqCst);
        let previous = self.live.fetch_add(bytes, SeqCst);
        self.peak.fetch_max(previous + bytes, SeqCst);
        self.end();
    }
    fn deallocate(&self, bytes: usize) {
        self.begin();
        self.deallocations.fetch_add(1, SeqCst);
        self.blocks.fetch_sub(1, SeqCst);
        self.total_freed.fetch_add(bytes, SeqCst);
        self.live.fetch_sub(bytes, SeqCst);
        self.end();
    }
    fn reallocate(&self, old: usize, new: usize) {
        self.begin();
        self.reallocations.fetch_add(1, SeqCst);
        self.total_allocated.fetch_add(new, SeqCst);
        self.total_freed.fetch_add(old, SeqCst);
        if new >= old {
            let previous = self.live.fetch_add(new - old, SeqCst);
            self.peak.fetch_max(previous + (new - old), SeqCst);
        } else {
            self.live.fetch_sub(old - new, SeqCst);
        }
        self.end();
    }

    fn snapshot(&self) -> Option<[usize; FIELDS]> {
        // A bounded coherent sample. Do not block, allocate or lock from a
        // global allocator. Concurrent mutation invalidates the whole sample.
        for _ in 0..64 {
            let epoch = self.epoch.load(SeqCst);
            if self.writers.load(SeqCst) != 0 {
                continue;
            }
            let values = [
                self.live.load(SeqCst),
                self.blocks.load(SeqCst),
                self.allocations.load(SeqCst),
                self.deallocations.load(SeqCst),
                self.reallocations.load(SeqCst),
                self.total_allocated.load(SeqCst),
                self.total_freed.load(SeqCst),
                self.peak.load(SeqCst),
            ];
            if self.writers.load(SeqCst) == 0 && self.epoch.load(SeqCst) == epoch {
                return Some(values);
            }
        }
        None
    }
}

static COUNTERS: Counters = Counters::new();
struct CountedSystem;

#[global_allocator]
static ALLOCATOR: CountedSystem = CountedSystem;

// SAFETY: use System with the original pointer and Layout. Only successful
// allocations/resizes are accounted; deallocation has the caller's exact
// layout. The bookkeeping never allocates or unwinds.
unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            COUNTERS.allocate(layout.size());
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            COUNTERS.allocate(layout.size());
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        COUNTERS.deallocate(layout.size());
        unsafe { System.dealloc(ptr, layout) };
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let next = unsafe { System.realloc(ptr, layout, size) };
        if !next.is_null() {
            COUNTERS.reallocate(layout.size(), size);
        }
        next
    }
}

thread_local! {
    static LAST: Cell<Option<[usize; FIELDS]>> = const { Cell::new(None) };
}

/// First key captures all eight counters; the next seven keys read that
/// exact snapshot rather than mixing allocations from different messages.
pub(crate) fn metric(key: usize) -> isize {
    LAST.with(|last| {
        if key == 1063 {
            last.set(COUNTERS.snapshot());
        }
        last.get()
            .and_then(|values| values.get(key.checked_sub(1063)?).copied())
            .and_then(|value| isize::try_from(value).ok())
            .unwrap_or(-1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_diagnostics_counts_resize_and_release_exactly() {
        let c = Counters::new();
        c.allocate(1024);
        c.allocate(64);
        c.reallocate(1024, 2048);
        c.reallocate(64, 16);
        assert_eq!(
            c.snapshot(),
            Some([2064, 2, 2, 0, 2, 3152, 1088, 2112])
        );
        c.deallocate(2048);
        c.deallocate(16);
        assert_eq!(c.snapshot(), Some([0, 0, 2, 2, 2, 3152, 3152, 2112]));
        c.begin();
        assert_eq!(c.snapshot(), None);
        c.end();
        assert!(c.snapshot().is_some());
    }
}
