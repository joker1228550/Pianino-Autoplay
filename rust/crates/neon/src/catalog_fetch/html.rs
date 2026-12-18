//! Bounded structural scanner for the pinned catalog card grammar.
//! This is a reader, never a browser: scripts, styles and templates are skipped.
use crate::catalog::Failure;

const MAX_NODES: usize = 32_768;
const MAX_DEPTH: usize = 128;
const MAX_ATTRIBUTES: usize = 128;

pub(crate) struct Node<'a> {
    pub name: &'a str,
    pub attributes: Vec<(&'a str, &'a str)>,
    pub start: usize,
    pub body: usize,
    pub end: usize,
    active: bool,
    pub in_pager: bool,
    classes: String,
}

impl Node<'_> {
    pub fn attr(&self, name: &str) -> Option<String> {
        self.attributes
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| entities(value))
    }
    pub fn has_class(&self, class: &str) -> bool {
        self.classes
            .split_ascii_whitespace()
            .any(|value| value.eq_ignore_ascii_case(class))
    }
    fn inactive(&self) -> bool {
        self.attr("hidden").is_some()
            || self.attr("disabled").is_some()
            || ["aria-hidden", "aria-disabled"].iter().any(|key| {
                self.attr(key)
                    .is_some_and(|s| s.eq_ignore_ascii_case("true"))
            })
            || ["disabled", "is-disabled", "page-disabled"]
                .iter()
                .any(|value| self.has_class(value))
            || self.attr("style").is_some_and(|style| {
                let style: String = style
                    .chars()
                    .filter(|c| !c.is_ascii_whitespace())
                    .flat_map(char::to_lowercase)
                    .collect();
                style.split(';').any(|rule| {
                    let rule = rule.strip_suffix("!important").unwrap_or(rule);
                    matches!(rule, "display:none" | "visibility:hidden")
                })
            })
    }
}

pub(crate) struct Document<'a> {
    pub raw: &'a str,
    pub nodes: Vec<Node<'a>>,
}

struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    close: bool,
    single: bool,
    len: usize,
}

fn tag(input: &str) -> Result<Tag<'_>, Failure> {
    let bytes = input.as_bytes();
    let close = bytes.get(1) == Some(&b'/');
    let name_start = 1 + usize::from(close);
    let mut at = name_start;
    while bytes
        .get(at)
        .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b':'))
    {
        at += 1;
    }
    if at == name_start {
        return Err(Failure::ChangedMarkup);
    }
    let name = &input[name_start..at];
    let mut attrs = Vec::new();
    loop {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        if bytes.get(at) == Some(&b'>') {
            return Ok(Tag {
                name,
                attrs,
                close,
                single: false,
                len: at + 1,
            });
        }
        if input.get(at..at + 2) == Some("/>") {
            return Ok(Tag {
                name,
                attrs,
                close,
                single: true,
                len: at + 2,
            });
        }
        if close || attrs.len() == MAX_ATTRIBUTES {
            return Err(Failure::ChangedMarkup);
        }
        let start = at;
        while bytes.get(at).is_some_and(|c| {
            !c.is_ascii_whitespace() && !matches!(c, b'=' | b'<' | b'>' | b'/' | b'\'' | b'"')
        }) {
            at += 1;
        }
        if start == at || at >= bytes.len() {
            return Err(Failure::ChangedMarkup);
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
            if let Some(quote @ (b'\'' | b'"')) = bytes.get(at) {
                at += 1;
                let start = at;
                while bytes.get(at).is_some_and(|c| c != quote) {
                    at += 1;
                }
                if at == bytes.len() {
                    return Err(Failure::ChangedMarkup);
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
        attrs.push((key, value));
    }
}

fn raw_end(input: &str, name: &str) -> Result<usize, Failure> {
    let mut offset = 0;
    while let Some(at) = input[offset..].find("</") {
        offset += at;
        if input
            .get(offset + 2..offset + 2 + name.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
            && input
                .as_bytes()
                .get(offset + 2 + name.len())
                .is_some_and(|c| c.is_ascii_whitespace() || *c == b'>')
        {
            let close = tag(&input[offset..])?;
            return Ok(offset + close.len);
        }
        offset += 2;
    }
    Err(Failure::ChangedMarkup)
}

impl<'a> Document<'a> {
    pub fn parse(raw: &'a str) -> Result<Self, Failure> {
        let mut nodes: Vec<Node<'a>> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut at = 0;
        while let Some(next) = raw[at..].find('<') {
            at += next;
            let tail = &raw[at..];
            if tail.starts_with("<!--") {
                at += tail.find("-->").ok_or(Failure::ChangedMarkup)? + 3;
                continue;
            }
            if tail.starts_with("<!") || tail.starts_with("<?") {
                at += tail.find('>').ok_or(Failure::ChangedMarkup)? + 1;
                continue;
            }
            // A literal less-than sign is legal text, not an HTML element.
            if !tail
                .as_bytes()
                .get(1)
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'/')
            {
                at += 1;
                continue;
            }
            let t = tag(tail)?;
            if t.close {
                if let Some(index) = stack
                    .iter()
                    .rposition(|i| nodes[*i].name.eq_ignore_ascii_case(t.name))
                {
                    for i in stack.drain(index..) {
                        nodes[i].end = at;
                    }
                }
                at += t.len;
                continue;
            }
            if ["script", "style", "template", "noscript"]
                .iter()
                .any(|n| t.name.eq_ignore_ascii_case(n))
            {
                at += t.len;
                at += raw_end(&raw[at..], t.name)?;
                continue;
            }
            if nodes.len() == MAX_NODES || stack.len() == MAX_DEPTH {
                return Err(Failure::TooLarge);
            }
            let single = t.single
                || [
                    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta",
                    "param", "source", "track", "wbr",
                ]
                .iter()
                .any(|n| t.name.eq_ignore_ascii_case(n));
            let parent = stack.last().copied();
            let classes = t
                .attrs
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("class"))
                .map(|(_, value)| entities(value))
                .unwrap_or_default();
            let mut node = Node {
                name: t.name,
                attributes: t.attrs,
                start: at,
                body: at + t.len,
                end: if single { at + t.len } else { raw.len() },
                active: parent.is_none_or(|p| nodes[p].active),
                in_pager: parent.is_some_and(|p| nodes[p].in_pager),
                classes,
            };
            node.active &= !node.inactive();
            node.in_pager |= ["pagelinks", "pagination", "pager"]
                .iter()
                .any(|c| node.has_class(c));
            nodes.push(node);
            if !single {
                stack.push(nodes.len() - 1);
            }
            at += t.len;
        }
        Ok(Self { raw, nodes })
    }
    pub fn inside(&self, child: usize, parent: usize) -> bool {
        self.nodes[child].start >= self.nodes[parent].body
            && self.nodes[child].start < self.nodes[parent].end
    }
    /// Nodes are stored in source order. Stay within a card or title rather
    /// than rescanning unrelated navigation and every earlier/later card.
    pub fn descendants(&self, parent: usize) -> impl Iterator<Item = (usize, &Node<'a>)> {
        let end = self.nodes[parent].end;
        self.nodes
            .iter()
            .enumerate()
            .skip(parent + 1)
            .take_while(move |(_, node)| node.start < end)
    }
    pub fn active(&self, index: usize) -> bool {
        self.nodes[index].active
    }
    pub fn text(&self, index: usize) -> String {
        let node = &self.nodes[index];
        plain(&self.raw[node.body..node.end], 1024)
    }
}

pub(super) fn plain(raw: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut at = 0;
    while at < raw.len() && out.len() <= limit * 4 {
        let tail = &raw[at..];
        if let Some(next) = tail.find('<') {
            out.push_str(&tail[..next]);
            at += next;
            let tail = &raw[at..];
            if tail.starts_with("<!--") {
                let Some(end) = tail.find("-->") else {
                    break;
                };
                at += end + 3;
            } else if let Ok(t) = tag(tail) {
                at += t.len;
                if !t.close
                    && ["script", "style", "template", "noscript", "svg"]
                        .iter()
                        .any(|n| t.name.eq_ignore_ascii_case(n))
                {
                    match raw_end(&raw[at..], t.name) {
                        Ok(n) => at += n,
                        Err(_) => break,
                    }
                } else if t.name.eq_ignore_ascii_case("br") {
                    out.push(' ');
                }
            } else {
                out.push('<');
                at += 1;
            }
        } else {
            out.push_str(tail);
            break;
        }
    }
    entities(&out)
        .chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .take(limit)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        // Search only the entity-sized prefix. Searching the entire suffix
        // for each bare ampersand would make an untrusted body quadratic.
        let end = after.as_bytes().iter().take(17).position(|b| *b == b';');
        let replacement = end.and_then(|end| match &after[..end] {
            "amp" | "AMP" => Some('&'),
            "lt" | "LT" => Some('<'),
            "gt" | "GT" => Some('>'),
            "quot" | "QUOT" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            key => {
                let n = key.strip_prefix('#')?;
                let (digits, radix) = n.strip_prefix(['x', 'X']).map_or((n, 10), |hex| (hex, 16));
                char::from_u32(u32::from_str_radix(digits, radix).ok()?)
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
