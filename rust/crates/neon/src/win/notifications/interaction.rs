//! Bounded page interaction independent of Win32 delivery and persistence.
use super::*;
use pianino_neon::notifications::Corner;

fn shifted(value: usize, amount: i32, limit: usize) -> usize {
    if amount < 0 {
        value.saturating_sub(amount.unsigned_abs() as usize)
    } else {
        value.saturating_add(amount as usize).min(limit)
    }
}

pub(super) fn stop_matches(
    binding: u16,
    key: usize,
    control: bool,
    shift: bool,
    other_modifier: bool,
    repeat: bool,
) -> bool {
    binding != 0
        && key <= 255
        && !shift
        && !other_modifier
        && !repeat
        && binding == (key as u16 | if control { crate::shortcuts::CTRL } else { 0 })
}

pub(super) fn activate(model: &mut Model, g: Geometry, hit: Hit) {
    model.set_focus(hit);
    match model {
        Model::Center(view) => match hit {
            Hit::Filter(unread_only) => {
                view.unread_only = unread_only;
                view.scroll = 0;
                view.detail_scroll = 0;
                view.notice = None;
            }
            Hit::Entry(id) => {
                if view.filtered().iter().any(|entry| entry.id == id) {
                    if view.selected != Some(id) {
                        view.detail_scroll = 0;
                    }
                    view.selected = Some(id);
                }
            }
            Hit::ListUp => view.scroll = view.scroll.saturating_sub(1),
            Hit::ListDown => {
                view.scroll =
                    (view.scroll + 1).min(view.filtered().len().saturating_sub(g.visible_rows()))
            }
            Hit::DetailsUp => view.detail_scroll = view.detail_scroll.saturating_sub(1),
            Hit::DetailsDown => {
                view.detail_scroll =
                    (view.detail_scroll + 1).min(view.lines.len().saturating_sub(g.detail_rows()))
            }
            _ => {}
        },
        Model::Settings(view) => match hit {
            Hit::Popup(category) => view.draft.popup_mask ^= category.bit(),
            Hit::History(category) if category != Category::Updates => {
                view.draft.history_mask ^= category.bit()
            }
            Hit::Corner => view.draft.corner = Corner::ALL[(view.draft.corner as usize + 1) % 4],
            Hit::SecondsDown => {
                view.draft.seconds = view.draft.seconds.saturating_sub(1).clamp(2, 15)
            }
            Hit::SecondsUp => {
                view.draft.seconds = view.draft.seconds.saturating_add(1).clamp(2, 15)
            }
            Hit::Quiet => view.draft.quiet_during_playback = !view.draft.quiet_during_playback,
            Hit::Sound => view.draft.sound = !view.draft.sound,
            Hit::Reset => view.draft = Preferences::default(),
            _ => {}
        },
    }
}

pub(super) fn key(
    model: &mut Model,
    g: Geometry,
    key: u32,
    shift: bool,
    control: bool,
) -> (bool, Option<Hit>) {
    if matches!(model, Model::Center(view) if view.clear.is_some()) {
        if key == 0x1b {
            return (true, Some(Hit::ClearCancel));
        }
        if key == 0x09 {
            model.next_focus(g, shift);
        } else if !control && matches!(key, 0x20 | 0x0d) {
            let focus = model.focus();
            if g.controls(model)
                .iter()
                .any(|c| c.hit == focus && c.enabled)
            {
                return (true, Some(focus));
            }
        }
        return (true, None);
    }
    if key == 0x1b {
        return (
            true,
            Some(match model {
                Model::Center(_) => Hit::Close,
                Model::Settings(_) => Hit::Cancel,
            }),
        );
    }
    if key == 0x09 {
        model.next_focus(g, shift);
        return (true, None);
    }
    if control && matches!(key, 0x46 | 0x4b) {
        model.set_focus(Hit::Search);
        return (true, None);
    }
    if control {
        return (false, None);
    }
    if matches!(model.focus(), Hit::Filter(_)) && matches!(key, 0x25 | 0x27) {
        return (true, Some(Hit::Filter(key == 0x27)));
    }
    if key == 0x0d && model.focus() == Hit::Search {
        match model {
            Model::Center(view) => {
                if let Some(id) = view.filtered().first().map(|entry| entry.id) {
                    view.selected = Some(id);
                    view.focus = Hit::Entry(id);
                    view.detail_scroll = 0;
                    view.scroll = 0;
                }
            }
            Model::Settings(view) => {
                if let Some(category) = view.categories().first() {
                    view.focus = Hit::Popup(*category);
                }
            }
        }
        return (true, None);
    }
    if matches!(key, 0x20 | 0x0d) && model.focus() != Hit::Search {
        let focus = model.focus();
        if g.controls(model)
            .iter()
            .any(|c| c.hit == focus && c.enabled)
        {
            return (true, Some(focus));
        }
        return (true, None);
    }
    if !matches!(key, 0x21..=0x28) {
        return (false, None);
    }
    match model {
        Model::Center(view)
            if matches!(view.focus, Hit::Details | Hit::DetailsUp | Hit::DetailsDown) =>
        {
            let limit = view.lines.len().saturating_sub(g.detail_rows());
            view.detail_scroll = match key {
                0x24 => 0,
                0x23 => limit,
                0x26 => view.detail_scroll.saturating_sub(1),
                0x28 => (view.detail_scroll + 1).min(limit),
                0x21 => view.detail_scroll.saturating_sub(g.detail_rows()),
                0x22 => (view.detail_scroll + g.detail_rows()).min(limit),
                _ => view.detail_scroll,
            };
            (true, None)
        }
        Model::Center(view)
            if matches!(view.focus, Hit::Entry(_) | Hit::ListUp | Hit::ListDown)
                || view.focus == Hit::Search && key == 0x28 =>
        {
            let ids: Vec<_> = view.filtered().iter().map(|entry| entry.id).collect();
            if ids.is_empty() {
                return (true, None);
            }
            let old = ids
                .iter()
                .position(|id| Some(*id) == view.selected)
                .unwrap_or(0);
            let at = match key {
                0x24 => 0,
                0x23 => ids.len() - 1,
                0x26 => old.saturating_sub(1),
                0x28 => (old + 1).min(ids.len() - 1),
                0x21 => old.saturating_sub(g.visible_rows()),
                0x22 => (old + g.visible_rows()).min(ids.len() - 1),
                _ => old,
            };
            view.selected = Some(ids[at]);
            view.focus = Hit::Entry(ids[at]);
            view.detail_scroll = 0;
            if at < view.scroll {
                view.scroll = at;
            }
            if at >= view.scroll + g.visible_rows() {
                view.scroll = at + 1 - g.visible_rows();
            }
            (true, None)
        }
        Model::Settings(view) if matches!(key, 0x25 | 0x27) && view.focus == Hit::Corner => {
            view.draft.corner =
                Corner::ALL[(view.draft.corner as usize + if key == 0x25 { 3 } else { 1 }) % 4];
            (true, None)
        }
        Model::Settings(view)
            if matches!(key, 0x25 | 0x27)
                && matches!(view.focus, Hit::SecondsDown | Hit::SecondsUp) =>
        {
            view.draft.seconds = (i32::from(view.draft.seconds) + if key == 0x25 { -1 } else { 1 })
                .clamp(2, 15) as u8;
            (true, None)
        }
        _ => (false, None),
    }
}

pub(super) fn character(
    query: &mut String,
    surrogate: &mut Option<u16>,
    selected: &mut bool,
    unit: u16,
) -> bool {
    if unit == 8 {
        surrogate.take();
        if *selected {
            query.clear();
            *selected = false;
            return true;
        }
        return query.pop().is_some();
    }
    if (0xd800..=0xdbff).contains(&unit) {
        *surrogate = Some(unit);
        return false;
    }
    let character = if (0xdc00..=0xdfff).contains(&unit) {
        surrogate.take().and_then(|high| {
            char::from_u32(
                0x10000 + ((u32::from(high) - 0xd800) << 10) + (u32::from(unit) - 0xdc00),
            )
        })
    } else {
        surrogate.take();
        char::from_u32(u32::from(unit))
    };
    let Some(character) = character.filter(|c| !c.is_control()) else {
        return false;
    };
    if *selected {
        query.clear();
        *selected = false;
    }
    if query.chars().count() >= 80 {
        return false;
    }
    query.push(character);
    true
}

pub(super) fn wheel(model: &mut Model, g: Geometry, x: i32, y: i32, delta: i32) {
    let Model::Center(view) = model else {
        return;
    };
    if delta == 0 || view.clear.is_some() {
        return;
    }
    let [_, y] = g.point(x, y);
    let amount = if delta > 0 { -3 } else { 3 };
    if y >= g.detail_top() {
        view.detail_scroll = shifted(
            view.detail_scroll,
            amount,
            view.lines.len().saturating_sub(g.detail_rows()),
        );
    } else {
        view.scroll = shifted(
            view.scroll,
            amount,
            view.filtered().len().saturating_sub(g.visible_rows()),
        );
    }
}

pub(super) fn focus_code(hit: Hit) -> isize {
    match hit {
        Hit::Search => 1,
        Hit::Filter(false) => 412,
        Hit::Filter(true) => 413,
        Hit::MarkRead(_, _) => 414,
        Hit::ClearConfirm => 415,
        Hit::ClearCancel => 416,
        Hit::Popup(category) => {
            100 + Category::ALL
                .iter()
                .position(|c| *c == category)
                .unwrap_or(0) as isize
        }
        Hit::History(category) => {
            200 + Category::ALL
                .iter()
                .position(|c| *c == category)
                .unwrap_or(0) as isize
        }
        Hit::Corner => 300,
        Hit::SecondsDown => 301,
        Hit::SecondsUp => 302,
        Hit::Quiet => 303,
        Hit::Sound => 304,
        Hit::Save => 305,
        Hit::Reset => 306,
        Hit::Cancel => 307,
        Hit::Entry(_) => 400,
        Hit::Details => 401,
        Hit::Action => 402,
        Hit::Clear => 403,
        Hit::Settings => 404,
        Hit::Close => 405,
        Hit::ListUp => 406,
        Hit::ListDown => 407,
        Hit::DetailsUp => 408,
        Hit::DetailsDown => 409,
        Hit::ToastOpen => 410,
        Hit::ToastDismiss => 411,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keyboard_filter_and_draft_never_change_saved_preferences() {
        let g = Geometry::panel(560, 490, 96).unwrap();
        let original = Preferences::default();
        let mut model = Model::Settings(SettingsView::new(original, true, None));
        let (mut surrogate, mut selected) = (None, false);
        for unit in "оБлОжКи".encode_utf16() {
            character(model.query_mut(), &mut surrogate, &mut selected, unit);
        }
        let Model::Settings(view) = &model else {
            unreachable!()
        };
        assert_eq!(view.categories(), vec![Category::CoversMetadata]);
        assert_eq!(key(&mut model, g, 13, false, false), (true, None));
        assert_eq!(model.focus(), Hit::Popup(Category::CoversMetadata));
        activate(&mut model, g, Hit::Popup(Category::CoversMetadata));
        activate(&mut model, g, Hit::History(Category::Updates));
        let Model::Settings(view) = &model else {
            unreachable!()
        };
        assert_ne!(view.draft, original);
        assert_eq!(view.saved, original);
        assert_ne!(view.draft.history_mask & Category::Updates.bit(), 0);
        activate(&mut model, g, Hit::Reset);
        let Model::Settings(view) = &model else {
            unreachable!()
        };
        assert_eq!(view.draft, original);
        assert_eq!(
            key(&mut model, g, 27, false, false),
            (true, Some(Hit::Cancel))
        );
    }

    #[test]
    fn tab_skips_locked_history_and_utf16_search_stays_bounded() {
        let g = Geometry::panel(560, 490, 96).unwrap();
        let mut model = Model::Settings(SettingsView::new(Preferences::default(), false, None));
        let controls = g.controls(&model).into_iter().filter(|c| c.enabled).count();
        for _ in 0..controls {
            key(&mut model, g, 9, false, false);
            assert_ne!(model.focus(), Hit::History(Category::Updates));
            assert_ne!(model.focus(), Hit::Save);
        }
        assert_eq!(model.focus(), Hit::Search);
        key(&mut model, g, 9, true, false);
        assert_eq!(model.focus(), Hit::Cancel);
        let (mut query, mut surrogate, mut selected) = (String::new(), None, false);
        for unit in "ё😀".encode_utf16() {
            character(&mut query, &mut surrogate, &mut selected, unit);
        }
        assert_eq!(query, "ё😀");
        character(&mut query, &mut surrogate, &mut selected, 8);
        assert_eq!(query, "ё");
        for _ in 0..100 {
            character(&mut query, &mut surrogate, &mut selected, b'a' as u16);
        }
        assert_eq!(query.chars().count(), 80);
        selected = true;
        character(&mut query, &mut surrogate, &mut selected, 'Я' as u16);
        assert_eq!(query, "Я");
    }

    #[test]
    fn emergency_stop_relay_requires_the_assigned_key_and_exact_modifiers() {
        assert!(stop_matches(121, 121, false, false, false, false));
        assert!(!stop_matches(121, 115, false, false, false, false));
        assert!(!stop_matches(0, 115, false, false, false, false));
        assert!(stop_matches(256 | 121, 121, true, false, false, false));
        for (control, shift, other, repeat) in [
            (false, false, false, false),
            (true, true, false, false),
            (true, false, true, false),
            (true, false, false, true),
        ] {
            assert!(!stop_matches(256 | 121, 121, control, shift, other, repeat));
        }
    }
}
