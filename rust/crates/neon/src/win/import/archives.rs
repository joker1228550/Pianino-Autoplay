//! Reopen one saved archive independently of its former source directory.
//! The inspector and existing opening route own all filesystem verification.
use super::*;
use pianino_neon::saved_draft::Archive;

impl Panel {
    pub fn archive_mode(&self) -> bool {
        self.draft && self.archived
    }

    pub fn archive_verified(&self) -> bool {
        self.archive_mode()
            && self.archive_state.as_ref().is_some_and(|archive| {
                self.drafts.plan.as_ref() == Some(&archive.plan)
                    && self.drafts.archive.as_ref() == self.from.as_ref()
                    && self.from.is_some()
            })
    }

    pub(super) fn toggle_archive(&mut self) {
        self.reset();
        self.archived = !self.archived;
        self.history = false;
        self.history_state = history::State::default();
        self.from = None;
        self.to = None;
        self.profile = None;
        self.focus = 3;
        self.note = if self.archived {
            "Выберите сохранённый архив. Прежняя папка профиля не требуется.".into()
        } else {
            "Выберите папку с черновиками и папку для отдельного архива.".into()
        };
    }

    pub(super) fn accept_saved_archive(
        &mut self,
        path: PathBuf,
        archive: Archive,
    ) -> Result<(), String> {
        if !self.archive_mode() || self.from.as_ref() != Some(&path) || archive.format != 2 {
            return Err("Выбранный архив изменился. Повторите проверку.".into());
        }
        self.drafts.clear();
        self.drafts.plan = Some(archive.plan.clone());
        self.drafts.archive = Some(path);
        self.archive_state = Some(archive);
        self.done = true;
        self.note = if self
            .drafts
            .plan
            .as_ref()
            .is_some_and(|plan| plan.projects.is_empty())
        {
            "Архив проверен, но в нём нет доступных проектов для открытия.".into()
        } else {
            "Архив проверен. Выберите проект и откройте отдельную рабочую копию.".into()
        };
        self.detail = "Исходный архив сохранится; музыка и голос не запускаются.".into();
        self.focus = [6, 7, 8, 13, 14, 15]
            .into_iter()
            .find(|&key| self.enabled(key))
            .unwrap_or(9);
        Ok(())
    }

    pub(super) fn archive_title(&self, key: usize) -> Option<String> {
        if key == 25 {
            return Some(if self.archive_mode() {
                "Сохранённый архив ✓".into()
            } else {
                "Сохранённый архив".into()
            });
        }
        if !self.archive_mode() {
            return None;
        }
        match key {
            3 => Some("Папка архива".into()),
            10 if self.busy() => Some("Подождите…".into()),
            10 if self.archive_verified() => Some("Проверить ещё раз".into()),
            10 => Some("Проверить архив".into()),
            _ => None,
        }
    }

    pub fn archive_origin_summary(&self) -> String {
        self.archive_state.as_ref().map_or_else(
            || "Сохранённый архив ещё не проверен".into(),
            Archive::origin_label,
        )
    }

    pub fn archive_summaries(&self) -> Vec<String> {
        if !self.archive_mode() {
            return Vec::new();
        }
        let mut summaries = vec![self.archive_origin_summary()];
        if let Some(archive) = &self.archive_state {
            summaries.push(format!(
                "Архив версии {} · SHA-256 {} · проверено проектов {}",
                archive.format,
                archive.plan.digest,
                archive.plan.projects.len(),
            ));
        }
        summaries
    }
}

pub(super) fn metric(app: &App, key: usize) -> isize {
    let Some(panel) = &app.import else {
        return 0;
    };
    match key {
        870 => panel.archive_mode() as isize,
        871 => panel.archive_verified() as isize,
        _ => -1,
    }
}

#[cfg(test)]
#[path = "archives_tests.rs"]
mod tests;
