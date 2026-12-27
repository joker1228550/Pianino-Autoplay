//! Bounded UIA fragments for the existing group picker and track rack.
//! The selected ListItem is the navigation cursor. Group membership and
//! enabled voices are separate Toggle controls, never partial GetSelection.
use super::super::actions::{Operation, scroll_target};
use super::*;
use crate::notes::{Book, SELECT, selection as s, tracks as t};
use pianino_midi::NoteId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    Selection(bool),
    Tracks(usize, bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    root: usize,
    document: usize,
    revision: u64,
    active: usize,
    pane: Pane,
}
impl Stamp {
    fn read(book: &Book) -> Option<Self> {
        if !book.open || book.text.is_some() || book.streams {
            return None;
        }
        let pane = if let Some(rack) = &book.rack {
            Pane::Tracks(rack.layer, rack.workspace)
        } else if book.selecting() {
            Pane::Selection(book.selection.as_ref()?.marks)
        } else {
            return None;
        };
        Some(Self {
            root: book.root().bytes().as_ptr() as usize,
            document: book.project.bytes().as_ptr() as usize,
            revision: book.project.revision(),
            active: book.layers.active,
            pane,
        })
    }
    fn matches(self, book: &Book) -> bool {
        Self::read(book) == Some(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Action(usize),
    Note(NoteId),
    Mark(NoteId),
    Voice(u16),
    Enabled(u16),
    Octave(u16),
    OctaveStep(u16, bool),
    Source(usize),
    Scroll,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditorCommand {
    stamp: Stamp,
    target: Target,
    // A retained Store/Load/Erase command must never address another slot or
    // turn its first invocation into a different confirmation proposal.
    slot: Option<(usize, usize)>,
}
impl EditorCommand {
    fn new(book: &Book, target: Target) -> Self {
        let stamp = Stamp::read(book).expect("visible editor");
        let slot = match (stamp.pane, target) {
            (Pane::Selection(_), Target::Action(s::STORE | s::LOAD | s::ERASE)) => {
                let p = book.selection.as_ref().unwrap();
                Some((p.slot, p.confirm))
            }
            (Pane::Tracks(..), Target::Action(t::STORE | t::LOAD | t::ERASE)) => {
                let p = book.rack.as_ref().unwrap();
                Some((p.slot, p.confirm))
            }
            _ => None,
        };
        Self {
            stamp,
            target,
            slot,
        }
    }
    fn valid(&self, book: &Book) -> bool {
        if !self.stamp.matches(book) {
            return false;
        }
        self.slot.is_none_or(|expected| match self.stamp.pane {
            Pane::Selection(_) => book
                .selection
                .as_ref()
                .is_some_and(|p| (p.slot, p.confirm) == expected),
            Pane::Tracks(..) => book
                .rack
                .as_ref()
                .is_some_and(|p| (p.slot, p.confirm) == expected),
        })
    }
    fn identity(&self) -> String {
        format!("{:?}:{:?}:{:?}", self.stamp, self.target, self.slot)
    }
}

pub(crate) fn context(book: &Book) -> Option<String> {
    Stamp::read(book).map(|stamp| format!("{stamp:?}"))
}

fn note_index(book: &Book, id: NoteId) -> Option<usize> {
    book.project.info(id).map(|info| info.original)
}
fn voice_index(book: &Book, id: u16) -> Option<usize> {
    book.rack
        .as_ref()?
        .voices
        .iter()
        .position(|voice| voice.id == id)
}
fn voice_name(id: u16) -> String {
    if id >= 10_000 {
        format!("Канал {}", id - 9_999)
    } else {
        format!("Дорожка {}", id + 1)
    }
}
fn note_name(book: &Book, index: usize) -> String {
    let id = book.project.ids()[index];
    let info = book.project.info(id).expect("visible original note");
    format!(
        "Нота {}, MIDI {}, {}, сила {}, начало {}",
        index + 1,
        info.edited.pitch,
        book.track_label(index),
        info.edited.velocity,
        info.edited.start_tick
    )
}

fn selection_id(key: usize) -> &'static str {
    match key {
        27 => "back",
        s::APPLY => "edit",
        s::LEARN => "learn",
        s::HEAR => "hear",
        sc::PAUSE => "pause",
        sc::STOP => "stop",
        s::PREV_PAGE => "previous-page",
        s::NEXT_PAGE => "next-page",
        s::MARKS => "bookmarks",
        s::BACK => "selection",
        s::FROM => "from",
        s::TO => "to",
        s::TRACK => "track",
        s::ALL => "all",
        s::TOGGLE => "toggle",
        s::CLEAR => "clear",
        s::PREV_SLOT => "previous-slot",
        s::NEXT_SLOT => "next-slot",
        s::STORE => "store",
        s::LOAD => "load",
        s::ERASE => "erase",
        _ => unreachable!("painted group action"),
    }
}
fn track_id(key: usize) -> &'static str {
    match key {
        27 => "cancel",
        t::APPLY => "apply",
        t::A => "before",
        t::B => "after",
        sc::PAUSE => "pause",
        sc::STOP => "stop",
        t::EARLIER => "earlier",
        t::LATER => "later",
        t::ALL => "all",
        t::MELODY => "melody",
        t::LIGHT => "light",
        t::WORKSPACE => "workspace",
        t::PREV_SLOT => "previous-slot",
        t::NEXT_SLOT => "next-slot",
        t::STORE => "store",
        t::LOAD => "load",
        t::ERASE => "erase",
        t::PREV_PAGE => "previous-page",
        t::NEXT_PAGE => "next-page",
        t::PREV_PRESET => "previous-preset",
        t::NEXT_PRESET => "next-preset",
        t::IMPORT => "import",
        t::PREV_CUE => "previous-cue",
        t::NEXT_CUE => "next-cue",
        _ => unreachable!("painted track action"),
    }
}

impl Builder<'_> {
    fn editor_node(&mut self, mut node: Node, target: Target) {
        let command = EditorCommand::new(&self.app.book, target);
        node.identity = command.identity();
        node.enabled &= source::available(self.app);
        self.add(node, Some(Command::Editor(command)));
    }

    pub(super) fn selection(&mut self) {
        let book = &self.app.book;
        let panel = book.selection.as_ref().unwrap();
        let scroll = self.layout.accessible_selection_scroll(book);
        let mut list = Node::new(
            "selection.notes",
            "Текущая нота для навигации",
            Role::List,
            self.layout.accessible_selection_list(book),
        );
        list.help = format!(
            "Выбор строки перемещает только текущую ноту. Отметки группы — отдельные переключатели. Отмечено {} из {}. Прокрутка не меняет текущую ноту или группу.",
            panel.rows.len(),
            scroll.total
        );
        list.selection_required = scroll.total != 0;
        list.scroll = Some(scroll);
        self.editor_node(list, Target::Scroll);
        let mut rows: Vec<_> = (scroll.first
            ..scroll
                .first
                .saturating_add(scroll.visible)
                .min(scroll.total))
            .collect();
        if book.cursor < scroll.total && !rows.contains(&book.cursor) {
            rows.push(book.cursor);
            rows.sort_unstable();
        }
        for index in rows {
            let id = book.project.ids()[index];
            let name = note_name(book, index);
            let row_id = format!("selection.note.{}.{}", id.track, id.ordinal);
            let bounds = self.layout.accessible_selection_row(book, index);
            let mut row = Node::button(&row_id, &name, bounds);
            row.parent = "selection.notes".into();
            row.role = Role::ListItem;
            row.selected = Some(index == book.cursor);
            row.tab_stop = index == book.cursor;
            row.scroll_item = true;
            row.offscreen = bounds.width == 0.;
            row.help = "Текущая нота для навигации. Select не изменяет отметку группы.".into();
            self.editor_node(row, Target::Note(id));
            // Keep only the current row and viewport, not all marked notes.
            // Its checkbox is independently addressable by stable source ID.
            let mut check = Node::new(
                format!("{row_id}.marked"),
                format!("Отметить в группе: {name}"),
                Role::CheckBox,
                self.layout.accessible_selection_check(book, index),
            );
            check.parent = row_id;
            check.focusable = true;
            check.tab_stop = index == book.cursor;
            check.toggle = Some(panel.rows.contains(&index));
            check.offscreen = bounds.width == 0.;
            check.scroll_item = true;
            check.help = "Переключает отметку только этой ноты и делает её текущей, как щелчок по флажку. Не применяет правку.".into();
            self.editor_node(check, Target::Mark(id));
        }
        for (key, bounds, label) in self.layout.accessible_selection(book) {
            let mut node = Node::button(
                format!("selection.action.{}", selection_id(key)),
                label,
                bounds,
            );
            node.focused = panel.action() == key;
            node.enabled = match key {
                s::APPLY | s::HEAR | s::STORE => !panel.rows.is_empty(),
                s::LEARN => crate::win::lesson::selection_entry_available(self.app),
                s::LOAD | s::ERASE => book.project.bookmarks().count(panel.slot) != 0,
                sc::PAUSE | sc::STOP => self.app.audition.is_some(),
                s::PREV_PAGE => scroll.first > 0,
                s::NEXT_PAGE => scroll.first + scroll.visible < scroll.total,
                _ => true,
            };
            node.help = match key {
                s::APPLY => "Открывает правку отмеченных нот. Изменения потребуют отдельного «Применить».",
                s::LEARN => "Открывает настройку обучения по отмеченным нотам без запуска. Границы расширяются до показанных тактов. Возврат сохраняет исходное выделение и позицию композиции.",
                s::ALL => "Отмечает все ноты источника, включая строки вне видимой страницы.",
                s::CLEAR => "Снимает все отметки группы; текущая нота остаётся прежней.",
                s::STORE => "Сохраняет группу в выбранной закладке проекта. Для замены занятой ячейки требуется повторное явное нажатие.",
                s::LOAD => "Заменяет группу нотами выбранной закладки; не начинает воспроизведение.",
                s::ERASE => "Очищает выбранную закладку после повторного явного подтверждения.",
                _ => "Существующее действие панели выделения нот.",
            }.into();
            self.editor_node(node, Target::Action(key));
        }
        if panel.marks {
            let mut slot = Node::new(
                "selection.slot",
                format!("Ячейка закладки {} из 16", panel.slot + 1),
                Role::Text,
                self.layout.accessible_selection_slot(),
            );
            slot.help = format!(
                "Нот в ячейке: {}. Отмечено в текущей группе: {}.",
                book.project.bookmarks().count(panel.slot),
                panel.rows.len()
            );
            self.add(slot, None);
        }
        self.status(book.message.map(str::to_owned).unwrap_or_else(|| {
            format!(
                "Текущая нота {} из {}. В группе {}. Правка открывается только явным действием.",
                book.cursor + 1,
                scroll.total,
                panel.rows.len()
            )
        }));
    }

    pub(super) fn tracks(&mut self) {
        let book = &self.app.book;
        let rack = book.rack.as_ref().unwrap();
        let scroll = self.layout.accessible_track_scroll(rack);
        let mut list = Node::new(
            "tracks.voices",
            "Текущая дорожка для навигации",
            Role::List,
            self.layout.accessible_track_list(),
        );
        list.help = format!(
            "Выбор строки перемещает только текущую дорожку. Включение и октава — отдельные поля черновика. Включено {} из {}. Прокрутка не меняет вариант.",
            rack.enabled(),
            rack.voices.len()
        );
        list.selection_required = !rack.voices.is_empty();
        list.scroll = Some(scroll);
        self.editor_node(list, Target::Scroll);
        let mut rows: Vec<_> = (scroll.first
            ..scroll
                .first
                .saturating_add(scroll.visible)
                .min(scroll.total))
            .collect();
        if rack.cursor < scroll.total && !rows.contains(&rack.cursor) {
            rows.push(rack.cursor);
            rows.sort_unstable();
        }
        for index in rows {
            let voice = &rack.voices[index];
            let name = voice_name(voice.id);
            let id = format!("tracks.voice.{}", voice.id);
            let bounds = self.layout.accessible_track_row(rack, index);
            let mut row = Node::button(&id, &name, bounds);
            row.role = Role::ListItem;
            row.parent = "tracks.voices".into();
            row.selected = Some(index == rack.cursor);
            row.tab_stop = index == rack.cursor;
            row.scroll_item = true;
            row.offscreen = bounds.width == 0.;
            row.help =
                "Текущая дорожка для навигации. Select не включает и не выключает дорожку.".into();
            self.editor_node(row, Target::Voice(voice.id));
            let mut check = Node::new(
                format!("{id}.enabled"),
                format!("Включить: {name}"),
                Role::CheckBox,
                self.layout.accessible_track_check(rack, index),
            );
            check.parent = id.clone();
            check.focusable = true;
            check.tab_stop = index == rack.cursor;
            check.toggle = Some(rack.plan.current.enabled(voice.id));
            check.scroll_item = true;
            check.offscreen = bounds.width == 0.;
            check.help = "Изменяет только черновик варианта. Сохранённый источник остаётся прежним до «Применить».".into();
            self.editor_node(check, Target::Enabled(voice.id));
            let mut octave = Node::new(
                format!("{id}.octave"),
                format!("Октава: {name}"),
                Role::Slider,
                self.layout.accessible_track_octave(rack, index),
            );
            octave.parent = id;
            octave.focusable = true;
            octave.tab_stop = index == rack.cursor;
            octave.range = Some(Range {
                value: f64::from(rack.plan.current.octave(voice.id)),
                min: -3.,
                max: 3.,
                step: 1.,
            });
            octave.scroll_item = true;
            octave.offscreen = bounds.width == 0.;
            octave.help = "Перенос от −3 до +3 октав в черновике. Допустимость звучания проверяется при явном применении.".into();
            self.editor_node(octave, Target::Octave(voice.id));
        }
        let controls = self.layout.accessible_tracks(self.app, rack);
        if book.root().sheet().is_some() {
            let mut list = Node::new(
                "tracks.sources",
                "Источник варианта",
                Role::List,
                source_bounds(&controls),
            );
            list.selection_required = true;
            list.help = "Выбор источника меняет только панель черновика. Для публикации нужен «Применить». Несохранённую настройку дорожек сначала примените или отмените.".into();
            self.add(list, None);
        }
        for (key, bounds, label, enabled) in controls {
            let (id, target, name) = if (t::SOURCE..=t::LAST_SOURCE).contains(&key) {
                let layer = key - t::SOURCE;
                (
                    format!("tracks.source.{layer}"),
                    Target::Source(layer),
                    label,
                )
            } else if (t::DOWN..t::UP + rack.voices.len()).contains(&key) {
                let up = key >= t::UP;
                let index = key - if up { t::UP } else { t::DOWN };
                let voice = rack.voices[index].id;
                (
                    format!("tracks.voice.{voice}.{}", if up { "up" } else { "down" }),
                    Target::OctaveStep(voice, up),
                    format!(
                        "{}: {} октаву",
                        voice_name(voice),
                        if up {
                            "повысить"
                        } else {
                            "понизить"
                        }
                    ),
                )
            } else {
                (
                    format!("tracks.action.{}", track_id(key)),
                    Target::Action(key),
                    label,
                )
            };
            let mut node = Node::button(id, name, bounds);
            node.enabled = enabled;
            node.focused = rack.focus == key;
            match target {
                Target::Source(layer) => {
                    node.parent = "tracks.sources".into();
                    node.role = Role::ListItem;
                    node.selected = Some(layer == rack.layer);
                    node.tab_stop = layer == rack.layer;
                    node.help =
                        "Целевой источник черновика; применённая партия пока не меняется.".into();
                }
                Target::OctaveStep(voice, _) => {
                    node.parent = format!("tracks.voice.{voice}");
                }
                Target::Action(t::LIGHT | t::WORKSPACE) => {
                    node.role = Role::CheckBox;
                    node.invoke = false;
                    node.toggle = Some(if key == t::LIGHT {
                        rack.plan.current.light
                    } else {
                        rack.workspace
                    });
                }
                Target::Action(t::APPLY) => {
                    node.help = "Проверяет и применяет текущий вариант одним обратимым действием. Не начинает воспроизведение.".into();
                }
                Target::Action(t::STORE | t::ERASE) => {
                    node.help = "Операция относится к текущей ячейке черновика. Замена или удаление требует повторного явного подтверждения.".into();
                }
                _ => {}
            }
            self.editor_node(node, target);
        }
        if rack.workspace {
            if let Some(workspace) = t::workspace(book) {
                self.add(
                    Node::new(
                        "tracks.preset",
                        format!(
                            "Вариант из файла: {}",
                            t::preset_name(workspace, rack.preset)
                        ),
                        Role::Text,
                        self.layout.accessible_track_preset(),
                    ),
                    None,
                );
                self.add(
                    Node::new(
                        "tracks.cue",
                        format!("Позиция из файла: {}", t::cue_name(workspace, rack.cue)),
                        Role::Text,
                        self.layout.accessible_track_cue(),
                    ),
                    None,
                );
            }
        } else if !rack.voices.is_empty() {
            let mut node = Node::new(
                "tracks.slot",
                format!("Ячейка варианта {} из 16", rack.slot + 1),
                Role::Text,
                self.layout.accessible_track_slot(),
            );
            node.help = if rack.plan.slots[rack.slot].is_some() {
                "Ячейка занята"
            } else {
                "Ячейка пуста"
            }
            .into();
            self.add(node, None);
        }
        self.status(
            book.message
                .unwrap_or(if rack.dirty() || rack.layer != book.layers.active {
                    "Черновик дорожек. Примените или отмените изменения."
                } else {
                    "Текущий вариант. Изменения применяются только явным действием."
                }),
        );
    }
}

fn source_bounds(controls: &[(usize, Bounds, String, bool)]) -> Bounds {
    let mut rows = controls
        .iter()
        .filter(|(key, ..)| (t::SOURCE..=t::LAST_SOURCE).contains(key));
    let Some((_, first, ..)) = rows.next() else {
        return Bounds::default();
    };
    let mut bounds = *first;
    for (_, next, ..) in rows {
        bounds.width = (next.x + next.width - bounds.x).max(bounds.width);
    }
    bounds
}

fn single_selection(mode: u8, selected: bool) -> i32 {
    match mode {
        0 => ffi::OK,
        1 if selected => ffi::OK,
        1 | 2 => ffi::INVALID_OPERATION,
        _ => ffi::NOT_SUPPORTED,
    }
}

pub(crate) fn execute(hwnd: Handle, app: &mut App, command: &EditorCommand, op: &Operation) -> i32 {
    if !command.valid(&app.book) {
        return ffi::UNAVAILABLE;
    }
    if !source::available(app) {
        return ffi::NOT_ENABLED;
    }
    let book = &app.book;
    let key = match (command.target, op) {
        (Target::Action(key), Operation::Invoke) if !matches!(key, t::LIGHT | t::WORKSPACE) => key,
        (Target::Action(key @ (t::LIGHT | t::WORKSPACE)), Operation::Toggle) => key,
        (Target::Note(id), Operation::Select(mode)) => {
            let Some(index) = note_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            let result = single_selection(*mode, book.cursor == index);
            if result != ffi::OK || *mode != 0 {
                return result;
            }
            SELECT + index
        }
        (Target::Voice(id), Operation::Select(mode)) => {
            let Some(index) = voice_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            let result = single_selection(*mode, book.rack.as_ref().unwrap().cursor == index);
            if result != ffi::OK || *mode != 0 {
                return result;
            }
            t::ROW + index
        }
        (Target::Source(layer), Operation::Select(mode)) => {
            let result = single_selection(*mode, book.rack.as_ref().unwrap().layer == layer);
            if result != ffi::OK || *mode != 0 {
                return result;
            }
            t::SOURCE + layer
        }
        (Target::Note(id), Operation::Invoke) => {
            let Some(index) = note_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            SELECT + index
        }
        (Target::Mark(id), Operation::Toggle) => {
            let Some(index) = note_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            s::CHECK + index
        }
        (Target::Voice(id), Operation::Invoke) => {
            let Some(index) = voice_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            t::ROW + index
        }
        (Target::Source(layer), Operation::Invoke) => t::SOURCE + layer,
        (Target::Enabled(id), Operation::Toggle) => {
            let Some(index) = voice_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            t::CHECK + index
        }
        (Target::OctaveStep(id, up), Operation::Invoke) => {
            let Some(index) = voice_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            if up { t::UP + index } else { t::DOWN + index }
        }
        (Target::Octave(id), Operation::Range(value)) => {
            if !(Range {
                value: 0.,
                min: -3.,
                max: 3.,
                step: 1.,
            })
            .accepts(*value)
            {
                return ffi::INVALID_ARGUMENT;
            }
            let Some(index) = voice_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            let old = book.rack.as_ref().unwrap().plan.current.octave(id);
            let value = *value as i8;
            let key = if value > old {
                t::UP + index
            } else {
                t::DOWN + index
            };
            for _ in 0..value.abs_diff(old) {
                source::handle(hwnd, app, key);
            }
            return ffi::OK;
        }
        (Target::Scroll, Operation::ScrollAmount(..) | Operation::ScrollPercent(..)) => {
            let layout = client_layout(hwnd);
            let scroll = match command.stamp.pane {
                Pane::Selection(_) => layout.accessible_selection_scroll(book),
                Pane::Tracks(..) => layout.accessible_track_scroll(book.rack.as_ref().unwrap()),
            };
            let first = match scroll_target(scroll, op) {
                Ok(first) => first,
                Err(error) => return error,
            };
            scroll_to(&mut app.book, command.stamp.pane, first, scroll.visible);
            return ffi::OK;
        }
        (target, Operation::ScrollIntoView) => {
            let layout = client_layout(hwnd);
            let (scroll, index) = match target {
                Target::Note(id) | Target::Mark(id) => (
                    layout.accessible_selection_scroll(book),
                    note_index(book, id),
                ),
                Target::Voice(id) | Target::Enabled(id) | Target::Octave(id) => (
                    layout.accessible_track_scroll(book.rack.as_ref().unwrap()),
                    voice_index(book, id),
                ),
                _ => return ffi::NOT_SUPPORTED,
            };
            let Some(index) = index else {
                return ffi::UNAVAILABLE;
            };
            scroll_to(
                &mut app.book,
                command.stamp.pane,
                scroll.reveal(index),
                scroll.visible,
            );
            return ffi::OK;
        }
        _ => return ffi::NOT_SUPPORTED,
    };
    source::handle(hwnd, app, key);
    ffi::OK
}

fn scroll_to(book: &mut Book, pane: Pane, first: usize, visible: usize) {
    match pane {
        Pane::Selection(_) => book.scroll_to(first, visible),
        Pane::Tracks(..) => book.rack.as_mut().unwrap().scroll_to(first, visible),
    }
}

pub(crate) fn focus(book: &mut Book, command: &EditorCommand) -> i32 {
    if !command.valid(book) {
        return ffi::UNAVAILABLE;
    }
    match command.target {
        Target::Note(id) | Target::Mark(id) => {
            let Some(index) = note_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            book.jump(SELECT + index);
        }
        Target::Voice(id)
        | Target::Enabled(id)
        | Target::Octave(id)
        | Target::OctaveStep(id, _) => {
            let Some(index) = voice_index(book, id) else {
                return ffi::UNAVAILABLE;
            };
            let rack = book.rack.as_mut().unwrap();
            rack.cursor = index;
            rack.follow_cursor();
        }
        Target::Action(key) => match command.stamp.pane {
            Pane::Selection(_) => book.selection.as_mut().unwrap().focus_action(key),
            Pane::Tracks(..) => book.rack.as_mut().unwrap().focus = key,
        },
        Target::Source(layer) => book.rack.as_mut().unwrap().focus = t::SOURCE + layer,
        Target::Scroll => return ffi::NOT_SUPPORTED,
    }
    ffi::OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn book() -> Book {
        let mut book = Book::read(
            Path::new("editors.autoplay"),
            include_bytes!("../../../../../fixtures/t05-streams.autoplay"),
        )
        .unwrap();
        book.open = true;
        book
    }
    #[test]
    fn retained_commands_never_follow_another_panel_layer_slot_or_document() {
        let mut b = book();
        b.pick();
        let note = EditorCommand::new(&b, Target::Mark(b.id()));
        assert!(note.valid(&b));
        b.select(s::MARKS).unwrap();
        assert!(!note.valid(&b));
        let store = EditorCommand::new(&b, Target::Action(s::STORE));
        b.select(s::NEXT_SLOT).unwrap();
        assert!(!store.valid(&b));
        b.select(27).unwrap();
        b.select(27).unwrap();
        b.open_rack().unwrap();
        let old = EditorCommand::new(&b, Target::Action(t::APPLY));
        b.rack_action(t::SOURCE + 2, 4).unwrap();
        assert!(!old.valid(&b));
        let old = EditorCommand::new(&b, Target::Action(t::APPLY));
        let mut replacement = book();
        replacement.open_rack().unwrap();
        replacement.rack_action(t::SOURCE + 2, 4).unwrap();
        assert!(!old.valid(&replacement));
        b.rack_action(27, 4).unwrap();
        assert!(!old.valid(&b));
    }

    #[test]
    fn current_item_is_required_single_selection_independent_of_membership() {
        assert_eq!(single_selection(0, false), ffi::OK);
        assert_eq!(single_selection(1, true), ffi::OK);
        for (mode, current) in [(1, false), (2, true), (2, false)] {
            assert_eq!(single_selection(mode, current), ffi::INVALID_OPERATION);
        }
        let mut b = book();
        b.pick();
        let group = b.selection.as_ref().unwrap().rows.clone();
        let command = EditorCommand::new(&b, Target::Note(b.project.ids()[1]));
        let before = b.recovery_bytes().unwrap();
        assert_eq!(focus(&mut b, &command), ffi::OK);
        assert_eq!(b.cursor, 1);
        assert_eq!(b.selection.as_ref().unwrap().rows, group);
        assert_eq!(b.recovery_bytes().unwrap(), before);
        assert!(!b.dirty() && !b.can_undo());
    }
}
