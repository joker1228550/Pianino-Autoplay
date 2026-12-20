#[cfg(not(windows))]
use crate::manifest::Verified;
#[cfg(windows)]
use crate::signed::Verified;
use crate::{deployment::Selection, trial::Route};

pub const UNCONFIGURED: &str = "Канал обновлений не настроен. Доверенный издатель не задан. Локальная установка и запуск из этого комплекта недоступны.";
pub const INTERNAL: &str = "Внутренний проверочный комплект. Ключ создан только для CI; это не подпись издателя и не публичный выпуск.";

fn hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub anchor: String,
    pub profile: String,
    pub first: String,
    pub launcher: String,
}

impl Identity {
    pub fn frame(&self) -> String {
        format!(
            "PNSETUP1\n{}\n{}\n{}\n{}\n",
            self.anchor, self.profile, self.first, self.launcher
        )
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        let bad = "Повреждена привязка установки. Автоматическая замена профиля запрещена.";
        if bytes.len() > 131_400 {
            return Err(bad);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| bad)?;
        let fields: Vec<_> = text.split('\n').collect();
        let ["PNSETUP1", anchor, profile, first, launcher, ""] = fields.as_slice() else {
            return Err(bad);
        };
        if !hex(anchor, 64)
            || !hex(first, 64)
            || !hex(launcher, 64)
            || profile.is_empty()
            || profile.len() > 131_068
            || profile.len() % 4 != 0
            || !hex(profile, profile.len())
        {
            return Err(bad);
        }
        Ok(Self {
            anchor: (*anchor).into(),
            profile: (*profile).into(),
            first: (*first).into(),
            launcher: (*launcher).into(),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub identity: Option<Identity>,
    pub committed: bool,
    pub selection: Option<Selection>,
    pub route: Route,
    pub initialization_pending: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            identity: None,
            committed: false,
            selection: None,
            route: Route::Trial,
            initialization_pending: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    First,
    RetryFirst,
    Initialize,
    Offer,
    Continue,
    RetryUpdate,
    Settle,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::First => "Первичная установка и пробный запуск",
            Self::RetryFirst => "Повтор первого запуска по вашему подтверждению",
            Self::Initialize => "Завершение уже принятой установки",
            Self::Offer => "Установка следующей версии и пробный запуск",
            Self::Continue => "Продолжение подготовленного обновления",
            Self::RetryUpdate => "Повтор обновления по вашему подтверждению",
            Self::Settle => "Завершение решения по незавершённому обновлению",
        }
    }
}

pub fn action(snapshot: &Snapshot, release: &Verified) -> Result<Action, &'static str> {
    if snapshot.route == Route::Waiting {
        return Err(
            "Предыдущий запуск ещё не завершён. Закройте Pianino Studio и обновите состояние.",
        );
    }
    if let Some(selection) = &snapshot.selection {
        if let Some(pending) = &selection.pending {
            if pending != release {
                return Err(
                    "Сначала завершите уже подготовленное обновление. Выберите его сохранённый пакет.",
                );
            }
            return match snapshot.route {
                Route::Trial => Ok(Action::Continue),
                Route::RetryManually => Ok(Action::RetryUpdate),
                Route::Accepted | Route::Previous => Ok(Action::Settle),
                Route::Waiting => unreachable!(),
            };
        }
        if release.sequence <= selection.high_water
            || release.build == selection.current.build
            || release.package == selection.current.package
        {
            return Err(
                "Эта версия уже использована или её номер не выше принятого предела. Для возврата используйте отдельную кнопку.",
            );
        }
        return Ok(Action::Offer);
    }
    if let Some(identity) = &snapshot.identity
        && identity.first != release.package
    {
        return Err(
            "Незавершённая первая установка привязана к другому пакету. Продолжите её с тем же подписанным пакетом.",
        );
    }
    match snapshot.route {
        Route::Trial if !snapshot.initialization_pending => Ok(Action::First),
        Route::RetryManually if !snapshot.initialization_pending => Ok(Action::RetryFirst),
        Route::Accepted => Ok(Action::Initialize),
        _ => Err(
            "Первая установка не принята. Автоматическая смена версии в этом каталоге запрещена.",
        ),
    }
}

pub fn fresh(expected: &Snapshot, actual: &Snapshot) -> Result<(), &'static str> {
    if expected == actual {
        Ok(())
    } else {
        Err(
            "Состояние установки изменилось после проверки. Постройте новый план и подтвердите его.",
        )
    }
}

/// recover-installed authenticates the version which remains selected after
/// settle. A durable Ready may precede Activate; two failed attempts instead
/// remove the pending release and keep the old current version.
pub fn recovery_release(selection: &Selection, pending_route: Option<Route>) -> &Verified {
    if pending_route == Some(Route::Accepted) {
        selection.pending.as_ref().unwrap_or(&selection.current)
    } else {
        &selection.current
    }
}
