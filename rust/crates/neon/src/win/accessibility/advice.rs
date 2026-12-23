//! Candidate root advisory bookkeeping. Only property-changed events use
//! this filter; all other UIA event classes keep their existing route.
//! https://learn.microsoft.com/windows/win32/api/uiautomationcore/nn-uiautomationcore-irawelementprovideradviseevents
use super::ffi;
use std::{collections::BTreeMap, ffi::c_void};

const MAX_PROPERTIES: usize = 512;
const WILDCARD: i32 = 0;

#[derive(Default)]
pub(super) struct Properties {
    counts: BTreeMap<i32, u32>,
    uncertain: bool,
    added: usize,
    removed: usize,
    allowed: usize,
    skipped: usize,
}

impl Properties {
    pub(super) fn fail_open(&mut self) {
        self.uncertain = true;
        self.counts.clear();
    }

    pub(super) fn update(&mut self, ids: &[i32], add: bool) {
        if add {
            self.added = self.added.saturating_add(1);
        } else {
            self.removed = self.removed.saturating_add(1);
        }
        if self.uncertain {
            return;
        }
        if ids.len() > MAX_PROPERTIES || ids.iter().any(|&id| id <= 0) {
            self.fail_open();
            return;
        }
        // A null or empty property list is treated conservatively as a
        // subscription to every property. Deduplicate within this callback.
        let mut ids = if ids.is_empty() {
            vec![WILDCARD]
        } else {
            ids.to_vec()
        };
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let old = self.count(id);
            let next = if add {
                old.checked_add(1)
            } else {
                old.checked_sub(1)
            };
            let Some(next) = next else {
                // An unbalanced notification cannot prove absence of a
                // listener. Never suppress an event after that ambiguity.
                self.fail_open();
                return;
            };
            if next == 0 {
                self.counts.remove(&id);
            } else {
                if old == 0 && self.counts.len() == MAX_PROPERTIES {
                    self.fail_open();
                    return;
                }
                self.counts.insert(id, next);
            }
        }
    }

    fn count(&self, id: i32) -> u32 {
        self.counts.get(&id).copied().unwrap_or(0)
    }

    pub(super) fn deliver(&mut self, id: i32) -> bool {
        let allowed = self.uncertain || self.count(WILDCARD) != 0 || self.count(id) != 0;
        if allowed {
            self.allowed = self.allowed.saturating_add(1);
        } else {
            self.skipped = self.skipped.saturating_add(1);
        }
        allowed
    }

    pub(super) fn metric(&self, key: usize) -> isize {
        match key {
            1010 => self.added as isize,
            1011 => self.removed as isize,
            1012 => self.allowed as isize,
            1013 => self.skipped as isize,
            1014 => isize::from(self.uncertain),
            1015 => self.count(30045) as isize,
            1016 => self.count(30005) as isize,
            1017 => self.count(WILDCARD) as isize,
            _ => -1,
        }
    }
}

/// Borrow the caller-owned, one-dimensional VT_I4 array. No destruction,
/// ownership transfer or raw storage access; reject unreasonable bounds.
/// On refusal the caller switches to unfiltered notification delivery.
pub(super) fn read_properties(array: *mut c_void) -> Result<Vec<i32>, ()> {
    if array.is_null() {
        return Ok(Vec::new());
    }
    let (mut kind, mut lower, mut upper) = (0u16, 0i32, 0i32);
    // SAFETY: UIA passes an existing SAFEARRAY for this call.
    unsafe {
        if ffi::SafeArrayGetDim(array) != 1
            || ffi::SafeArrayGetVartype(array, &mut kind) < 0
            || kind != 3
            || ffi::SafeArrayGetLBound(array, 1, &mut lower) < 0
            || ffi::SafeArrayGetUBound(array, 1, &mut upper) < 0
        {
            return Err(());
        }
    }
    let count = i64::from(upper) - i64::from(lower) + 1;
    if !(0..=MAX_PROPERTIES as i64).contains(&count) {
        return Err(());
    }
    let mut ids = Vec::with_capacity(count as usize);
    for index in lower..=upper {
        let mut id = 0i32;
        // SAFETY: validated VT_I4 array and an in-bounds scalar index.
        if unsafe { ffi::SafeArrayGetElement(array, &index, (&mut id as *mut i32).cast()) } < 0
            || id <= 0
        {
            return Err(());
        }
        ids.push(id);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_property_registrations_preserve_other_listeners_and_wildcards() {
        let mut state = Properties::default();
        assert!(!state.deliver(30045));
        state.update(&[30045, 30045], true);
        state.update(&[30045, 30005], true);
        assert_eq!(state.metric(1015), 2);
        assert_eq!(state.metric(1016), 1);
        assert!(state.deliver(30045));
        assert!(!state.deliver(30010));
        state.update(&[30045], false);
        assert!(state.deliver(30045));
        assert!(state.deliver(30005));
        state.update(&[], true);
        assert!(state.deliver(30010));
        state.update(&[30005, 30045], false);
        assert!(state.deliver(30045));
        state.update(&[], false);
        assert!(!state.deliver(30045));
        assert_eq!(state.metric(1014), 0);
    }

    #[test]
    fn unbalanced_or_unbounded_advice_never_suppresses_a_property() {
        let mut state = Properties::default();
        state.update(&[30045], false);
        assert!(state.deliver(30010));
        assert_eq!(state.metric(1014), 1);
        state.update(&[30045], true);
        state.update(&[30045], false);
        assert!(state.deliver(30045));
        let mut state = Properties::default();
        for id in 1..=MAX_PROPERTIES as i32 + 1 {
            state.update(&[id], true);
        }
        assert!(state.deliver(30045));
        assert_eq!(state.metric(1014), 1);
        assert!(state.counts.is_empty());
        let mut state = Properties::default();
        state.update(&[0], true);
        assert!(state.deliver(30045));
    }

    #[test]
    fn real_safearray_bounds_and_types_are_validated_without_taking_ownership() {
        use std::ptr::null_mut;

        assert_eq!(read_properties(null_mut()), Ok(vec![]));
        unsafe {
            let array = ffi::SafeArrayCreateVector(3, -2, 2);
            assert!(!array.is_null());
            for (index, id) in [(-2, 30045i32), (-1, 30005i32)] {
                assert_eq!(
                    ffi::SafeArrayPutElement(array, &index, (&id as *const i32).cast()),
                    ffi::OK
                );
            }
            assert_eq!(read_properties(array), Ok(vec![30045, 30005]));
            assert_eq!(read_properties(array), Ok(vec![30045, 30005]));
            assert_eq!(ffi::SafeArrayDestroy(array), ffi::OK);
            let wrong = ffi::SafeArrayCreateVector(5, 0, 1);
            assert!(!wrong.is_null());
            assert!(read_properties(wrong).is_err());
            assert_eq!(ffi::SafeArrayDestroy(wrong), ffi::OK);
            let huge = ffi::SafeArrayCreateVector(3, 0, MAX_PROPERTIES as u32 + 1);
            assert!(!huge.is_null());
            assert!(read_properties(huge).is_err());
            assert_eq!(ffi::SafeArrayDestroy(huge), ffi::OK);
        }
    }
}
