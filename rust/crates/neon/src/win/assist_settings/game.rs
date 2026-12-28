//! Ordinary UI owner. Only the outer Studio pump publishes liveness. The
//! retained settings window blocks source edits until the child has returned
//! its final observation; a UI result never becomes a local scoring journal.
use super::*;
use pianino_neon::acapella::{game_performance_live as live, profile::Mode};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReviewTarget {
    pub root: PathBuf,
    pub link: crate::session::attempts::catalog::link::ReviewLink,
}

pub(super) struct Run {
    job: Option<live::Job>,
    strip: Option<crate::win::game::acapella::controls::Strip>,
    guide: live::guide::Guide,
    pub snapshot: live::Snapshot,
    preference_consumed: bool,
    review_root: Option<PathBuf>,
}

impl Run {
    pub fn start(
        prepared: crate::training::setup::game::Prepared,
        target: Selection,
        root: PathBuf,
        commands: MidiCommands,
        review: Option<live::archive::Destination>,
    ) -> Result<Self, String> {
        let mut strip = crate::win::game::acapella::controls::Strip::new(
            &target,
            keys::Mapping::Virtual,
            Mode::Continuous,
        )?;
        let review_root = review.as_ref().map(|destination| destination.root.clone());
        let job = live::Job::start(live::Request {
            diagnostic_root: root,
            payload: prepared.payload,
            target,
            commands,
            authorized: true,
            review,
        })?;
        strip.attach_assist(job.ui_handle());
        Ok(Self {
            snapshot: job.snapshot(),
            job: Some(job),
            strip: Some(strip),
            guide: prepared.guide,
            preference_consumed: false,
            review_root,
        })
    }

    pub fn finished(&self) -> bool {
        self.job.is_none()
    }

    pub fn saved_review(&self) -> Option<ReviewTarget> {
        if !self.finished() {
            return None;
        }
        let saved = self.snapshot.saved_review()?;
        let summary = self.snapshot.summary;
        let link = crate::session::attempts::catalog::link::ReviewLink::game(
            crate::session::attempt_review::Receipt {
                id: saved.id,
                digest: saved.digest,
                bytes: saved.bytes,
            },
            crate::session::attempt_review::Context {
                source_digest: summary.source_digest,
                project_digest: summary.project_digest,
                input_digest: summary.input_digest,
            },
            self.snapshot.saved_review_plan_digest()?,
        )
        .ok()?;
        Some(ReviewTarget {
            root: self.review_root.clone()?,
            link,
        })
    }

    fn accept_preference(&mut self) -> bool {
        if !self.snapshot.started || self.preference_consumed {
            return false;
        }
        self.preference_consumed = true;
        true
    }

    pub fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop();
        }
    }

    pub fn poll(&mut self, current_source: bool) -> bool {
        let before = self.snapshot.clone();
        if let Some(job) = &self.job {
            let handle = job.ui_handle();
            if !current_source {
                handle.fail("Исходная партия или настройки изменились. Исполнение остановлено.");
            } else if !handle.stopping() {
                let _ = handle.pulse(self.snapshot.summary.digest, Instant::now());
            }
            self.snapshot = job.snapshot();
            if let Some(strip) = &mut self.strip
                && let Err(error) = strip.sync_assist(&self.snapshot, &self.guide)
            {
                handle.fail(error);
            }
            if job.finished() {
                self.snapshot = self
                    .job
                    .take()
                    .expect("owned Game Assist")
                    .finish_with_snapshot();
                self.strip = None;
            }
        }
        before != self.snapshot
    }

    pub fn status(&self) -> String {
        let s = &self.snapshot;
        let score = s.progress.map(|p| p.score());
        let score_text = score.map_or_else(String::new, |score| {
            format!(
                "{} очк. · Комбо {} · ×{} · попаданий {} · пропусков {} · лишних {}",
                score.points,
                score.combo,
                pianino_assist::multiplier(score.combo),
                score.results.hits(),
                score.results.miss,
                score.results.wrong,
            )
        });
        if s.phase == live::Phase::Closed {
            let outcome = if s.completed() {
                "Исполнение завершено."
            } else if matches!(s.terminal, Some(live::Terminal::NotStarted)) {
                "Исполнение не запускалось."
            } else {
                "Исполнение остановлено."
            };
            let cleanup = if s.cleanup_confirmed() {
                "Завершение владельца подтверждено."
            } else {
                "Освобождение клавиш не подтверждено. Повторный запуск заблокирован."
            };
            return format!(
                "{outcome} {cleanup}\n{score_text}\n{}\n{}",
                s.error.as_deref().unwrap_or(""),
                match &s.review {
                    live::archive::Publication::Saved { .. } =>
                        "Игровой разбор сохранён. Нажмите «Открыть разбор», чтобы увидеть эту попытку.",
                    live::archive::Publication::Failed(error) => error.as_str(),
                    live::archive::Publication::Unavailable => s
                        .terminal
                        .as_ref()
                        .and_then(|terminal| {
                            if let live::Terminal::Returned(result) = terminal {
                                result.archive_error()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(""),
                },
            );
        }
        let phase = match s.phase {
            live::Phase::Preparing => {
                "Подготавливаем выбранную партию и независимый игровой процесс…"
            }
            live::Phase::AwaitingStart => {
                "Перейдите в выбранное окно, сядьте за пианино, затем нажмите «Старт» на панели или выбранную клавишу старта."
            }
            live::Phase::Arming => "Проверяем окно, ввод и право исполнения…",
            live::Phase::Playing => {
                "Играйте свою партию. Программа исполняет только сопровождение."
            }
            live::Phase::Cleaning => {
                "Останавливаем исполнение и ждём подтверждения освобождения клавиш…"
            }
            live::Phase::Closed => unreachable!(),
        };
        format!("{phase}\n{score_text}")
    }
}

impl Panel {
    pub(super) fn is_game(&self) -> bool {
        self.input.place == studio_mode::Place::Game
    }

    pub(super) fn game_busy(&self) -> bool {
        self.game_requested || self.game.as_ref().is_some_and(|game| !game.finished())
    }

    pub(super) fn game_retry_allowed(&self) -> bool {
        !self.game_busy()
            && self
                .game
                .as_ref()
                .is_none_or(|game| game.snapshot.cleanup_confirmed())
    }

    /// A result belongs to its exact frozen attempt. Once the user edits a
    /// cleanly finished draft, showing that old result would mislabel the new
    /// preview. An unconfirmed cleanup must remain visible and block retry.
    pub(super) fn clear_game_result(&mut self) {
        if self
            .game
            .as_ref()
            .is_some_and(|game| game.finished() && game.snapshot.cleanup_confirmed())
        {
            self.game = None;
            self.game_warning = None;
            self.review_requested = None;
        }
    }

    pub(super) fn refresh_targets(&mut self) {
        match selectable_windows() {
            Ok(targets) => {
                self.target = self.target.as_ref().and_then(|old| {
                    targets
                        .iter()
                        .find(|target| target.same_window(old))
                        .cloned()
                });
                self.targets = targets;
                self.target_error = self
                    .targets
                    .is_empty()
                    .then(|| "Игровых окон нет. Откройте игру и нажмите «Обновить».".into());
            }
            Err(error) => {
                self.targets.clear();
                self.target = None;
                self.target_error = Some(error);
            }
        }
        let selector = child(self.hwnd, TARGET);
        unsafe {
            SendMessageW(selector, 0x14b, 0, 0);
            SendMessageW(
                selector,
                0x143,
                0,
                wide("Выберите игровое окно").as_ptr() as isize,
            );
            for target in &self.targets {
                SendMessageW(selector, 0x143, 0, wide(&target.label()).as_ptr() as isize);
            }
            let selected = self
                .target
                .as_ref()
                .and_then(|current| {
                    self.targets
                        .iter()
                        .position(|target| target.same_window(current))
                })
                .map_or(0, |index| index + 1);
            SendMessageW(selector, 0x14e, selected, 0);
        }
    }

    /// WM_CLOSE requests cancellation; native destruction follows the join.
    pub(super) fn request_close(&mut self) -> bool {
        self.accepted = false;
        self.review_requested = None;
        self.game_requested = false;
        if let Some(game) = &self.game
            && !game.finished()
        {
            self.close_after_game = true;
            game.stop();
            self.update();
            return false;
        }
        true
    }

    pub(super) fn poll_game(&mut self) {
        if !self.is_game() {
            return;
        }
        let current = APP.with(|slot| {
            slot.try_borrow()
                .is_ok_and(|slot| slot.as_ref().is_some_and(|app| self.input.matches(app)))
        });
        if self.game_requested {
            self.game_requested = false;
            self.clear_game_result();
            let result = (|| {
                if !current || !modal_owner::open_for(self.hwnd) {
                    return Err(
                        "Партия или настройки изменились. Откройте настройку Assist ещё раз."
                            .into(),
                    );
                }
                if self.ci {
                    return Err("В диагностическом режиме доступен расчёт партии; игровой ввод не запускается.".into());
                }
                let target = self
                    .target
                    .as_ref()
                    .and_then(Selection::refresh)
                    .ok_or("Выбранное игровое окно больше недоступно. Обновите список.")?;
                let root = music::directory(self.ci)
                    .ok_or("Папка музыки недоступна.")?
                    .join("P09");
                let prepared = std::mem::replace(
                    &mut self.preview,
                    Err("Партия передана игровому процессу.".into()),
                )?;
                let Prepared::Game(prepared) = prepared else {
                    return Err("Подготовлена локальная партия вместо игровой.".into());
                };
                let review = sc::location().map(|path| live::archive::Destination {
                    root: path.with_file_name("Practice"),
                    title: self.input.title.clone(),
                });
                Run::start(*prepared, target, root, self.input.game_commands, review)
            })();
            match result {
                Ok(game) => {
                    self.game = Some(game);
                }
                Err(error) => {
                    self.preview = self.input.prepare(self.choice);
                    self.target_error = Some(error);
                }
            }
            self.update();
        }
        let changed = self.game.as_mut().is_some_and(|game| game.poll(current));
        if self.game.as_mut().is_some_and(Run::accept_preference) {
            self.game_warning = remember(
                self.ci,
                self.input.place,
                &self.remembered,
                self.input.keyboard,
                preferences::Selection {
                    choice: self.choice,
                    hints: self.input.hints,
                },
            )
            .err();
            if self.game_warning.is_none() {
                // A retained window may start another attempt. Its next save
                // must compare against the just-accepted disk snapshot.
                self.remembered = preferences_for(self.ci, self.input.place);
            }
        }
        if changed {
            if self.game.as_ref().is_some_and(Run::finished) {
                self.preview = self.input.prepare(self.choice);
            }
            self.update();
        }
        if self.close_after_game && self.game.as_ref().is_none_or(Run::finished) {
            modal_owner::request(self.hwnd);
        }
    }
}
