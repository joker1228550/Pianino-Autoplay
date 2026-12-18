//! Query parameters follow the pinned legacy OnlineSequencerCatalog. No
//! guessed endpoint is constructed for a manual source.
use super::SourceId;

pub const MAX_PAGE: u16 = 10_000;
pub const MAX_SEARCH_UTF16: usize = 200;
pub const BAD_URL: &str = "Нужна HTTPS-ссылка выбранного источника без постороннего адреса.";
pub const BAD_QUERY: &str = "Проверьте запрос, страницу и фильтры каталога.";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Query {
    pub source: SourceId,
    pub search: String,
    pub sort: u8,
    pub period: u8,
    pub filter: u8,
    pub page: u16,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            source: SourceId::OnlineSequencer,
            search: String::new(),
            sort: 1,
            period: 1,
            filter: 1,
            page: 1,
        }
    }
}

impl Query {
    pub fn new(source: SourceId, search: &str) -> Result<Self, &'static str> {
        let mut query = Self {
            source,
            search: search.trim().to_owned(),
            ..Self::default()
        };
        // Public OS search links without explicit filters cover all dates and
        // authors. Explicit UI values remain untouched by validate/url.
        if source == SourceId::OnlineSequencer && !query.search.is_empty() {
            query.period = 4;
            query.filter = 3;
        }
        query.validate()?;
        Ok(query)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.search.encode_utf16().count() > MAX_SEARCH_UTF16
            || self.search.chars().any(char::is_control)
            || !(1..=5).contains(&self.sort)
            || !(1..=4).contains(&self.period)
            || !(1..=3).contains(&self.filter)
            || !(1..=MAX_PAGE).contains(&self.page)
        {
            return Err(BAD_QUERY);
        }
        if self.source != SourceId::OnlineSequencer
            && (self.sort != 1 || self.period != 1 || self.filter != 1 || self.page != 1)
        {
            return Err("Этот источник не поддерживает фильтры и страницы Online Sequencer.");
        }
        Ok(())
    }

    pub fn url(&self) -> Result<String, &'static str> {
        self.validate()?;
        match self.source {
            SourceId::OnlineSequencer => Ok(format!(
                "https://onlinesequencer.net/sequences?search={}&sort={}&date={}&type={}&page={}",
                encode(self.search.trim()),
                self.sort,
                self.period,
                self.filter,
                self.page
            )),
            SourceId::VirtualPiano if !self.search.trim().is_empty() => Ok(format!(
                "https://virtualpiano.net/?s={}",
                encode(self.search.trim())
            )),
            _ => Ok(self.source.source().address.to_owned()),
        }
    }

    pub fn reset_filters(&mut self) {
        self.sort = 1;
        // CatalogSearchHistory3130.ResetFilters restores the GUI defaults,
        // which differ from an empty public catalog URL's defaults.
        self.period = if self.source == SourceId::OnlineSequencer {
            4
        } else {
            1
        };
        self.filter = if self.source == SourceId::OnlineSequencer {
            3
        } else {
            1
        };
        self.page = 1;
    }

    pub fn same_search(&self, other: &Self) -> bool {
        self.source == other.source
            && self.search.trim() == other.search.trim()
            && self.sort == other.sort
            && self.period == other.period
            && self.filter == other.filter
    }

    /// Parse only documented search endpoints. Unknown options are refused
    /// instead of silently forwarding arbitrary source endpoints.
    pub fn from_url(source: SourceId, raw: &str) -> Result<Self, &'static str> {
        let path = source_path(source, raw)?;
        let (path, fields) = path.split_once('?').unwrap_or((&path, ""));
        let mut values = std::collections::BTreeMap::new();
        for field in fields.split('&').filter(|value| !value.is_empty()) {
            let (key, value) = field.split_once('=').unwrap_or((field, ""));
            let key = decode(key, true)?;
            let value = decode(value, true)?;
            if values.insert(key, value).is_some() {
                return Err(BAD_QUERY);
            }
        }
        match source {
            SourceId::OnlineSequencer => {
                if !matches!(path.trim_end_matches('/'), "" | "/sequences")
                    || values.keys().any(|key| {
                        !["search", "sort", "date", "type", "page"].contains(&key.as_str())
                    })
                {
                    return Err(BAD_URL);
                }
                let mut query = Self::new(source, values.get("search").map_or("", String::as_str))?;
                for (name, target) in [
                    ("sort", &mut query.sort),
                    ("date", &mut query.period),
                    ("type", &mut query.filter),
                ] {
                    if let Some(value) = values.get(name) {
                        *target = number(value)?.try_into().map_err(|_| BAD_QUERY)?;
                    }
                }
                if let Some(value) = values.get("page") {
                    query.page = number(value)?;
                }
                query.validate()?;
                Ok(query)
            }
            SourceId::VirtualPiano => {
                if values.is_empty() && path.trim_end_matches('/') == "/music-sheets" {
                    return Self::new(source, "");
                }
                if path != "/" || values.len() > 1 || values.keys().any(|key| key != "s") {
                    return Err(BAD_URL);
                }
                Self::new(source, values.get("s").map_or("", String::as_str))
            }
            _ if raw == source.source().address => Self::new(source, ""),
            _ => Err(BAD_URL),
        }
    }
}

fn number(value: &str) -> Result<u16, &'static str> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(BAD_QUERY);
    }
    value.parse().map_err(|_| BAD_QUERY)
}

pub(crate) fn encode(value: &str) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut result = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            result.push(byte as char);
        } else {
            result.push('%');
            result.push(HEX[usize::from(byte >> 4)] as char);
            result.push(HEX[usize::from(byte & 15)] as char);
        }
    }
    result
}

fn decode(value: &str, plus: bool) -> Result<String, &'static str> {
    let mut result = Vec::new();
    let mut bytes = value.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' => {
                let hex = |byte: u8| (byte as char).to_digit(16).map(|v| v as u8).ok_or(BAD_URL);
                let high = hex(bytes.next().ok_or(BAD_URL)?)?;
                let low = hex(bytes.next().ok_or(BAD_URL)?)?;
                result.push(high * 16 + low);
            }
            b'+' if plus => result.push(b' '),
            _ => result.push(byte),
        }
    }
    let value = String::from_utf8(result).map_err(|_| BAD_URL)?;
    if value.chars().any(char::is_control) || value.contains('\\') {
        return Err(BAD_URL);
    }
    Ok(value)
}

pub(crate) fn source_path(source: SourceId, raw: &str) -> Result<String, &'static str> {
    let raw = raw.trim();
    if raw.len() > 8192
        || !raw.is_ascii()
        || raw.bytes().any(|byte| {
            !(33..=126).contains(&byte) || matches!(byte, b'\\' | b'#' | b'"' | b'<' | b'>')
        })
    {
        return Err(BAD_URL);
    }
    let tail = raw
        .get(..8)
        .filter(|prefix| prefix.eq_ignore_ascii_case("https://"))
        .and_then(|_| raw.get(8..))
        .ok_or(BAD_URL)?;
    let end = tail.find(['/', '?']).unwrap_or(tail.len());
    let (authority, path) = tail.split_at(end);
    let host = authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .to_ascii_lowercase();
    let preferred = source.host();
    let bare = preferred.strip_prefix("www.").unwrap_or(preferred);
    if host != preferred && host != bare && host != format!("www.{bare}") {
        return Err(BAD_URL);
    }
    let decoded = decode(path, false)?;
    let just_path = decoded.split('?').next().unwrap_or("");
    if just_path
        .split('/')
        .any(|segment| matches!(segment, "." | ".."))
    {
        return Err(BAD_URL);
    }
    Ok(if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    })
}
