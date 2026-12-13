//! The desktop reads the native queue protocol rather than reimplementing
//! its disk format. A stale or malformed snapshot never enables a write.
use std::collections::BTreeMap;

const BAD: &str = "Не удалось подтвердить состояние очереди. Обновите список.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Incomplete,
    Queued,
    Running,
    CancelPending,
    Ready,
    NoNotes,
    Failed,
    Cancelled,
    Interrupted,
    TimedOut,
}

impl Phase {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "preparation-incomplete" => Self::Incomplete,
            "queued" => Self::Queued,
            "running-or-interrupted" => Self::Running,
            "cancel-requested" => Self::CancelPending,
            "ready" => Self::Ready,
            "no-notes" => Self::NoNotes,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "interrupted" => Self::Interrupted,
            "timed-out" => Self::TimedOut,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Incomplete => "Подготовка не завершена",
            Self::Queued => "Ожидает запуска",
            Self::Running => "Запущено или прервано",
            Self::CancelPending => "Запрошена отмена",
            Self::Ready => "Готово · нужна проверка",
            Self::NoNotes => "Ноты не найдены",
            Self::Failed => "Ошибка",
            Self::Cancelled => "Отменено",
            Self::Interrupted => "Прервано",
            Self::TimedOut => "Истекло время",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub attempt: Option<u32>,
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Run,
    Cancel,
    Recover,
    Retry,
    Verify,
}

impl Action {
    pub fn command(self) -> &'static str {
        match self {
            Self::Run => "--recognition-run",
            Self::Cancel => "--recognition-cancel",
            Self::Recover => "--recognition-recover",
            Self::Retry => "--recognition-retry",
            Self::Verify => "--recognition-check-result",
        }
    }
}

impl Job {
    pub fn allows(&self, action: Action, owned_worker: bool) -> bool {
        let Some(n) = self.attempt else {
            return false;
        };
        match action {
            Action::Run => !owned_worker && n > 0 && self.phase == Phase::Queued,
            Action::Cancel => n > 0 && matches!(self.phase, Phase::Queued | Phase::Running),
            Action::Recover => {
                !owned_worker
                    && n > 0
                    && matches!(self.phase, Phase::Running | Phase::CancelPending)
            }
            Action::Retry => {
                !owned_worker
                    && n < 64
                    && matches!(
                        self.phase,
                        Phase::Incomplete
                            | Phase::NoNotes
                            | Phase::Failed
                            | Phase::Cancelled
                            | Phase::Interrupted
                            | Phase::TimedOut
                    )
            }
            Action::Verify => !owned_worker && n > 0 && self.phase == Phase::Ready,
        }
    }
}

fn hex(s: &str, length: usize) -> bool {
    s.len() == length
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn hash(s: &str, name: &str) -> Result<String, &'static str> {
    let prefix = format!("{name}=");
    let mut values = s.lines().filter_map(|line| line.strip_prefix(&prefix));
    let value = values.next().filter(|v| hex(v, 64)).ok_or(BAD)?;
    if values.next().is_some() {
        return Err(BAD);
    }
    Ok(value.to_owned())
}

pub fn parse(s: &str) -> Result<Vec<Job>, &'static str> {
    let mut lines = s.lines();
    if lines.next() != Some("PIANINO-NATIVE-RECOGNITION-QUEUE-1")
        || lines.next() != Some("startup=manual")
        || lines.next() != Some("live-worker=not-observed")
        || lines.next() != Some("input-integrity=check-on-run-or-check-result")
    {
        return Err(BAD);
    }
    let mut rows: BTreeMap<String, (Job, bool)> = BTreeMap::new();
    loop {
        let line = lines.next().ok_or(BAD)?;
        if line == "writes=none" {
            if lines.next().is_some() || rows.values().any(|(_, current)| !current) {
                return Err(BAD);
            }
            return Ok(rows.into_values().map(|(job, _)| job).collect());
        }
        let fields: Vec<_> = line.split(';').collect();
        let id = fields
            .first()
            .and_then(|x| x.strip_prefix("job="))
            .filter(|v| hex(v, 32))
            .ok_or(BAD)?;
        let (attempt, phase, current) = match fields.as_slice() {
            [_, "status=preparation-incomplete"] => (None, Phase::Incomplete, true),
            [_, "attempt=0", "status=preparation-incomplete"] => (Some(0), Phase::Incomplete, true),
            [_, attempt, status, current] => {
                let raw = attempt.strip_prefix("attempt=").ok_or(BAD)?;
                let n: u32 = raw.parse().map_err(|_| BAD)?;
                if !(1..=64).contains(&n) || n.to_string() != raw {
                    return Err(BAD);
                }
                let phase = Phase::parse(status.strip_prefix("status=").ok_or(BAD)?).ok_or(BAD)?;
                let current = match *current {
                    "current=true" => true,
                    "current=false" => false,
                    _ => return Err(BAD),
                };
                (Some(n), phase, current)
            }
            _ => return Err(BAD),
        };
        let job = Job {
            id: id.to_owned(),
            attempt,
            phase,
        };
        if let Some((old, was_current)) = rows.get(id) {
            if *was_current || old.attempt.and_then(|n| n.checked_add(1)) != attempt {
                return Err(BAD);
            }
        } else if attempt.is_some_and(|n| n > 1) || rows.len() >= 128 {
            return Err(BAD);
        }
        rows.insert(id.to_owned(), (job, current));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "PIANINO-NATIVE-RECOGNITION-QUEUE-1\nstartup=manual\nlive-worker=not-observed\ninput-integrity=check-on-run-or-check-result\n";
    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn current_attempt_and_unverified_state() {
        let s = format!(
            "{HEAD}job={ID};attempt=1;status=cancelled;current=false\njob={ID};attempt=2;status=queued;current=true\nwrites=none\n"
        );
        let rows = parse(&s).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].attempt, Some(2));
        assert!(rows[0].allows(Action::Run, false));
        assert!(!rows[0].allows(Action::Run, true));
        assert!(rows[0].allows(Action::Cancel, true));
        assert!(!rows[0].allows(Action::Verify, false));
        assert!(parse(&s.replace("current=false", "current=true")).is_err());
        assert!(parse(&s.replace("attempt=2", "attempt=3")).is_err());
        assert!(parse(&s.replace("current=true", "current=false")).is_err());
        assert!(parse(&s.replace("writes=none", "writes=some")).is_err());
        assert!(parse(&s.replace("status=queued", "status=unknown")).is_err());
    }

    #[test]
    fn incomplete_and_worker_permissions() {
        let s = format!("{HEAD}job={ID};status=preparation-incomplete\nwrites=none\n");
        let mut job = parse(&s).unwrap().remove(0);
        assert!(!job.allows(Action::Retry, false));
        job.attempt = Some(0);
        assert!(job.allows(Action::Retry, false));
        assert!(!job.allows(Action::Cancel, false));
        job.attempt = Some(64);
        assert!(!job.allows(Action::Retry, false));
        job.phase = Phase::Running;
        assert!(job.allows(Action::Recover, false));
        assert!(!job.allows(Action::Recover, true));
        assert!(job.allows(Action::Cancel, true));
        job.phase = Phase::Ready;
        assert!(job.allows(Action::Verify, false));
        assert!(!job.allows(Action::Retry, false));
    }

    #[test]
    fn hashes_are_exact_and_unambiguous() {
        let digest = "a".repeat(64);
        let s = format!("status=verified\nresult.sha256={digest}\nwrites=none\n");
        assert_eq!(hash(&s, "result.sha256").unwrap(), digest);
        assert!(hash(&format!("{s}{s}"), "result.sha256").is_err());
        assert!(hash(&s.to_uppercase(), "result.sha256").is_err());
    }
}
