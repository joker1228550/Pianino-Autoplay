use super::{
    Detail, Receipt, Store, Summary, check, clock, difference, outcome, score, text, utc_ms,
};
use pianino_preview::practice::{Grade, ReviewMode, ReviewOutcome};
use std::{path::Path, sync::atomic::AtomicBool};

pub(crate) struct Opened {
    pub receipt: Receipt,
    pub detail: Box<Detail>,
    pub progress: String,
    pub compared: bool,
}

pub(super) fn comparable(current: &Detail, previous: &Detail) -> bool {
    current.snapshot.outcome == ReviewOutcome::Completed
        && previous.snapshot.outcome == ReviewOutcome::Completed
        && current.context == previous.context
        && current.snapshot.plan == previous.snapshot.plan
}

/// The selection owns the exact receipt shown by the catalogue. A changed
/// file cannot silently supply another performance or comparison. Candidate
/// archives are examined one at a time under the existing total store bound.
pub(crate) fn open_detail(
    root: &Path,
    receipt: &Receipt,
    rows: &[Summary],
    stop: &AtomicBool,
) -> Result<Opened, &'static str> {
    check(stop)?;
    let store = Store::open(root.join("AttemptReviews"))?;
    let detail = Box::new(store.load_cancellable(receipt, stop)?);
    let mut progress = if detail.snapshot.outcome == ReviewOutcome::Completed {
        "Предыдущей завершённой попытки с теми же исходником, правками, раскладкой, профилем, темпом, диапазоном и фактической помощью нет.".into()
    } else {
        "Попытка прервана. Полноценный ранг и сообщение об улучшении не присваиваются.".into()
    };
    let mut compared = false;
    if detail.snapshot.outcome == ReviewOutcome::Completed {
        let plan_digest = super::attempt_review::plan_identity(&detail.snapshot.plan)?;
        let mut candidates: Vec<_> = rows
            .iter()
            .filter(|row| {
                row.receipt.id != receipt.id
                    && row.outcome == ReviewOutcome::Completed
                    && row.context == detail.context
                    && row.mode == detail.snapshot.plan.mode
                    && row.plan_digest == plan_digest
                    && (row.created_ms, row.receipt.id) < (detail.created_ms, detail.id)
            })
            .collect();
        candidates.sort_unstable_by(|a, b| {
            b.created_ms
                .cmp(&a.created_ms)
                .then(b.receipt.id.cmp(&a.receipt.id))
        });
        let mut bytes = receipt.bytes;
        for previous in candidates {
            check(stop)?;
            bytes = match bytes.checked_add(previous.receipt.bytes) {
                Some(value) if value <= super::attempt_review::MAX_STORE_BYTES => value,
                _ => {
                    progress = "Предыдущие подробности превышают предел чтения. Выбранный разбор открыт; сравнение не выполнено.".into();
                    break;
                }
            };
            let previous = match store.load_cancellable(&previous.receipt, stop) {
                Ok(value) => value,
                Err(reason) => {
                    check(stop)?;
                    progress = format!("Сравнение не выполнено: {reason} Обновите историю.");
                    break;
                }
            };
            if comparable(&detail, &previous) {
                progress = difference(
                    &utc_ms(u128::from(previous.created_ms)),
                    previous.snapshot.score,
                    detail.snapshot.score,
                    "Полностью совпадают сохранённый план, источник, правки и профиль ввода; темп, диапазон, подсказки, поправка и фактическое распределение помощи одинаковы",
                );
                compared = true;
                break;
            }
        }
    }
    if detail.snapshot.plan.mode.is_game() {
        progress.push_str("\r\nИгровой разбор доступен для просмотра. Обучение открывайте отдельно по исходной композиции.");
    }
    check(stop)?;
    Ok(Opened {
        receipt: receipt.clone(),
        detail,
        progress,
        compared,
    })
}

impl Opened {
    pub fn learning_unavailable_hint(&self) -> &'static str {
        if self.detail.snapshot.plan.mode.is_game() {
            "Для новой игровой попытки закройте историю и откройте Assist в режиме «В игре»."
        } else {
            "Для повтора откройте ту же композицию без несохранённых изменений. Совместимость профиля проверяется в обучении."
        }
    }

    pub fn information(&self) -> String {
        let value = &self.detail;
        let snapshot = &value.snapshot;
        let plan = &snapshot.plan;
        let human = plan
            .targets
            .iter()
            .filter(|t| t.human && plan.range.contains(&t.start))
            .count();
        let program = plan
            .targets
            .iter()
            .filter(|t| !t.human && plan.range.contains(&t.start))
            .count();
        let mode = match plan.mode {
            ReviewMode::Adaptive => "Адаптивное исполнение",
            ReviewMode::Fixed => "Фиксированная партия",
            ReviewMode::Fragment => "Упражнение",
            ReviewMode::GameFixed => "Игровой Assist · отдельно от локальных рекордов",
            ReviewMode::GameAdaptive => "Адаптивный игровой Assist · фактическая помощь по фразам",
        };
        let rank = if snapshot.outcome == ReviewOutcome::Completed {
            snapshot
                .score
                .results
                .rank()
                .map_or_else(|| "нет данных".into(), |rank| format!("{rank:?}"))
        } else {
            "не присвоен".into()
        };
        let mut information = format!(
            concat!(
                "{}\r\n{} · {} · {} · темп {}%\r\n",
                "Участок {} — {} · уровень {} · потолок {}\r\n{} · ранг {}\r\n",
                "В участке: атаки игрока {} · атаки сопровождения {} · сохранённых событий {}\r\n",
                "Раскладка {} · подсказки {} · поправка {:+.6} мс\r\nРазбор {:032x}"
            ),
            text(&value.title, 1024),
            utc_ms(u128::from(value.created_ms)),
            outcome(snapshot.outcome),
            mode,
            plan.speed,
            clock(plan.range.start),
            clock(plan.range.end),
            plan.level.label(),
            plan.ceiling.label(),
            score(snapshot.score),
            rank,
            human,
            program,
            snapshot.events.len(),
            if plan.virtual_keys {
                "Virtual Piano"
            } else {
                "по сохранённому профилю ввода"
            },
            if plan.hints {
                "включены"
            } else {
                "выключены"
            },
            plan.offset_ms,
            value.id
        );
        if plan.mode == ReviewMode::GameAdaptive {
            information.push_str(&format!("\r\nПомощь по фразам ({}):", plan.phrases.len()));
            for (index, phrase) in plan.phrases.iter().take(32).enumerate() {
                let onset = plan.targets[phrase.start as usize].start;
                let reached = snapshot.outcome == ReviewOutcome::Completed
                    || (snapshot.reached_before_source.is_none()
                        && pianino_preview::scaled_frame(onset, plan.speed)
                            <= snapshot.reached_frame);
                information.push_str(&format!(
                    "\r\n{} · {} · {}{}",
                    index + 1,
                    clock(onset),
                    phrase.level.label(),
                    if reached {
                        ""
                    } else {
                        " · не исполнена"
                    },
                ));
            }
            if plan.phrases.len() > 32 {
                information.push_str(
                    "\r\nПоказаны первые 32 фразы; полное распределение сохранено в разборе.",
                );
            }
        }
        information
    }

    pub fn event_count(&self) -> usize {
        self.detail.snapshot.events.len()
    }

    pub fn event(&self, index: usize) -> Option<String> {
        let event = self.detail.snapshot.events.get(index)?;
        let grade = match event.grade {
            Grade::Perfect => "Идеально",
            Grade::Great => "Отлично",
            Grade::Good => "Хорошо",
            Grade::Miss => "Пропуск",
            Grade::Wrong => "Лишняя нота",
        };
        let expected = event
            .expected_frame
            .map_or_else(|| "нет ожидаемой ноты".into(), clock);
        let actual = event.actual_source_frame().map_or_else(
            || "не нажата".into(),
            |frame| {
                format!(
                    "{}{}",
                    if frame < 0 { "−" } else { "" },
                    clock(frame.unsigned_abs())
                )
            },
        );
        let pitch = |value: Option<u8>| value.map_or_else(|| "—".into(), |value| value.to_string());
        let error = event
            .error_ms
            .map_or_else(String::new, |error| format!(" · ошибка {error:+.3} мс"));
        Some(format!(
            "{} / {} · {} · ожидалось {} · нажатие {} · MIDI {} → {}{}",
            index + 1,
            self.event_count(),
            grade,
            expected,
            actual,
            pitch(event.expected_pitch),
            pitch(event.actual_pitch),
            error
        ))
    }
}
