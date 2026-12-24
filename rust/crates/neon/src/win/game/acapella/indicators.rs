//! Shared, read-only state semantics for the Neon view and UI Automation.
//! Device enumeration is evidence of presence, not successful audio output.
use pianino_neon::acapella::{
    launch::Stage,
    live::{Phase, Snapshot},
    profile::Mode,
};
use pianino_output::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Neutral,
    Active,
    Error,
}

pub(crate) struct Cell {
    pub id: &'static str,
    pub label: &'static str,
    pub value: &'static str,
    pub tone: Tone,
}

pub(super) fn check_inventory(
    vocal: &str,
    monitor: Option<&str>,
    outputs: Option<&[(String, String)]>,
) -> Result<(), &'static str> {
    let Some(outputs) = outputs else {
        // The actual worker must still validate and open the endpoints.
        return Ok(());
    };
    let available = |id: &str| outputs.iter().any(|(key, _)| key == id);
    if !available(vocal) {
        return Err("Выход MP3 недоступен. Обновите список аудиоустройств.");
    }
    if monitor.is_some_and(|id| !available(id)) {
        return Err("Монитор недоступен. Обновите список или отключите монитор.");
    }
    Ok(())
}

fn audio(
    vocal: Option<&str>,
    monitor: Option<&str>,
    outputs: Option<&[(String, String)]>,
    snapshot: Option<&Snapshot>,
    owns_output: bool,
) -> (&'static str, Tone) {
    use Tone::*;
    if let Some(s) = snapshot {
        if s.audio == State::Failed {
            return ("Ошибка", Error);
        }
        if owns_output {
            match s.phase {
                Phase::Preparing => return ("Проверяем", Neutral),
                Phase::AwaitingStart => return ("Подготовлен", Active),
                Phase::Running(_) if !s.cleanup_confirmed => return ("Открыт", Active),
                _ => {}
            }
        }
    }
    let Some(vocal) = vocal else {
        return ("Не выбран", Error);
    };
    if check_inventory(vocal, monitor, outputs).is_err() {
        ("Недоступен", Error)
    } else if outputs.is_some() {
        ("Найден", Neutral)
    } else {
        ("Не проверен", Neutral)
    }
}

pub(super) fn cells(
    mode: Mode,
    snapshot: Option<&Snapshot>,
    owns_output: bool,
    vocal: Option<&str>,
    monitor: Option<&str>,
    outputs: Option<&[(String, String)]>,
) -> [Cell; 5] {
    use Tone::*;
    let cell = |id, label, (value, tone)| Cell {
        id,
        label,
        value,
        tone,
    };
    let running =
        snapshot.is_some_and(|s| matches!(s.phase, Phase::Running(Stage::Playing | Stage::Paused)));
    let error = snapshot.is_some_and(|s| s.error.is_some());
    [
        cell(
            "mic",
            "MIC · приложение",
            if snapshot.is_some_and(|s| s.voice_held) {
                ("Удерживается", Active)
            } else {
                ("Отпущен", Neutral)
            },
        ),
        cell(
            "midi",
            "MIDI",
            if snapshot.is_some_and(|s| s.midi_done) {
                ("Завершён", Neutral)
            } else if running {
                (
                    if mode == Mode::Automatic {
                        "Активен"
                    } else {
                        "Ориентир"
                    },
                    Active,
                )
            } else {
                ("Ожидание", Neutral)
            },
        ),
        cell(
            "vocal",
            "VOCAL",
            match snapshot.map(|s| s.audio) {
                Some(State::Playing) => ("Воспроизведение", Active),
                Some(State::Paused) => ("Пауза", Neutral),
                Some(State::Finished) => ("Завершён", Neutral),
                Some(State::Failed) => ("Ошибка", Error),
                _ => ("Ожидание", Neutral),
            },
        ),
        cell(
            "audio",
            "AUDIO",
            audio(vocal, monitor, outputs, snapshot, owns_output),
        ),
        cell(
            "sync",
            "SYNC",
            if error {
                ("Ошибка", Error)
            } else if snapshot.is_some_and(|s| s.seeking) {
                ("Перемотка", Neutral)
            } else if snapshot.is_some_and(|s| s.waiting) {
                ("Аккорд", Active)
            } else if running {
                ("Общая шкала", Active)
            } else if owns_output {
                ("Подготовка", Neutral)
            } else {
                ("Не начато", Neutral)
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_presence_is_not_a_live_audio_claim() {
        let rows = vec![("cable".into(), "Cable".into())];
        assert_eq!(
            audio(None, None, None, None, false),
            ("Не выбран", Tone::Error)
        );
        assert_eq!(
            audio(Some("cable"), None, None, None, false),
            ("Не проверен", Tone::Neutral)
        );
        assert_eq!(
            audio(Some("cable"), None, Some(&rows), None, false),
            ("Найден", Tone::Neutral)
        );
        assert_eq!(
            audio(Some("cable"), Some("monitor"), Some(&rows), None, false),
            ("Недоступен", Tone::Error)
        );
        assert!(check_inventory("cable", None, None).is_ok());
        assert!(check_inventory("cable", None, Some(&rows)).is_ok());
        assert!(check_inventory("missing", None, Some(&rows)).is_err());
        assert!(check_inventory("cable", Some("monitor"), Some(&rows)).is_err());

        let mut s = Snapshot {
            phase: Phase::AwaitingStart,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        assert_eq!(
            audio(Some("cable"), None, None, Some(&s), true),
            ("Подготовлен", Tone::Active)
        );
        assert_eq!(
            audio(Some("cable"), None, None, Some(&s), false),
            ("Не проверен", Tone::Neutral)
        );
        s.audio = State::Failed;
        assert_eq!(
            audio(Some("cable"), None, Some(&rows), Some(&s), false),
            ("Ошибка", Tone::Error)
        );
    }

    #[test]
    fn idle_and_manual_indicators_do_not_claim_automatic_playback_or_sync() {
        let idle = cells(Mode::Automatic, None, false, None, None, None);
        assert_eq!(
            idle.map(|c| c.tone),
            [
                Tone::Neutral,
                Tone::Neutral,
                Tone::Neutral,
                Tone::Error,
                Tone::Neutral
            ]
        );
        let s = Snapshot {
            phase: Phase::Running(Stage::Playing),
            voice_held: true,
            audio: State::Playing,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let manual = cells(Mode::Continuous, Some(&s), true, Some("cable"), None, None);
        assert_eq!(manual[1].value, "Ориентир");
        assert!(manual.iter().all(|c| c.tone == Tone::Active));
        let auto = cells(Mode::Automatic, Some(&s), true, Some("cable"), None, None);
        assert_eq!(auto[1].value, "Активен");
        let mut failed = s;
        failed.error = Some("fixture".into());
        assert_eq!(
            cells(
                Mode::Automatic,
                Some(&failed),
                false,
                Some("cable"),
                None,
                None
            )[4]
            .tone,
            Tone::Error
        );
    }
}
