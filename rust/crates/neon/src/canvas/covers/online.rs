//! Both text entry and release selection use the same logical rectangles
//! for input, drawing, and keyboard focus.
use super::{BG, BORDER, CYAN, Canvas, Editor, Layout, MUTED, PURPLE, Panel, SURFACE, WHITE};
use crate::{
    releases::{Candidate, Decision, Reason},
    win::music::covers::online::{Action, Online},
};
use Action::*;

const PAGE: usize = 4;
const WARN: u32 = 0xffce89;

#[derive(Clone, Copy)]
struct Control {
    action: Action,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &'static str,
    enabled: bool,
}
impl Control {
    fn new(action: Action, x: i32, y: i32, w: i32, h: i32, label: &'static str) -> Self {
        Self {
            action,
            x,
            y,
            w,
            h,
            label,
            enabled: true,
        }
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x)
            && (self.y - self.h / 2..self.y + self.h / 2).contains(&y)
    }
}

struct Form {
    items: Vec<Control>,
    left: i32,
    top: i32,
    side: i32,
    list: i32,
    right: i32,
}
impl Form {
    fn new(w: i32, h: i32, direct: bool, page: usize, count: usize, preview: bool) -> Self {
        let width = (w - 72).min(1380);
        let left = (w - width) / 2;
        let right = left + width;
        let submit = (width / 6).clamp(130, 178);
        let gap = 12;
        let fields = if direct {
            &["Адрес HTTPS"][..]
        } else {
            &["Название композиции", "Исполнитель", "Альбом"][..]
        };
        let span = (width - submit) / fields.len() as i32;
        let mut items = Vec::with_capacity(12);
        for (n, &label) in fields.iter().enumerate() {
            items.push(Control::new(
                Field(n),
                left + n as i32 * span,
                120,
                span - gap,
                40,
                label,
            ));
        }
        items.push(Control::new(
            Submit,
            right - submit,
            120,
            submit,
            40,
            if direct {
                "Загрузить"
            } else {
                "Найти"
            },
        ));
        let top = 170;
        // Preserve enough horizontal space for the two-line release details
        // when the client is tall but narrow.
        let extra = ((width - 720) / 4).clamp(0, 40);
        let step = 46 + ((h - 520) / 5).clamp(0, extra);
        let side = step * PAGE as i32 - 6;
        let list = left + side + 22;
        if direct {
            items.push(Control::new(Direct, list, top + 4, 168, 34, "Изображение"));
            items.push(Control::new(
                SourcePage,
                list + 180,
                top + 4,
                168,
                34,
                "Страница MIDI",
            ));
        } else {
            let first = page * PAGE;
            for (row, index) in (first..count).take(PAGE).enumerate() {
                items.push(Control::new(
                    Row(index),
                    list,
                    top + row as i32 * step + (step - 6) / 2,
                    right - list,
                    step - 6,
                    "",
                ));
            }
            if count > PAGE {
                let y = top + side + 22;
                let mut prev = Control::new(Prev, right - 204, y, 98, 28, "Назад");
                prev.enabled = page > 0;
                let mut next = Control::new(Next, right - 98, y, 98, 28, "Далее");
                next.enabled = first + PAGE < count;
                items.extend([prev, next]);
            }
        }
        items.push(Control::new(Cancel, 36, h - 48, 145, 40, "Отмена"));
        let mut choose = Control::new(Choose, w - 208, h - 48, 172, 40, "Выбрать");
        choose.enabled = preview;
        items.push(choose);
        Self {
            items,
            left,
            top,
            side,
            list,
            right,
        }
    }
    fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.items
            .iter()
            .find(|c| c.enabled && c.contains(x, y))
            .map(|c| c.action)
    }
}
impl Layout {
    fn online_form(&self, o: &Online) -> Form {
        Form::new(
            self.w,
            self.h,
            o.direct,
            o.page,
            o.result.as_ref().map_or(0, |r| r.candidates.len()),
            o.image().is_some(),
        )
    }
    pub fn online_hit(&self, online: &Online, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        self.online_form(online).hit(x, y)
    }
    pub(crate) fn accessible_cover_online(
        &self,
        online: &Online,
    ) -> Vec<super::super::accessibility::Area<Action>> {
        self.online_form(online)
            .items
            .into_iter()
            .map(|control| {
                let label = if let Row(index) = control.action {
                    let row = &online.result.as_ref().unwrap().candidates[index];
                    format!(
                        "{} · {} · {} · {}",
                        row.title, row.artist, row.album, row.date
                    )
                } else {
                    control.label.into()
                };
                (
                    control.action,
                    self.accessible_rect(
                        control.x,
                        control.y - control.h / 2,
                        control.w,
                        control.h,
                    ),
                    label,
                )
            })
            .collect()
    }
    pub(crate) fn accessible_cover_online_status(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(36, self.h - 115, self.w - 72, 27)
    }
    pub(crate) fn accessible_cover_online_preview(
        &self,
        online: &Online,
    ) -> crate::accessibility::Bounds {
        let form = self.online_form(online);
        self.accessible_rect(form.left + 3, form.top + 3, form.side - 6, form.side - 6)
    }
    pub(crate) fn accessible_cover_online_page(
        &self,
        online: &Online,
    ) -> crate::accessibility::Bounds {
        let form = self.online_form(online);
        self.accessible_rect(
            form.list,
            form.top + form.side + 8,
            form.right - form.list - 215,
            28,
        )
    }
    pub(crate) fn accessible_cover_online_summary(&self) -> crate::accessibility::Bounds {
        if self.workspace {
            self.accessible_rect(36, 68, self.w - 436, 24)
        } else {
            self.accessible_rect(298, 20, self.w - 334, 24)
        }
    }
    pub(crate) fn cover_online_status(
        &self,
        panel: &Panel,
        editor: &Editor,
        online: &Online,
    ) -> String {
        tip(panel, editor, online).0.into()
    }
}

fn confirm(reason: Reason) -> &'static str {
    match reason {
        Reason::Incomplete => "Выдача неполная. Проверьте издание перед выбором.",
        Reason::UnknownArtist => "Исполнитель не указан. Выберите нужную запись из списка.",
        Reason::NoExactMatch => "Точных совпадений нет. Сверьте название и исполнителя.",
        Reason::MultipleRecordings => "Несколько записей с тем же названием. Выберите нужную.",
        Reason::MultipleGroups => "Найдено несколько групп релизов. Проверьте альбом и дату.",
        Reason::Version => "Проверьте версию записи перед выбором обложки.",
        Reason::Unofficial => "Официальное издание не найдено. Проверьте предложенные варианты.",
        Reason::MultipleEditions => {
            "Доступно несколько официальных изданий. Сверьте альбом и дату."
        }
    }
}

fn tip<'a>(p: &'a Panel, e: &Editor, o: &Online) -> (&'a str, u32) {
    if p.error {
        return (&p.message, 0xff92a5);
    }
    if e.loading {
        return (
            if o.direct || o.selected.is_some() {
                "Загружаем обложку…"
            } else {
                "Ищем записи в MusicBrainz…"
            },
            CYAN,
        );
    }
    if o.image().is_some() {
        return (
            "Нажмите «Выбрать», затем «Применить» в редакторе обложки.",
            CYAN,
        );
    }
    if o.direct {
        return ("Из ссылки в профиле сохранится только домен сайта.", MUTED);
    }
    match o.result.as_ref().map(|r| &r.decision) {
        Some(Decision::Confirm(reason)) => (confirm(*reason), WARN),
        Some(Decision::Automatic) => ("Найдено точное совпадение. Проверьте обложку.", CYAN),
        Some(Decision::Empty) => (
            "Уточните название, исполнителя или альбом и повторите поиск.",
            MUTED,
        ),
        None => (
            "Студия отправит заполненные поля в MusicBrainz только после запуска поиска.",
            MUTED,
        ),
    }
}

impl Canvas<'_> {
    fn online_field(&mut self, c: Control, text: &str, focused: bool, select_all: bool) {
        let Control { x, y, w, label, .. } = c;
        self.label(
            (x + 2, y - 35, w - 4),
            label,
            14,
            600,
            if focused { CYAN } else { MUTED },
            0,
        );
        self.round(x, y - 20, w, 40, 10, if focused { CYAN } else { BORDER });
        self.round(
            x + 1,
            y - 19,
            w - 2,
            38,
            9,
            if focused && select_all && !text.is_empty() {
                0x2c4260
            } else {
                SURFACE
            },
        );
        let cursor;
        let value = if focused && (!select_all || text.is_empty()) {
            // The input model appends at the end. Keep that end in view even
            // for long URLs and non-ASCII names.
            let start = text
                .char_indices()
                .rev()
                .nth(((w - 33) / 11) as usize)
                .map(|(i, ch)| i + ch.len_utf8())
                .unwrap_or(0);
            cursor = format!("{}{}│", if start > 0 { "…" } else { "" }, &text[start..]);
            &cursor
        } else {
            text
        };
        self.label((x + 12, y, w - 24), value, 15, 600, WHITE, 0);
    }
    fn online_row(&mut self, c: Control, r: &Candidate, focused: bool, selected: bool) {
        let Control { x, y, w, h, .. } = c;
        let accent = if focused {
            PURPLE
        } else if selected {
            CYAN
        } else {
            BORDER
        };
        self.round(x, y - h / 2, w, h, 10, accent);
        self.round(
            x + 1,
            y - h / 2 + 1,
            w - 2,
            h - 2,
            9,
            if selected { 0x18333e } else { SURFACE },
        );
        let (quality, ink) = if r.version {
            ("Другая версия", WARN)
        } else if !r.official {
            ("Проверить", WARN)
        } else if r.exact_title && r.exact_artist {
            ("Совпадение", CYAN)
        } else {
            ("Официальное", MUTED)
        };
        let artist = if r.artist.is_empty() {
            "Исполнитель неизвестен"
        } else {
            &r.artist
        };
        let big = h >= 60;
        let offset = if big { 12 } else { 9 };
        self.label(
            (x + 14, y - offset, w - 154),
            &format!("{} — {artist}", r.title),
            if big { 17 } else { 15 },
            600,
            WHITE,
            0,
        );
        self.label(
            (x + 14, y + offset, w - 154),
            &r.album,
            if big { 15 } else { 13 },
            500,
            MUTED,
            0,
        );
        self.label((x + w - 138, y - offset, 124), quality, 13, 600, ink, 2);
        self.label((x + w - 138, y + offset, 124), &r.date, 13, 500, MUTED, 2);
    }
    fn online_hint(&mut self, f: &Form, o: &Online, e: &Editor) {
        let inset = if o.direct { 34 } else { 0 };
        let (x, y, w, h) = (f.list, f.top + inset, f.right - f.list, f.side - inset);
        self.panel(x, y, w, h, PURPLE);
        let (title, line1, line2) = if o.from_page {
            (
                if o.image().is_some() {
                    "Изображение страницы"
                } else {
                    "Страница композиции"
                },
                "Вставьте ссылку на ноты Virtual Piano или запись Online Sequencer.",
                "Картинка сайта может быть превью нот, а не обложкой.",
            )
        } else if o.direct {
            (
                if o.image().is_some() {
                    "Предпросмотр готов"
                } else {
                    "Изображение по ссылке"
                },
                "Подойдёт прямая HTTPS-ссылка на PNG, JPEG, GIF или BMP.",
                "Переходы на другие адреса отключены.",
            )
        } else if e.loading {
            (
                "Поиск записей…",
                "Можно изменить запрос или отменить поиск.",
                "",
            )
        } else if o.result.is_some() {
            (
                "Записей не найдено",
                "Проверьте название и имя исполнителя.",
                "Попробуйте выполнить поиск без названия альбома.",
            )
        } else {
            (
                "Поиск по названию",
                "Укажите исполнителя и альбом для более точного поиска.",
                "Выберите запись в списке, чтобы увидеть обложку.",
            )
        };
        let mid = y + h / 2;
        self.label((x + 24, mid - 34, w - 48), title, 19, 700, WHITE, 0);
        self.label((x + 24, mid + 2, w - 48), line1, 15, 500, MUTED, 0);
        self.label((x + 24, mid + 28, w - 48), line2, 15, 500, MUTED, 0);
    }
    pub(super) fn online_editor(&mut self, p: &Panel, e: &Editor, o: &Online) {
        let (w, h) = (self.layout.w, self.layout.h);
        let form = self.layout.online_form(o);
        let rows = o
            .result
            .as_ref()
            .map_or(&[][..], |r| r.candidates.as_slice());
        self.label(
            if self.layout.workspace {
                (36, 80, w - 436)
            } else {
                (298, 32, w - 334)
            },
            if o.from_page {
                "Изображение страницы"
            } else if o.direct {
                "Обложка по ссылке"
            } else {
                "Поиск обложки"
            },
            18,
            700,
            WHITE,
            0,
        );
        if !o.direct {
            self.label(
                (w - 360, if self.layout.workspace { 80 } else { 32 }, 324),
                "MusicBrainz   ·   Cover Art Archive",
                14,
                500,
                MUTED,
                2,
            );
        }
        self.round(form.left, form.top, form.side, form.side, 11, BORDER);
        self.cover_picture(form.left + 3, form.top + 3, form.side - 6, o.image());
        let note = if o.from_page {
            "Изображение сайта"
        } else if o.direct {
            "Предпросмотр"
        } else if matches!(
            o.result.as_ref().map(|s| &s.decision),
            Some(Decision::Automatic)
        ) && o.selected == Some(0)
        {
            "Точное совпадение"
        } else {
            "Обложка релиза"
        };
        self.label(
            (form.left, form.top + form.side + 22, form.side),
            note,
            14,
            600,
            if o.image().is_some() { CYAN } else { MUTED },
            1,
        );
        if o.direct || rows.is_empty() {
            self.online_hint(&form, o, e);
        } else if rows.len() > PAGE {
            self.label(
                (
                    form.list,
                    form.top + form.side + 22,
                    form.right - form.list - 215,
                ),
                &format!("Страница {} из {}", o.page + 1, rows.len().div_ceil(PAGE)),
                14,
                600,
                MUTED,
                0,
            );
        }
        let (message, ink) = tip(p, e, o);
        self.label((36, h - 102, w - 72), message, 15, 600, ink, 0);
        for c in form.items {
            let focused = o.focus == c.action;
            match c.action {
                Field(i) => self.online_field(c, &o.fields[i], focused, o.select_all),
                Row(i) => self.online_row(c, &rows[i], focused, o.selected == Some(i)),
                _ => {
                    let enabled =
                        crate::win::music::covers::accessibility::online_enabled(p, c.action);
                    let primary = enabled
                        && (c.action == Choose
                            || c.action == Submit && o.image().is_none()
                            || c.action == Direct && !o.from_page
                            || c.action == SourcePage && o.from_page);
                    let Control { x, y, w, h, .. } = c;
                    if enabled && focused {
                        self.round(x - 2, y - h / 2 - 2, w + 4, h + 4, 13, PURPLE);
                    }
                    self.cta(x, y - h / 2, w, h, primary);
                    self.label(
                        (x, y, w),
                        c.label,
                        15,
                        600,
                        if primary {
                            BG
                        } else if enabled {
                            WHITE
                        } else {
                            0x838aa9
                        },
                        1,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::music::covers::Button;

    #[test]
    fn search_and_link_controls_match_native_clicks() {
        let l = Layout::new(880, 520, 96);
        assert_eq!(l.cover_hit(430, 300), Some(Button::Search));
        assert_eq!(l.cover_hit(645, 300), Some(Button::Link));
        assert_eq!(l.cover_hit(645, 248), Some(Button::Auto));
        assert_eq!(l.cover_hit(166, 338), Some(Button::Archive));
        let first = Form::new(l.w, l.h, false, 0, 6, true);
        let link = Form::new(l.w, l.h, true, 0, 0, true);
        for (i, x) in [100, 390, 590].into_iter().enumerate() {
            assert_eq!(first.hit(x, 120), Some(Field(i)));
            assert_eq!(link.hit(x, 120), Some(Field(0)));
        }
        for f in [&first, &link] {
            assert_eq!(f.hit(770, 120), Some(Submit));
            assert_eq!(f.hit(90, 472), Some(Cancel));
            assert_eq!(f.hit(760, 472), Some(Choose));
        }
        for (i, y) in [190, 236, 282, 328].into_iter().enumerate() {
            assert_eq!(first.hit(500, y), Some(Row(i)));
            assert_eq!(link.hit(500, y), (y == 190).then_some(SourcePage));
        }
        assert_eq!(link.hit(318, 170), Some(Direct));
        assert_eq!(link.hit(480, 170), Some(SourcePage));
        assert_eq!(first.hit(680, 370), None);
        assert_eq!(first.hit(780, 370), Some(Next));
        let last = Form::new(l.w, l.h, false, 1, 6, false);
        assert_eq!(last.hit(500, 190), Some(Row(4)));
        assert_eq!(last.hit(500, 236), Some(Row(5)));
        assert_eq!(last.hit(500, 282), None);
        assert_eq!(last.hit(680, 370), Some(Prev));
        assert_eq!(last.hit(780, 370), None);
        assert_eq!(last.hit(760, 472), None);
    }

    #[test]
    fn online_controls_stay_disjoint_and_reachable_across_dpi() {
        for w in [850, 880, 1024, 1280, 1920, 3840] {
            for h in [500, 520, 640, 720, 1080, 2160] {
                for dpi in [96, 120, 144, 192] {
                    let l = Layout::new(w, h, dpi);
                    let cover = l.cover_controls();
                    for (i, &(action, x, y, width, _)) in cover.iter().enumerate() {
                        assert!(x >= 0 && x + width <= l.w && y >= 20 && y + 20 <= l.h);
                        let (px, py) = (l.px(x + width / 2), l.px(y));
                        assert_eq!(l.cover_hit(px, py), Some(action));
                        for &(_, other_x, other_y, other_width, _) in &cover[..i] {
                            assert!(
                                x + width <= other_x
                                    || other_x + other_width <= x
                                    || (y - other_y).abs() >= 40
                            );
                        }
                    }
                    for direct in [false, true] {
                        let f = Form::new(l.w, l.h, direct, 1, 12, true);
                        assert!(f.left + f.side < f.list && f.right - f.list >= 520);
                        assert!(f.top + f.side + 36 < l.h - 109);
                        for (i, c) in f.items.iter().enumerate() {
                            assert!(c.x >= 0 && c.x + c.w <= l.w);
                            assert!(c.y >= c.h / 2 && c.y + c.h / 2 <= l.h);
                            for d in &f.items[..i] {
                                assert!(
                                    c.x + c.w <= d.x
                                        || d.x + d.w <= c.x
                                        || (c.y - d.y).abs() * 2 >= c.h + d.h
                                );
                            }
                            let (x, y) = l.logical_point(l.px(c.x + c.w / 2), l.px(c.y));
                            assert_eq!(f.hit(x, y), Some(c.action));
                        }
                    }
                }
            }
        }
    }
}
