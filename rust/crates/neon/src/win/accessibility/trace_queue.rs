//! Bounded, allocation-free producer path for an explicitly enabled trace.
//!
//! Producers reserve distinct positions and publish complete Copy records.
//! A single consumer releases a slot only after copying it. A stalled producer
//! can delay draining, but cannot expose a partial record or overwrite a live
//! slot. Producer contention is bounded and reported as lost evidence.
use std::{
    cell::UnsafeCell,
    mem::MaybeUninit,
    ops::Deref,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering},
};

const PUSH_ATTEMPTS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PushError {
    Full,
    Contended,
}

struct Slot<T: Copy> {
    ready: AtomicBool,
    value: UnsafeCell<MaybeUninit<T>>,
}

// SAFETY: the unique reserved position owns each write. Release/acquire
// publication protects the copy; head advances only after the copy completes.
unsafe impl<T: Copy + Send> Sync for Slot<T> {}

pub(super) struct Queue<T: Copy> {
    slots: Box<[Slot<T>]>,
    head: AtomicUsize,
    tail: AtomicUsize,
    consuming: AtomicBool,
}

impl<T: Copy> Queue<T> {
    pub(super) fn new(capacity: usize) -> Option<Self> {
        if capacity == 0 || capacity > 65536 {
            return None;
        }
        // Build each small slot directly on the heap. No capacity-sized
        // temporary array is placed on the Windows thread's stack.
        let slots = (0..capacity)
            .map(|_| Slot {
                ready: AtomicBool::new(false),
                value: UnsafeCell::new(MaybeUninit::uninit()),
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Some(Self {
            slots,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            consuming: AtomicBool::new(false),
        })
    }

    fn reserve(&self) -> Result<usize, PushError> {
        let mut tail = self.tail.load(Ordering::Relaxed);
        for _ in 0..PUSH_ATTEMPTS {
            if tail.wrapping_sub(self.head.load(Ordering::Acquire)) >= self.slots.len() {
                return Err(PushError::Full);
            }
            match self.tail.compare_exchange_weak(
                tail,
                tail.wrapping_add(1),
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Ok(tail % self.slots.len()),
                Err(actual) => tail = actual,
            }
        }
        Err(PushError::Contended)
    }

    fn publish(&self, index: usize, value: T) {
        // SAFETY: reserve returns an in-bounds slot owned by this producer;
        // its prior value was consumed before head released that position.
        let slot = unsafe { self.slots.get_unchecked(index) };
        unsafe { (*slot.value.get()).write(value) };
        slot.ready.store(true, Ordering::Release);
    }

    pub(super) fn push(&self, value: T) -> Result<(), PushError> {
        let index = self.reserve()?;
        // No call, allocation, formatting or fallible operation can interrupt
        // a successful reservation before it publishes the complete record.
        self.publish(index, value);
        Ok(())
    }

    pub(super) fn consumer(&self) -> Option<Consumer<'_, T>> {
        self.consuming
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Consumer { queue: self })
    }

    pub(super) fn pending(&self) -> usize {
        self.tail
            .load(Ordering::Acquire)
            .wrapping_sub(self.head.load(Ordering::Acquire))
    }

    pub(super) fn allocated_bytes(&self) -> usize {
        self.slots.len() * std::mem::size_of::<Slot<T>>()
    }

    /// # Safety
    /// No producer or consumer may access this queue during initialization.
    pub(super) unsafe fn prefault(&self, zero: T) {
        // SAFETY: called only before publication of the Queue's containing
        // state. Initialized data stays unread until a producer publishes it.
        for slot in &self.slots {
            unsafe { (*slot.value.get()).write(zero) };
        }
    }
}

pub(super) struct Consumer<'a, T: Copy> {
    queue: &'a Queue<T>,
}

impl<T: Copy> Consumer<'_, T> {
    pub(super) fn pop(&mut self) -> Option<T> {
        let head = self.queue.head.load(Ordering::Relaxed);
        if self.queue.tail.load(Ordering::Acquire) == head {
            return None;
        }
        // SAFETY: Queue::new forbids zero capacity; modulo stays in bounds.
        let slot = unsafe {
            self.queue
                .slots
                .get_unchecked(head % self.queue.slots.len())
        };
        if !slot.ready.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: ready was published only after a complete write. This is
        // the sole consumer; the producer cannot reuse this slot until head.
        let value = unsafe { (*slot.value.get()).assume_init_read() };
        slot.ready.store(false, Ordering::Release);
        self.queue
            .head
            .store(head.wrapping_add(1), Ordering::Release);
        Some(value)
    }
}

impl<T: Copy> Drop for Consumer<'_, T> {
    fn drop(&mut self) {
        self.queue.consuming.store(false, Ordering::Release);
    }
}

/// A session publishes one heap allocation, stops admission, then waits for
/// its current leases before freeing it. A lease never allocates or locks.
pub(super) struct Published<T> {
    pointer: AtomicPtr<T>,
    leases: AtomicUsize,
}

impl<T: Sync> Published<T> {
    pub(super) const fn new() -> Self {
        Self {
            pointer: AtomicPtr::new(ptr::null_mut()),
            leases: AtomicUsize::new(0),
        }
    }

    /// # Safety
    /// `value` remains allocated and immutable apart from interior mutability
    /// until clear(value) succeeds AND quiescent() has subsequently returned
    /// true. A nonquiescent allocation must be retained, never freed.
    pub(super) unsafe fn install(&self, value: *mut T) -> bool {
        !value.is_null()
            && self
                .pointer
                .compare_exchange(ptr::null_mut(), value, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
    }

    pub(super) fn acquire(&self) -> Option<Lease<'_, T>> {
        self.leases.fetch_add(1, Ordering::SeqCst);
        let pointer = self.pointer.load(Ordering::SeqCst);
        if pointer.is_null() {
            self.leases.fetch_sub(1, Ordering::SeqCst);
            None
        } else {
            Some(Lease {
                owner: self,
                pointer,
            })
        }
    }

    pub(super) fn clear(&self, value: *mut T) -> bool {
        self.pointer
            .compare_exchange(value, ptr::null_mut(), Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub(super) fn quiescent(&self) -> bool {
        self.leases.load(Ordering::SeqCst) == 0
    }

    pub(super) fn count(&self) -> usize {
        self.leases.load(Ordering::SeqCst)
    }
}

pub(super) struct Lease<'a, T> {
    owner: &'a Published<T>,
    pointer: *mut T,
}

impl<T> Deref for Lease<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: acquire incremented leases before loading the published
        // pointer. The owner's clear/quiescent protocol retains the allocation
        // until every previously admitted lease has left.
        unsafe { &*self.pointer }
    }
}

impl<T> Drop for Lease<'_, T> {
    fn drop(&mut self) {
        self.owner.leases.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, sync::Arc, thread};

    #[test]
    fn stalled_publication_never_exposes_partial_data_or_overwrites_slots() {
        let queue = Queue::new(3).unwrap();
        unsafe { queue.prefault((0u32, 0u32)) };
        let reserved = queue.reserve().unwrap();
        queue.push((2, 22)).unwrap();
        queue.push((3, 33)).unwrap();
        assert_eq!(queue.push((4, 44)), Err(PushError::Full));
        let mut consumer = queue.consumer().unwrap();
        assert!(queue.consumer().is_none());
        assert_eq!(consumer.pop(), None);
        queue.publish(reserved, (1, 11));
        assert_eq!(consumer.pop(), Some((1, 11)));
        assert_eq!(consumer.pop(), Some((2, 22)));
        assert_eq!(consumer.pop(), Some((3, 33)));
        assert_eq!(consumer.pop(), None);
        assert_eq!(queue.pending(), 0);
        assert!(queue.allocated_bytes() >= 3 * std::mem::size_of::<(u32, u32)>());
    }

    #[test]
    fn concurrent_producers_and_drain_preserve_complete_unique_records() {
        let queue = Arc::new(Queue::new(31).unwrap());
        let mut consumer = queue.consumer().unwrap();
        let jobs = (0u32..6)
            .map(|lane| {
                let queue = Arc::clone(&queue);
                thread::spawn(move || {
                    for ordinal in 0u32..2000 {
                        let value = (lane, ordinal, lane ^ ordinal ^ 0x55aa);
                        while queue.push(value).is_err() {
                            thread::yield_now();
                        }
                    }
                })
            })
            .collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        while seen.len() != 12000 {
            match consumer.pop() {
                Some((lane, ordinal, check)) => {
                    assert_eq!(check, lane ^ ordinal ^ 0x55aa);
                    assert!(seen.insert((lane, ordinal)));
                }
                None => thread::yield_now(),
            }
        }
        for job in jobs {
            job.join().unwrap();
        }
        assert_eq!(queue.pending(), 0);
        assert_eq!(consumer.pop(), None);
    }

    #[test]
    fn overflow_is_explicit_and_a_drained_slot_can_be_reused() {
        assert!(Queue::<u64>::new(0).is_none());
        assert!(Queue::<u64>::new(65537).is_none());
        let queue = Queue::new(1).unwrap();
        let mut consumer = queue.consumer().unwrap();
        for ordinal in 0..5000 {
            assert_eq!(queue.push(ordinal), Ok(()));
            assert_eq!(queue.push(999999), Err(PushError::Full));
            assert_eq!(consumer.pop(), Some(ordinal));
        }
        drop(consumer);
        assert!(queue.consumer().is_some());
    }

    #[test]
    fn admission_stop_retains_nested_leases_until_both_unwind() {
        let published = Published::<AtomicUsize>::new();
        assert!(published.acquire().is_none());
        let mut value = Box::new(AtomicUsize::new(7));
        let pointer = &mut *value as *mut _;
        unsafe { assert!(published.install(pointer)) };
        let outer = published.acquire().unwrap();
        let nested = published.acquire().unwrap();
        assert_eq!(published.count(), 2);
        assert!(published.clear(pointer));
        assert!(!published.quiescent());
        assert!(published.acquire().is_none());
        drop(outer);
        assert!(!published.quiescent());
        assert_eq!(nested.fetch_add(1, Ordering::Relaxed), 7);
        drop(nested);
        assert!(published.quiescent());
        assert_eq!(value.load(Ordering::Relaxed), 8);
        drop(value);
    }

    #[test]
    fn concurrent_admission_stop_never_releases_a_live_allocation() {
        let published = Arc::new(Published::<AtomicUsize>::new());
        let mut value = Box::new(AtomicUsize::new(0));
        let pointer = &mut *value as *mut _;
        unsafe { assert!(published.install(pointer)) };
        let jobs = (0..6)
            .map(|_| {
                let published = Arc::clone(&published);
                thread::spawn(move || {
                    while let Some(lease) = published.acquire() {
                        lease.fetch_add(1, Ordering::Relaxed);
                    }
                })
            })
            .collect::<Vec<_>>();
        while value.load(Ordering::Relaxed) < 1000 {
            thread::yield_now();
        }
        assert!(published.clear(pointer));
        while !published.quiescent() {
            thread::yield_now();
        }
        drop(value);
        for job in jobs {
            job.join().unwrap();
        }
        assert!(published.acquire().is_none());
    }
}
