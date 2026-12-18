//! Read the legacy, pinned Online Sequencer card and pagination grammar.
//! Page links remain untrusted: only their identity is used, never fetched.
use super::html::{Document, Node};
use crate::catalog::{Failure, Item, Page, Query, SourceId};
use std::collections::HashSet;

fn card(node: &Node<'_>) -> bool {
    ["sequence-card", "sequence-item", "sequence-row"]
        .iter()
        .any(|c| node.has_class(c))
        || node.attr("data-sequence-id").is_some()
}
fn container(node: &Node<'_>) -> bool {
    [
        "sequences-list",
        "sequence-list",
        "sequences-grid",
        "sequence-grid",
        "catalog-results",
    ]
    .iter()
    .any(|c| node.has_class(c))
        || node
            .attr("id")
            .is_some_and(|id| matches!(id.as_str(), "sequences-list" | "sequence-list"))
}
fn link(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let full = if raw.starts_with('/') && !raw.starts_with("//") {
        format!("https://onlinesequencer.net{raw}")
    } else {
        raw.to_owned()
    };
    SourceId::OnlineSequencer.page_url(&full).ok()
}
fn title(doc: &Document<'_>, scope: usize) -> Option<(String, String)> {
    for (at, node) in doc.nodes.iter().enumerate() {
        if !node.name.eq_ignore_ascii_case("a") || !doc.inside(at, scope) || !doc.active(at) {
            continue;
        }
        let Some(url) = node.attr("href").and_then(|href| link(&href)) else {
            continue;
        };
        let mut label = doc.text(at);
        if label.is_empty() {
            label = node.attr("title").unwrap_or_default();
        }
        if !label.trim().is_empty() {
            return Some((url, label));
        }
    }
    None
}

fn number(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 64 {
        return None;
    }
    if raw.bytes().all(|b| b.is_ascii_digit()) {
        return raw.parse().ok();
    }
    let mut pieces = raw.split([',', ' ', '\u{a0}', '\u{202f}']);
    let first = pieces.next()?;
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut digits = first.to_owned();
    let mut groups = 0;
    for piece in pieces {
        if piece.len() != 3 || !piece.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.push_str(piece);
        groups += 1;
    }
    (groups > 0).then(|| digits.parse().ok()).flatten()
}
fn duration(raw: &str) -> Option<String> {
    let parts: Vec<_> = raw.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut total = 0u64;
    for (i, part) in parts.iter().enumerate() {
        if (i == 0 && !(1..=6).contains(&part.len()))
            || (i > 0 && part.len() != 2)
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let value = part.parse::<u64>().ok()?;
        if i > 0 && value > 59 {
            return None;
        }
        total = total.checked_mul(60)?.checked_add(value)?;
        if total > i32::MAX as u64 {
            return None;
        }
    }
    Some(format!(
        "{}:{}",
        parts[0].parse::<u64>().ok()?,
        parts[1..].join(":")
    ))
}
#[derive(Clone, Copy, PartialEq)]
enum Metric {
    Duration,
    Notes,
    Plays,
    Downloads,
    Comments,
}
fn metric_name(value: &str) -> Option<Metric> {
    match value.to_ascii_lowercase().as_str() {
        "duration" => Some(Metric::Duration),
        "notes" => Some(Metric::Notes),
        "plays" => Some(Metric::Plays),
        "downloads" => Some(Metric::Downloads),
        "comments" => Some(Metric::Comments),
        _ => None,
    }
}
fn metric(doc: &Document<'_>, at: usize) -> Option<Metric> {
    let node = &doc.nodes[at];
    for key in [
        "title",
        "data-original-title",
        "data-bs-original-title",
        "data-tooltip",
        "data-tippy-content",
        "aria-label",
    ] {
        if let Some(kind) = node.attr(key).and_then(|s| metric_name(&s)) {
            return Some(kind);
        }
    }
    if !node.has_class("sequence-details-item") {
        return None;
    }
    let mut found = None;
    for (child, icon) in doc.nodes.iter().enumerate().skip(at + 1) {
        if icon.start >= node.end {
            break;
        }
        if !doc.inside(child, at)
            || !["i", "svg"]
                .iter()
                .any(|n| icon.name.eq_ignore_ascii_case(n))
        {
            continue;
        }
        let named = icon.attr("data-icon").unwrap_or_default();
        let current =
            if icon.has_class("fa-clock") || icon.has_class("fa-clock-o") || named == "clock" {
                Some(Metric::Duration)
            } else if icon.has_class("fa-music") || named == "music" {
                Some(Metric::Notes)
            } else if icon.has_class("fa-play") || named == "play" {
                Some(Metric::Plays)
            } else if icon.has_class("fa-download") || named == "download" {
                Some(Metric::Downloads)
            } else if icon.has_class("fa-comment") || named == "comment" {
                Some(Metric::Comments)
            } else {
                None
            };
        if let Some(current) = current {
            if found.is_some_and(|old| old != current) {
                return None;
            }
            found = Some(current);
        }
    }
    found
}
fn read_card(doc: &Document<'_>, at: usize) -> Option<Item> {
    let preferred = doc
        .nodes
        .iter()
        .enumerate()
        .skip(at + 1)
        .take_while(|(_, n)| n.start < doc.nodes[at].end)
        .filter(|(i, n)| {
            doc.inside(*i, at) && (n.has_class("sequence-title") || n.has_class("sequence-name"))
        })
        .find_map(|(i, _)| title(doc, i));
    let (url, label) = preferred.or_else(|| title(doc, at))?;
    let mut item = Item::new(SourceId::OnlineSequencer, &url, &label).ok()?;
    for (child, node) in doc.nodes.iter().enumerate().skip(at + 1) {
        if node.start >= doc.nodes[at].end {
            break;
        }
        if !doc.inside(child, at) || !doc.active(child) {
            continue;
        }
        if item.author.is_none()
            && (node.has_class("sequence-author") || node.has_class("sequence-user"))
        {
            item.author = doc
                .nodes
                .iter()
                .enumerate()
                .skip(child + 1)
                .take_while(|(_, n)| n.start < node.end)
                .find(|(i, n)| n.name.eq_ignore_ascii_case("a") && doc.inside(*i, child))
                .map(|(i, _)| doc.text(i))
                .filter(|name| !name.is_empty());
        }
        if !node.has_class("sequence-details-item")
            && node.attr("class").is_some_and(|c| !c.is_empty())
        {
            continue;
        }
        let Some(kind) = metric(doc, child) else {
            continue;
        };
        if kind == Metric::Comments {
            continue;
        }
        let raw = doc.text(child);
        match kind {
            Metric::Duration if item.metadata.duration.is_none() => {
                item.metadata.duration = duration(&raw)
            }
            Metric::Notes if item.metadata.notes.is_none() => item.metadata.notes = number(&raw),
            Metric::Plays if item.metadata.plays.is_none() => item.metadata.plays = number(&raw),
            Metric::Downloads if item.metadata.downloads.is_none() => {
                item.metadata.downloads = number(&raw)
            }
            _ => {}
        }
    }
    Some(item)
}

fn next_url(raw: &str, current: u16) -> bool {
    if current >= 10_000 || raw.contains('#') || raw.contains('\\') {
        return false;
    }
    let raw = raw.trim();
    let path = raw
        .strip_prefix("https://onlinesequencer.net")
        .or_else(|| raw.strip_prefix("https://www.onlinesequencer.net"))
        .unwrap_or(raw);
    let query = path
        .strip_prefix("/sequences?")
        .or_else(|| path.strip_prefix('?'));
    let Some(query) = query else {
        return false;
    };
    let mut keys = HashSet::new();
    let mut page = None;
    for field in query.split('&') {
        let Some((key, value)) = field.split_once('=') else {
            return false;
        };
        if !matches!(key, "search" | "sort" | "date" | "type" | "page") || !keys.insert(key) {
            return false;
        }
        if key == "page" {
            page = value.parse::<u16>().ok();
        }
    }
    page == Some(current + 1)
}
fn next_page(doc: &Document<'_>, current: u16) -> bool {
    doc.nodes.iter().enumerate().any(|(at, node)| {
        if !node.name.eq_ignore_ascii_case("a") || !doc.active(at) {
            return false;
        }
        let pager = node.in_pager
            || ["page-next", "page-link", "page-last"]
                .iter()
                .any(|c| node.has_class(c))
            || node.attr("rel").is_some_and(|s| {
                s.split_ascii_whitespace()
                    .any(|v| v.eq_ignore_ascii_case("next"))
            });
        pager
            && node
                .attr("href")
                .is_some_and(|href| next_url(&href, current))
    })
}

pub(super) fn parse(query: &Query, html: &str) -> Result<Page, Failure> {
    let doc = Document::parse(html)?;
    let containers: Vec<_> = doc
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| container(n) && doc.active(*i))
        .map(|(i, _)| i)
        .collect();
    let cards: Vec<_> = doc
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| card(n) && doc.active(*i))
        .map(|(i, _)| i)
        .collect();
    if containers.is_empty() && cards.is_empty() {
        return Err(Failure::ChangedMarkup);
    }
    let mut page = Page::new(query);
    let mut seen = HashSet::new();
    if cards.len() > crate::catalog::browse::MAX_ITEMS {
        return Err(Failure::TooLarge);
    }
    for at in &cards {
        if page.items.len() == crate::catalog::browse::MAX_ITEMS {
            return Err(Failure::TooLarge);
        }
        match read_card(&doc, *at) {
            Some(item) if seen.insert(item.id.clone()) => page.items.push(item),
            Some(_) => {}
            None => page.unreadable += 1,
        }
    }
    if cards.is_empty() {
        for (at, node) in doc.nodes.iter().enumerate() {
            if !node.name.eq_ignore_ascii_case("a")
                || !doc.active(at)
                || !containers.iter().any(|i| doc.inside(at, *i))
            {
                continue;
            }
            let Some(url) = node.attr("href").and_then(|s| link(&s)) else {
                continue;
            };
            let label = doc.text(at);
            if label.is_empty() || !seen.insert(url.clone()) {
                continue;
            }
            if page.items.len() == crate::catalog::browse::MAX_ITEMS {
                return Err(Failure::TooLarge);
            }
            match Item::new(SourceId::OnlineSequencer, &url, &label) {
                Ok(item) => page.items.push(item),
                Err(_) => page.unreadable += 1,
            }
        }
        if page.items.is_empty() {
            let text = containers
                .iter()
                .map(|i| doc.text(*i))
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            let explicitly_empty = [
                "no sequences",
                "no results",
                "no songs",
                "nothing found",
                "ничего не найдено",
                "нет композиций",
                "нет результатов",
            ]
            .iter()
            .any(|s| text.contains(s));
            // A blank container may be a script-loaded skeleton, not proof
            // of an empty catalog. Only an explicit empty message settles it.
            if !explicitly_empty {
                return Err(Failure::ChangedMarkup);
            }
        }
    }
    if page.items.is_empty() && page.unreadable > 0 {
        return Err(Failure::ChangedMarkup);
    }
    page.has_more = next_page(&doc, query.page);
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_metrics_do_not_invent_missing_or_abbreviated_numbers() {
        assert_eq!(number("1,234"), Some(1234));
        assert_eq!(number("0"), Some(0));
        assert_eq!(number("1\u{202f}234\u{202f}567"), Some(1234567));
        for value in ["", "1.2K", "-1", "1e3", "1,23", "1234 567"] {
            assert_eq!(number(value), None);
        }
        assert_eq!(duration("001:02:03"), Some("1:02:03".into()));
        for value in ["", "1:99", "1:2", "1:00:60"] {
            assert_eq!(duration(value), None);
        }
    }
    #[test]
    fn pagination_is_one_next_public_catalog_page_only() {
        assert!(next_url("/sequences?search=test&page=2", 1));
        for url in [
            "/sequences?page=1",
            "/sequences?page=3",
            "//evil.example/sequences?page=2",
            "https://evil.example/sequences?page=2",
            "/sequences?page=2&page=2",
            "/sequences?page=2#login",
        ] {
            assert!(!next_url(url, 1));
        }
    }
}
