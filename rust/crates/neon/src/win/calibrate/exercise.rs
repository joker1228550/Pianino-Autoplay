//! Independent of the P04 audio and screen estimates. No automatic save.
use super::*;
use crate::keys::Mapping;
use crate::skill_test::surface::{self, Action, Stage, View};
use crate::skill_test::{ResultCard, Run};
use pianino_assist::fixed::Skill;

pub struct Selection {
    pub skill: Skill,
    path: PathBuf,
    bytes: Vec<u8>,
    devices: String,
}

pub fn load_skill(path: &Path) -> Result<(Skill, Vec<u8>), String> {
    let bytes = read_file(path, Skill::LIMIT)?;
    let skill = Skill::decode(&bytes)?;
    if !skill.compatible_layout(&Mapping::Virtual.record_keys()) {
        return Err("Профиль навыков несовместим с раскладкой Virtual Piano.".into());
    }
    Ok((skill, bytes))
}

fn choose(hwnd: Handle, app: &App) -> Result<Option<Selection>, String> {
    let devices = keyboards();
    let Some(path) = document::pick_skill(hwnd, app.ci)? else {
        return Ok(None);
    };
    let (skill, bytes) = load_skill(&path)?;
    Ok(Some(Selection {
        skill,
        path,
        bytes,
        devices,
    }))
}

fn activate(app: &mut App) -> Result<(), &'static str> {
    if !available(app) || !app.focused {
        return Err("Вернитесь к раскладке Virtual Piano.");
    }
    let Page::Choice(next) = &app.calibration.exercise else {
        return Err("Сначала выберите профиль.");
    };
    let profile = if let Some(next) = next {
        if next.devices != keyboards() {
            return Err("Состав клавиатур изменился. Выберите профиль снова.");
        }
        let (_, bytes) = load_skill(&next.path).map_err(|_| "Профиль больше недоступен.")?;
        if bytes != next.bytes {
            return Err("Файл изменился. Откройте его заново и проверьте значения.");
        }
        Some(crate::assist_preferences::Profile::read(bytes)?)
    } else {
        None
    };
    app.assist_preferences.retry_read()?;
    app.assist_preferences.select_profile(profile)?;
    let skill = app.assist_preferences.settings().skill();
    let message = if skill.is_some() {
        "Профиль сохранён для следующего полуавтоматического исполнения Virtual Piano; нажмите Старт."
    } else {
        "Возвращены базовые настройки. Файлы профилей сохранены."
    };
    if let Some(t) = app.practice.as_mut() {
        t.skill = skill;
        t.notice = Some(message);
    } else {
        app.hud_error = Some(message.into());
    }
    Ok(())
}

#[derive(Default)]
pub enum Page {
    #[default]
    Ready,
    Choice(Option<Box<Selection>>),
    Playing(Box<Run>, Instant),
    Review(ResultCard),
    Rejected(&'static str),
}

impl Page {
    pub fn stage(&self) -> Stage {
        match self {
            Self::Ready => Stage::Ready,
            Self::Choice(_) => Stage::Choice,
            Self::Playing(..) => Stage::Playing,
            Self::Review(_) => Stage::Review,
            Self::Rejected(_) => Stage::Rejected,
        }
    }
}

pub fn view(app: &App, width: i32, height: i32) -> View {
    View {
        width,
        height,
        stage: app.calibration.exercise.stage(),
        assist: app.practice.is_some(),
        profile: app.practice.as_ref().is_some_and(|t| t.skill.is_some()),
    }
}

pub fn action_available(app: &App, action: Action) -> bool {
    app.calibration.step == Step::Skill
        && app
            .calibration
            .exercise
            .stage()
            .actions(
                app.practice.is_some(),
                app.practice.as_ref().is_some_and(|t| t.skill.is_some()),
            )
            .contains(&action)
        && (!matches!(
            action,
            Action::Start | Action::OpenProfile | Action::ApplyProfile | Action::SaveResult
        ) || app.focused && available(app))
}

pub fn action_label(app: &App, action: Action) -> String {
    if action == Action::Retry {
        app.keys.caption(sc::CAL, action.key(), "Повторить")
    } else {
        action.label(app.practice.is_some()).into()
    }
}

pub fn accessibility_action(hwnd: Handle, app: &mut App, action: Action) -> bool {
    if !action_available(app, action) {
        return false;
    }
    // The same owner command as Enter/Escape and the painted pointer target.
    // No profile, result, timer or key response is manufactured by UIA.
    app.focus = None;
    super::command(hwnd, app, action.key());
    true
}

pub fn hint(app: &App) -> String {
    let p = &app.calibration;
    match &p.exercise {
        Page::Ready => {
            if !p.message.is_empty() {
                p.message.clone()
            } else if let Some(skill) = app.practice.as_ref().and_then(|t| t.skill.as_ref()) {
                format!("Активный профиль    {:+.2} мс", skill.offset_ms()).replace('.', ",")
            } else if app.practice.is_none() {
                "Пройдите тест и сохраните профиль; выбрать его можно в настройке Assist.".into()
            } else {
                "Базовые настройки. Можно открыть сохранённый профиль или пройти тест.".into()
            }
        }
        Page::Choice(_) => {
            "Для следующей фиксированной или адаптивной партии Virtual Piano.".into()
        }
        Page::Playing(..) => "Играйте слева при вспышке. Справа показаны следующие клавиши.".into(),
        Page::Review(_) if !p.message.is_empty() => p.message.clone(),
        Page::Review(_) if app.practice.is_some() => {
            "Новая копия в Practice/Skills применится при следующем старте Assist.".into()
        }
        Page::Review(_) => {
            "Новая копия в Practice/Skills. Выберите её в настройке Assist перед игрой.".into()
        }
        Page::Rejected(_) => "Прежний профиль сохранён.".into(),
    }
}

pub fn description(app: &App) -> String {
    match &app.calibration.exercise {
        Page::Ready => [
            surface::READY_COUNT,
            surface::READY_TITLE,
            surface::READY_KEYS,
            surface::READY_CHORDS,
        ]
        .join("\n"),
        Page::Choice(Some(_)) => "ПРОФИЛЬ НАВЫКОВ\nПодключить профиль?".into(),
        Page::Choice(None) => "ПРОФИЛЬ НАВЫКОВ\nВернуться к базовым настройкам?".into(),
        Page::Playing(run, _) => format!(
            "Верно   {} / {}     Лишних   {}",
            run.correct(),
            crate::skill_test::COUNT,
            run.wrong
        ),
        Page::Review(card) => format!(
            "РЕЗУЛЬТАТ ТЕСТА\nВерно   {} / {}      Лишних нажатий   {}",
            card.correct,
            crate::skill_test::COUNT,
            card.wrong
        ),
        Page::Rejected(reason) => format!("Повторите тест\n{reason}"),
    }
}

pub fn available(app: &App) -> bool {
    !app.calibration.busy() && can_open(app)
}

/// Only the explicit calibration-to-assessment handoff may wait for its
/// retiring audio worker. Eligibility is checked before cancellation and
/// again after the join; unavailable layouts or sources remain untouched.
pub fn can_open(app: &App) -> bool {
    app.keyboard == Mapping::Virtual
        && source::eligible_for_assessment(app)
        && !app.player.read().0.busy()
        && !app.book.open
        && app.pending.is_none()
        && !app.game.open
        && app.game.active.is_none()
        && !app.sound.open
        && app.midi.step == 0
}

pub fn metric(app: &App, index: usize) -> isize {
    let p = &app.calibration;
    if index == 404 {
        return app
            .practice
            .as_ref()
            .and_then(|t| t.skill.as_ref())
            .map_or(-1, |s| (s.offset_ms() * 1000.).round() as isize);
    }
    if p.step != Step::Skill {
        return 0;
    }
    match (&p.exercise, index) {
        (Page::Ready, 400) => 1,
        (Page::Choice(Some(_)), 400) => 5,
        (Page::Choice(None), 400) => 6,
        (_, 405) => isize::from(!p.message.is_empty()),
        (Page::Playing(..), 400) => 2,
        (Page::Review(_), 400) => 3,
        (Page::Rejected(_), 400) => 4,
        (Page::Playing(_, start), 401) => start.elapsed().as_millis() as isize,
        (Page::Playing(run, _), 402) => run.correct() as isize,
        (Page::Review(c), 402) => c.correct as isize,
        (Page::Review(c), 403) => c.width as isize,
        _ => 0,
    }
}

pub fn open(hwnd: Handle, app: &mut App) {
    poll_completed(hwnd, app);
    if !can_open(app) {
        return;
    }
    if app.calibration.busy() {
        close(hwnd, app);
        // This is the explicit request to enter the key test, not a Start.
        // Recheck its full availability only after the old stream is joined.
        app.calibration.assessment_after_worker = true;
        app.hud_error = Some(CLOSING.into());
        return;
    }
    // Retire a pending click or visual cue before starting the key test.
    close(hwnd, app);
    app.calibration.step = Step::Skill;
    app.shifts = 0;
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub fn edge(app: &mut App, scan: isize, shift: bool, down: bool) -> bool {
    let Page::Playing(run, start) = &mut app.calibration.exercise else {
        return false;
    };
    if !app.focused || app.keyboard != Mapping::Virtual {
        return false;
    }
    let Some(base) = Mapping::Virtual
        .pitch(scan, false)
        .and_then(|p| Mapping::Virtual.label(p))
    else {
        return false;
    };
    let key = base.as_bytes()[0].to_ascii_uppercase();
    let pitch = Mapping::Virtual.pitch(scan, shift).unwrap_or(0);
    if !down || scan & (1 << 30) == 0 {
        run.observe(key, pitch, down, start.elapsed().as_secs_f64() * 1000.);
    }
    true
}

pub(super) fn update(hwnd: Handle, app: &mut App) {
    let p = &mut app.calibration;
    if let Page::Playing(run, start) = &p.exercise {
        if start.elapsed().as_secs_f64() * 1000. >= run.end
            && let Page::Playing(run, _) = std::mem::take(&mut p.exercise)
        {
            p.exercise = match run.finish() {
                Ok(card) => Page::Review(card),
                Err(msg) => Page::Rejected(msg),
            };
            schedule(hwnd, p);
        }
        invalidate(hwnd);
    }
}

fn save(app: &mut App) -> Result<(), &'static str> {
    if !available(app) || !app.focused {
        return Err("Вернитесь к раскладке Virtual Piano.");
    }
    let Page::Review(card) = &app.calibration.exercise else {
        return Err("Нет результата.");
    };
    let dir = if app.ci {
        std::env::var_os("PIANINO_PRACTICE_DIR").map(std::path::PathBuf::from)
    } else {
        sc::location().map(|p| p.with_file_name("Practice"))
    }
    .ok_or("Папка Practice недоступна.")?;
    let now = crate::session::attempts::clock();
    let utc = crate::session::attempts::skill_date(now)?;
    let selected = crate::assist_preferences::Profile::read(card.encode(&utc).into_bytes())?;
    card.save(&dir, now, &utc)?;
    app.assist_preferences.retry_read()?;
    app.assist_preferences.select_profile(Some(selected)).map_err(|_| {
        "Профиль сохранён в Practice/Skills, но выбрать его не удалось. Прежний выбор сохранён; проверьте папку настроек."
    })?;
    if let Some(t) = app.practice.as_mut() {
        t.skill = app.assist_preferences.settings().skill();
        t.notice = Some(
            "Профиль сохранён в Practice/Skills и выбран для следующих исполнений Virtual Piano. Текущий результат не изменён.",
        );
    } else {
        app.hud_error = Some("Профиль сохранён в Practice/Skills и выбран. Откройте композицию для следующего исполнения Virtual Piano.".into());
    }
    Ok(())
}

pub(super) fn command(hwnd: Handle, app: &mut App, key: usize) {
    if matches!(key, 13 | 32)
        && let Some(action) = app
            .calibration
            .exercise
            .stage()
            .actions(
                app.practice.is_some(),
                app.practice.as_ref().is_some_and(|t| t.skill.is_some()),
            )
            .into_iter()
            .find(|action| app.focus == Some(action.focus()))
    {
        // UIA focus names an actual footer control. Enter on Cancel must
        // keep its meaning instead of falling through to the default Start.
        accessibility_action(hwnd, app, action);
        return;
    }
    match (&app.calibration.exercise, key) {
        (Page::Ready, 0x25) if app.focused && app.practice.is_some() => {
            app.calibration.message.clear();
            match choose(hwnd, app) {
                Ok(Some(next)) => {
                    app.calibration.exercise = Page::Choice(Some(Box::new(next)));
                }
                Ok(None) => {}
                Err(e) => app.calibration.message = e,
            }
        }
        (Page::Ready, 0x27) if app.practice.as_ref().is_some_and(|t| t.skill.is_some()) => {
            app.calibration.message.clear();
            app.calibration.exercise = Page::Choice(None);
        }
        (Page::Choice(_), 13) => match activate(app) {
            Ok(()) => {
                close(hwnd, app);
                return;
            }
            Err(e) => {
                app.calibration.exercise = Page::Ready;
                app.calibration.message = e.to_string();
            }
        },
        (Page::Ready, 13) if app.focused => {
            app.calibration.message.clear();
            app.shifts = 0;
            app.calibration.exercise = Page::Playing(Box::new(Run::new()), Instant::now());
        }
        (Page::Rejected(_) | Page::Review(_), 0x52) => {
            app.calibration.exercise = Page::Ready;
            app.calibration.message.clear();
        }
        (Page::Review(_), 13) => match save(app) {
            Ok(()) => {
                close(hwnd, app);
                return;
            }
            Err(e) => app.calibration.message = e.to_string(),
        },
        _ => return,
    }
    schedule(hwnd, &mut app.calibration);
    invalidate(hwnd);
}
