//! Bounded text tree: inline adjacency is meaningful in Virtual Piano scores.
//! No DOM, scripts, styles, navigation, browser state or network resources.
use super::{CANCELLED, MAX_BYTES};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_NODES: usize = 32_768;
const MAX_DEPTH: usize = 128;
const MAX_ATTRIBUTES: usize = 128;
const INVALID: &str =
    "Разметка страницы Virtual Piano не распознана или превышает допустимую сложность.";

pub(super) struct Node<'a> {
    pub name: &'a str,
    attributes: Vec<(&'a str, &'a str)>,
    text: Option<String>,
    children: Vec<usize>,
    hidden: bool,
}
impl Node<'_> {
    pub fn attr(&self, name: &str) -> Option<String> {
        self.attributes
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| entities(value))
    }
    pub fn has_class(&self, class: &str) -> bool {
        self.attr("class").is_some_and(|value| {
            value
                .split_ascii_whitespace()
                .any(|v| v.eq_ignore_ascii_case(class))
        })
    }
    pub fn named(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
    pub fn explicit_notation(&self) -> bool {
        self.named("pre")
            || self.named("textarea")
            || self.attributes.iter().any(|(key, value)| {
                let text = format!("{key}={value}").to_ascii_lowercase();
                text.contains("notation")
                    || joined(&text, &["music", "sheet", "notes"])
                    || joined(&text, &["music", "sheet", "text"])
                    || joined(&text, &["piano", "notes"])
                    || joined(&text, &["music", "notes"])
                    || text.contains("sheet-notes")
                    || text.contains("sheet_notes")
            })
    }
}

/// Match the legacy regex's optional single `[-_ ]?` between each word.
/// Separators can differ at each boundary; repeated separators stay literal.
fn joined(text: &str, words: &[&str]) -> bool {
    text.match_indices(words[0]).any(|(at, _)| {
        let mut tail = &text[at + words[0].len()..];
        for word in &words[1..] {
            tail = tail.strip_prefix(['-', '_', ' ']).unwrap_or(tail);
            let Some(next) = tail.strip_prefix(word) else {
                return false;
            };
            tail = next;
        }
        true
    })
}

struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, &'a str)>,
    close: bool,
    single: bool,
    len: usize,
}

fn tag(input: &str) -> Result<Option<Tag<'_>>, String> {
    let bytes = input.as_bytes();
    let mut at = 1;
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    let close = bytes.get(at) == Some(&b'/');
    at += usize::from(close);
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    if !bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
        return Ok(None);
    }
    let start = at;
    while bytes
        .get(at)
        .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b':' | b'-'))
    {
        at += 1;
    }
    let name = &input[start..at];
    let mut attributes = Vec::new();
    loop {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        if bytes.get(at) == Some(&b'>') {
            return Ok(Some(Tag {
                name,
                attributes,
                close,
                single: false,
                len: at + 1,
            }));
        }
        if input.get(at..at + 2) == Some("/>") {
            return Ok(Some(Tag {
                name,
                attributes,
                close,
                single: true,
                len: at + 2,
            }));
        }
        if close || attributes.len() == MAX_ATTRIBUTES {
            return Err(INVALID.into());
        }
        let start = at;
        while bytes.get(at).is_some_and(|c| {
            !c.is_ascii_whitespace() && !matches!(c, b'=' | b'<' | b'>' | b'/' | b'\'' | b'"')
        }) {
            at += 1;
        }
        if start == at || at >= bytes.len() {
            return Err(INVALID.into());
        }
        let key = &input[start..at];
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let mut value = "";
        if bytes.get(at) == Some(&b'=') {
            at += 1;
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            if let Some(quote @ (b'\'' | b'"')) = bytes.get(at).copied() {
                at += 1;
                let start = at;
                while bytes.get(at).is_some_and(|c| *c != quote) {
                    at += 1;
                }
                if at == bytes.len() {
                    return Err(INVALID.into());
                }
                value = &input[start..at];
                at += 1;
            } else {
                let start = at;
                while bytes
                    .get(at)
                    .is_some_and(|c| !c.is_ascii_whitespace() && *c != b'>')
                {
                    at += 1;
                }
                value = &input[start..at];
            }
        }
        attributes.push((key, value));
    }
}

fn hidden(name: &str) -> bool {
    [
        "script", "style", "nav", "header", "footer", "aside", "button", "select", "noscript",
        "svg", "template",
    ]
    .iter()
    .any(|n| name.eq_ignore_ascii_case(n))
}
fn block(name: &str) -> bool {
    [
        "div", "p", "section", "article", "pre", "textarea", "li", "h1", "h2", "h3", "h4", "h5",
        "h6", "tr",
    ]
    .iter()
    .any(|n| name.eq_ignore_ascii_case(n))
}
fn void(name: &str) -> bool {
    [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ]
    .iter()
    .any(|n| name.eq_ignore_ascii_case(n))
}

pub(super) struct Document<'a> {
    pub nodes: Vec<Node<'a>>,
    cancel: &'a AtomicBool,
}
impl<'a> Document<'a> {
    pub fn parse(raw: &'a str, cancel: &'a AtomicBool) -> Result<Self, String> {
        let mut nodes = vec![Node {
            name: "root",
            attributes: Vec::new(),
            text: None,
            children: Vec::new(),
            hidden: false,
        }];
        let mut stack = vec![0];
        let mut at = 0;
        while at < raw.len() {
            if cancel.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            if nodes.len() == MAX_NODES {
                return Err(INVALID.into());
            }
            let parent = *stack.last().unwrap();
            let tail = &raw[at..];
            if tail.starts_with("<!--") {
                at += tail.find("-->").ok_or(INVALID)? + 3;
                continue;
            }
            if tail.starts_with("<!") || tail.starts_with("<?") {
                at += tail.find('>').ok_or(INVALID)? + 1;
                continue;
            }
            if tail.starts_with('<')
                && let Some(t) = tag(tail)?
            {
                at += t.len;
                if t.close {
                    if let Some(index) = stack.iter().rposition(|i| nodes[*i].named(t.name)) {
                        stack.truncate(index.max(1));
                    }
                    continue;
                }
                if ["script", "style"]
                    .iter()
                    .any(|n| t.name.eq_ignore_ascii_case(n))
                    && !t.single
                {
                    let mut offset = at;
                    let mut found = false;
                    while let Some(next) = raw[offset..].find("</") {
                        offset += next;
                        if cancel.load(Ordering::Acquire) {
                            return Err(CANCELLED.into());
                        }
                        if raw
                            .get(offset + 2..offset + 2 + t.name.len())
                            .is_some_and(|name| name.eq_ignore_ascii_case(t.name))
                            && raw
                                .as_bytes()
                                .get(offset + 2 + t.name.len())
                                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
                            && let Some(end) = tag(&raw[offset..])?
                        {
                            at = offset + end.len;
                            found = true;
                            break;
                        }
                        offset += 2;
                    }
                    if !found {
                        return Err(INVALID.into());
                    }
                    continue;
                }
                let child = nodes.len();
                let is_hidden = nodes[parent].hidden || hidden(t.name);
                nodes.push(Node {
                    name: t.name,
                    attributes: t.attributes,
                    text: None,
                    children: Vec::new(),
                    hidden: is_hidden,
                });
                nodes[parent].children.push(child);
                if !t.single && !void(t.name) {
                    if stack.len() == MAX_DEPTH {
                        return Err(INVALID.into());
                    }
                    stack.push(child);
                }
            } else {
                let consumed = if tail.starts_with('<') {
                    1
                } else {
                    tail.find('<').unwrap_or(tail.len())
                };
                let child = nodes.len();
                let is_hidden = nodes[parent].hidden;
                nodes.push(Node {
                    name: "",
                    attributes: Vec::new(),
                    text: Some(entities(&tail[..consumed])),
                    children: Vec::new(),
                    hidden: is_hidden,
                });
                nodes[parent].children.push(child);
                at += consumed;
            }
        }
        Ok(Self { nodes, cancel })
    }

    pub fn descendants(&self, root: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut todo: Vec<_> = self.nodes[root].children.iter().copied().rev().collect();
        while let Some(index) = todo.pop() {
            let node = &self.nodes[index];
            if node.hidden || node.text.is_some() {
                continue;
            }
            out.push(index);
            todo.extend(node.children.iter().copied().rev());
        }
        out
    }

    pub fn text(&self, root: usize, budget: &mut usize) -> Result<String, String> {
        let mut out = String::new();
        let mut todo = vec![(root, false)];
        while let Some((index, closing)) = todo.pop() {
            if self.cancel.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            let node = &self.nodes[index];
            if node.hidden {
                continue;
            }
            if closing {
                out.push('\n');
            } else if let Some(text) = &node.text {
                out.push_str(text);
            } else if node.named("br") {
                out.push('\n');
            } else {
                let is_block = block(node.name);
                if is_block && !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                if is_block {
                    todo.push((index, true));
                }
                todo.extend(node.children.iter().rev().map(|i| (*i, false)));
            }
            if out.len() > MAX_BYTES {
                return Err(INVALID.into());
            }
        }
        *budget = budget.checked_sub(out.len()).ok_or(INVALID)?;
        Ok(out)
    }
}

// Unknown entities remain literal and cannot become score keys
// silently: their semicolon fails the authoritative paragraph alphabet gate.
pub(super) fn entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let end = after.as_bytes().iter().take(17).position(|b| *b == b';');
        let replacement = end.and_then(|end| {
            let key = &after[..end];
            if let Some(number) = key.strip_prefix('#') {
                let (digits, radix) = number
                    .strip_prefix(['x', 'X'])
                    .map_or((number, 10), |hex| (hex, 16));
                if digits.is_empty()
                    || !digits.bytes().all(|b| {
                        if radix == 16 {
                            b.is_ascii_hexdigit()
                        } else {
                            b.is_ascii_digit()
                        }
                    })
                {
                    return None;
                }
                char::from_u32(u32::from_str_radix(digits, radix).ok()?)
            } else {
                super::entities::named(key)
            }
        });
        if let (Some(end), Some(c)) = (end, replacement) {
            out.push(c);
            rest = &after[end + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}
