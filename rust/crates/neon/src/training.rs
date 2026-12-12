//! One window, one local series. The keyboard and the HUD share the audio
//! cursor. Only fresh note-on events reach the scorer. No ranking writes.
use crate::{
    keys::{self, Held},
    model::Chart,
    runtime::{Phase, Player},
};
use pianino_midi::Song;
use pianino_preview::{
    practice::{Grade, Session},
    scaled_frame,
};

pub struct Training {
    pub session: Session,
    pub held: Held,
    pub focused: bool,
    pub hints: bool,
    pub notice: Option<&'static str>,
    pub piano: usize,
    pub last: Option<(u64, Grade, Option<f64>)>,
    pub active: bool,
    original: Vec<(u64, u64)>,
    length: u64,
    next: usize,
    through: u64,
}

impl Training {
    pub fn new(
        song: &Song,
        chart: &Chart,
        length: u64,
        name: &str,
        speed: u8,
        hints: bool,
    ) -> Result<Self, &'static str> {
        let mut session = Session::new(song, name, speed)?;
        session.set_hints(hints);
        Ok(Self {
            session,
            held: Held::default(),
            focused: false,
            hints,
            notice: None,
            piano: 0,
            last: None,
            active: false,
            original: chart.notes.iter().map(|n| (n.start, n.end)).collect(),
            length,
            next: 0,
            through: 0,
        })
    }
    pub fn apply(&mut self, chart: &mut Chart, player: &mut Player) -> Result<u64, &'static str> {
        let speed = self.session.speed();
        let duration = scaled_frame(self.length, speed);
        player.configure(speed, self.session.assigned().to_vec())?;
        chart.channels = [false; 16];
        chart.channels[..2].fill(true);
        chart.retime(&self.original, speed);
        self.assign(chart, 0);
        self.last = None;
        self.next = 0;
        self.through = keys::horizon(0, duration, false, 0);
        self.notice = None;
        self.active = false;
        self.session.set_hints(self.hints);
        Ok(duration)
    }
    fn assign(&mut self, chart: &mut Chart, first: usize) {
        let mask = self.session.assigned();
        for (note, &human) in chart.notes[first..].iter_mut().zip(&mask[first..]) {
            note.voice = u8::from(!human);
        }
        self.piano = mask.iter().filter(|&&v| !v).count();
    }
    pub fn release(&mut self, player: &mut Player) {
        self.held.clear();
        player.silence();
    }
    pub fn cancel(&mut self, player: &mut Player) {
        self.release(player);
        if self.active {
            self.session.cancel();
            self.active = false;
        }
        self.last = None;
    }
    pub fn sync(
        &mut self,
        player: &mut Player,
        chart: &mut Chart,
        phase: Phase,
        frame: u64,
        video: bool,
    ) -> Result<(), &'static str> {
        if !self.active {
            return Ok(());
        }
        match phase {
            Phase::Playing if !player.accepts_input() => return Ok(()),
            Phase::Playing | Phase::Finished => {
                self.session.set_paused(false);
                self.through = self.through.max(keys::horizon(
                    frame,
                    scaled_frame(self.length, self.session.speed()),
                    video,
                    player.committed(),
                ));
                if self.session.advance(frame, self.through)? {
                    let first = self.session.changed_from();
                    if !player.reassign(first, &self.session.assigned()[first..]) {
                        return Err("Партия не совпала с очередью звука. Начните заново.");
                    }
                    self.assign(chart, first);
                }
                while self.next < chart.notes.len() && chart.notes[self.next].start < frame {
                    self.next += 1;
                }
                if phase == Phase::Finished {
                    self.release(player);
                    self.session.finish()?;
                    self.active = false;
                }
            }
            Phase::Paused | Phase::CountPaused => {
                self.session.set_paused(true);
                self.release(player);
            }
            Phase::Stopping | Phase::Stopped | Phase::Error => self.cancel(player),
            _ => {}
        }
        Ok(())
    }
    pub fn press(&mut self, player: &mut Player, note: u8, frame: u64) -> Result<(), &'static str> {
        if let Some(m) = self.session.press(note, frame)? {
            self.last = Some((frame, m.grade, m.error_ms));
            player.note(note, true);
        }
        Ok(())
    }
    pub fn cue(&self, chart: &Chart) -> Option<&'static str> {
        // Do not announce an uncommitted future note through a long rest.
        let end = chart.notes.partition_point(|n| n.start <= self.through);
        chart.notes[self.next.min(end)..end]
            .iter()
            .find(|n| n.voice == 0)
            .and_then(|n| keys::label(n.pitch))
    }
    pub fn status(&self, chart: &Chart, state: Phase, frame: u64, count: bool) -> String {
        if let Some(msg) = self.notice {
            return msg.into();
        }
        let s = &self.session;
        let level = s.level().label();
        let speed = s.speed();
        let score = s.score();
        let hits = score.results.hits();
        let total = s.total();
        let cue = self.cue(chart).unwrap_or("—");
        match state {
            Phase::Playing | Phase::Paused => {
                let detail = if state == Phase::Paused {
                    "Пауза".to_owned()
                } else if let Some((_, grade, delta)) = self.last.filter(|(t, _, _)| {
                    frame.saturating_sub(*t) < u64::from(pianino_preview::RATE) / 2
                }) {
                    match (grade, delta) {
                        (Grade::Wrong, _) => "Лишняя нота".to_owned(),
                        (_, Some(ms)) => format!(
                            "{} {ms:+.0} мс",
                            if grade == Grade::Perfect {
                                "Точно"
                            } else {
                                "Попадание"
                            }
                        ),
                        _ => String::new(),
                    }
                } else {
                    format!("Серия {}", score.combo)
                };
                format!(
                    "{level} · {speed}%    /    {hits} из {total}    /    {} очк.    /    {detail}",
                    score.points
                )
            }
            Phase::Finished => {
                if self.hints {
                    if let Some(fact) = s.message() {
                        return fact.to_owned();
                    }
                }
                format!("{level} · {speed}%    /    Сыграно {hits} из {total}")
            }
            Phase::Stopped | Phase::Stopping => format!(
                "{}   /   {speed}%   /   Тренировка прервана",
                s.ceiling().label()
            ),
            _ => {
                let extra = if count {
                    "   ·   Отсчёт 3 с"
                } else {
                    ""
                };
                format!("{level}   /   {speed}%  PgUp PgDn   /   Первая клавиша  {cue}{extra}")
            }
        }
    }
}
