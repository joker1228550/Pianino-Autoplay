//! Compact Neon catalog geometry is shared by paint, mouse and keyboard.
use super::*;
use crate::{
    catalog::SourceId,
    win::catalog::{Hit, Panel},
};
mod downloads;
mod material;

pub(crate) struct Control {
    pub hit: Hit,
    pub rect: [i32; 4],
    pub enabled: bool,
}
const PAD: i32 = 36;
const ROW: i32 = 42;

impl Layout {
    fn catalog_stop_rect(&self) -> [i32; 4] {
        [self.w - 148, if self.workspace { 78 } else { 20 }, 112, 32]
    }
    fn catalog_list_top(&self, p: &Panel) -> i32 {
        if p.tab == 1 {
            212
        } else if p.tab == 2 {
            133
        } else {
            174
        }
    }
    fn catalog_details(&self, p: &Panel) -> i32 {
        self.h - if p.tab == 0 { 204 } else { 178 }
    }
    pub(crate) fn catalog_rows(&self, p: &Panel) -> usize {
        ((self.catalog_details(p) - 12 - self.catalog_list_top(p)) / ROW).max(1) as usize
    }

    pub(crate) fn catalog_controls(&self, p: &Panel) -> Vec<Control> {
        let mut controls = self.catalog_panel_controls(p);
        if p.closing() {
            for control in &mut controls {
                control.enabled = control.hit == Hit::Stop;
            }
        }
        controls
    }

    fn catalog_panel_controls(&self, p: &Panel) -> Vec<Control> {
        if p.queue_draft.is_some() {
            return self.catalog_queue_draft_controls(p);
        }
        if p.material.open {
            return self.catalog_material_controls(p);
        }
        let mut controls = Vec::with_capacity(32);
        let mut add = |hit, rect, enabled| controls.push(Control { hit, rect, enabled });
        let w = self.w;
        add(Hit::Stop, self.catalog_stop_rect(), true);
        let reserved = if self.workspace {
            if p.material.item.is_some() { 272 } else { 120 }
        } else {
            0
        };
        let tab_w = (w - 2 * PAD - 24 - reserved) / 4;
        for i in 0..4 {
            add(
                Hit::Tab(i),
                [PAD + i32::from(i) * (tab_w + 8), 78, tab_w, 32],
                true,
            );
        }
        match p.tab {
            0 => {
                add(Hit::Search, [PAD, 125, w - 430, 32], true);
                add(Hit::Format, [w - 382, 125, 186, 32], true);
                add(Hit::Reset, [w - 188, 125, 152, 32], true);
            }
            1 => {
                add(Hit::Search, [PAD, 125, w - 292, 32], true);
                add(Hit::Go, [w - 248, 125, 102, 32], p.can_search());
                add(Hit::Cancel, [w - 138, 125, 102, 32], p.busy());
                let cell = (w - 2 * PAD - 32) / 5;
                let online = p.query.source == SourceId::OnlineSequencer;
                for (i, hit) in [Hit::Source, Hit::Sort, Hit::Period, Hit::Filter, Hit::Reset]
                    .into_iter()
                    .enumerate()
                {
                    add(
                        hit,
                        [PAD + i as i32 * (cell + 8), 165, cell, 32],
                        online || matches!(hit, Hit::Source | Hit::Reset),
                    );
                }
            }
            3 => {
                let idle = !p.downloads.running && p.downloads.active.is_none() && !p.queue_busy();
                let waiting = p
                    .jobs()
                    .iter()
                    .any(|job| job.state == crate::catalog_queue::State::Waiting);
                let prepared =
                    p.downloads.active.as_ref().is_some_and(|active| {
                        active.stage == crate::catalog_download::Stage::Prepared
                    });
                add(
                    Hit::QueueStart,
                    [PAD, 125, 136, 32],
                    p.downloads.available
                        && p.downloads.library_available
                        && !p.queue_busy()
                        && !p.downloads.running
                        && (waiting || prepared),
                );
                add(Hit::QueueImport, [180, 125, 186, 32], idle);
                add(Hit::QueuePause, [374, 125, 122, 32], p.downloads.running);
                add(Hit::QueueReload, [504, 125, 128, 32], idle);
                add(Hit::QueueEnqueue, [640, 125, w - 676, 32], p.can_queue());
            }
            _ => {}
        }
        let top = p.top.min(p.rows().saturating_sub(self.catalog_rows(p)));
        for at in top..(top + self.catalog_rows(p)).min(p.rows()) {
            add(
                Hit::Row(at),
                [
                    PAD,
                    self.catalog_list_top(p) + (at - top) as i32 * ROW,
                    w - 2 * PAD - 32,
                    ROW - 4,
                ],
                true,
            );
        }
        add(
            Hit::Up,
            [w - 60, self.catalog_list_top(p), 24, 28],
            p.row > 0,
        );
        add(
            Hit::Down,
            [w - 60, self.catalog_details(p) - 42, 24, 28],
            p.row + 1 < p.rows(),
        );
        let y = self.h - 48;
        add(Hit::Back, [PAD, y, 96, 32], !p.writing());
        match p.tab {
            0 => {
                add(Hit::Site, [142, y, 164, 32], p.rows() != 0);
                add(
                    Hit::Catalog,
                    [314, y, 180, 32],
                    p.selected_source().is_some_and(SourceId::supports_search),
                );
                add(Hit::Import, [w - 238, y, 202, 32], !p.writing());
            }
            1 => {
                let pager = !p.busy() && p.query == p.session.view().query;
                add(Hit::Site, [142, y, 168, 32], true);
                add(
                    Hit::Previous,
                    [318, y, 48, 32],
                    pager && p.query.page > 1 && p.can_search(),
                );
                add(
                    Hit::Next,
                    [374, y, 48, 32],
                    pager
                        && p.session
                            .view()
                            .page
                            .as_ref()
                            .is_some_and(|page| page.has_more),
                );
                add(Hit::Prepare, [430, y, w - 676, 32], p.can_prepare());
                add(Hit::QueueEnqueue, [w - 238, y, 202, 32], p.can_queue());
            }
            2 => {
                add(Hit::RestoreQuery, [142, y, 218, 32], p.rows() != 0);
                add(Hit::Go, [368, y, 226, 32], p.rows() != 0);
                add(Hit::Site, [602, y, 168, 32], p.rows() != 0);
            }
            _ => {
                let jobs = p.jobs();
                let job = jobs.get(p.row);
                let ready = !p.queue_busy() && p.downloads.available;
                let publishing = p.downloads.active.as_ref().is_some_and(|active| {
                    active.stage == crate::catalog_download::Stage::Publishing
                });
                let pending = p.downloads.active.as_ref().is_some_and(|active| {
                    active.stage == crate::catalog_download::Stage::ReceiptPending
                        && job.is_some_and(|job| job.id == active.id)
                });
                let retry_active = p.downloads.error
                    && p.downloads.active.as_ref().is_some_and(|active| {
                        matches!(
                            active.stage,
                            crate::catalog_download::Stage::Prepared
                                | crate::catalog_download::Stage::ReceiptPending
                        ) && job.is_some_and(|job| job.id == active.id)
                    });
                add(
                    Hit::QueueCancel,
                    [142, y, 116, 32],
                    !p.downloads.loading
                        && p.downloads.available
                        && !publishing
                        && !pending
                        && job.is_some_and(|j| j.state.active()),
                );
                add(
                    Hit::QueueRetry,
                    [266, y, 184, 32],
                    ready && (retry_active || job.is_some_and(|j| j.state.retryable())),
                );
                add(
                    Hit::QueueClear,
                    [458, y, 152, 32],
                    ready
                        && p.downloads.active.is_none()
                        && jobs.iter().any(|j| {
                            matches!(
                                j.state,
                                crate::catalog_queue::State::Complete
                                    | crate::catalog_queue::State::Canceled
                            )
                        }),
                );
                add(Hit::Site, [w - 182, y, 146, 32], job.is_some());
            }
        }
        if p.material.item.is_some() {
            // A prepared card remains reachable after returning to any list.
            add(
                Hit::MaterialResume,
                [w - 300, if self.workspace { 78 } else { 20 }, 144, 32],
                true,
            );
        }
        controls
    }

    pub(crate) fn catalog_hit(&self, p: &Panel, x: i32, y: i32) -> Option<Hit> {
        let (x, y) = self.logical_point(x, y);
        self.catalog_controls(p)
            .into_iter()
            .find(|c| {
                c.enabled && {
                    let [l, t, w, h] = c.rect;
                    (l..l + w).contains(&x) && (t..t + h).contains(&y)
                }
            })
            .map(|c| c.hit)
    }
}

fn number(n: Option<u64>) -> String {
    n.map_or_else(|| "—".into(), |n| n.to_string())
}
fn wrap(text: &str, width: usize, lines: usize) -> Vec<String> {
    let mut out = vec![];
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + word.chars().count() + 1 > width {
            out.push(std::mem::take(&mut line));
            if out.len() == lines {
                break;
            }
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if out.len() < lines && !line.is_empty() {
        out.push(line);
    }
    out
}

impl Canvas<'_> {
    fn catalog_lines(&mut self, text: &str, y: i32, lines: usize, color: u32) {
        for (i, line) in wrap(text, ((self.layout.w - 2 * PAD) / 8).max(1) as usize, lines)
            .iter()
            .enumerate()
        {
            self.label(
                (PAD + 10, y + i as i32 * 18, self.layout.w - 2 * PAD - 20),
                line,
                13,
                500,
                color,
                0,
            );
        }
    }
    pub(super) fn catalog(&mut self, p: &Panel) {
        if p.queue_draft.is_some() {
            self.catalog_queue_draft(p);
            return;
        }
        if p.material.open {
            self.catalog_material(p);
            return;
        }
        let w = self.layout.w;
        let h = self.layout.h;
        self.label(
            (
                300,
                32,
                w - if p.material.item.is_some() { 616 } else { 464 },
            ),
            "Источники и каталоги",
            17,
            700,
            WHITE,
            0,
        );
        let detail = self.layout.catalog_details(p);
        self.round(
            PAD,
            detail - 8,
            w - 2 * PAD,
            if p.tab == 0 { 124 } else { 98 },
            10,
            SURFACE,
        );
        let controls = self.layout.catalog_controls(p);
        for control in controls {
            let [x, y, cw, ch] = control.rect;
            let selected = control.hit == Hit::Row(p.row) || control.hit == Hit::Tab(p.tab);
            let focused = control.hit == p.focus;
            let edge = if focused && control.enabled {
                CYAN
            } else if selected {
                PURPLE
            } else {
                BORDER
            };
            self.round(x, y, cw, ch, 8, edge);
            self.round(
                x + 1,
                y + 1,
                cw - 2,
                ch - 2,
                7,
                if selected { 0x20253b } else { SURFACE },
            );
            let color = if control.enabled { WHITE } else { MUTED };
            let label = match control.hit {
                Hit::Tab(0) => "Источники".into(),
                Hit::Tab(1) => "Поиск композиций".into(),
                Hit::Tab(2) => "Последние запросы".into(),
                Hit::Tab(_) => "Очередь загрузки".into(),
                Hit::Search => {
                    if p.input().is_empty() {
                        if p.tab == 0 {
                            "Название, жанр или формат…"
                        } else {
                            "Название композиции…"
                        }
                        .into()
                    } else {
                        p.input_label(cw)
                    }
                }
                Hit::Format => p.format.label().into(),
                Hit::Source => p.query.source.source().name.into(),
                Hit::Sort => ["Новые", "Популярные", "Больше нот", "Старые", "Длинные"]
                    [usize::from(p.query.sort - 1)]
                .into(),
                Hit::Period => ["Сегодня", "Неделя", "Месяц", "Всё время"]
                    [usize::from(p.query.period - 1)]
                .into(),
                Hit::Filter => ["Избранные сайта", "С аккаунтом", "Все композиции"]
                    [usize::from(p.query.filter - 1)]
                .into(),
                Hit::Reset => "Сброс фильтров".into(),
                Hit::Go if p.tab == 2 => "Восстановить и найти".into(),
                Hit::Go => "Найти".into(),
                Hit::RestoreQuery => "Восстановить запрос".into(),
                Hit::Cancel => "Отменить".into(),
                Hit::Previous => "←".into(),
                Hit::Next => "→".into(),
                Hit::Prepare => "Подготовить".into(),
                Hit::MaterialResume => "Композиция".into(),
                Hit::Up => "↑".into(),
                Hit::Down => "↓".into(),
                Hit::Site => "Открыть сайт".into(),
                Hit::Catalog => "Встроенный каталог".into(),
                Hit::Import => "Открыть локальный файл…".into(),
                Hit::Back => "Назад".into(),
                Hit::QueueImport => "Из прежнего профиля…".into(),
                Hit::QueueStart => "Запустить".into(),
                Hit::QueuePause => "Пауза очереди".into(),
                Hit::QueueReload => "Обновить".into(),
                Hit::QueueEnqueue if p.tab == 3 => "Новое задание…".into(),
                Hit::QueueEnqueue => "В очередь…".into(),
                Hit::QueueCancel => "Отменить".into(),
                Hit::QueueRetry => "Повторить".into(),
                Hit::QueueClear => "Убрать завершённые".into(),
                Hit::Stop => "Стоп".into(),
                Hit::Row(at) => {
                    let (title, extra) = match p.tab {
                        0 => p
                            .sources()
                            .get(at)
                            .map(|s| (s.name.to_owned(), s.format_caption.to_owned())),
                        1 => p
                            .session
                            .view()
                            .page
                            .as_ref()
                            .and_then(|page| page.items.get(at))
                            .map(|item| {
                                (
                                    item.title.clone(),
                                    item.author
                                        .clone()
                                        .unwrap_or_else(|| "Автор не указан".into()),
                                )
                            }),
                        2 => p.session.history().get(at).map(|q| {
                            (
                                if q.search.is_empty() {
                                    "Все композиции".into()
                                } else {
                                    q.search.clone()
                                },
                                q.source.source().name.into(),
                            )
                        }),
                        _ => p.jobs().get(at).map(|j| {
                            let state = p
                                .downloads
                                .active
                                .as_ref()
                                .filter(|active| active.id == j.id)
                                .map_or(j.state.caption(), |active| active.stage.caption());
                            (j.title().to_owned(), state.into())
                        }),
                    }
                    .unwrap_or_default();
                    let right = ((cw - 24) / 3).min(240);
                    self.label(
                        (x + 12, y + ch / 2, cw - right - 32),
                        &title,
                        14,
                        600,
                        WHITE,
                        0,
                    );
                    self.label(
                        (x + cw - right - 12, y + ch / 2, right),
                        &extra,
                        13,
                        500,
                        MUTED,
                        2,
                    );
                    continue;
                }
                _ => continue,
            };
            self.label(
                (x + 8, y + ch / 2, cw - 16),
                &label,
                if cw < 160 { 12 } else { 13 },
                600,
                color,
                if control.hit == Hit::Search { 0 } else { 1 },
            );
        }
        if p.rows() == 0 {
            let message = match p.tab {
                0 => "Подходящие источники не найдены.",
                1 if p.busy() => "Получаем ответ сайта…",
                1 if p.session.view().page.is_some() => "По этому запросу композиций нет.",
                1 => "Введите название и нажмите «Найти».",
                2 => "Здесь появятся последние десять запросов.",
                _ if p.queue_busy() => "Читаем очередь…",
                _ => {
                    "Очередь пуста. Выберите композицию в поиске или импортируйте прежнюю очередь."
                }
            };
            self.label(
                (
                    PAD + 12,
                    self.layout.catalog_list_top(p) + 25,
                    w - 2 * PAD - 48,
                ),
                message,
                15,
                500,
                MUTED,
                0,
            );
        }
        match p.tab {
            0 => {
                if let Some(source) = p.sources().get(p.row) {
                    self.label(
                        (PAD + 10, detail + 10, w - 2 * PAD - 20),
                        source.name,
                        15,
                        700,
                        CYAN,
                        0,
                    );
                    self.catalog_lines(source.description, detail + 34, 2, WHITE);
                    self.catalog_lines(source.access_note, detail + 76, 2, MUTED);
                }
            }
            1 => {
                if let Some(item) = p.session.view().selected_item() {
                    self.label(
                        (PAD + 10, detail + 10, w - 2 * PAD - 20),
                        &item.id,
                        13,
                        500,
                        CYAN,
                        0,
                    );
                    let m = &item.metadata;
                    let cell = (w - 2 * PAD - 20) / 4;
                    for (i, (label, value)) in [
                        (
                            "Длительность",
                            m.duration.clone().unwrap_or_else(|| "—".into()),
                        ),
                        ("Нот", number(m.notes)),
                        ("Прослушиваний", number(m.plays)),
                        ("Скачиваний", number(m.downloads)),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let x = PAD + 10 + cell * i as i32;
                        self.label((x, detail + 32, cell - 8), label, 11, 500, MUTED, 0);
                        self.label((x, detail + 50, cell - 8), &value, 13, 600, WHITE, 0);
                    }
                } else {
                    self.catalog_lines("Выбор результата сохраняет текущую композицию. Страница откроется в вашем браузере; скачанный MIDI можно открыть отдельно.",detail+12,2,MUTED);
                }
                let view = p.session.view();
                let cache = if p.query != view.query {
                    " · результаты предыдущего запроса"
                } else if view.from_cache {
                    if view.stale {
                        " · устаревший кэш"
                    } else {
                        " · из кэша"
                    }
                } else {
                    ""
                };
                self.label(
                    (PAD + 10, detail + 76, w - 2 * PAD - 20),
                    &format!(
                        "Страница {} · {} композиций{}",
                        view.query.page,
                        p.rows(),
                        cache
                    ),
                    13,
                    500,
                    MUTED,
                    0,
                );
            }
            2 => {
                if let Some(q) = p.session.history().get(p.row) {
                    self.label(
                        (PAD + 10, detail + 12, w - 2 * PAD - 20),
                        q.source.source().name,
                        15,
                        600,
                        CYAN,
                        0,
                    );
                    self.catalog_lines(&format!("Запрос: {} · страница {}. «Восстановить запрос» вернёт поля без поиска. «Восстановить и найти» выполнит поиск.",q.search,q.page),detail+38,2,WHITE);
                }
            }
            _ => {
                if let Some(job) = p.jobs().get(p.row) {
                    self.label(
                        (PAD + 10, detail + 10, w - 2 * PAD - 20),
                        &format!(
                            "Подборка: {} · попыток: {}",
                            job.destination_name(),
                            job.attempts
                        ),
                        14,
                        600,
                        CYAN,
                        0,
                    );
                    let failed_active = p.downloads.error
                        && p.downloads
                            .active
                            .as_ref()
                            .is_some_and(|active| active.id == job.id);
                    self.catalog_lines(
                        if failed_active {
                            &p.downloads.message
                        } else {
                            job.message()
                        },
                        detail + 34,
                        2,
                        if failed_active { 0xff929d } else { WHITE },
                    );
                    self.label(
                        (PAD + 10, detail + 72, w - 2 * PAD - 20),
                        &job.url,
                        12,
                        500,
                        MUTED,
                        0,
                    );
                }
            }
        }
        let note = if p.note.is_empty() {
            match p.tab {
                0 => {
                    "Справочник: 29.11.2026 · условия файла уточняйте на сайте. PDF доступен для чтения."
                }
                3 => {
                    "«Запустить» начинает очередь. «Пауза» сохраняет текущую загрузку и останавливает следующие."
                }
                _ => "Tab — выбор   ↑ ↓ — список   Enter — действие   Esc — отмена / назад",
            }
        } else {
            &p.note
        };
        self.catalog_lines(note, h - 77, 1, if p.error { 0xff929d } else { MUTED });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_wrapping_preserves_words_and_limits_rows() {
        assert_eq!(
            wrap("один два три четыре", 8, 3),
            vec!["один два", "три", "четыре"]
        );
        assert_eq!(wrap("один два три четыре", 8, 2), vec!["один два", "три"]);
    }
}
