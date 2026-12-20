//! Only explicit diagnostics retain accepted, application-owned musical edges.
//! No keyboard hook or arbitrary key/path/device string enters this recorder.
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

pub const LIMIT: usize = 16_384;
static ACTIVE: AtomicU64 = AtomicU64::new(0);
static NEXT: AtomicU64 = AtomicU64::new(1);
static LOST: AtomicU64 = AtomicU64::new(0);
static SLOT: OnceLock<Mutex<Weak<Trace>>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub session: u64,
    pub pitch: u8,
    pub down: bool,
    pub qpc: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub notes: Vec<Note>,
    pub lost: u64,
}

pub struct Trace {
    snapshot: OnceLock<Snapshot>,
    generation: u64,
    lost_before: u64,
    notes: Mutex<Vec<Note>>,
    lost: AtomicU64,
    active: AtomicBool,
}

impl Trace {
    pub fn begin() -> Result<Arc<Self>, &'static str> {
        let mut slot = SLOT
            .get_or_init(|| Mutex::new(Weak::new()))
            .lock()
            .map_err(|_| "Журнал отправителя недоступен.")?;
        if slot
            .upgrade()
            .is_some_and(|t| t.active.load(Ordering::Acquire))
        {
            return Err("Другая звуковая проверка уже наблюдает отправителя.");
        }
        let generation = NEXT.fetch_add(1, Ordering::Relaxed);
        if generation == 0 {
            return Err("Исчерпаны поколения диагностики.");
        }
        let result = Arc::new(Self {
            snapshot: OnceLock::new(),
            generation,
            lost_before: LOST.load(Ordering::Acquire),
            notes: Mutex::new(Vec::with_capacity(LIMIT)),
            lost: AtomicU64::new(0),
            active: AtomicBool::new(true),
        });
        *slot = Arc::downgrade(&result);
        ACTIVE.store(generation, Ordering::Release);
        Ok(result)
    }

    pub fn finish(&self) -> Snapshot {
        self.snapshot
            .get_or_init(|| {
                let _slot = SLOT
                    .get()
                    .unwrap()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                self.active.store(false, Ordering::Release);
                let _ = ACTIVE.compare_exchange(
                    self.generation,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                Snapshot {
                    notes: self.notes.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                    lost: self.lost.load(Ordering::Acquire).saturating_add(
                        LOST.load(Ordering::Acquire)
                            .saturating_sub(self.lost_before),
                    ),
                }
            })
            .clone()
    }

    fn push(&self, note: Option<Note>) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        if let Some(note) = note.filter(|n| n.session != 0 && n.pitch < 128 && n.qpc != 0)
            && let Ok(mut rows) = self.notes.try_lock()
            && rows.len() < LIMIT
            && self.active.load(Ordering::Acquire)
        {
            rows.push(note);
            return;
        }
        self.lost.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        let _ = ACTIVE.compare_exchange(self.generation, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// A missing timestamp at a potentially accepted send is an explicit gap.
/// A busy diagnostic recorder must never delay musical dispatch.
pub fn accepted(note: Option<Note>) {
    let generation = ACTIVE.load(Ordering::Acquire);
    if generation == 0 {
        return;
    }
    let Some(slot) = SLOT.get() else {
        return;
    };
    if let Ok(slot) = slot.try_lock()
        && let Some(trace) = slot.upgrade()
        && trace.generation == generation
    {
        trace.push(note);
    } else {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_capture_retains_bounded_accepted_notes() {
        let trace = Trace::begin().unwrap();
        assert!(Trace::begin().is_err());
        accepted(Some(Note {
            session: 1,
            pitch: 60,
            down: true,
            qpc: 30,
        }));
        accepted(None);
        for _ in 1..=LIMIT {
            trace.push(Some(Note {
                session: 1,
                pitch: 61,
                down: false,
                qpc: 40,
            }));
        }
        let result = trace.finish();
        assert_eq!(result.notes.len(), LIMIT);
        assert_eq!(result.lost, 2);
        accepted(Some(Note {
            session: 1,
            pitch: 62,
            down: true,
            qpc: 50,
        }));
        assert_eq!(trace.finish(), result);
    }
}
