//! Locate the pinned v2 proto reference without executing any page script.
//! Only a same-ID, numeric revision can construct a network endpoint.
use super::*;

pub(super) struct Page {
    pub title: Option<String>,
    pub sequence_url: String,
}

fn restricted(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("cf-chl-")
        || lower.contains("cf_chl_opt")
        || lower.contains("/cdn-cgi/challenge-platform/")
}

fn challenge_title(title: &str) -> bool {
    let title = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    [
        "just a moment",
        "attention required",
        "checking your browser",
        "verify you are human",
        "access denied",
    ]
    .iter()
    .any(|marker| title.starts_with(marker))
}

fn delimiter(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(byte, b'\'' | b'"' | b'`' | b'<' | b'>' | b'(' | b')' | b';')
}

fn separator(text: &str) -> Option<&str> {
    text.strip_prefix("&amp;")
        .or_else(|| text.strip_prefix('&'))
}

fn candidate(text: &str, at: usize, id: u32) -> Option<String> {
    // A fixed prefix bound prevents a hostile page from repeatedly scanning
    // its entire prefix. Host/path text is checked even though only r is used.
    let bytes = text.as_bytes();
    let start = (at.saturating_sub(100)..at)
        .rev()
        .find(|i| delimiter(bytes[*i]))
        .map_or(at.saturating_sub(100), |i| i + 1);
    let prefix = text.get(start..at)?;
    let prefix = prefix
        .strip_prefix("href=")
        .or_else(|| prefix.strip_prefix("src="))
        .unwrap_or(prefix);
    if !matches!(
        prefix,
        "" | "app/api/"
            | "/app/api/"
            | "https://onlinesequencer.net/app/api/"
            | "https://www.onlinesequencer.net/app/api/"
            | "//onlinesequencer.net/app/api/"
            | "//www.onlinesequencer.net/app/api/"
    ) {
        return None;
    }
    let tail = text[at..].strip_prefix("get_proto.php?v=2")?;
    let tail = separator(tail)?.strip_prefix("id=")?;
    let tail = tail.strip_prefix(&id.to_string())?;
    let tail = separator(tail)?.strip_prefix("r=")?;
    let count = tail.bytes().take(65).take_while(u8::is_ascii_digit).count();
    if !(1..=64).contains(&count) || tail.as_bytes().get(count).is_some_and(|b| !delimiter(*b)) {
        return None;
    }
    net::sequence_url(id, &tail[..count]).ok()
}

fn link(text: &str, id: u32, cancel: &AtomicBool) -> Result<String, Failure> {
    let mut selected = None;
    // HTML comments are inert, including stale copies of download references.
    let mut rest = text;
    loop {
        let (visible, after) = match rest.split_once("<!--") {
            Some((visible, comment)) => (
                visible,
                Some(comment.split_once("-->").ok_or(Failure::ChangedMarkup)?.1),
            ),
            None => (rest, None),
        };
        for (at, _) in visible.match_indices("get_proto.php?") {
            if cancel.load(Ordering::Acquire) {
                return Err(Failure::Cancelled);
            }
            let Some(url) = candidate(visible, at, id) else {
                continue;
            };
            if selected.as_ref().is_some_and(|old| old != &url) {
                return Err(Failure::ChangedMarkup);
            }
            selected = Some(url);
        }
        let Some(after) = after else { break };
        rest = after;
    }
    selected.ok_or(Failure::ChangedMarkup)
}

pub(super) fn read(id: u32, bytes: &[u8], cancel: &AtomicBool) -> Result<Page, Failure> {
    if cancel.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    if bytes.len() > MAX_PAGE_BYTES {
        return Err(Failure::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::ChangedMarkup)?;
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() || text.contains('\0') || !text.starts_with('<') {
        return Err(Failure::ChangedMarkup);
    }
    if restricted(text) {
        return Err(Failure::BrowserRequired);
    }
    let doc = html::Document::parse(text)?;
    let title = doc
        .nodes
        .iter()
        .enumerate()
        .find(|(_, node)| node.name.eq_ignore_ascii_case("title"))
        .map(|(i, _)| doc.text(i))
        .unwrap_or_default();
    if challenge_title(&title) {
        return Err(Failure::BrowserRequired);
    }
    let title = title
        .strip_suffix(" - Online Sequencer")
        .unwrap_or(&title)
        .trim();
    let sequence_url = link(text, id, cancel)?;
    Ok(Page {
        title: (!title.is_empty()).then(|| title.to_owned()),
        sequence_url,
    })
}

pub(super) fn sequence_body(bytes: &[u8]) -> Result<(), Failure> {
    if bytes.len() > MAX_SEQUENCE_BYTES {
        return Err(Failure::TooLarge);
    }
    if bytes.is_empty() {
        return Err(Failure::ChangedMarkup);
    }
    let prefix = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let prefix = prefix.trim_start_matches('\u{feff}').trim_start();
    if prefix.starts_with('<') {
        if restricted(prefix) {
            return Err(Failure::BrowserRequired);
        }
        if let Ok(doc) = html::Document::parse(prefix)
            && doc.nodes.iter().enumerate().any(|(i, node)| {
                node.name.eq_ignore_ascii_case("title") && challenge_title(&doc.text(i))
            })
        {
            return Err(Failure::BrowserRequired);
        }
        return Err(Failure::ChangedMarkup);
    }
    Ok(())
}
