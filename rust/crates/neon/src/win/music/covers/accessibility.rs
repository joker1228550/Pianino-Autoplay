//! Cover visits and online fields retain their own UIA authority. A hidden
//! parent draft, old candidate or prior search visit cannot receive an action.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    Button(Button),
    Online(online::Action),
}

fn current(p: &Panel, editor: &Editor) -> bool {
    p.writer.is_none()
        && !p.busy()
        && !p.composing
        && p.view.snapshot_current(&p.lib)
        && p.lib
            .live_song(editor.song.id)
            .is_some_and(|song| song.path == editor.song.path && song.digest == editor.song.digest)
        && editor.origin_details.is_none_or(|scope| {
            p.card
                .as_ref()
                .is_some_and(|card| card.scope() == scope && card.draft.current(&p.lib))
        })
}

pub(crate) fn base_enabled(p: &Panel, button: Button) -> bool {
    let Some(editor) = &p.art.editor else {
        return false;
    };
    if editor.online.is_some() || editor.saving {
        return false;
    }
    if button == Cancel {
        return true;
    }
    if editor.current_loading || !current(p, editor) {
        return false;
    }
    match button {
        Apply => editor.can_apply(),
        Search | Link => !editor.loading,
        _ => true,
    }
}

pub(crate) fn online_enabled(p: &Panel, action: online::Action) -> bool {
    use online::Action::*;
    let Some(editor) = &p.art.editor else {
        return false;
    };
    let Some(panel) = &editor.online else {
        return false;
    };
    if editor.saving || panel.composing {
        return false;
    }
    if action == online::Action::Cancel {
        return true;
    }
    if !current(p, editor) {
        return false;
    }
    match action {
        Field(index) => index < if panel.direct { 1 } else { 3 },
        Submit => !panel.fields[0].trim().is_empty(),
        Direct | SourcePage => panel.direct,
        Row(index) => index < panel.count() && index / 4 == panel.page,
        Prev => panel.page > 0,
        Next => (panel.page + 1) * 4 < panel.count(),
        Choose => !editor.loading && panel.image().is_some(),
        Cancel => true,
    }
}

pub(crate) fn enabled_for(p: &Panel, action: Access) -> bool {
    match action {
        Access::Button(button) => base_enabled(p, button),
        Access::Online(action) => online_enabled(p, action),
    }
}

pub(crate) fn stamp_for(p: &Panel, action: Access) -> Option<String> {
    let editor = p.art.editor.as_ref()?;
    let context = (
        editor.owner,
        editor.song.id,
        editor.song.digest,
        &editor.song.path,
        p.lib.view_stamp(),
    );
    match action {
        Access::Button(_) if editor.online.is_none() => {
            Some(format!("{context:?}:{}", editor.stage))
        }
        Access::Online(action) => {
            let panel = editor.online.as_ref()?;
            let field = matches!(action, online::Action::Field(_));
            // ValuePattern survives ordinary typing, but not a new search
            // visit. Every command is pinned to the exact current fields/results.
            let content = (!field).then(|| sha256(panel.fields.join("\0").as_bytes()));
            Some(format!(
                "{context:?}:{}:{}:{}:{:?}",
                panel.owner,
                panel.from_page,
                if field { 0 } else { panel.revision },
                content
            ))
        }
        _ => None,
    }
}

pub(crate) fn stamp(app: &App, action: Access) -> Option<String> {
    stamp_for(app.music.as_ref()?, action)
}
pub(crate) fn enabled(app: &App, action: Access) -> bool {
    app.music
        .as_ref()
        .is_some_and(|panel| enabled_for(panel, action))
}
pub(crate) fn focus(app: &mut App, action: Access) {
    if let Some(panel) = app.music.as_mut().filter(|p| enabled_for(p, action)) {
        let editor = panel.art.editor.as_mut().unwrap();
        match action {
            Access::Button(button) => editor.focus = button,
            Access::Online(action) => {
                let online = editor.online.as_mut().unwrap();
                online.focus = action;
                online.select_all = false;
            }
        }
    }
}
pub(crate) fn invoke(hwnd: Handle, app: &mut App, action: Access) {
    if let Some(panel) = app.music.as_mut().filter(|p| enabled_for(p, action)) {
        let result = match action {
            Access::Button(button) => act(hwnd, panel, app.ci, button),
            Access::Online(action) => online::start(panel, app.ci, action),
        };
        if let Err(error) = result {
            panel.notice(error, true);
        }
    }
    invalidate(hwnd);
}
pub(crate) fn value(app: &mut App, action: Access, value: &str) -> bool {
    let Access::Online(online::Action::Field(index)) = action else {
        return false;
    };
    let Some(panel) = app.music.as_mut().filter(|p| enabled_for(p, action)) else {
        return false;
    };
    online::set_value(panel, index, value).is_ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::win::music::{Action, details::tests::Fixture};
    use std::fs;

    pub(crate) fn fixture() -> Fixture {
        let mut fixture = Fixture::new();
        fixture.panel.view.set_mark(2, false);
        fixture.panel.open_card().unwrap();
        fixture.draft_field(Action::Number, "Metadata draft");
        fixture
    }

    pub(crate) fn ready(p: &mut Panel) {
        let song = p.art.editor.as_ref().unwrap().song.clone();
        let result = work(
            p.lib.directory(),
            Work::Current(song),
            &AtomicBool::new(false),
        )
        .unwrap();
        p.art.next = None;
        receive(0, p, &Layout::new(880, 520, 96), result, true);
    }
    pub(crate) fn show_search(p: &mut Panel) {
        act(0, p, true, Search).unwrap();
    }
    pub(crate) fn search_value(p: &mut Panel, value: &str) {
        online::set_value(p, 0, value).unwrap();
    }

    #[test]
    fn cover_child_retires_parent_commands_and_cancel_restores_same_metadata_draft() {
        let mut f = fixture();
        let bytes = fs::read(f.directory.join("music.pnlib")).unwrap();
        let old = f.panel.detail_stamp(Action::SaveDetails).unwrap();
        let selection = (
            f.panel.view.current,
            f.panel.view.ids(),
            f.panel.view.query.clone(),
        );
        f.panel.detail_action(Action::CoverDetails).unwrap();
        assert!(!f.panel.detail_enabled(Action::Back));
        assert!(f.panel.detail_stamp(Action::SaveDetails).is_none());
        assert!(!base_enabled(&f.panel, File));
        assert!(base_enabled(&f.panel, Cancel));
        ready(&mut f.panel);
        let candidate = stamp_for(&f.panel, Access::Button(Apply)).unwrap();
        act(0, &mut f.panel, true, Hide).unwrap();
        assert_ne!(
            stamp_for(&f.panel, Access::Button(Apply)).unwrap(),
            candidate
        );
        act(0, &mut f.panel, true, Cancel).unwrap();
        assert_ne!(f.panel.detail_stamp(Action::SaveDetails).unwrap(), old);
        assert_eq!(
            f.panel.card.as_ref().unwrap().draft.title(1),
            Some("Metadata draft")
        );
        assert_eq!(
            (
                f.panel.view.current,
                f.panel.view.ids(),
                f.panel.view.query.clone()
            ),
            selection
        );
        assert_eq!(fs::read(f.directory.join("music.pnlib")).unwrap(), bytes);
        assert!(!f.directory.join("pn-covers").exists());
    }

    #[test]
    fn separately_applied_cover_does_not_rebase_or_commit_metadata_and_external_edits_stay_protected()
     {
        let mut f = fixture();
        let index = f.directory.join("music.pnlib");
        let bytes = fs::read(&index).unwrap();
        f.panel.detail_action(Action::CoverDetails).unwrap();
        ready(&mut f.panel);
        act(0, &mut f.panel, true, Hide).unwrap();
        let e = f.panel.art.editor.as_ref().unwrap();
        let result = work(
            f.panel.lib.directory(),
            Work::Save(e.song.clone(), e.draft.clone()),
            &AtomicBool::new(false),
        )
        .unwrap();
        receive(0, &mut f.panel, &Layout::new(880, 520, 96), result, true);
        assert_eq!(fs::read(&index).unwrap(), bytes);
        assert!(f.panel.card.as_ref().unwrap().draft.current(&f.panel.lib));
        assert!(f.panel.message.contains("сохранена отдельно"));
        let mut foreign = crate::library::Library::open(f.directory.clone()).unwrap();
        foreign.rename(1, "Foreign edit").unwrap();
        assert!(f.panel.detail_action(Action::SaveDetails).is_err());
        assert_eq!(
            f.panel.card.as_ref().unwrap().draft.title(1),
            Some("Metadata draft")
        );
        f.panel.detail_action(Action::Back).unwrap();
        assert_eq!(
            store::load(&f.directory, &foreign.songs()[0]).unwrap().mode,
            Mode::Hidden
        );
        assert_eq!(
            crate::library::Library::open(f.directory.clone())
                .unwrap()
                .songs()[0]
                .title,
            "Foreign edit"
        );
    }

    #[test]
    fn search_value_survives_typing_but_prior_submit_choice_and_reopened_values_do_not() {
        let mut f = fixture();
        f.panel.detail_action(Action::CoverDetails).unwrap();
        ready(&mut f.panel);
        act(0, &mut f.panel, true, Search).unwrap();
        let field = Access::Online(online::Action::Field(0));
        let submit = Access::Online(online::Action::Submit);
        let value = stamp_for(&f.panel, field).unwrap();
        let request = stamp_for(&f.panel, submit).unwrap();
        online::set_value(&mut f.panel, 0, "Original fixture").unwrap();
        assert_eq!(stamp_for(&f.panel, field).unwrap(), value);
        assert_ne!(stamp_for(&f.panel, submit).unwrap(), request);
        assert!(!base_enabled(&f.panel, Apply));
        online::set_value(&mut f.panel, 0, "").unwrap();
        assert!(!online_enabled(&f.panel, online::Action::Submit));
        online::start(&mut f.panel, true, online::Action::Cancel).unwrap();
        act(0, &mut f.panel, true, Search).unwrap();
        assert_ne!(stamp_for(&f.panel, field).unwrap(), value);
        let prior = f
            .panel
            .art
            .editor
            .as_ref()
            .unwrap()
            .online
            .as_ref()
            .unwrap()
            .fields
            .clone();
        assert!(online::set_value(&mut f.panel, 0, "bad\ntext").is_err());
        assert_eq!(
            f.panel
                .art
                .editor
                .as_ref()
                .unwrap()
                .online
                .as_ref()
                .unwrap()
                .fields,
            prior
        );
    }
}
