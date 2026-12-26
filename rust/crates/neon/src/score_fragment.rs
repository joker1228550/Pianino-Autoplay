//! Main-score selection is a view choice in original source frames. A pointer
//! gesture retains its exact document/take and viewport until release; it never
//! seeks, edits notes or starts a player.
use pianino_midi::{Project, ProjectSnapshot, Song, SongIdentity};
use pianino_preview::{RATE, practice::TakeIdentity};
use std::ops::Range;

pub fn musical_end(song: &Song) -> Option<u64> {
    song.tempo_map
        .tick_to_frame(song.duration_ticks, RATE)
        .filter(|&end| end != 0)
}

#[derive(Clone)]
pub struct Scope {
    project: ProjectSnapshot,
    take: Option<TakeIdentity>,
    version: bool,
    pub speed: u8,
    pub end: u64,
}
impl Scope {
    pub fn new(
        project: &Project,
        take: Option<TakeIdentity>,
        version: bool,
        speed: u8,
        end: u64,
    ) -> Option<Self> {
        (speed != 0 && end != 0).then(|| Self {
            project: project.snapshot(),
            take,
            version,
            speed,
            end,
        })
    }
    pub fn matches(
        &self,
        project: &Project,
        take: Option<TakeIdentity>,
        version: bool,
        speed: u8,
        end: u64,
    ) -> bool {
        self.project.matches(project)
            && self.take == take
            && self.version == version
            && self.speed == speed
            && self.end == end
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    pub start: u64,
    pub stop: u64,
}
impl Surface {
    pub fn contains(self, x: i32, y: i32) -> bool {
        self.left < self.right
            && self.top < self.bottom
            && (self.left..self.right).contains(&x)
            && (self.top..self.bottom).contains(&y)
            && self.start < self.stop
    }
    pub fn source_frame(self, x: i32, speed: u8, end: u64) -> u64 {
        let width = (i64::from(self.right) - i64::from(self.left)).max(1) as u128;
        let x = (i64::from(x.clamp(self.left, self.right)) - i64::from(self.left)) as u128;
        let frame =
            u128::from(self.start) + u128::from(self.stop.saturating_sub(self.start)) * x / width;
        ((frame * u128::from(speed) + 50) / 100).min(u128::from(end)) as u64
    }
}

pub struct Gesture {
    pub scope: Scope,
    pub surface: Surface,
    anchor_x: i32,
    current_x: i32,
}
impl Gesture {
    pub fn begin(scope: Scope, surface: Surface, x: i32, y: i32) -> Option<Self> {
        surface.contains(x, y).then_some(Self {
            scope,
            surface,
            anchor_x: x,
            current_x: x,
        })
    }
    pub fn update(&mut self, x: i32) {
        self.current_x = x;
    }
    pub fn range(&self) -> Option<Range<u64>> {
        // A click merely focuses the score. A vertical drag also leaves the
        // previous selection intact, rather than creating a one-frame clip.
        if self.current_x.abs_diff(self.anchor_x) < 3 {
            return None;
        }
        let a = self
            .surface
            .source_frame(self.anchor_x, self.scope.speed, self.scope.end);
        let b = self
            .surface
            .source_frame(self.current_x, self.scope.speed, self.scope.end);
        (a != b).then_some(a.min(b)..a.max(b))
    }
}

/// A choice made before Assist setup may be handed to exactly the prepared
/// piano source once. Ordinary source/take replacement never rebinds it.
pub struct Pending {
    project: ProjectSnapshot,
    source: SongIdentity,
    version: bool,
    range: Range<u64>,
}
impl Pending {
    pub fn new(
        project: &Project,
        piano_source: &Song,
        version: bool,
        range: Range<u64>,
    ) -> Result<Self, &'static str> {
        if range.start >= range.end || musical_end(piano_source).is_none_or(|end| range.end > end) {
            return Err("Выбранный фрагмент не относится к текущей партии");
        }
        Ok(Self {
            project: project.snapshot(),
            source: SongIdentity::new(piano_source)?,
            version,
            range,
        })
    }
    pub fn range(&self, project: &Project, version: bool) -> Option<Range<u64>> {
        (self.project.matches(project) && self.version == version).then(|| self.range.clone())
    }
    pub fn prepared_range(&self, project: &Project, song: &Song) -> Option<Range<u64>> {
        (self.project.matches(project) && self.source.matches(song)).then(|| self.range.clone())
    }
}

/// Keyboard counterpart of the pointer range. Plain arrows shift the whole
/// range; Shift+arrows move its end. Endpoints remain exclusive and nonempty.
pub fn nudge(range: Range<u64>, later: bool, extend: bool, step: u64, end: u64) -> Range<u64> {
    if extend {
        let last = if later {
            range.end.saturating_add(step).min(end)
        } else {
            range.end.saturating_sub(step).max(range.start + 1)
        };
        range.start..last
    } else {
        let length = range.end - range.start;
        let start = if later {
            range.start.saturating_add(step).min(end - length)
        } else {
            range.start.saturating_sub(step)
        };
        start..start + length
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_preview::practice::Session;

    fn project() -> Project {
        Project::new(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap()
    }
    fn surface() -> Surface {
        Surface {
            left: 100,
            right: 500,
            top: 40,
            bottom: 200,
            start: 44_100,
            stop: 220_500,
        }
    }

    #[test]
    fn drag_is_bidirectional_clamped_and_in_source_frames_at_reduced_speed() {
        let project = project();
        let scope = Scope::new(&project, None, true, 50, 100_000).unwrap();
        let mut drag = Gesture::begin(scope.clone(), surface(), 200, 100).unwrap();
        assert_eq!(drag.range(), None);
        drag.update(202);
        assert_eq!(drag.range(), None);
        drag.update(400);
        assert_eq!(drag.range(), Some(44_100..88_200));
        drag.update(-100);
        assert_eq!(drag.range(), Some(22_050..44_100));
        drag.update(1000);
        assert_eq!(drag.range(), Some(44_100..100_000));
        assert!(Gesture::begin(scope, surface(), 200, 201).is_none());
    }

    #[test]
    fn scope_refuses_reopened_source_new_take_source_version_and_speed() {
        let project = project();
        let mut session = Session::new(project.song(), "easy", 100).unwrap();
        let end = musical_end(project.song()).unwrap();
        let scope = Scope::new(&project, Some(session.take_identity()), true, 100, end).unwrap();
        assert!(scope.matches(
            &project.clone(),
            Some(session.take_identity()),
            true,
            100,
            end
        ));
        assert!(!scope.matches(
            &self::project(),
            Some(session.take_identity()),
            true,
            100,
            end
        ));
        assert!(!scope.matches(&project, None, true, 100, end));
        assert!(!scope.matches(&project, Some(session.take_identity()), false, 100, end));
        assert!(!scope.matches(&project, Some(session.take_identity()), true, 70, end));
        session.restart(100).unwrap();
        assert!(!scope.matches(&project, Some(session.take_identity()), true, 100, end));
    }

    #[test]
    fn automatic_handoff_requires_same_prepared_music_and_document() {
        let project = project();
        let pending = Pending::new(&project, project.song(), true, 11_025..55_125).unwrap();
        assert_eq!(pending.range(&project, true), Some(11_025..55_125));
        assert_eq!(pending.range(&project, false), None);
        assert_eq!(
            pending.prepared_range(&project, project.song()),
            Some(11_025..55_125)
        );
        assert_eq!(
            pending.prepared_range(&self::project(), project.song()),
            None
        );
        let mut changed = project.song().clone();
        changed.notes[0].pitch += 1;
        assert_eq!(pending.prepared_range(&project, &changed), None);
        assert!(Pending::new(&project, project.song(), true, 20..20).is_err());
        assert!(Pending::new(&project, project.song(), true, 0..u64::MAX).is_err());
    }

    #[test]
    fn keyboard_ranges_keep_length_and_never_cross_or_escape_source() {
        assert_eq!(nudge(20..60, false, false, 30, 100), 0..40);
        assert_eq!(nudge(20..60, true, false, 60, 100), 60..100);
        assert_eq!(nudge(20..60, false, true, 100, 100), 20..21);
        assert_eq!(nudge(20..60, true, true, u64::MAX, 100), 20..100);
        assert_eq!(nudge(0..100, true, false, 1, 100), 0..100);
    }

    #[test]
    fn source_axis_uses_wide_intermediates_and_preserves_endpoint() {
        let axis = Surface {
            left: -100,
            right: 100,
            top: 0,
            bottom: 20,
            start: u64::MAX / 2,
            stop: u64::MAX,
        };
        assert_eq!(axis.source_frame(100, 100, u64::MAX), u64::MAX);
        assert_eq!(axis.source_frame(-100, 50, u64::MAX), u64::MAX / 4 + 1);
    }
}
