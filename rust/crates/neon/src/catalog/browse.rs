//! UI-owned request generations, independent source views and bounded page
//! cache. A reply can never replace a different request or the studio document.
use super::{History, Query, SourceId};
use std::collections::{BTreeSet, VecDeque};

pub const MAX_PAGES: usize = 20;
pub const MAX_ITEMS: usize = 500;
pub const MAX_TEXT_UTF16: usize = 256 * 1024;
pub const CACHE_LIFETIME_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub duration: Option<String>,
    pub notes: Option<u64>,
    pub plays: Option<u64>,
    pub downloads: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Canonical page URL, scoped by Page.source. Never a display-row index.
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub metadata: Metadata,
}

impl Item {
    pub fn new(source: SourceId, url: &str, title: &str) -> Result<Self, &'static str> {
        let item = Self {
            id: source.page_url(url)?,
            title: title.trim().into(),
            author: None,
            metadata: Metadata::default(),
        };
        item.validate(source)?;
        Ok(item)
    }

    fn validate(&self, source: SourceId) -> Result<(), &'static str> {
        if source.page_url(&self.id)? != self.id
            || !text_ok(&self.title, 4096)
            || self.title.trim().is_empty()
            || self
                .author
                .as_ref()
                .is_some_and(|text| !text_ok(text, 1024))
            || self
                .metadata
                .duration
                .as_ref()
                .is_some_and(|text| !text_ok(text, 128) || text.trim().is_empty())
        {
            return Err("Некорректная карточка каталога.");
        }
        Ok(())
    }

    fn text_size(&self) -> usize {
        self.id.encode_utf16().count()
            + self.title.encode_utf16().count()
            + self.author.as_deref().unwrap_or("").encode_utf16().count()
            + self
                .metadata
                .duration
                .as_deref()
                .unwrap_or("")
                .encode_utf16()
                .count()
    }
}

fn text_ok(value: &str, max: usize) -> bool {
    value.encode_utf16().count() <= max && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub source: SourceId,
    pub number: u16,
    pub items: Vec<Item>,
    pub has_more: bool,
    pub unreadable: usize,
}

impl Page {
    pub fn new(query: &Query) -> Self {
        Self {
            source: query.source,
            number: query.page,
            items: Vec::new(),
            has_more: false,
            unreadable: 0,
        }
    }

    pub fn validate(&self, query: &Query) -> Result<(), &'static str> {
        query.validate()?;
        if self.source != query.source
            || self.number != query.page
            || self.items.len() > MAX_ITEMS
            || self.unreadable > MAX_ITEMS
            || self.has_more && self.number >= super::query::MAX_PAGE
            || self.has_more && self.source != SourceId::OnlineSequencer
        {
            return Err("Страница каталога не соответствует запросу или превышает предел.");
        }
        let mut ids = BTreeSet::new();
        let mut total = 0usize;
        for item in &self.items {
            item.validate(self.source)?;
            total = total.saturating_add(item.text_size());
            if total > MAX_TEXT_UTF16 || !ids.insert(&item.id) {
                return Err("Карточки каталога повторяются или превышают предел текста.");
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Cancelled,
    Timeout,
    Offline,
    Denied(u16),
    NotFound,
    RateLimited { retry_after_secs: Option<u64> },
    Http(u16),
    Redirect,
    BrowserRequired,
    ChangedMarkup,
    TooLarge,
    InvalidRequest,
    Busy,
}

impl Failure {
    pub fn label(&self) -> String {
        match self {
            Self::Cancelled => "Поиск отменён.".into(),
            Self::Timeout => "Сайт не ответил вовремя. Повторите поиск позже.".into(),
            Self::Offline => "Нет подключения. Сохранённые результаты доступны без сети.".into(),
            Self::Denied(code) => {
                format!("Сайт отклонил запрос (HTTP {code}). Откройте его вручную.")
            }
            Self::NotFound => "Страница не найдена (HTTP 404). Откройте сайт вручную.".into(),
            Self::RateLimited {
                retry_after_secs: Some(seconds),
            } => {
                format!("Сайт ограничил запросы. Повторите не раньше чем через {seconds} с.")
            }
            Self::RateLimited {
                retry_after_secs: None,
            } => "Сайт ограничил запросы. Повторите поиск позже.".into(),
            Self::Http(code) => format!("Сайт вернул HTTP {code}. Повторите поиск позже."),
            Self::Redirect => "Сайт перенаправляет запрос. Откройте его вручную.".into(),
            Self::BrowserRequired => {
                "Сайт запросил проверку в браузере. Откройте его вручную.".into()
            }
            Self::ChangedMarkup => {
                "Структура ответа сайта не распознана. Откройте сайт вручную.".into()
            }
            Self::TooLarge => "Ответ сайта превышает допустимый размер.".into(),
            Self::InvalidRequest => "Проверьте источник, запрос и фильтры каталога.".into(),
            Self::Busy => "Предыдущий запрос ещё завершается. Повторите поиск.".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub generation: u64,
    pub query: Query,
}

#[derive(Clone, Debug)]
pub struct View {
    pub query: Query,
    pub page: Option<Page>,
    pub selected: Option<String>,
    pub top: Option<String>,
    pub loading: bool,
    pub failure: Option<Failure>,
    pub from_cache: bool,
    pub cache_age_ms: Option<u64>,
    pub stale: bool,
}

impl View {
    fn new(source: SourceId) -> Self {
        Self {
            query: Query {
                source,
                ..Query::default()
            },
            page: None,
            selected: None,
            top: None,
            loading: false,
            failure: None,
            from_cache: false,
            cache_age_ms: None,
            stale: false,
        }
    }

    pub fn selected_item(&self) -> Option<&Item> {
        let id = self.selected.as_ref()?;
        self.page.as_ref()?.items.iter().find(|item| &item.id == id)
    }
}

#[derive(Clone)]
struct Cached {
    query: Query,
    page: Page,
    created: u64,
    selected: Option<String>,
    top: Option<String>,
}

pub struct Session {
    current: SourceId,
    generation: u64,
    active: Option<Request>,
    prefetch: Option<Request>,
    #[cfg(any(windows, test))]
    prefetch_generation: Option<u64>,
    views: [View; 8],
    cache: VecDeque<Cached>,
    history: History,
}

impl Default for Session {
    fn default() -> Self {
        Self::with_history(History::default())
    }
}

impl Session {
    pub fn with_history(history: History) -> Self {
        let views = std::array::from_fn(|index| {
            let source = SourceId::ALL[index];
            let mut view = View::new(source);
            if let Some(saved) = history.view(source) {
                view.query = saved.query.clone();
                view.selected = saved.selected.clone();
                view.top = saved.top.clone();
            }
            view
        });
        Self {
            current: SourceId::OnlineSequencer,
            generation: 0,
            active: None,
            prefetch: None,
            #[cfg(any(windows, test))]
            prefetch_generation: None,
            views,
            cache: VecDeque::new(),
            history,
        }
    }

    pub fn view(&self) -> &View {
        &self.views[self.current.index()]
    }

    pub fn source_view(&self, source: SourceId) -> &View {
        &self.views[source.index()]
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn history_mut(&mut self) -> &mut History {
        &mut self.history
    }

    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// Merely changing source restores its independent view; it never
    /// schedules a request, preview, download or studio replacement.
    pub fn switch_source(&mut self, source: SourceId) {
        if source != self.current {
            self.cancel();
            self.current = source;
        }
    }

    /// Restore a history entry as an editable form, without searching or
    /// treating an earlier response as its result. Cache and history remain
    /// available for the next explicit search; late workers lose authority.
    pub fn restore_draft(&mut self, query: Query) -> Result<(), &'static str> {
        query.validate()?;
        self.cancel();
        self.current = query.source;
        let mut view = View::new(query.source);
        view.query = query;
        self.views[self.current.index()] = view;
        Ok(())
    }

    /// Navigation may reuse an exact, still-fresh page without scheduling a
    /// transfer. Explicit Search/Refresh continues to call `begin` instead.
    /// A miss leaves the current request/view/history untouched, including
    /// expired entries retained for the usual stale-on-failure fallback.
    pub fn restore_cached(&mut self, mut query: Query, now_ms: u64) -> Result<bool, &'static str> {
        query.search = query.search.trim().to_owned();
        query.validate()?;
        let Some(index) = self.cache.iter().position(|entry| {
            entry.query == query
                && now_ms
                    .checked_sub(entry.created)
                    .is_some_and(|age| age < CACHE_LIFETIME_MS)
        }) else {
            return Ok(false);
        };
        let generation = self
            .generation
            .checked_add(1)
            .ok_or("Закройте и снова откройте каталог.")?;
        let entry = self.cache.remove(index).expect("located cached page");
        // A response already in flight must not overwrite a restored page.
        // The UI cancels its corresponding worker after this returns true.
        self.cancel();
        self.generation = generation;
        self.current = query.source;
        self.history.remember(query.clone())?;
        let view = &mut self.views[self.current.index()];
        view.query = query.clone();
        view.page = Some(entry.page.clone());
        view.selected = entry.selected.clone();
        view.top = entry.top.clone();
        view.loading = false;
        view.failure = None;
        view.from_cache = true;
        view.cache_age_ms = Some(now_ms - entry.created);
        view.stale = false;
        self.history
            .set_view(query, view.selected.clone(), view.top.clone())?;
        self.cache.push_back(entry);
        Ok(true)
    }

    pub fn begin(&mut self, mut query: Query, now_ms: u64) -> Result<Request, &'static str> {
        query.search = query.search.trim().to_owned();
        query.validate()?;
        let generation = self
            .generation
            .checked_add(1)
            .ok_or("Закройте и снова откройте каталог.")?;
        // Validate before cancelling the old request or changing any view.
        self.cancel();
        self.generation = generation;
        self.current = query.source;
        self.history.remember(query.clone())?;
        let cached = self
            .cache
            .iter()
            .position(|entry| entry.query == query)
            .and_then(|index| self.cache.remove(index));
        let view = &mut self.views[self.current.index()];
        if let Some(entry) = cached {
            let age = now_ms.checked_sub(entry.created);
            view.page = Some(entry.page.clone());
            view.selected = entry.selected.clone();
            view.top = entry.top.clone();
            view.from_cache = true;
            view.cache_age_ms = age;
            view.stale = age.is_none_or(|age| age >= CACHE_LIFETIME_MS);
            self.cache.push_back(entry);
        } else if view.query != query {
            view.page = None;
            view.selected = None;
            view.top = None;
            view.from_cache = false;
            view.cache_age_ms = None;
            view.stale = false;
        }
        view.query = query.clone();
        view.loading = true;
        view.failure = None;
        self.history
            .set_view(query.clone(), view.selected.clone(), view.top.clone())?;
        let request = Request { generation, query };
        self.active = Some(request.clone());
        Ok(request)
    }

    /// False means an old/cancelled request. Its success or failure has no
    /// effect, including on cache, history and the currently selected source.
    pub fn accept(
        &mut self,
        request: &Request,
        reply: Result<Page, Failure>,
        now_ms: u64,
    ) -> Result<bool, &'static str> {
        if self.active.as_ref() != Some(request) {
            return Ok(false);
        }
        self.active = None;
        let view = &mut self.views[request.query.source.index()];
        view.loading = false;
        match reply {
            Err(failure) => {
                view.failure = Some(failure);
                Ok(true)
            }
            Ok(page) => {
                if let Err(error) = page.validate(&request.query) {
                    view.failure = Some(Failure::ChangedMarkup);
                    return Err(error);
                }
                let first = page.items.first().map(|item| item.id.clone());
                let retain = |previous: &Option<String>| {
                    previous
                        .as_ref()
                        .filter(|id| page.items.iter().any(|item| &item.id == *id))
                        .cloned()
                        .or_else(|| first.clone())
                };
                view.selected = retain(&view.selected);
                view.top = retain(&view.top);
                view.failure = None;
                view.from_cache = false;
                view.cache_age_ms = Some(0);
                view.stale = false;
                view.page = Some(page.clone());
                self.history.set_view(
                    request.query.clone(),
                    view.selected.clone(),
                    view.top.clone(),
                )?;
                self.cache.retain(|entry| entry.query != request.query);
                if self.cache.len() >= MAX_PAGES {
                    self.cache.pop_front();
                }
                self.cache.push_back(Cached {
                    query: request.query.clone(),
                    page,
                    created: now_ms,
                    selected: view.selected.clone(),
                    top: view.top.clone(),
                });
                Ok(true)
            }
        }
    }

    /// At most one speculative adjacent page per explicit visible generation.
    /// Unlike begin(), this never changes visible data, history or selection.
    #[cfg(any(windows, test))]
    pub fn begin_prefetch(&mut self, now_ms: u64) -> Option<Request> {
        let view = self.view();
        if self.generation == 0
            || self.active.is_some()
            || self.prefetch.is_some()
            || self.prefetch_generation == Some(self.generation)
            || view.loading
            || view.failure.is_some()
            || view.query.source != SourceId::OnlineSequencer
            || !view.page.as_ref().is_some_and(|page| page.has_more)
        {
            return None;
        }
        let mut query = view.query.clone();
        query.page = query.page.checked_add(1)?;
        query.validate().ok()?;
        self.prefetch_generation = Some(self.generation);
        if self.cache.iter().any(|entry| {
            entry.query == query
                && now_ms
                    .checked_sub(entry.created)
                    .is_some_and(|age| age < CACHE_LIFETIME_MS)
        }) {
            return None;
        }
        let request = Request {
            generation: self.generation,
            query,
        };
        self.prefetch = Some(request.clone());
        Some(request)
    }

    /// A passive reply can populate only its exact adjacent page in the
    /// bounded cache. A failure is not a visible search failure, and a
    /// completed prefetch cannot recursively schedule another request.
    #[cfg(any(windows, test))]
    pub fn accept_prefetch(
        &mut self,
        request: &Request,
        reply: Result<Page, Failure>,
        now_ms: u64,
    ) -> bool {
        if self.prefetch.as_ref() != Some(request)
            || self.active.is_some()
            || self.generation != request.generation
        {
            return false;
        }
        self.prefetch = None;
        let Ok(page) = reply else {
            return false;
        };
        let view = self.view();
        if !view.query.same_search(&request.query)
            || view.query.page.checked_add(1) != Some(request.query.page)
            || view.failure.is_some()
            || !view.page.as_ref().is_some_and(|page| page.has_more)
            || page.validate(&request.query).is_err()
        {
            return false;
        }
        let old = self
            .cache
            .iter()
            .position(|entry| entry.query == request.query)
            .and_then(|index| self.cache.remove(index));
        let retain = |previous: Option<&String>| {
            previous
                .filter(|id| page.items.iter().any(|item| &item.id == *id))
                .cloned()
                .or_else(|| page.items.first().map(|item| item.id.clone()))
        };
        let selected = retain(old.as_ref().and_then(|entry| entry.selected.as_ref()));
        let top = retain(old.as_ref().and_then(|entry| entry.top.as_ref()));
        if self.cache.len() >= MAX_PAGES {
            self.cache.pop_front();
        }
        self.cache.push_back(Cached {
            query: request.query.clone(),
            page,
            created: now_ms,
            selected,
            top,
        });
        true
    }

    /// Explicit Next may adopt an already running request for the same
    /// exact adjacent page. It now belongs to a new visible generation.
    #[cfg(any(windows, test))]
    pub fn promote_prefetch(
        &mut self,
        request: &Request,
        query: &Query,
        now_ms: u64,
    ) -> Result<Option<Request>, &'static str> {
        if self.prefetch.as_ref() != Some(request)
            || self.active.is_some()
            || self.generation != request.generation
            || &request.query != query
            || !self.view().query.same_search(query)
            || self.view().query.page.checked_add(1) != Some(query.page)
        {
            return Ok(None);
        }
        self.begin(query.clone(), now_ms).map(Some)
    }

    pub fn cancel_prefetch(&mut self) {
        self.prefetch = None;
    }

    pub fn cancel(&mut self) {
        self.cancel_prefetch();
        if let Some(request) = self.active.take() {
            let view = &mut self.views[request.query.source.index()];
            view.loading = false;
            view.failure = Some(Failure::Cancelled);
        }
    }

    pub fn select(&mut self, id: Option<&str>) -> bool {
        self.change_position(id, false)
    }

    pub fn set_top(&mut self, id: Option<&str>) -> bool {
        self.change_position(id, true)
    }

    fn change_position(&mut self, id: Option<&str>, top: bool) -> bool {
        let view = &mut self.views[self.current.index()];
        if id.is_some_and(|id| {
            !view
                .page
                .as_ref()
                .is_some_and(|page| page.items.iter().any(|item| item.id == id))
        }) {
            return false;
        }
        let value = id.map(str::to_owned);
        let slot = if top {
            &mut view.top
        } else {
            &mut view.selected
        };
        if *slot == value {
            return false;
        }
        *slot = value.clone();
        // IDs have already been checked against this validated page.
        let _ = self
            .history
            .set_view(view.query.clone(), view.selected.clone(), view.top.clone());
        if let Some(entry) = self
            .cache
            .iter_mut()
            .find(|entry| entry.query == view.query)
        {
            if top {
                entry.top = value;
            } else {
                entry.selected = value;
            }
        }
        true
    }
}
