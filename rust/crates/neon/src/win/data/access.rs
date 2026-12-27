//! Immutable UI authority. A retained confirmation cannot turn into another
//! scan, category, profile, panel visit, or later confirmation of the same plan.
use super::*;
use pianino_neon::maintenance::Digest;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn next_serial() -> Result<u64, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| "Исчерпан счётчик подтверждений. Перезапустите Studio.".into())
}

pub(super) struct Visit(u64);
impl Default for Visit {
    fn default() -> Self {
        Self(next_serial().unwrap_or(0))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Access {
    pub hit: Hit,
    visit: u64,
    consent: u64,
    stage: Stage,
    menu: linked::Menu,
    scope: Option<Scope>,
    digest: Option<Digest>,
    row: Option<String>,
}

impl Panel {
    pub fn access(&self, hit: Hit) -> Access {
        Access {
            hit,
            visit: self.visit.0,
            consent: self.consent,
            stage: self.stage(),
            menu: self.menu,
            scope: self.scope(),
            digest: self.plan().map(|p| p.digest),
            row: match hit {
                Hit::Row(index) => self.rows().get(index).map(|r| r.key.clone()),
                _ => None,
            },
        }
    }

    pub fn accepts_access(&self, access: &Access) -> bool {
        self.visit.0 != 0 && self.child.is_none() && *access == self.access(access.hit)
    }

    pub fn accessibility_context(&self) -> String {
        format!(
            "{}:{}:{}:{:?}:{:?}:{}",
            self.visit.0,
            self.generation,
            self.consent,
            self.stage(),
            self.menu,
            self.plan()
                .map_or_else(String::new, |plan| plan.digest.hex())
        )
    }

    pub fn manifest_file_detail(&self, index: usize) -> Option<String> {
        let reviewed = self.reviewed.as_ref()?;
        let file = reviewed.manifest.files.get(index)?;
        let path = reviewed.scope.root.join(file.relative_path());
        Some(format!(
            "Файл из плана очистки: {}\nКатегория: {}\nЛогические байты: {}\nSHA-256 содержимого: {}\nПлан: {}\nСведения только для чтения. Изменение файла отзовёт весь план при предварительной проверке.",
            path.display(),
            file.category.label(),
            file.logical_bytes,
            file.content_digest.hex(),
            reviewed.plan.digest.hex()
        ))
    }

    pub fn confirmation_help(&self) -> String {
        let Some(reviewed) = &self.reviewed else {
            return String::new();
        };
        format!(
            "Область: {}. Профиль: {}. Подтверждение относится только к показанному плану {}: {} файлов, {} логических байт. Точный состав доступен в списке «Состав плана»; сведения о каждом файле открываются отдельно. Удаляются только выбранные страницы каталога и автоматические обложки. Композиции, проекты, настройки, модели и неизвестные файлы не удаляются. Перед удалением модуль заново проверит этот план и существующие блокировки. Для следующего использования кэша может понадобиться повторная загрузка. Отмена до подтверждения не меняет файлы; отмена выполняемой задачи не восстанавливает уже удалённое.",
            reviewed.scope.root.display(),
            reviewed.scope.mode.label(),
            reviewed.plan.digest.hex(),
            reviewed.plan.candidates.files,
            reviewed.plan.candidates.logical_bytes
        )
    }

    pub fn accessible_focus(&mut self, hit: Hit) {
        if let Hit::Row(index) = hit {
            self.cursor = index;
            self.focus = Hit::List;
        } else {
            self.focus = hit;
        }
    }

    pub fn accessible_query(&mut self, value: &str) -> bool {
        if value.chars().count() > 80 || value.chars().any(char::is_control) || self.composing {
            return false;
        }
        self.query = value.into();
        self.surrogate = None;
        self.scroll = 0;
        self.cursor = 0;
        true
    }

    pub fn accessible_scroll(&mut self, first: usize, visible: usize) {
        self.scroll = first;
        self.clamp_view(visible);
    }
}

pub(crate) fn accessibility_activate(hwnd: Handle, app: &mut App, hit: Hit) {
    let layout = crate::win::app_layout(hwnd, app);
    interaction::activate(hwnd, app, &layout, hit);
}
