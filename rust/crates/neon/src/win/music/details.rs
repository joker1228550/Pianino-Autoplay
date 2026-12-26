//! One owned metadata draft, shared by ordinary mouse, keyboard and UIA.
//! Apply changes only the draft. Save publishes all fields together; Back drops it.
use super::{Action, App, Handle, Id, Panel, invalidate};
use crate::library::{MetadataDraft, TagEdit};
use Action::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

pub struct Card {
    pub ids: Vec<Id>,
    pub editing: Option<Action>,
    pub all_checked: bool,
    pub checked_count: usize,
    pub source_path: std::path::PathBuf,
    pub source_digest: [u8; 32],
    pub common_tags: Vec<String>,
    pub tag_page: usize,
    pub draft: MetadataDraft,
    owner: u64,
    stage: u64,
}

impl Card {
    pub(super) fn scope(&self) -> (u64, u64) {
        (self.owner, self.stage)
    }

    fn refresh(&mut self) {
        self.checked_count = self.draft.checked_count();
        self.all_checked = self.checked_count == self.ids.len();
        self.common_tags = self.draft.common_tags();
        self.tag_page = self
            .tag_page
            .min(self.common_tags.len().saturating_sub(1) / 4);
    }
}

impl Panel {
    pub(crate) fn open_card(&mut self) -> Result<(), String> {
        let ids: Vec<_> = self
            .view
            .marked_songs(&self.lib)
            .iter()
            .map(|song| song.id)
            .collect();
        let draft = self.lib.metadata_draft(&ids)?;
        let checked_count = draft.checked_count();
        self.card = Some(Card {
            source_path: self.lib.live_song(ids[0]).unwrap().path.clone(),
            source_digest: self.lib.live_song(ids[0]).unwrap().digest,
            all_checked: checked_count == ids.len(),
            checked_count,
            common_tags: draft.common_tags(),
            tag_page: 0,
            ids,
            editing: None,
            draft,
            owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
            stage: 0,
        });
        self.focus = TagAdd;
        Ok(())
    }

    pub(crate) fn detail_enabled(&self, action: Action) -> bool {
        let Some(card) = &self.card else {
            return false;
        };
        if self.art.editor.is_some() || self.writer.is_some() || self.busy() || self.composing {
            return false;
        }
        // Cancel remains available even if another local owner changed the index.
        if action == Back {
            return true;
        }
        if !card.draft.current(&self.lib) || !self.view.snapshot_current(&self.lib) {
            return false;
        }
        if let Some(editing) = card.editing {
            return action == Name || action == editing;
        }
        match action {
            TagAdd | TagRemove | TagReplace | Number | Verified => true,
            SaveDetails => card.draft.dirty(),
            CoverDetails => card.ids.len() == 1,
            _ => false,
        }
    }

    pub(crate) fn detail_stamp(&self, action: Action) -> Option<String> {
        if self.art.editor.is_some() {
            return None;
        }
        let card = self.card.as_ref()?;
        // An edit Value provider survives typing; its Apply command is pinned
        // to those exact bytes. No old Apply can become a new Save or Verify.
        let text = (card.editing == Some(action)).then(|| {
            pianino_midi::project_file::sha256(self.name.as_deref().unwrap_or("").as_bytes())
        });
        Some(format!(
            "{}:{}:{:?}:{:?}:{:?}",
            card.owner,
            card.stage,
            card.editing,
            self.lib.view_stamp(),
            text
        ))
    }

    pub(crate) fn detail_action(&mut self, action: Action) -> Result<(), String> {
        if !self.detail_enabled(action) {
            return Ok(());
        }
        self.surrogate = None;
        self.notice("", false);
        if action == CoverDetails {
            let card = self.card.as_mut().unwrap();
            card.stage = card.stage.wrapping_add(1);
            return super::covers::open_details(self);
        }
        let card = self.card.as_mut().unwrap();
        if action == Back {
            self.name = None;
            if let Some(editing) = card.editing.take() {
                card.stage = card.stage.wrapping_add(1);
                self.focus = editing;
            } else {
                self.card = None;
                self.focus = Row(self.view.current);
            }
            return Ok(());
        }
        if action == Name && card.editing.is_some() {
            self.focus = Name;
            return Ok(());
        }
        if let Some(editing) = card.editing {
            if editing != action {
                return Ok(());
            }
            let text = self.name.as_deref().unwrap_or_default();
            match editing {
                Number => card.draft.rename(text)?,
                TagAdd | TagRemove | TagReplace => card.draft.edit_tags(
                    text,
                    match editing {
                        TagAdd => TagEdit::Add,
                        TagRemove => TagEdit::Remove,
                        _ => TagEdit::Replace,
                    },
                )?,
                _ => return Ok(()),
            }
            card.editing = None;
            card.stage = card.stage.wrapping_add(1);
            card.refresh();
            self.name = None;
            self.focus = SaveDetails;
            self.notice("Черновик обновлён. «Сохранить сведения» применит все изменения; «Отмена» оставит прежние данные.", false);
        } else if action == Verified {
            card.draft.verify(!card.all_checked);
            card.stage = card.stage.wrapping_add(1);
            card.refresh();
            self.focus = Verified;
            self.notice(
                "Отметка изменена в черновике. Сохраните сведения или отмените изменения.",
                false,
            );
        } else if action == SaveDetails {
            // On any failure the owned draft, selection and current screen remain.
            self.lib.save_metadata(&card.draft)?;
            self.card = None;
            self.name = None;
            self.view.metadata_saved(&self.lib);
            self.focus = Row(self.view.current);
            self.notice(
                "Сведения сохранены. Исходные файлы и состав подборок не изменены.",
                false,
            );
        } else if matches!(action, TagAdd | TagRemove | TagReplace | Number) {
            self.name = Some(match action {
                Number if card.ids.len() == 1 => {
                    card.draft.title(card.ids[0]).unwrap_or_default().into()
                }
                TagReplace => card.common_tags.join(", "),
                _ => String::new(),
            });
            card.editing = Some(action);
            card.stage = card.stage.wrapping_add(1);
            self.focus = Name;
        }
        Ok(())
    }
}

pub(crate) fn stamp(app: &App, action: Action) -> Option<String> {
    app.music.as_ref()?.detail_stamp(action)
}
pub(crate) fn enabled(app: &App, action: Action) -> bool {
    app.music
        .as_ref()
        .is_some_and(|panel| panel.detail_enabled(action))
}
pub(crate) fn focus(app: &mut App, action: Action) {
    if let Some(panel) = app
        .music
        .as_mut()
        .filter(|panel| panel.detail_enabled(action))
    {
        panel.focus = action;
    }
}
pub(crate) fn invoke(hwnd: Handle, app: &mut App, action: Action) {
    if let Some(panel) = &mut app.music
        && let Err(error) = panel.detail_action(action)
    {
        panel.notice(error, true);
    }
    invalidate(hwnd);
}
pub(crate) fn value(app: &mut App, value: &str) -> bool {
    let Some(panel) = app
        .music
        .as_mut()
        .filter(|panel| panel.detail_enabled(Name))
    else {
        return false;
    };
    let tags = panel
        .card
        .as_ref()
        .is_some_and(|card| matches!(card.editing, Some(TagAdd | TagRemove | TagReplace)));
    if value.chars().count() > if tags { 560 } else { 96 } || value.chars().any(char::is_control) {
        return false;
    }
    let Some(field) = &mut panel.name else {
        return false;
    };
    *field = value.into();
    panel.surrogate = None;
    panel.focus = Name;
    panel.notice("", false);
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::win::{music::covers, playlist};
    use std::{fs, path::PathBuf};

    pub(crate) struct Fixture {
        pub(crate) directory: PathBuf,
        pub(crate) panel: Panel,
    }
    impl Fixture {
        pub(crate) fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let directory = std::env::temp_dir().join(format!(
                "pianino-metadata-ui-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&directory).unwrap();
            let mut lib = crate::library::Library::open(directory.clone()).unwrap();
            let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
            let source = fixtures.join("neon-etude.mid").canonicalize().unwrap();
            let other = fixtures
                .join("t05-streams.autoplay")
                .canonicalize()
                .unwrap();
            let hash =
                |path: &PathBuf| pianino_midi::project_file::sha256(&fs::read(path).unwrap());
            lib.add(vec![
                (source.clone(), hash(&source)),
                (other.clone(), hash(&other)),
            ])
            .unwrap();
            let mut panel = Panel {
                context: None,
                art: covers::Art::default(),
                row_information: crate::library_rows::Rows::default(),
                row_information_timer: 0,
                resume: None,
                legacy: None,
                writer: None,
                performance_after_save: false,
                saves: 0,
                audit: None,
                audit_lane: pianino_neon::queue_work::Lane::new("details-test-audit"),
                arranging: false,
                transfer: None,
                picker: None,
                card: None,
                lib,
                deck: playlist::Deck::new(Some(directory.clone())),
                view: crate::collection::View::default(),
                focus: Details,
                name: None,
                message: String::new(),
                error: false,
                favorite_count: 0,
                confirm: None,
                surrogate: None,
                composing: false,
                scan: None,
            };
            panel.rebuild(None);
            panel.view.set_mark(2, true);
            Self { directory, panel }
        }
        fn bytes(&self) -> Vec<u8> {
            fs::read(self.directory.join("music.pnlib")).unwrap()
        }
        pub(crate) fn draft_field(&mut self, action: Action, text: &str) {
            self.panel.detail_action(action).unwrap();
            self.panel.name = Some(text.into());
            self.panel.detail_action(action).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    #[test]
    fn details_cancel_retains_library_and_group_and_edit_back_retains_previous_draft() {
        let mut fixture = Fixture::new();
        let before = fixture.bytes();
        let selected = fixture.panel.view.ids();
        fixture.panel.open_card().unwrap();
        fixture.draft_field(TagAdd, "Учебное");
        fixture.draft_field(Number, "Группа");
        fixture.panel.detail_action(Verified).unwrap();
        assert_eq!(fixture.bytes(), before);
        let card = fixture.panel.card.as_ref().unwrap();
        assert_eq!(card.checked_count, 2);
        assert_eq!(card.common_tags, ["Учебное"]);
        assert_eq!(card.draft.title(2), Some("Группа 02"));
        fixture.panel.detail_action(TagReplace).unwrap();
        fixture.panel.name = Some("Отменённый ввод".into());
        fixture.panel.detail_action(Back).unwrap();
        assert_eq!(
            fixture.panel.card.as_ref().unwrap().common_tags,
            ["Учебное"]
        );
        fixture.panel.detail_action(Back).unwrap();
        assert!(fixture.panel.card.is_none());
        assert_eq!(fixture.bytes(), before);
        assert_eq!(fixture.panel.view.ids(), selected);
    }

    #[test]
    fn details_apply_scope_retires_on_value_change_and_reopen_but_value_scope_survives_typing() {
        let mut fixture = Fixture::new();
        fixture.panel.open_card().unwrap();
        fixture.panel.detail_action(TagAdd).unwrap();
        let value = fixture.panel.detail_stamp(Name).unwrap();
        let apply = fixture.panel.detail_stamp(TagAdd).unwrap();
        fixture.panel.edit('x' as u16);
        assert_eq!(fixture.panel.detail_stamp(Name).unwrap(), value);
        assert_ne!(fixture.panel.detail_stamp(TagAdd).unwrap(), apply);
        fixture.panel.detail_action(TagAdd).unwrap();
        let save = fixture.panel.detail_stamp(SaveDetails).unwrap();
        fixture.panel.detail_action(Back).unwrap();
        fixture.panel.open_card().unwrap();
        assert_ne!(fixture.panel.detail_stamp(SaveDetails).unwrap(), save);
        assert!(!fixture.panel.detail_enabled(SaveDetails));
        let before = fixture.bytes();
        fixture.panel.detail_action(SaveDetails).unwrap();
        assert_eq!(fixture.bytes(), before);
    }

    #[test]
    fn details_save_failure_keeps_draft_and_success_keeps_frozen_group() {
        let mut fixture = Fixture::new();
        let marks = fixture.panel.view.ids();
        fixture.panel.open_card().unwrap();
        fixture.draft_field(Number, "Saved");
        fixture.draft_field(TagAdd, "Keep");
        fixture.panel.detail_action(Verified).unwrap();
        let path = fixture.directory.join("music.pnlib");
        let permissions = fs::metadata(&path).unwrap().permissions();
        let mut locked = permissions.clone();
        locked.set_readonly(true);
        fs::set_permissions(&path, locked).unwrap();
        let before = fixture.bytes();
        assert!(fixture.panel.detail_action(SaveDetails).is_err());
        assert!(fixture.panel.card.as_ref().unwrap().draft.dirty());
        assert_eq!(fixture.bytes(), before);
        fs::set_permissions(&path, permissions).unwrap();
        fixture.panel.detail_action(SaveDetails).unwrap();
        assert!(fixture.panel.card.is_none());
        assert_eq!(fixture.panel.view.ids(), marks);
        assert_eq!(fixture.panel.lib.songs()[0].title, "Saved 01");
        assert!(fixture.panel.lib.checked(2));
        assert_eq!(fixture.panel.lib.tags(1), ["Keep"]);
    }
}
