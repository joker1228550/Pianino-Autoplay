//! Download status and list position are independent. The window owns only
//! a view of durable job identities, never an active worker or a queue store.
use crate::catalog_queue::Job;
use std::collections::HashMap;

pub(crate) fn same_order(previous: &[Job], current: &[Job]) -> bool {
    previous.len() == current.len()
        && previous
            .iter()
            .zip(current)
            .all(|(old, new)| old.id == new.id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Position {
    pub row: usize,
    pub top: usize,
    pub focused: Option<usize>,
}

impl Position {
    pub(crate) fn reconcile(self, previous: &[Job], current: &[Job]) -> Self {
        if current.is_empty() {
            return Self {
                row: 0,
                top: 0,
                focused: None,
            };
        }
        let by_id: HashMap<_, _> = current
            .iter()
            .enumerate()
            .map(|(at, job)| (job.id.as_str(), at))
            .collect();
        let locate = |job: &Job| by_id.get(job.id.as_str()).copied();
        // Prefer the same identity. If it was removed, retain the nearest
        // following old row, then the nearest preceding one. Only a wholly
        // replaced list falls back to the previous bounded numeric position.
        let nearest = |at: usize| {
            let at = at.min(previous.len().saturating_sub(1));
            previous[at..]
                .iter()
                .find_map(locate)
                .or_else(|| previous[..at].iter().rev().find_map(locate))
        };
        let row = nearest(self.row).unwrap_or_else(|| self.row.min(current.len() - 1));
        let top = nearest(self.top)
            .unwrap_or_else(|| self.top.min(current.len() - 1))
            .min(row);
        Self {
            row,
            top,
            // A removed focused row follows the reconciled selection. The
            // caller keeps any transport, tab or modal focus unchanged.
            focused: self
                .focused
                .map(|at| previous.get(at).and_then(locate).unwrap_or(row)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_queue::{Destination, NewJob, Queues, State};
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicBool, AtomicU64, Ordering},
    };

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "pianino-download-selection-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn jobs(ids: &[&str]) -> Vec<Job> {
        ids.iter()
            .map(|id| {
                let mut job = Job::default();
                job.id = (*id).into();
                job.title = Some("Same display title".into());
                job
            })
            .collect()
    }

    #[test]
    fn clear_finished_then_cancel_targets_the_selected_durable_job() {
        let temp = Temp::new();
        let cancel = AtomicBool::new(false);
        let mut queue = Queues::open(&temp.0).unwrap();
        let songs = (318701..=318703)
            .map(|id| NewJob {
                url: format!("https://onlinesequencer.net/{id}"),
                title: "Same display title".into(),
            })
            .collect::<Vec<_>>();
        queue
            .enqueue(
                &songs,
                Destination {
                    id: "neon:all".into(),
                    name: "All".into(),
                },
                1,
                &cancel,
            )
            .unwrap();
        let first = queue.start_next(2, &cancel).unwrap().unwrap();
        assert!(queue.complete(&first, "neon:1", 3, &cancel).unwrap());
        let previous = queue.snapshot();
        let selected = previous[1].id.clone();
        let untouched = previous[2].id.clone();
        assert_eq!(queue.clear_finished(&cancel).unwrap(), 1);
        let current = queue.snapshot();
        let position = Position {
            row: 1,
            top: 0,
            focused: Some(1),
        }
        .reconcile(&previous, &current);
        // This is the same captured ID used by the window's Cancel command.
        queue
            .cancel(&[&current[position.row].id], 4, &cancel)
            .unwrap();
        let stored = Queues::open(&temp.0).unwrap().snapshot();
        assert_eq!(
            stored.iter().find(|job| job.id == selected).unwrap().state,
            State::Canceled,
            "the selected B job must receive Cancel after A is removed"
        );
        assert_eq!(
            stored.iter().find(|job| job.id == untouched).unwrap().state,
            State::Waiting,
            "the following C job must not receive the selected-row command"
        );
    }

    #[test]
    fn removed_prefix_keeps_selected_top_and_keyboard_focus_identities() {
        let previous = jobs(&["a", "b", "c", "d", "e", "f"]);
        let current = jobs(&["c", "d", "e", "f"]);
        let position = Position {
            row: 4,
            top: 2,
            focused: Some(4),
        }
        .reconcile(&previous, &current);
        assert_eq!(current[position.row].id, "e");
        assert_eq!(current[position.top].id, "c");
        assert_eq!(current[position.focused.unwrap()].id, "e");
    }

    #[test]
    fn inserted_rows_do_not_change_the_selected_job_or_visible_anchor() {
        let previous = jobs(&["a", "b", "c", "d"]);
        let current = jobs(&["new", "a", "b", "c", "d"]);
        let position = Position {
            row: 2,
            top: 1,
            focused: Some(2),
        }
        .reconcile(&previous, &current);
        assert_eq!(
            position,
            Position {
                row: 3,
                top: 2,
                focused: Some(3),
            }
        );
    }

    #[test]
    fn removed_selection_and_anchor_use_surviving_old_neighbors() {
        let previous = jobs(&["a", "b", "c", "d", "e", "f"]);
        let current = jobs(&["a", "c", "e"]);
        let position = Position {
            row: 3,
            top: 1,
            focused: Some(3),
        }
        .reconcile(&previous, &current);
        assert_eq!(current[position.row].id, "e");
        assert_eq!(current[position.top].id, "c");
        assert_eq!(position.focused, Some(position.row));
        let tail = Position {
            row: 5,
            top: 5,
            focused: None,
        }
        .reconcile(&previous, &current);
        assert_eq!(tail.row, 2);
        assert_eq!(tail.top, 2);
        assert_eq!(tail.focused, None);
    }

    #[test]
    fn reload_reorders_by_id_and_keeps_the_selection_above_the_visible_anchor() {
        let previous = jobs(&["a", "b", "c", "d"]);
        let current = jobs(&["d", "c", "a", "b"]);
        let position = Position {
            row: 2,
            top: 1,
            focused: Some(3),
        }
        .reconcile(&previous, &current);
        assert_eq!(position.row, 1);
        assert_eq!(position.top, 1);
        assert_eq!(position.focused, Some(0));
    }

    #[test]
    fn empty_and_wholly_replaced_lists_have_bounded_fallback_positions() {
        let previous = jobs(&["a", "b"]);
        let position = Position {
            row: usize::MAX,
            top: usize::MAX,
            focused: Some(usize::MAX),
        };
        assert_eq!(
            position.reconcile(&previous, &[]),
            Position {
                row: 0,
                top: 0,
                focused: None,
            }
        );
        let current = jobs(&["new-a", "new-b", "new-c"]);
        assert_eq!(
            position.reconcile(&previous, &current),
            Position {
                row: 2,
                top: 2,
                focused: Some(2),
            }
        );
        assert_eq!(
            Position {
                row: 0,
                top: 0,
                focused: None,
            }
            .reconcile(&[], &current),
            Position {
                row: 0,
                top: 0,
                focused: None,
            }
        );
    }

    #[test]
    fn status_title_and_progress_updates_are_not_row_replacements() {
        let previous = jobs(&["a", "b", "c"]);
        let mut current = previous.clone();
        current[0].state = State::Complete;
        current[1].title = Some("Updated title".into());
        current[2].message = Some("Preparing".into());
        assert!(same_order(&previous, &current));
        current.swap(0, 1);
        assert!(!same_order(&previous, &current));
        assert!(!same_order(&previous, &current[..2]));
        assert!(same_order(&[], &[]));
    }
}
