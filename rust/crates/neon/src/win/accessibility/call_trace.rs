//! CI-only aggregate observations of actual UIA API boundaries.
//! Counts are process-wide snapshots, not allocation stacks or object identities.
use super::ffi;
use std::{
    cell::Cell,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

pub(super) const ENABLED_METRIC: usize = 2000;
const FIRST: usize = 2001;
const FIELDS: usize = 8;

#[derive(Clone, Copy)]
#[repr(usize)]
pub(super) enum Site {
    ReturnRaw,
    Host,
    Disconnect,
    Listening,
    Structure,
    Automation,
    Property,
    WindowMap,
}

const SITES: usize = 8;
#[derive(Default)]
struct Stats {
    calls: AtomicUsize,
    nested: AtomicUsize,
    observed: AtomicUsize,
    unavailable: AtomicUsize,
    increases: AtomicUsize,
    decreases: AtomicUsize,
    added: AtomicUsize,
    removed: AtomicUsize,
}

impl Stats {
    fn metric(&self, field: usize) -> usize {
        match field {
            0 => self.calls.load(Relaxed),
            1 => self.nested.load(Relaxed),
            2 => self.observed.load(Relaxed),
            3 => self.unavailable.load(Relaxed),
            4 => self.increases.load(Relaxed),
            5 => self.decreases.load(Relaxed),
            6 => self.added.load(Relaxed),
            7 => self.removed.load(Relaxed),
            _ => unreachable!(),
        }
    }

    fn record(&self, before: Option<u32>, after: Option<u32>) {
        let (Some(before), Some(after)) = (before, after) else {
            self.unavailable.fetch_add(1, Relaxed);
            return;
        };
        self.observed.fetch_add(1, Relaxed);
        if after > before {
            self.increases.fetch_add(1, Relaxed);
            self.added.fetch_add((after - before) as usize, Relaxed);
        } else if before > after {
            self.decreases.fetch_add(1, Relaxed);
            self.removed.fetch_add((before - after) as usize, Relaxed);
        }
    }
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

struct Outer;
impl Drop for Outer {
    fn drop(&mut self) {
        ACTIVE.set(false);
    }
}

#[derive(Default)]
pub(super) struct Trace {
    sites: [Stats; SITES],
    snapshot: Mutex<[[usize; FIELDS]; SITES]>,
}

impl Trace {
    pub(super) fn enabled() -> Option<Self> {
        (std::env::var("PIANINO_CI_UIA_CALL_TRACE").as_deref() == Ok("1")).then(Self::default)
    }

    pub(super) fn measure<T>(&self, site: Site, work: impl FnOnce() -> T) -> T {
        self.measure_with(site, own_handles, work)
    }

    fn measure_with<T>(
        &self,
        site: Site,
        mut sample: impl FnMut() -> Option<u32>,
        work: impl FnOnce() -> T,
    ) -> T {
        let stats = &self.sites[site as usize];
        stats.calls.fetch_add(1, Relaxed);
        if ACTIVE.replace(true) {
            stats.nested.fetch_add(1, Relaxed);
            return work();
        }
        let _outer = Outer;
        let before = sample();
        let result = work();
        stats.record(before, sample());
        result
    }

    pub(super) fn metric(&self, key: usize) -> isize {
        if key == ENABLED_METRIC {
            // Refuse a reentrant sample while an outer API call is incomplete.
            if ACTIVE.get() {
                return -1;
            }
            let mut snapshot = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            *snapshot = std::array::from_fn(|i| {
                std::array::from_fn(|field| self.sites[i].metric(field))
            });
            return 1;
        }
        let Some(offset) = key.checked_sub(FIRST) else {
            return -1;
        };
        self.snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(offset / FIELDS)
            .map_or(-1, |site| site[offset % FIELDS] as isize)
    }
}

fn own_handles() -> Option<u32> {
    let mut count = 0;
    // SAFETY: current-process pseudo handle, one local DWORD; no handle
    // is created or duplicated and no object names or addresses are read.
    (unsafe { ffi::GetProcessHandleCount(ffi::GetCurrentProcess(), &mut count) } != 0)
        .then_some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_api_observations_count_nested_once_without_double_attribution() {
        let trace = Trace::default();
        let mut samples = [Some(100), Some(103)].into_iter();
        let result = trace.measure_with(
            Site::ReturnRaw,
            || samples.next().unwrap(),
            || {
                assert_eq!(trace.metric(ENABLED_METRIC), -1);
                trace.measure_with(Site::Host, || panic!("nested sample"), || 17)
            },
        );
        assert_eq!(result, 17);
        assert_eq!(trace.metric(ENABLED_METRIC), 1);
        assert_eq!(trace.metric(FIRST), 1);
        assert_eq!(trace.metric(FIRST + 2), 1);
        assert_eq!(trace.metric(FIRST + 4), 1);
        assert_eq!(trace.metric(FIRST + 6), 3);
        assert_eq!(trace.metric(FIRST + FIELDS), 1);
        assert_eq!(trace.metric(FIRST + FIELDS + 1), 1);
        assert_eq!(trace.metric(FIRST + FIELDS + 2), 0);
        let mut samples = [Some(103), Some(101)].into_iter();
        trace.measure_with(Site::ReturnRaw, || samples.next().unwrap(), || ());
        assert_eq!(trace.metric(FIRST), 1); // Prior snapshot remains immutable.
        assert_eq!(trace.metric(ENABLED_METRIC), 1);
        assert_eq!(trace.metric(FIRST + 5), 1);
        assert_eq!(trace.metric(FIRST + 7), 2);
        trace.measure_with(Site::ReturnRaw, || None, || ());
        assert_eq!(trace.metric(ENABLED_METRIC), 1);
        assert_eq!(trace.metric(FIRST + 3), 1);
        assert_eq!(trace.metric(FIRST), 3);
        assert_eq!(trace.metric(FIRST + 2), 2);
        assert_eq!(trace.metric(FIRST + SITES * FIELDS), -1);
    }
}
