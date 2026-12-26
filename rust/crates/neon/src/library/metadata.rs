//! A frozen, ordered group of library metadata. Editing this value never writes
//! the index or source files. One explicit save publishes the entire draft.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: Id,
    title: String,
    details: Details,
}

#[derive(Clone, Debug)]
pub struct MetadataDraft {
    path: PathBuf,
    revision: Option<Digest>,
    original: Vec<Row>,
    rows: Vec<Row>,
}

impl MetadataDraft {
    pub fn title(&self, id: Id) -> Option<&str> {
        self.rows
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.title.as_str())
    }

    pub fn checked_count(&self) -> usize {
        self.rows.iter().filter(|row| row.details.checked).count()
    }

    pub fn common_tags(&self) -> Vec<String> {
        let Some(first) = self.rows.first() else {
            return Vec::new();
        };
        let mut common = first.details.tags.clone();
        for row in &self.rows[1..] {
            if common.is_empty() {
                break;
            }
            let keys: HashSet<_> = row
                .details
                .tags
                .iter()
                .map(|tag| tag.to_lowercase())
                .collect();
            common.retain(|tag| keys.contains(&tag.to_lowercase()));
        }
        common
    }

    pub fn dirty(&self) -> bool {
        self.rows != self.original
    }

    /// In-memory authority is checked on every UI operation. Publication also
    /// uses Library's existing on-disk lease and revision check.
    pub fn current(&self, library: &Library) -> bool {
        self.path == library.path && self.revision == library.revision
    }

    pub fn verify(&mut self, checked: bool) {
        for row in &mut self.rows {
            row.details.checked = checked;
        }
    }

    pub fn rename(&mut self, base: &str) -> Result<(), String> {
        let base = base.trim();
        let width = self.rows.len().to_string().len().max(2);
        let numbered = self.rows.len() > 1;
        if !valid_title(base) || (numbered && base.len() + 1 + width > MAX_TITLE) {
            return Err(
                "Введите непустое название в одну строку и оставьте место для номера.".into(),
            );
        }
        for (index, row) in self.rows.iter_mut().enumerate() {
            row.title = if numbered {
                format!("{base} {:0width$}", index + 1)
            } else {
                base.into()
            };
        }
        Ok(())
    }

    pub fn edit_tags(&mut self, text: &str, operation: TagEdit) -> Result<(), String> {
        let tags = parse_tags(text)?;
        if tags.is_empty() && (operation != TagEdit::Replace || !text.trim().is_empty()) {
            return Err("Введите хотя бы один тег.".into());
        }
        let keys: HashSet<_> = tags.iter().map(|tag| tag.to_lowercase()).collect();
        // Validate every result before replacing even the first draft row.
        let mut next = self.rows.clone();
        for row in &mut next {
            let dst = &mut row.details.tags;
            match operation {
                TagEdit::Replace => dst.clone_from(&tags),
                TagEdit::Remove => dst.retain(|tag| !keys.contains(&tag.to_lowercase())),
                TagEdit::Add => {
                    let present: HashSet<_> = dst.iter().map(|tag| tag.to_lowercase()).collect();
                    dst.extend(
                        tags.iter()
                            .filter(|tag| !present.contains(&tag.to_lowercase()))
                            .cloned(),
                    );
                    if dst.len() > TAG_LIMIT {
                        return Err(BAD_TAG.into());
                    }
                }
            }
        }
        self.rows = next;
        Ok(())
    }
}

impl Library {
    pub fn metadata_draft(&self, ids: &[Id]) -> Result<MetadataDraft, String> {
        if self.selected(ids)?.len() != ids.len() {
            return Err(UNKNOWN.into());
        }
        let rows: Vec<_> = ids
            .iter()
            .map(|&id| {
                let song = self.live_song(id).expect("validated metadata ID");
                Row {
                    id,
                    title: song.title.clone(),
                    details: self.index.details.get(&id).cloned().unwrap_or_default(),
                }
            })
            .collect();
        Ok(MetadataDraft {
            path: self.path.clone(),
            revision: self.revision,
            original: rows.clone(),
            rows,
        })
    }

    pub fn save_metadata(&mut self, draft: &MetadataDraft) -> Result<(), String> {
        if !draft.current(self) {
            return Err(CONFLICT.into());
        }
        let mut next = self.index.clone();
        for row in &draft.rows {
            let index = next
                .songs
                .binary_search_by_key(&row.id, |song| song.id)
                .map_err(|_| UNKNOWN)?;
            next.songs[index].title.clone_from(&row.title);
            next.details.insert(row.id, row.details.clone());
        }
        self.commit(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::{temp, track};

    #[test]
    fn metadata_cover_write_preserves_revision_and_external_edit_refuses_draft_without_rebase() {
        use crate::bundle::covers::{self, Mode};
        use std::sync::atomic::AtomicBool;
        let dir = temp("metadata-cover");
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("original.mid");
        let bytes = include_bytes!("../../../../fixtures/neon-etude.mid");
        fs::write(&source, bytes).unwrap();
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(vec![(source, sha256(bytes))]).unwrap();
        let index = fs::read(&lib.path).unwrap();
        let mut draft = lib.metadata_draft(&[1]).unwrap();
        draft.rename("Pending metadata").unwrap();
        covers::save_cancelable(
            &dir,
            &lib.songs()[0],
            Mode::Hidden,
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(fs::read(&lib.path).unwrap(), index);
        assert!(draft.current(&lib));
        let mut external = Library::open(dir.clone()).unwrap();
        external.rename(1, "External metadata").unwrap();
        assert!(lib.save_metadata(&draft).is_err());
        assert_eq!(draft.title(1), Some("Pending metadata"));
        assert_eq!(
            covers::load(&dir, &external.songs()[0]).unwrap().mode,
            Mode::Hidden
        );
        assert_eq!(
            Library::open(dir.clone()).unwrap().songs()[0].title,
            "External metadata"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_save_publishes_title_tags_and_review_without_touching_sources() {
        let dir = temp("metadata-atomic");
        let mut lib = Library::open(dir.clone()).unwrap();
        let source = track(&dir, 1);
        fs::create_dir_all(source.0.parent().unwrap()).unwrap();
        fs::write(&source.0, b"user supplied source bytes").unwrap();
        lib.add(vec![source.clone(), track(&dir, 2), track(&dir, 3)])
            .unwrap();
        lib.edit_tags(&[1, 2], "Common", TagEdit::Add).unwrap();
        lib.edit_tags(&[1], "Retain", TagEdit::Add).unwrap();
        let before = fs::read(&lib.path).unwrap();
        let untouched = lib.songs()[2].clone();
        let mut draft = lib.metadata_draft(&[2, 1]).unwrap();
        draft.rename("Группа").unwrap();
        draft.edit_tags("common, Новое", TagEdit::Add).unwrap();
        draft.verify(true);
        assert_eq!(draft.common_tags(), ["Common", "Новое"]);
        assert_eq!(draft.checked_count(), 2);
        assert!(draft.dirty());
        assert_eq!(fs::read(&lib.path).unwrap(), before);
        assert_eq!(lib.songs()[0].title, "Тема 🎹");
        lib.save_metadata(&draft).unwrap();
        let reopened = Library::open(dir.clone()).unwrap();
        assert_eq!(reopened.songs()[0].title, "Группа 02");
        assert_eq!(reopened.songs()[1].title, "Группа 01");
        assert_eq!(reopened.songs()[2], untouched);
        assert_eq!(reopened.tags(1), ["Common", "Retain", "Новое"]);
        assert_eq!(reopened.tags(2), ["Common", "Новое"]);
        assert!(reopened.checked(1) && reopened.checked(2));
        assert_eq!(reopened.songs()[0].path, source.0);
        assert_eq!(fs::read(source.0).unwrap(), b"user supplied source bytes");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancelled_draft_and_invalid_group_operation_never_publish_partial_values() {
        let dir = temp("metadata-cancel");
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(vec![track(&dir, 1), track(&dir, 2)]).unwrap();
        let full = (0..16)
            .map(|n| format!("tag{n}"))
            .collect::<Vec<_>>()
            .join(",");
        lib.edit_tags(&[2], &full, TagEdit::Add).unwrap();
        let before = fs::read(&lib.path).unwrap();
        let mut draft = lib.metadata_draft(&[1, 2]).unwrap();
        let original = draft.rows.clone();
        assert!(draft.edit_tags("extra", TagEdit::Add).is_err());
        assert_eq!(draft.rows, original);
        assert!(draft.rename("  ").is_err());
        assert_eq!(draft.rows, original);
        draft.rename("Черновик").unwrap();
        draft.verify(true);
        drop(draft);
        assert_eq!(fs::read(&lib.path).unwrap(), before);
        assert_eq!(Library::open(dir.clone()).unwrap().songs(), lib.songs());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replacement_removal_and_empty_replace_have_separate_draft_semantics() {
        let dir = temp("metadata-tag-actions");
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(vec![track(&dir, 1), track(&dir, 2)]).unwrap();
        lib.edit_tags(&[1, 2], "Keep, Remove", TagEdit::Add)
            .unwrap();
        let mut draft = lib.metadata_draft(&[1, 2]).unwrap();
        draft.edit_tags("REMOVE", TagEdit::Remove).unwrap();
        assert_eq!(draft.common_tags(), ["Keep"]);
        assert!(draft.edit_tags(", ,", TagEdit::Replace).is_err());
        draft.edit_tags("Only", TagEdit::Replace).unwrap();
        assert_eq!(draft.common_tags(), ["Only"]);
        draft.edit_tags("", TagEdit::Replace).unwrap();
        assert!(draft.common_tags().is_empty());
        lib.save_metadata(&draft).unwrap();
        assert!(lib.tags(1).is_empty() && lib.tags(2).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_or_foreign_draft_cannot_overwrite_a_changed_library() {
        let dir = temp("metadata-stale");
        let other = temp("metadata-foreign");
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(vec![track(&dir, 1)]).unwrap();
        let mut draft = lib.metadata_draft(&[1]).unwrap();
        draft.rename("Old draft").unwrap();
        let mut outside = Library::open(dir.clone()).unwrap();
        outside.rename(1, "New writer").unwrap();
        let newer = fs::read(&lib.path).unwrap();
        assert!(lib.save_metadata(&draft).is_err());
        assert_eq!(fs::read(&lib.path).unwrap(), newer);
        assert!(outside.save_metadata(&draft).is_err());
        let mut foreign = Library::open(other.clone()).unwrap();
        foreign.add(vec![track(&dir, 1)]).unwrap();
        assert!(foreign.save_metadata(&draft).is_err());
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(other).unwrap();
    }

    #[test]
    fn duplicate_and_missing_ids_refused_and_readonly_failure_retains_draft() {
        let dir = temp("metadata-refusals");
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add(vec![track(&dir, 1)]).unwrap();
        assert!(lib.metadata_draft(&[]).is_err());
        assert!(lib.metadata_draft(&[1, 1]).is_err());
        assert!(lib.metadata_draft(&[2]).is_err());
        let mut draft = lib.metadata_draft(&[1]).unwrap();
        draft.rename("Retained after refusal").unwrap();
        let before = fs::read(&lib.path).unwrap();
        let permissions = fs::metadata(&lib.path).unwrap().permissions();
        let mut locked = permissions.clone();
        locked.set_readonly(true);
        fs::set_permissions(&lib.path, locked).unwrap();
        assert!(lib.save_metadata(&draft).is_err());
        assert!(draft.dirty() && draft.current(&lib));
        assert_eq!(fs::read(&lib.path).unwrap(), before);
        fs::set_permissions(&lib.path, permissions).unwrap();
        lib.save_metadata(&draft).unwrap();
        assert_eq!(lib.songs()[0].title, "Retained after refusal");
        fs::remove_dir_all(dir).unwrap();
    }
}
