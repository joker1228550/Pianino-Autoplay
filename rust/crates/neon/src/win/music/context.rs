//! An owned L02 visit pins the visible selection, source identity and revision.
//! Menu navigation never performs an operation; leaf commands reuse the owners.
use super::{Action as MusicAction, App, Confirm, Handle, Panel, SetAction, canvas, invalidate};
use crate::library::{Id, Song};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Root,
    Game,
    Queue,
    Edit,
    Tags,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Open,
    Update,
    Listen,
    Game,
    Prepare,
    Automatic,
    Manual,
    Queue,
    Insert,
    Append,
    RemoveQueue,
    ShowQueue,
    Favorite,
    Edit,
    Rename,
    Number,
    Tags,
    AddTags,
    RemoveTags,
    ReplaceTags,
    MoveSet,
    Verify,
    Unverify,
    Cover,
    Up,
    Down,
    Details,
    Locate,
    Remove,
    Back,
    Close,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Available,
    Changed,
    Missing,
    Group,
}

pub(crate) struct Menu {
    owner: u64,
    stage: u64,
    pub page: Page,
    pub focus: Item,
    pub anchor: (i32, i32),
    pub title: String,
    library: (PathBuf, Option<[u8; 32]>),
    selected: [u8; 32],
    visible: [u8; 32],
    songs: Vec<Song>,
    current: usize,
    query: String,
    filters: (Option<Id>, bool, bool, bool),
    confirmation: Option<Confirm>,
    return_focus: MusicAction,
    source: Source,
    checked: usize,
    favorite: bool,
}

impl Menu {
    pub fn items(&self) -> Vec<Item> {
        use Item::*;
        match self.page {
            Page::Root => vec![
                if self.source == Source::Changed {
                    Update
                } else {
                    Open
                },
                Listen,
                Game,
                Queue,
                Favorite,
                Edit,
                Locate,
                Remove,
                Close,
            ],
            Page::Game => vec![Prepare, Automatic, Manual, Back, Close],
            Page::Queue => vec![Insert, Append, RemoveQueue, ShowQueue, Back, Close],
            Page::Edit => vec![
                Rename,
                Number,
                Tags,
                MoveSet,
                if self.checked == self.songs.len() {
                    Unverify
                } else {
                    Verify
                },
                Cover,
                Up,
                Down,
                Details,
                Back,
                Close,
            ],
            Page::Tags => vec![AddTags, RemoveTags, ReplaceTags, Back, Close],
        }
    }
    pub fn heading(&self) -> &'static str {
        match self.page {
            Page::Root => "Действия с композицией",
            Page::Game => "Игра и MP3",
            Page::Queue => "Очередь прослушивания",
            Page::Edit => "Изменить",
            Page::Tags => "Теги",
        }
    }
    pub fn description(&self) -> String {
        format!(
            "Выбрано: {}. Проверено пользователем: {}. {}",
            self.songs.len(),
            self.checked,
            match self.source {
                Source::Available => "Источник доступен; версия проверяется при открытии.",
                Source::Changed => "Источник изменился; обновление требует явной команды.",
                Source::Missing => "Источник недоступен. Запись и сведения сохранены.",
                Source::Group => "Одиночные команды недоступны для группы.",
            }
        )
    }
    pub fn short_description(&self) -> String {
        format!(
            "{} · Проверено {} из {}",
            match self.source {
                Source::Available => "Источник доступен",
                Source::Changed => "Источник изменился",
                Source::Missing => "Источник не найден",
                Source::Group => "Групповые действия",
            },
            self.checked,
            self.songs.len()
        )
    }
    fn current(&self, p: &Panel) -> bool {
        let (path, revision) = p.lib.view_stamp();
        eligible(p)
            && self.library.0 == path
            && self.library.1 == revision
            && p.view.snapshot_current(&p.lib)
            && p.view.visible_digest(&p.lib) == Some(self.visible)
            && p.view.selected_digest() == self.selected
            && p.view.current == self.current
            && p.view.query == self.query
            && (
                p.view.set,
                p.view.favorites,
                p.view.unchecked,
                p.view.alphabetical,
            ) == self.filters
            && p.confirm == self.confirmation
            && self
                .songs
                .iter()
                .all(|song| p.lib.live_song(song.id) == Some(song))
    }
    fn one(&self) -> bool {
        self.songs.len() == 1
    }
}

fn eligible(p: &Panel) -> bool {
    p.writer.is_none()
        && !p.busy()
        && !p.composing
        && p.name.is_none()
        && p.card.is_none()
        && p.picker.is_none()
        && p.art.editor.is_none()
        && p.legacy.is_none()
        && p.resume.is_none()
        && p.transfer.is_none()
        && p.audit.is_none()
        && !p.deck.open
}

pub(crate) fn open(
    p: &mut Panel,
    layout: &canvas::Layout,
    row: Option<usize>,
    anchor: Option<(i32, i32)>,
) -> bool {
    if !eligible(p) || !p.view.snapshot_current(&p.lib) {
        return false;
    }
    let first = p.view.first_row(layout.music_count());
    if let Some(index) = row {
        let Some(song) = p.view.song(&p.lib, index) else {
            return false;
        };
        if !p.view.marked().contains(&song.id) {
            p.confirm = None;
            p.focus_row(index, false, false);
        } else {
            p.view.current = index;
            p.focus = MusicAction::Row(index);
        }
        p.view.scroll_to(first, layout.music_count());
    }
    if p.view.marked().is_empty() {
        return false;
    }
    let songs: Vec<_> = p.view.marked_songs(&p.lib).into_iter().cloned().collect();
    if songs.is_empty() {
        return false;
    }
    let source = if songs.len() != 1 {
        Source::Group
    } else if !songs[0].path.is_file() {
        Source::Missing
    } else if matches!(&p.confirm, Some(Confirm::Changed(id, _)) if *id == songs[0].id) {
        Source::Changed
    } else {
        Source::Available
    };
    let checked = songs.iter().filter(|s| p.lib.checked(s.id)).count();
    let favorite = songs.iter().all(|s| s.favorite);
    let title = if songs.len() == 1 {
        songs[0].title.clone()
    } else {
        format!("Выбрано композиций: {}", songs.len())
    };
    let (path, revision) = p.lib.view_stamp();
    p.context = Some(Menu {
        owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
        stage: 0,
        page: Page::Root,
        focus: Item::Close,
        anchor: anchor.unwrap_or_else(|| layout.music_context_anchor(p.view.current, first)),
        title,
        library: (path.to_path_buf(), revision),
        selected: p.view.selected_digest(),
        visible: p.view.visible_digest(&p.lib).unwrap(),
        songs,
        current: p.view.current,
        query: p.view.query.clone(),
        filters: (
            p.view.set,
            p.view.favorites,
            p.view.unchecked,
            p.view.alphabetical,
        ),
        confirmation: p.confirm.clone(),
        return_focus: p.focus,
        source,
        checked,
        favorite,
    });
    select_first(p);
    true
}

pub(crate) fn dismiss(p: &mut Panel) {
    if let Some(menu) = p.context.take() {
        p.focus = menu.return_focus;
    }
}

pub(crate) fn enabled_for(p: &Panel, item: Item) -> bool {
    use Item::*;
    let Some(menu) = &p.context else {
        return false;
    };
    if !menu.items().contains(&item) {
        return false;
    }
    if matches!(item, Close | Back) {
        return true;
    }
    if !menu.current(p) {
        return false;
    }
    let one = menu.one();
    let available = one && menu.source == Source::Available;
    match item {
        Open | Listen | Game | Prepare | Automatic | Manual => available,
        Update => one && menu.source == Source::Changed,
        Locate => one && menu.source == Source::Missing,
        Rename | Cover => one,
        Number => !one,
        RemoveQueue => {
            one && p
                .deck
                .queue
                .items
                .iter()
                .any(|row| row.id == menu.songs[0].id)
        }
        MoveSet => p.view.set.is_some() && p.lib.sets().len() > 1,
        Up | Down => {
            one && !p.view.alphabetical
                && !p.view.favorites
                && !p.view.unchecked
                && p.view.query.is_empty()
                && p.view
                    .rows()
                    .iter()
                    .position(|&i| p.lib.songs()[i].id == menu.songs[0].id)
                    .is_some_and(|i| {
                        if item == Up {
                            i > 0
                        } else {
                            i + 1 < p.view.rows().len()
                        }
                    })
        }
        _ => true,
    }
}

pub(crate) fn label(p: &Panel, item: Item) -> &'static str {
    use Item::*;
    match item {
        Open => "Открыть в Студии",
        Update => "Обновить и открыть",
        Listen => "Прослушать",
        Game => "Игра и MP3  ›",
        Prepare => "Открыть подготовку к игре",
        Automatic => "Автоматически",
        Manual => "Самостоятельно",
        Queue => "Очередь прослушивания  ›",
        Insert => "Играть следующими",
        Append => "Добавить в конец",
        RemoveQueue => "Убрать из очереди",
        ShowQueue => "Открыть очередь и длительность",
        Favorite if p.context.as_ref().is_some_and(|m| m.favorite) => "Убрать из избранного",
        Favorite => "В избранное",
        Edit => "Изменить  ›",
        Rename => "Переименовать…",
        Number => "Нумерованные названия…",
        Tags => "Теги  ›",
        AddTags => "Добавить теги…",
        RemoveTags => "Убрать теги…",
        ReplaceTags => "Заменить теги…",
        MoveSet => "Перенести в подборку…",
        Verify => "Отметить «Проверено»",
        Unverify => "Вернуть отметку «На проверку»",
        Cover => "Обложка…",
        Up => "Переместить выше",
        Down => "Переместить ниже",
        Details => "Сведения…",
        Locate => "Найти исходный файл…",
        Remove if p.removing() => "Подтвердить удаление записей",
        Remove => "Убрать из моей музыки…",
        Back => "‹ Назад",
        Close => "Закрыть меню",
    }
}

pub(crate) fn help(p: &Panel, item: Item) -> &'static str {
    use Item::*;
    let Some(menu) = &p.context else {
        return "Меню закрыто.";
    };
    if !matches!(item, Back | Close) && !menu.current(p) {
        return "Список или выбранные записи изменились. Закройте меню и откройте его заново.";
    }
    if !enabled_for(p, item) {
        return match item {
            Up | Down
                if p.view.alphabetical
                    || p.view.favorites
                    || p.view.unchecked
                    || !p.view.query.is_empty() =>
            {
                "Для перемещения выберите «По порядку» и сбросьте поиск и фильтры."
            }
            Up | Down => "Выберите одну запись, которую можно переместить в эту сторону.",
            Number => "Нумерованные названия доступны для нескольких выбранных записей.",
            MoveSet => "Откройте исходную подборку; должна существовать другая целевая подборка.",
            RemoveQueue => "Выберите одну запись, которая уже находится в очереди.",
            Locate => "Доступно для одной записи с недоступным исходным файлом.",
            _ if !menu.one() => "Эта команда доступна для одной выбранной записи.",
            _ => "Исходный файл недоступен или изменился. Найдите его либо явно обновите запись.",
        };
    }
    match item {
        Open => {
            "Открыть без запуска. Несохранённые правки и версия исходного файла проверяются существующим загрузчиком."
        }
        Update => {
            "Явно принять обнаруженную новую версию источника и открыть без запуска. Несохранённые правки защищены."
        }
        Listen => {
            "Явно запустить выбранную композицию существующим локальным плеером очереди. Игровое исполнение не запускается."
        }
        Prepare => {
            "Открыть проверенную композицию и подготовку игры и MP3. Исполнение запускается отдельной командой."
        }
        Automatic => {
            "Открыть подготовку выбранной композиции с автоматическим режимом. Параметры сохраняются отдельно; исполнение не запускается."
        }
        Manual => {
            "Открыть подготовку выбранной композиции с ручным режимом. Параметры сохраняются отдельно; наблюдение клавиатуры и исполнение не запускаются."
        }
        Insert | Append => {
            "Добавить выбранные записи в существующую очередь без запуска прослушивания."
        }
        RemoveQueue => {
            "Удалить только выбранную позицию очереди. Запись библиотеки и исходный файл сохраняются."
        }
        ShowQueue => "Открыть очередь, порядок и длительность без запуска музыки.",
        Rename | Number | AddTags | RemoveTags | ReplaceTags | Verify | Unverify => {
            "Изменить черновик сведений. Окончательное сохранение и отмена выполняются в карточке сведений."
        }
        MoveSet => {
            "Открыть подборки, выбрать другую целевую подборку и подтвердить существующей командой «Перенести»."
        }
        Cover => {
            "Открыть сведения выбранной композиции и дочерний выбор обложки. Применение обложки выполняется отдельно."
        }
        Remove => {
            "Требуется конкретное подтверждение удаления выбранных записей. Исходные музыкальные файлы сохраняются."
        }
        Back | Close => {
            "Вернуться без выполнения команды; выбранная группа, фильтр и положение списка сохраняются."
        }
        _ => "Действие относится к зафиксированным выбранным записям этого меню.",
    }
}

pub(crate) fn stamp_for(p: &Panel) -> Option<String> {
    let menu = p.context.as_ref()?;
    Some(format!(
        "{}:{}:{:?}:{:?}:{:?}:{:?}:{}:{:?}:{:?}",
        menu.owner,
        menu.stage,
        menu.page,
        p.lib.view_stamp(),
        p.view.selected_digest(),
        p.view.visible_digest(&p.lib),
        p.view.current,
        (
            &p.view.query,
            p.view.set,
            p.view.favorites,
            p.view.unchecked,
            p.view.alphabetical
        ),
        p.confirm
    ))
}
pub(crate) fn stamp(app: &App) -> Option<String> {
    stamp_for(app.music.as_ref()?)
}
pub(crate) fn enabled(app: &App, item: Item) -> bool {
    app.music.as_ref().is_some_and(|p| enabled_for(p, item))
}
pub(crate) fn focus(app: &mut App, item: Item) {
    if let Some(p) = app.music.as_mut().filter(|p| enabled_for(p, item)) {
        p.context.as_mut().unwrap().focus = item;
        app.workspace.focus = None;
    }
}

fn select_first(p: &mut Panel) {
    let first = p
        .context
        .as_ref()
        .unwrap()
        .items()
        .into_iter()
        .find(|&item| enabled_for(p, item))
        .unwrap_or(Item::Close);
    p.context.as_mut().unwrap().focus = first;
}
fn page(p: &mut Panel, next: Page) {
    let menu = p.context.as_mut().unwrap();
    menu.page = next;
    menu.stage = menu.stage.wrapping_add(1);
    select_first(p);
}

fn run(hwnd: Handle, app: &mut App, item: Item) -> Result<(), String> {
    use Item::*;
    let p = app.music.as_mut().ok_or("Библиотека закрыта.")?;
    if !enabled_for(p, item) {
        return Ok(());
    }
    match item {
        Close => {
            dismiss(p);
            return Ok(());
        }
        Back => {
            let previous = if p.context.as_ref().unwrap().page == Page::Tags {
                Page::Edit
            } else {
                Page::Root
            };
            page(p, previous);
            return Ok(());
        }
        Game | Queue | Edit | Tags => {
            page(
                p,
                match item {
                    Game => Page::Game,
                    Queue => Page::Queue,
                    Edit => Page::Edit,
                    _ => Page::Tags,
                },
            );
            return Ok(());
        }
        _ => {}
    }
    p.lib.verify_current()?;
    let id = p.context.as_ref().unwrap().songs[0].id;
    dismiss(p);
    let metadata = match item {
        Rename | Number => Some(MusicAction::Number),
        AddTags => Some(MusicAction::TagAdd),
        RemoveTags => Some(MusicAction::TagRemove),
        ReplaceTags => Some(MusicAction::TagReplace),
        Verify | Unverify => Some(MusicAction::Verified),
        Cover => Some(MusicAction::CoverDetails),
        _ => None,
    };
    if let Some(action) = metadata {
        p.open_card()?;
        return p.detail_action(action);
    }
    if matches!(item, Prepare | Automatic | Manual) {
        let confirmed = p.confirm.take();
        return super::load_song(
            hwnd,
            app,
            confirmed,
            Some(if item == Manual {
                super::workspace::Mode::Manual
            } else {
                super::workspace::Mode::Automatic
            }),
        );
    }
    if matches!(item, Listen | RemoveQueue) {
        return super::playlist::from_library(hwnd, app, id, item == Listen);
    }
    let action = match item {
        Open | Update => MusicAction::Open,
        Insert => MusicAction::Insert,
        Append => MusicAction::Append,
        ShowQueue => MusicAction::Queue,
        Favorite => MusicAction::Favorite,
        MoveSet => MusicAction::Sets,
        Up => MusicAction::Up,
        Down => MusicAction::Down,
        Details => MusicAction::Details,
        Locate => MusicAction::Locate,
        Remove => MusicAction::Remove,
        _ => return Ok(()),
    };
    p.focus = action;
    super::act(hwnd, app, action)?;
    if item == MoveSet
        && let Some(p) = &mut app.music
    {
        if let Some(picker) = &mut p.picker {
            picker.focus = SetAction::Row(picker.current);
        }
        p.notice("Выберите целевую подборку и нажмите «Перенести». Исходная подборка и выделенные записи сохранены.", false);
    }
    Ok(())
}

pub(crate) fn invoke(hwnd: Handle, app: &mut App, item: Item) {
    if let Err(reason) = run(hwnd, app, item)
        && let Some(p) = &mut app.music
    {
        if let Some(menu) = &mut p.context {
            menu.stage = menu.stage.wrapping_add(1);
        }
        p.notice(reason, true);
    }
    invalidate(hwnd);
}

fn navigate(p: &mut Panel, backwards: bool) {
    let menu = p.context.as_ref().unwrap();
    let items = menu.items();
    let i = items
        .iter()
        .position(|&item| item == menu.focus)
        .unwrap_or_default();
    let step = if backwards { items.len() - 1 } else { 1 };
    let next = (1..=items.len())
        .map(|n| items[(i + n * step) % items.len()])
        .find(|&item| enabled_for(p, item));
    if let Some(item) = next {
        p.context.as_mut().unwrap().focus = item;
    }
}

pub(crate) fn keyboard_trigger(key: usize, shift: bool, ctrl: bool, alt: bool) -> bool {
    !ctrl && !alt && (key == 0x5d || key == 0x79 && shift)
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let Some(p) = app.music.as_mut() else {
        return false;
    };
    if p.context.is_none() {
        let keyboard = matches!(msg, 0x100 | 0x104) && lp & (1 << 30) == 0
            // SAFETY: read the modifiers for this foreground window event.
            && keyboard_trigger(wp, unsafe { super::GetKeyState(16) } < 0,
                unsafe { super::GetKeyState(17) } < 0, unsafe { super::GetKeyState(18) } < 0);
        if keyboard || msg == 0x7b && lp == -1 {
            let _ = open(p, layout, None, None);
        } else if matches!(msg, 0x205 | 0x7b) {
            let mut point = [lp as i16 as i32, (lp >> 16) as i16 as i32];
            if msg == 0x7b {
                // SAFETY: two initialized coordinates, owned client HWND.
                if unsafe { ScreenToClient(hwnd, point.as_mut_ptr()) } == 0 {
                    return true;
                }
            }
            if let Some(MusicAction::Row(row) | MusicAction::Mark(row) | MusicAction::Cover(row)) =
                layout.music_hit(p, point[0], point[1])
            {
                let anchor = layout.music_context_point(point[0], point[1]);
                let _ = open(p, layout, Some(row), Some(anchor));
            }
        } else {
            return false;
        }
        if p.context.is_some() {
            app.workspace.focus = None;
        }
        invalidate(hwnd);
        return true;
    }
    let item = match msg {
        0x08 => {
            dismiss(p);
            invalidate(hwnd);
            return false;
        }
        0x100 | 0x104 if lp & (1 << 30) == 0 || matches!(wp, 0x26 | 0x28) => match wp {
            27 | 0x25 if p.context.as_ref().unwrap().page != Page::Root => Some(Item::Back),
            27 | 0x5d => Some(Item::Close),
            0x26 => {
                navigate(p, true);
                None
            }
            0x28 => {
                navigate(p, false);
                None
            }
            9 => {
                navigate(p, unsafe { super::GetKeyState(16) } < 0);
                None
            }
            13 | 32 => Some(p.context.as_ref().unwrap().focus),
            0x27 if matches!(
                p.context.as_ref().unwrap().focus,
                Item::Game | Item::Queue | Item::Edit | Item::Tags
            ) =>
            {
                Some(p.context.as_ref().unwrap().focus)
            }
            _ => None,
        },
        0x201 => Some(
            layout
                .music_context_hit(p, lp as i16 as i32, (lp >> 16) as i16 as i32)
                .unwrap_or(Item::Close),
        ),
        0x205 | 0x7b => Some(Item::Close),
        0x233 => {
            let _ = super::document::music_drop(wp);
            return true;
        }
        0x100..=0x109 | 0x200..=0x20e => None,
        _ => return false,
    };
    if let Some(item) = item {
        invoke(hwnd, app, item);
    } else {
        invalidate(hwnd);
    }
    true
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ScreenToClient(hwnd: Handle, pt: *mut i32) -> i32;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::win::music::details::tests::Fixture;
    use std::fs;

    pub(crate) fn fixture() -> Fixture {
        Fixture::new()
    }
    pub(crate) fn open_group(f: &mut Fixture, layout: &canvas::Layout) {
        assert!(open(&mut f.panel, layout, None, None));
    }
    pub(crate) fn edit(p: &mut Panel) {
        page(p, Page::Edit);
    }
    pub(crate) fn root(p: &mut Panel) {
        page(p, Page::Root);
    }
    pub(crate) fn game(p: &mut Panel) {
        page(p, Page::Game);
    }

    #[test]
    fn context_keyboard_cancel_preserves_group_filter_cursor_focus_and_transport() {
        let mut f = fixture();
        f.panel.view.query = "t".into();
        f.panel.view.filter(&f.panel.lib, None);
        f.panel.view.set_mark(2, true);
        f.panel.focus = MusicAction::Search;
        let layout = canvas::Layout::new(880, 520, 96);
        let before = (
            f.panel.view.ids(),
            f.panel.view.query.clone(),
            f.panel.view.current,
            f.panel.view.first_row(layout.music_count()),
            f.panel.focus,
            f.panel.deck.phase,
            f.panel.deck.queue.items.len(),
        );
        let index = fs::read(f.directory.join("music.pnlib")).unwrap();
        open_group(&mut f, &layout);
        assert!(!enabled_for(&f.panel, Item::Open));
        page(&mut f.panel, Page::Edit);
        assert!(enabled_for(&f.panel, Item::Number));
        assert!(!enabled_for(&f.panel, Item::Rename));
        assert!(!enabled_for(&f.panel, Item::Cover));
        page(&mut f.panel, Page::Tags);
        assert!(enabled_for(&f.panel, Item::ReplaceTags));
        navigate(&mut f.panel, true);
        dismiss(&mut f.panel);
        assert_eq!(
            (
                f.panel.view.ids(),
                f.panel.view.query.clone(),
                f.panel.view.current,
                f.panel.view.first_row(layout.music_count()),
                f.panel.focus,
                f.panel.deck.phase,
                f.panel.deck.queue.items.len()
            ),
            before
        );
        assert_eq!(fs::read(f.directory.join("music.pnlib")).unwrap(), index);
    }

    #[test]
    fn pointer_member_keeps_group_and_other_row_replaces_only_selection_without_scroll_jump() {
        let mut f = fixture();
        for number in 0..8 {
            let source = f.directory.join(format!("selection-{number}.txt"));
            let bytes = format!("selection fixture {number}").into_bytes();
            fs::write(&source, &bytes).unwrap();
            f.panel
                .lib
                .add(vec![(source, pianino_midi::project_file::sha256(&bytes))])
                .unwrap();
        }
        f.panel.rebuild(None);
        let layout = canvas::Layout::new(880, 520, 96);
        f.panel.view.set_mark(4, true);
        f.panel.view.scroll_to(2, layout.music_count());
        let group = f.panel.view.ids();
        let first = f.panel.view.first_row(layout.music_count());
        assert_eq!(first, 2);
        assert!(open(&mut f.panel, &layout, Some(3), Some((180, 300))));
        assert_eq!(f.panel.view.ids(), group);
        assert_eq!(f.panel.view.current, 3);
        dismiss(&mut f.panel);
        assert_eq!(f.panel.focus, MusicAction::Row(3));
        assert_eq!(f.panel.view.first_row(layout.music_count()), first);
        assert!(open(&mut f.panel, &layout, Some(4), None));
        assert_eq!(f.panel.view.ids(), [5]);
        dismiss(&mut f.panel);
        assert_eq!(f.panel.view.first_row(layout.music_count()), first);
        assert_eq!(f.panel.focus, MusicAction::Row(4));
    }

    #[test]
    fn context_authority_retires_on_submenu_return_reopen_selection_and_library_change() {
        let mut f = fixture();
        let layout = canvas::Layout::new(880, 520, 96);
        open_group(&mut f, &layout);
        let original = stamp_for(&f.panel).unwrap();
        page(&mut f.panel, Page::Edit);
        page(&mut f.panel, Page::Root);
        assert_ne!(stamp_for(&f.panel).unwrap(), original);
        let returned = stamp_for(&f.panel).unwrap();
        dismiss(&mut f.panel);
        open_group(&mut f, &layout);
        assert_ne!(stamp_for(&f.panel).unwrap(), returned);
        let selection = stamp_for(&f.panel).unwrap();
        f.panel.view.set_mark(2, false);
        assert_ne!(stamp_for(&f.panel).unwrap(), selection);
        assert!(!enabled_for(&f.panel, Item::Remove));
        assert!(enabled_for(&f.panel, Item::Close));
        dismiss(&mut f.panel);
        open_group(&mut f, &layout);
        f.panel.lib.rename(1, "Changed while menu existed").unwrap();
        assert!(!enabled_for(&f.panel, Item::Open));
        assert!(enabled_for(&f.panel, Item::Close));
    }

    #[test]
    fn missing_changed_and_filtered_sources_have_precise_leaf_availability() {
        let mut f = fixture();
        let source = f.directory.join("source-state.txt");
        let raw = b"source state fixture";
        fs::write(&source, raw).unwrap();
        f.panel
            .lib
            .add(vec![(
                source.clone(),
                pianino_midi::project_file::sha256(raw),
            )])
            .unwrap();
        f.panel.rebuild(Some(3));
        let layout = canvas::Layout::new(880, 520, 96);
        fs::remove_file(&source).unwrap();
        open_group(&mut f, &layout);
        assert!(enabled_for(&f.panel, Item::Locate));
        assert!(!enabled_for(&f.panel, Item::Open));
        page(&mut f.panel, Page::Game);
        for item in [Item::Prepare, Item::Automatic, Item::Manual] {
            assert!(!enabled_for(&f.panel, item));
        }
        dismiss(&mut f.panel);
        fs::write(&source, raw).unwrap();
        f.panel.confirm = Some(Confirm::Changed(3, [7; 32]));
        open_group(&mut f, &layout);
        assert!(enabled_for(&f.panel, Item::Update));
        assert!(!enabled_for(&f.panel, Item::Listen));
        page(&mut f.panel, Page::Game);
        for item in [Item::Prepare, Item::Automatic, Item::Manual] {
            assert!(!enabled_for(&f.panel, item));
        }
        dismiss(&mut f.panel);
        f.panel.confirm = None;
        f.panel.view.query = "source-state".into();
        f.panel.view.filter(&f.panel.lib, Some(3));
        open_group(&mut f, &layout);
        page(&mut f.panel, Page::Edit);
        assert!(enabled_for(&f.panel, Item::Rename));
        assert!(!enabled_for(&f.panel, Item::Up));
        assert!(help(&f.panel, Item::Up).contains("сбросьте поиск"));
    }

    #[test]
    fn named_game_modes_require_one_current_source_and_keep_menu_navigation_read_only() {
        let mut f = fixture();
        let layout = canvas::Layout::new(880, 520, 96);
        let before = fs::read(f.directory.join("music.pnlib")).unwrap();
        open_group(&mut f, &layout);
        page(&mut f.panel, Page::Game);
        assert_eq!(
            f.panel.context.as_ref().unwrap().items(),
            [
                Item::Prepare,
                Item::Automatic,
                Item::Manual,
                Item::Back,
                Item::Close
            ]
        );
        for item in [Item::Automatic, Item::Manual] {
            assert!(!enabled_for(&f.panel, item));
        }
        dismiss(&mut f.panel);
        f.panel.view.set_mark(2, false);
        open_group(&mut f, &layout);
        let parent = stamp_for(&f.panel).unwrap();
        page(&mut f.panel, Page::Game);
        assert_ne!(stamp_for(&f.panel).unwrap(), parent);
        for item in [Item::Automatic, Item::Manual] {
            assert!(enabled_for(&f.panel, item));
        }
        assert_eq!(fs::read(f.directory.join("music.pnlib")).unwrap(), before);
        f.panel.lib.rename(1, "Revised selection").unwrap();
        for item in [Item::Automatic, Item::Manual] {
            assert!(!enabled_for(&f.panel, item));
        }
        // Only the explicit metadata operation above writes. Entering or
        // leaving this submenu never saves a profile or starts a transport.
        assert_eq!(f.panel.deck.queue.items.len(), 0);
        assert!(!f.panel.deck.busy());
        assert!(!f.directory.join("P09").exists());
        assert_ne!(fs::read(f.directory.join("music.pnlib")).unwrap(), before);
    }

    #[test]
    fn standard_menu_keys_do_not_capture_plain_f10_or_modified_shortcuts() {
        assert!(keyboard_trigger(0x5d, false, false, false));
        assert!(keyboard_trigger(0x79, true, false, false));
        assert!(!keyboard_trigger(0x79, false, false, false));
        assert!(!keyboard_trigger(0x79, true, true, false));
        assert!(!keyboard_trigger(0x5d, false, false, true));
    }
}
