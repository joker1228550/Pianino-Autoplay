use super::{Error, Stats, check};
use std::sync::atomic::AtomicBool;

// The .NET Framework char.IsWhiteSpace / Regex \s table used by the pinned
// importer. Do not let a future Unicode table change input token boundaries.
fn whitespace(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | '\u{20}' | '\u{85}' | '\u{a0}' | '\u{1680}'
        | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}'
        | '\u{205f}' | '\u{3000}')
}

fn brackets(raw: &str, cancel: &AtomicBool) -> Result<(), Error> {
    let mut inside = false;
    for (i, c) in raw.chars().enumerate() {
        if i & 4095 == 0 {
            check(cancel)?;
        }
        match c {
            '[' if inside => return Err(Error::NestedBracket),
            '[' => inside = true,
            ']' if !inside => return Err(Error::UnopenedBracket),
            ']' => inside = false,
            '\r' | '\n' if inside => return Err(Error::MultilineBracket),
            _ => {}
        }
    }
    if inside {
        Err(Error::UnclosedBracket)
    } else {
        Ok(())
    }
}

fn clean(raw: &str, skip_space: bool, cancel: &AtomicBool) -> Result<(String, u32), Error> {
    let mut cleaned = String::with_capacity(raw.len());
    let mut skipped = 0;
    for (i, c) in raw.chars().enumerate() {
        if i & 4095 == 0 {
            check(cancel)?;
        }
        let mapped = match c {
            '!' => '!',
            '@' => '"',
            '#' => '#',
            '$' => '¤',
            '%' => '%',
            '^' => '&',
            '&' => '/',
            '*' => '(',
            '(' => ')',
            ')' => '=',
            c if c.is_ascii_alphanumeric() => c,
            c if skip_space && whitespace(c) => continue,
            c => {
                // C# iterates UTF-16 chars; a supplementary scalar is two
                // skipped characters even though Rust exposes one scalar.
                skipped += c.len_utf16() as u32;
                continue;
            }
        };
        cleaned.push(mapped);
    }
    Ok((cleaned, skipped))
}

fn horizontal(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    i
}

fn fast_or_single(cleaned: &str, out: &mut String, stats: &mut Stats) {
    let count = cleaned.chars().count() as u32;
    if count >= 2 {
        out.push('{');
        out.push_str(cleaned);
        out.push('}');
        stats.fast_groups += 1;
        stats.fast_events += count;
    } else {
        out.push_str(cleaned);
        stats.normal_events += count;
    }
}

pub(super) fn convert(raw: &str, cancel: &AtomicBool) -> Result<(String, Stats), Error> {
    brackets(raw, cancel)?;
    let normalized = raw
        .trim_matches(whitespace)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut out = String::with_capacity(raw.len());
    let mut stats = Stats::default();
    let mut previous_blank = false;
    let mut any_content = false;
    for raw_line in normalized.split('\n') {
        check(cancel)?;
        let line = raw_line.trim_matches([' ', '\t']);
        if line.is_empty() {
            if any_content && !previous_blank {
                out.push_str(",\n");
                stats.pauses += 1;
                stats.pause_weight += 3.0;
            }
            previous_blank = true;
            continue;
        }
        previous_blank = false;
        let bytes = line.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            check(cancel)?;
            // Regex pause alternative has priority over the ordinary space
            // alternative; surrounding spaces belong to the same pause.
            let pipe = horizontal(bytes, at);
            if pipe < bytes.len() && bytes[pipe] == b'|' {
                let mut end = pipe;
                let mut pipes = 0;
                loop {
                    pipes += 1;
                    end = horizontal(bytes, end + 1);
                    if end >= bytes.len() || bytes[end] != b'|' {
                        break;
                    }
                }
                let spaces = end - at - pipes;
                let (character, weight) = if pipes >= 2 || spaces >= 2 {
                    (',', 3.0)
                } else if spaces == 1 {
                    (':', 1.75)
                } else {
                    (';', 0.75)
                };
                out.push(character);
                stats.pauses += 1;
                stats.pause_weight += weight;
                any_content = true;
                at = end;
            } else if bytes[at] == b'[' {
                // Whole-input bracket validation already guarantees a closing
                // bracket on this line and forbids nested groups.
                let end = at + line[at..].find(']').ok_or(Error::UnclosedBracket)?;
                let inner = &line[at + 1..end];
                let quick = inner.chars().any(whitespace);
                let (cleaned, skipped) = clean(inner, true, cancel)?;
                stats.skipped += skipped;
                if !cleaned.is_empty() {
                    if quick {
                        fast_or_single(&cleaned, &mut out, &mut stats);
                    } else {
                        out.push('[');
                        out.push_str(&cleaned);
                        out.push(']');
                        stats.chords += 1;
                        stats.normal_events += 1;
                    }
                    any_content = true;
                }
                at = end + 1;
            } else {
                let c = line[at..].chars().next().unwrap();
                if whitespace(c) {
                    // Only space/tab match the source's plain-space token.
                    // Other whitespace is skipped by Regex.Matches; the
                    // resulting output is the same and no delay is emitted.
                    at += c.len_utf8();
                    continue;
                }
                let length = line[at..]
                    .char_indices()
                    .find(|(_, c)| whitespace(*c) || matches!(c, '[' | ']' | '|'))
                    .map_or(bytes.len() - at, |(offset, _)| offset);
                let end = at + length;
                let (cleaned, skipped) = clean(&line[at..end], false, cancel)?;
                stats.skipped += skipped;
                if !cleaned.is_empty() {
                    fast_or_single(&cleaned, &mut out, &mut stats);
                    any_content = true;
                }
                at = end;
            }
        }
        out.push('\n');
    }
    check(cancel)?;
    Ok((out, stats))
}
