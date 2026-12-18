use super::{CHALLENGE, MAX_BYTES, html::Document};
use std::sync::atomic::AtomicBool;

pub(super) struct Page {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub difficulty: Option<String>,
    pub recommended_time_ms: Option<u32>,
    pub sheet_tempo: Option<u32>,
    pub raw_notation: String,
}

fn key(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!@#$%^&*()".contains(c)
}
fn keys(value: &str) -> usize {
    value.chars().filter(|c| key(*c)).count()
}
fn alphabet(c: char) -> bool {
    c.is_whitespace() || matches!(c, '[' | ']' | '|') || key(c)
}

const PROSE: &[&str] = &[
    "this",
    "that",
    "these",
    "those",
    "the",
    "and",
    "for",
    "from",
    "with",
    "which",
    "your",
    "you",
    "play",
    "song",
    "music",
    "sheet",
    "click",
    "rate",
    "share",
    "comments",
    "recommended",
    "time",
    "level",
    "difficulty",
    "artist",
    "about",
    "other",
    "learn",
    "video",
    "download",
    "save",
    "keyboard",
    "author",
    "please",
    "enter",
    "search",
    "requires",
    "practice",
    "mobile",
    "tablet",
    "easy",
    "intermediate",
];

fn words(line: &str) -> Vec<&str> {
    // The legacy regular expression uses word boundaries: digits/underscore
    // adjoining a letter run prevent it from becoming an English prose word.
    line.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| s.len() >= 3 && s.bytes().all(|b| b.is_ascii_alphabetic()))
        .collect()
}
fn looks_like_notation(line: &str) -> bool {
    let header = line
        .trim()
        .trim_end_matches(':')
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    if [
        "intro",
        "verse",
        "chorus",
        "bridge",
        "outro",
        "title",
        "artist",
        "difficulty",
        "comments",
        "music sheet",
        "recommended time",
    ]
    .iter()
    .any(|p| header.eq_ignore_ascii_case(p))
    {
        return false;
    }
    if !line.chars().all(alphabet) || keys(line) == 0 {
        return false;
    }
    let words = words(line);
    if words
        .iter()
        .filter(|w| PROSE.iter().any(|p| w.eq_ignore_ascii_case(p)))
        .count()
        >= 2
    {
        return false;
    }
    if !line
        .chars()
        .any(|c| c.is_ascii_digit() || matches!(c, '[' | '|'))
    {
        let title_words = words
            .iter()
            .filter(|word| {
                word.as_bytes()[0].is_ascii_uppercase()
                    && word.as_bytes()[1..].iter().all(u8::is_ascii_lowercase)
            })
            .count();
        if title_words >= 2 {
            return false;
        }
    }
    true
}

fn stop_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    ["rate this music sheet", "submit feedback", "comments"]
        .iter()
        .any(|prefix| {
            lower.strip_prefix(prefix).is_some_and(|tail| {
                if tail.is_empty() {
                    return true;
                }
                let tail = tail.trim();
                let tail = tail.strip_prefix('(').unwrap_or(tail);
                let tail = tail.strip_suffix(')').unwrap_or(tail);
                tail.bytes().all(|b| b.is_ascii_digit())
            })
        })
}

fn notation_block(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut current = String::new();
    let mut current_keys = 0;
    let mut best = String::new();
    let mut best_keys = 0;
    for line in normalized.lines().map(str::trim) {
        if stop_line(line) {
            break;
        }
        if line.is_empty() {
            if !current.is_empty() && !current.ends_with("\n\n") {
                current.push('\n');
            }
        } else if looks_like_notation(line) {
            current.push_str(line);
            current.push('\n');
            current_keys += keys(line);
        } else {
            if current_keys > best_keys {
                best = std::mem::take(&mut current);
                best_keys = current_keys;
            }
            current.clear();
            current_keys = 0;
        }
    }
    if current_keys > best_keys {
        best = current;
    }
    best.trim().to_owned()
}

fn notation(
    document: &Document<'_>,
    nodes: &[usize],
    page_text: &str,
    budget: &mut usize,
) -> Result<String, String> {
    if let Some(score) = nodes.iter().copied().find(|i| {
        document.nodes[*i].attr("id").as_deref() == Some("sheet-content")
            || document.nodes[*i].has_class("sheet__content")
    }) {
        let mut paragraphs = Vec::new();
        for index in document.descendants(score) {
            let node = &document.nodes[index];
            if node.named("p") && node.has_class("wp-block-paragraph") {
                let text = document.text(index, budget)?;
                let text = text.trim();
                if !text.is_empty() {
                    paragraphs.push(text.to_owned());
                }
            }
        }
        if !paragraphs.is_empty() {
            let notation = paragraphs.join("\n");
            if !notation.chars().all(alphabet) {
                return Err("В блоке нот Virtual Piano есть неподдерживаемый текст. Проверьте страницу и используйте только ноты.".into());
            }
            return Ok(notation);
        }
        // An existing main score is authoritative even if empty or invalid.
        // Never replace it with a longer recommendation further down the page.
        return Ok(notation_block(&document.text(score, budget)?));
    }
    let mut best = String::new();
    let mut best_keys = 0;
    for index in nodes
        .iter()
        .copied()
        .filter(|i| document.nodes[*i].explicit_notation())
    {
        let candidate = notation_block(&document.text(index, budget)?);
        let count = keys(&candidate);
        if count > best_keys {
            best = candidate;
            best_keys = count;
        }
    }
    if !best.is_empty() {
        Ok(best)
    } else {
        // Metadata already extracted the complete visible page text. Reuse
        // that bounded value instead of walking and allocating it again.
        Ok(notation_block(page_text))
    }
}

fn duration(text: &str, max_minutes_digits: usize, positive: bool, entire: bool) -> Option<u32> {
    let text = text.trim();
    let colon = text.find(':')?;
    if colon == 0
        || colon > max_minutes_digits
        || !text.as_bytes()[..colon].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let seconds = text.get(colon + 1..colon + 3)?;
    if !seconds.bytes().all(|b| b.is_ascii_digit()) || entire && text.len() != colon + 3 {
        return None;
    }
    let minutes: u32 = text[..colon].parse().ok()?;
    let seconds: u32 = seconds.parse().ok()?;
    let milliseconds = (minutes * 60 + seconds) * 1000;
    (seconds < 60 && (!positive || milliseconds > 0)).then_some(milliseconds)
}

fn compact(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn difficulty(plain: &str) -> Option<String> {
    let plain = compact(plain).to_ascii_lowercase();
    let mut matches = Vec::new();
    for article in ["this is a ", "this is an "] {
        for (at, rest) in plain
            .match_indices(article)
            .map(|(at, _)| (at, &plain[at + article.len()..]))
        {
            for (name, label) in [
                ("super easy", "Super Easy"),
                ("easy", "Easy"),
                ("intermediate", "Intermediate"),
                ("expert", "Expert"),
            ] {
                if rest
                    .strip_prefix(name)
                    .is_some_and(|s| s.starts_with(" song"))
                {
                    matches.push((at, label));
                }
            }
        }
    }
    matches
        .into_iter()
        .min_by_key(|(at, _)| *at)
        .map(|(_, label)| label.to_owned())
}

pub(super) fn read(raw: &str, canonical_url: &str, cancel: &AtomicBool) -> Result<Page, String> {
    if raw.to_ascii_lowercase().contains("cf-chl-widget") {
        return Err(CHALLENGE.into());
    }
    let document = Document::parse(raw, cancel)?;
    let nodes = document.descendants(0);
    let mut budget = MAX_BYTES * 4;
    for title in nodes
        .iter()
        .copied()
        .filter(|i| document.nodes[*i].named("title"))
    {
        let text = compact(&document.text(title, &mut budget)?).to_ascii_lowercase();
        if [
            "just a moment",
            "attention required",
            "checking your browser",
            "verify you are human",
            "access denied",
        ]
        .iter()
        .any(|start| {
            text.strip_prefix(start).is_some_and(|tail| {
                !tail
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
        }) {
            return Err(CHALLENGE.into());
        }
    }
    let title = nodes
        .iter()
        .copied()
        .find(|i| document.nodes[*i].named("h1"))
        .map(|index| document.text(index, &mut budget))
        .transpose()?
        .map(|value| compact(&value))
        .filter(|v| !v.is_empty())
        .or_else(|| {
            canonical_url
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .map(|slug| slug.replace('-', " "))
        });
    let artist = nodes
        .iter()
        .copied()
        .find(|i| {
            document.nodes[*i].named("a")
                && document.nodes[*i]
                    .attr("href")
                    .is_some_and(|href| href.contains("/artists/"))
        })
        .map(|index| document.text(index, &mut budget))
        .transpose()?
        .map(|value| compact(&value))
        .filter(|v| !v.is_empty());
    let plain = document.text(0, &mut budget)?;
    let difficulty = difficulty(&plain);
    let by_id = |id: &str, budget: &mut usize| -> Result<Option<String>, String> {
        nodes
            .iter()
            .copied()
            .find(|i| {
                document.nodes[*i]
                    .attr("id")
                    .is_some_and(|value| value.eq_ignore_ascii_case(id))
            })
            .map(|index| document.text(index, budget))
            .transpose()
    };
    let recommended_time_ms = by_id("target-length", &mut budget)?
        .and_then(|text| duration(&text, 3, true, true))
        .or_else(|| {
            let plain = compact(&plain).to_ascii_lowercase();
            let (_, time) = plain.split_once("recommended time to play this music sheet is ")?;
            duration(time, 2, false, false)
        });
    let sheet_tempo = by_id("tempo", &mut budget)?
        .and_then(|text| text.trim().parse::<u32>().ok())
        .filter(|value| (1..2000).contains(value));
    let raw_notation = notation(&document, &nodes, &plain, &mut budget)?;
    if raw_notation.trim().is_empty() || keys(&raw_notation) == 0 {
        return Err("Не удалось найти текст нот на этой странице Virtual Piano. Возможно, разметка изменилась или это не страница с нотами.".into());
    }
    Ok(Page {
        title,
        artist,
        difficulty,
        recommended_time_ms,
        sheet_tempo,
        raw_notation,
    })
}
