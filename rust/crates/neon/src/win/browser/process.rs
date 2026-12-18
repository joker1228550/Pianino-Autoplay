//! Process kinds from the pinned WebView2.h. Only failures documented as
//! automatically recovered by the Runtime may leave the current host usable.
//! https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-related-events
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Browser,
    Renderer,
    Unresponsive,
    Frame,
    Utility,
    Sandbox,
    Gpu,
    Plugin,
    Broker,
    Unknown(i32),
}

impl Failure {
    pub fn from_raw(kind: i32) -> Self {
        match kind {
            0 => Self::Browser,
            1 => Self::Renderer,
            2 => Self::Unresponsive,
            3 => Self::Frame,
            4 => Self::Utility,
            5 => Self::Sandbox,
            6 => Self::Gpu,
            7 => Self::Plugin,
            8 => Self::Broker,
            other => Self::Unknown(other),
        }
    }

    pub fn automatic(self) -> bool {
        matches!(self, Self::Gpu | Self::Utility)
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Browser => {
                "Процесс браузера завершился. Нажмите «Повторить», чтобы открыть сайт в прежнем профиле."
            }
            Self::Renderer | Self::Frame => {
                "Процесс страницы завершился. Нажмите «Повторить», чтобы загрузить её заново."
            }
            Self::Unresponsive => {
                "Страница перестала отвечать. Нажмите «Повторить», чтобы заново открыть сайт."
            }
            Self::Gpu => {
                "WebView2 восстанавливает отображение страницы. Если оно не вернётся, нажмите «Обновить»."
            }
            Self::Utility => {
                "WebView2 восстанавливает службу сайта. Если загрузка прервётся, повторите её кнопкой «Обновить»."
            }
            _ => {
                "Один из процессов WebView2 завершился. Нажмите «Повторить», чтобы заново открыть сайт."
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_process_kinds_allow_only_documented_automatic_recovery() {
        let kinds = [
            Failure::Browser,
            Failure::Renderer,
            Failure::Unresponsive,
            Failure::Frame,
            Failure::Utility,
            Failure::Sandbox,
            Failure::Gpu,
            Failure::Plugin,
            Failure::Broker,
            Failure::Unknown(9),
        ];
        for (raw, expected) in kinds.into_iter().enumerate() {
            let failure = Failure::from_raw(raw as i32);
            assert_eq!(failure, expected);
            assert_eq!(failure.automatic(), matches!(raw, 4 | 6));
        }
    }

    #[test]
    fn unknown_or_future_process_failure_never_becomes_automatic_recovery() {
        for kind in [i32::MIN, -1, 9, 10, 1000, i32::MAX] {
            assert_eq!(Failure::from_raw(kind), Failure::Unknown(kind));
            assert!(!Failure::from_raw(kind).automatic());
        }
    }
}
