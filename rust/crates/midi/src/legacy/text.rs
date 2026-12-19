//! Historical SongDocumentCodec.Load line format and PlaybackTimeline.Create
//! for notation-only songs. Keep the original file in the caller. The aliases,
//! replacements and chord unisons here affect the playback projection only.
use super::{Attack, Parsed};
use std::collections::{BTreeMap, BTreeSet};

const MAX_DELAY: u32 = 3_600_000;
const MAX_NOTATION: usize = 2_000_000;

// ReadLine consumes CRLF, LF or CR. Do not trim characters or notation:
// even a space can be a user-defined delay.
struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    fn line(&mut self) -> Result<&'a str, String> {
        if self.0.is_empty() {
            return Err("Неожиданный конец файла песни".into());
        }
        let Some(i) = self.0.find(['\r', '\n']) else {
            return Ok(std::mem::take(&mut self.0));
        };
        let (line, rest) = self.0.split_at(i);
        self.0 = rest.strip_prefix("\r\n").unwrap_or(&rest[1..]);
        Ok(line)
    }

    fn expect(&mut self, section: &str) -> Result<(), String> {
        if self.line()? != section {
            return Err(format!("Ожидался раздел {section}"));
        }
        Ok(())
    }

    fn number(&mut self, max: u32) -> Result<u32, String> {
        self.line()?
            .trim_matches([' ', '\t', '\x0b', '\x0c'])
            .parse::<i32>()
            .ok()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n <= max)
            .ok_or_else(|| format!("Ожидалось целое число от 0 до {max}"))
    }

    fn character(&mut self) -> Result<char, String> {
        let mut chars = self.line()?.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if c.len_utf16() == 1 => Ok(c),
            _ => Err("Ожидался один символ UTF-16".into()),
        }
    }
}

struct Document<'a> {
    version: &'static str,
    notation: &'a str,
    normal: u32,
    fast: u32,
    delays: Vec<(char, u32)>,
    mappings: Vec<(char, char)>,
}

pub(super) fn parse(text: &str) -> Result<Parsed, String> {
    let d = read(text)?;
    compile(
        d.version,
        d.notation,
        d.normal,
        d.fast,
        25,
        &d.delays,
        &d.mappings,
    )
}

pub(super) fn editable(text: &str) -> Result<super::timing::EditableText, String> {
    let d = read(text)?;
    let parsed = compile(
        d.version,
        d.notation,
        d.normal,
        d.fast,
        25,
        &d.delays,
        &d.mappings,
    )?;
    if parsed.notes.is_empty() {
        return Err("Партия должна содержать от 1 до 250 000 нот".into());
    }
    super::tick(parsed.duration_ms)?;
    Ok(super::timing::EditableText {
        text: d.notation.to_owned(),
        rules: super::timing::Rules::from_legacy(d.normal, d.fast, 25, &d.delays, &d.mappings)?,
    })
}

fn read(text: &str) -> Result<Document<'_>, String> {
    let mut input = Reader(text);
    let version = match input.line()? {
        "Version: 2.1" => "2.1",
        "Version: 2.2a" => "2.2a",
        "Version: 2.2b" => "2.2b",
        "Version: 2.2c" => "2.2c",
        "Version: 3.0" => "3.0",
        _ => return Err("Неизвестная версия текстового документа".into()),
    };
    input.expect("DELAYS")?;
    let mut delays = Vec::new();
    for _ in 0..input.number(65_536)? {
        delays.push((input.character()?, input.number(MAX_DELAY)?));
    }
    input.expect("CUSTOM NOTES")?;
    let mut mappings = Vec::new();
    for _ in 0..input.number(512)? {
        // The historical writers put the replacement before its source.
        let target = input.character()?;
        mappings.push((input.character()?, target));
    }
    input.expect("SPEEDS")?;
    let normal = input.number(MAX_DELAY)?;
    let fast = input.number(MAX_DELAY)?;
    input.expect("NOTES")?;
    // The old count is advisory. Load checks its range, then reads to EOF.
    input.number(500_000)?;
    Ok(Document {
        version,
        notation: input.0,
        normal,
        fast,
        delays,
        mappings,
    })
}

pub(crate) fn normalize(c: char) -> char {
    match c {
        '@' => '"',
        '$' => '¤',
        '^' => '&',
        '*' => '(',
        _ => c,
    }
}

/// 3.18.7 accepts shifted natural semitones as well as black keys. Distinct
/// legacy characters may yield the same pitch, including m, M and N at C7.
pub(crate) fn pitch(c: char) -> Option<u8> {
    const WHITE: &[u8] = b"1234567890qwertyuiopasdfghjklzxcvbnm";
    const SCALE: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
    // Legacy CreateNote uppercases the physical key with ToUpperInvariant.
    // Long s also selects S, while retaining its own character identity.
    let c = if c == 'ſ' { 's' } else { normalize(c) };
    let (i, high) = if c.is_ascii_alphanumeric() {
        let key = c.to_ascii_lowercase() as u8;
        (
            WHITE.iter().position(|&k| k == key)?,
            c.is_ascii_uppercase(),
        )
    } else {
        ("!\"#¤%&/()=".chars().position(|k| k == c)?, true)
    };
    Some((36 + 12 * (i / 7) as u8 + SCALE[i % 7] + u8::from(high)).min(96))
}

struct Rules {
    delays: BTreeMap<char, u32>,
    mappings: BTreeMap<char, char>,
}

fn rules(delays: &[(char, u32)], mappings: &[(char, char)]) -> Result<Rules, String> {
    if delays.len() > 65_536 || mappings.len() > 512 {
        return Err("Слишком много задержек или замен".into());
    }
    let mut pauses = BTreeMap::new();
    for &(c, ms) in delays {
        if c.len_utf16() != 1
            || matches!(c, '[' | ']' | '{' | '}' | '\0' | '\r' | '\n' | '\t')
            || ms > MAX_DELAY
        {
            return Err(format!("Некорректная задержка {c:?}"));
        }
        if pauses.insert(c, ms).is_some() {
            return Err(format!("Повторная задержка {c:?}"));
        }
    }
    let mut keys = BTreeMap::new();
    for &(from, to) in mappings {
        if pitch(from).is_none() || pitch(to).is_none() {
            return Err(format!("Некорректная замена {from:?} → {to:?}"));
        }
        if keys.insert(normalize(from), normalize(to)).is_some() {
            return Err(format!("Повторная замена ноты {from:?}"));
        }
    }
    Ok(Rules {
        delays: pauses,
        mappings: keys,
    })
}

pub(super) fn validate(delays: &[(char, u32)], mappings: &[(char, char)]) -> Result<(), String> {
    rules(delays, mappings).map(|_| ())
}

pub(super) struct CompileError {
    position: Option<usize>,
    message: String,
}
impl CompileError {
    fn at(position: usize, message: String) -> Self {
        Self {
            position: Some(position),
            message,
        }
    }
    pub(super) fn issue(self, text: &str) -> crate::notation::Issue {
        let (start, end) = self
            .position
            .and_then(|p| text.char_indices().nth(p.saturating_sub(1)))
            .map_or((0, 0), |(i, c)| (i, i + c.len_utf8()));
        crate::notation::Issue {
            start,
            end,
            message: self.message,
        }
    }
}
impl From<String> for CompileError {
    fn from(message: String) -> Self {
        Self {
            position: None,
            message,
        }
    }
}
impl From<&str> for CompileError {
    fn from(message: &str) -> Self {
        Self::from(message.to_owned())
    }
}

pub(super) fn compile(
    version: &'static str,
    notation: &str,
    normal: u32,
    fast: u32,
    hold: u32,
    delays: &[(char, u32)],
    mappings: &[(char, char)],
) -> Result<Parsed, String> {
    compile_diagnostic(version, notation, normal, fast, hold, delays, mappings)
        .map_err(|e| e.message)
}

pub(super) fn compile_diagnostic(
    version: &'static str,
    notation: &str,
    normal: u32,
    fast: u32,
    hold: u32,
    delays: &[(char, u32)],
    mappings: &[(char, char)],
) -> Result<Parsed, CompileError> {
    if !(1..=MAX_DELAY).contains(&normal)
        || !(1..=MAX_DELAY).contains(&fast)
        || !(1..=10_000).contains(&hold)
    {
        return Err("Некорректная скорость или длительность нажатия".into());
    }
    if notation.encode_utf16().take(MAX_NOTATION + 1).count() > MAX_NOTATION {
        return Err("Текст нот превышает 2 млн символов UTF-16".into());
    }
    let rules = rules(delays, mappings)?;
    let mut notes = Vec::new();
    let mut chord = None;
    let mut seen = BTreeSet::new();
    let mut quick = None;
    // Even MAX_NOTATION times MAX_DELAY is exactly representable in f64.
    let mut due = 0.0;
    for (i, c) in notation.chars().enumerate() {
        let pos = i + 1;
        let step = f64::from(if quick.is_some() { fast } else { normal });
        match c {
            '[' if chord.is_some() => {
                return Err(CompileError::at(
                    pos,
                    format!("Вложенный аккорд в позиции {pos}"),
                ));
            }
            '[' => {
                chord = Some(pos);
                seen.clear();
            }
            ']' => {
                let open = chord
                    .take()
                    .ok_or_else(|| CompileError::at(pos, format!("Лишняя ] в позиции {pos}")))?;
                if seen.is_empty() {
                    return Err(CompileError::at(
                        open,
                        format!("Пустой аккорд в позиции {open}"),
                    ));
                }
                due += step;
            }
            '{' | '}' if chord.is_some() => {
                return Err(CompileError::at(
                    pos,
                    format!("Смена скорости внутри аккорда в позиции {pos}"),
                ));
            }
            '{' if quick.is_some() => {
                return Err(CompileError::at(
                    pos,
                    format!("Вложенный быстрый участок в позиции {pos}"),
                ));
            }
            '{' => quick = Some(pos),
            '}' if quick.is_none() => {
                return Err(CompileError::at(pos, format!("Лишняя }} в позиции {pos}")));
            }
            '}' => quick = None,
            _ => {
                // Lookup is raw and precedes whitespace skipping and key aliases.
                if let Some(&delay) = rules.delays.get(&c) {
                    if chord.is_some() {
                        return Err(CompileError::at(
                            pos,
                            format!("Задержка внутри аккорда в позиции {pos}"),
                        ));
                    }
                    due += f64::from(delay);
                    continue;
                }
                if c.is_whitespace() {
                    continue;
                }
                let key = normalize(c);
                let character = rules.mappings.get(&key).copied().unwrap_or(key);
                let pitch = pitch(character).ok_or_else(|| {
                    CompileError::at(pos, format!("Неизвестный символ {c:?} в позиции {pos}"))
                })?;
                if chord.is_some() && !seen.insert(character) {
                    continue;
                }
                if notes.len() >= crate::MAX_NOTES {
                    return Err("Слишком много нот в текстовой песне".into());
                }
                notes.push(Attack {
                    start_ms: due,
                    duration_ms: f64::from(hold),
                    pitch,
                    velocity: 100,
                    character,
                });
                if chord.is_none() {
                    due += step;
                }
            }
        }
    }
    if let Some(pos) = chord {
        return Err(CompileError::at(
            pos,
            format!("Не закрыт аккорд в позиции {pos}"),
        ));
    }
    if let Some(pos) = quick {
        return Err(CompileError::at(
            pos,
            format!("Не закрыт быстрый участок в позиции {pos}"),
        ));
    }
    if let Some(last) = notes.last() {
        due = due.max(last.start_ms + last.duration_ms);
    }
    Ok(Parsed {
        version,
        notation_only: true,
        notes,
        duration_ms: due,
        events: Vec::new(),
        profile: None,
        workspace: None,
        sustain: None,
        sustain_invalid: false,
        sustain_removed: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str =
        "Version: 2.2c\nDELAYS\n1\n;\n43\nCUSTOM NOTES\n0\nSPEEDS\n120\n40\nNOTES\n8\nq{[w e];r}t;";

    #[test]
    fn historical_headers_and_line_endings() {
        for version in ["2.1", "2.2a", "2.2b", "2.2c", "3.0"] {
            for line_end in ["\n", "\r\n", "\r"] {
                let raw = SHEET.replace("2.2c", version).replace('\n', line_end);
                let parsed = parse(&raw).unwrap();
                assert_eq!(parsed.version, version);
                assert!(parsed.events.is_empty());
                assert_eq!(parsed.duration_ms, 406.0);
                let starts: Vec<_> = parsed
                    .notes
                    .iter()
                    .map(|a| (a.character, a.start_ms))
                    .collect();
                assert_eq!(
                    starts,
                    [
                        ('q', 0.),
                        ('w', 120.),
                        ('e', 120.),
                        ('r', 203.),
                        ('t', 243.)
                    ]
                );
                assert!(
                    parsed
                        .notes
                        .iter()
                        .all(|a| a.duration_ms == 25. && a.velocity == 100)
                );
            }
        }
    }

    #[test]
    fn advisory_count_and_multiline_notation() {
        let raw = SHEET.replace("8\nq", "0\nq\n");
        assert_eq!(parse(&raw), parse(SHEET));
        assert!(parse(&SHEET.replace("8\nq", "500001\nq")).is_err());
    }

    #[test]
    fn historical_replacement_order_single_lookup_and_chord_deduplication() {
        let raw = "Version: 3.0\nDELAYS\n0\nCUSTOM NOTES\n3\nw\nq\ne\nw\nw\nr\nSPEEDS\n120\n60\nNOTES\n3\n[qrwe]qw";
        let parsed = parse(raw).unwrap();
        let played: Vec<_> = parsed
            .notes
            .iter()
            .map(|a| (a.character, a.pitch, a.start_ms))
            .collect();
        assert_eq!(
            played,
            [
                ('w', 55, 0.),
                ('e', 57, 0.),
                ('w', 55, 120.),
                ('e', 57, 240.)
            ]
        );
        assert_eq!(parsed.duration_ms, 360.);
    }

    #[test]
    fn shifted_numbers_aliases_and_distinct_keys_at_the_same_pitch() {
        let parsed = compile("3.0", "[@\"$¤^&*(#4/8mMN]", 10, 5, 25, &[], &[]).unwrap();
        let keys: String = parsed.notes.iter().map(|a| a.character).collect();
        let midi: Vec<_> = parsed.notes.iter().map(|a| a.pitch).collect();
        assert_eq!(keys, "\"¤&(#4/8mMN");
        assert_eq!(midi, [39, 42, 46, 49, 41, 41, 48, 48, 96, 96, 96]);
        assert_eq!(parsed.duration_ms, 25.);
        assert_eq!(pitch('0'), Some(52));
        assert_eq!(pitch('='), Some(53));
        assert_eq!(pitch('1'), Some(36));
    }

    #[test]
    fn raw_delay_precedes_alias_and_whitespace_with_full_last_hold() {
        let parsed = compile(
            "3.1",
            " @\"\t{q}",
            10,
            2,
            40,
            &[(' ', 45), ('@', 25)],
            &[('@', 'A')],
        )
        .unwrap();
        assert_eq!(parsed.notes[0].character, 'A');
        assert_eq!(parsed.notes[0].start_ms, 70.);
        assert_eq!(parsed.notes[1].start_ms, 80.);
        assert_eq!(parsed.duration_ms, 120.);
    }

    #[test]
    fn distinct_legacy_characters_can_share_a_physical_key() {
        let parsed = compile("3.0", "[ſsS]", 10, 2, 25, &[], &[('s', 'w')]).unwrap();
        let notes: Vec<_> = parsed
            .notes
            .iter()
            .map(|a| (a.character, a.pitch))
            .collect();
        assert_eq!(notes, [('ſ', 72), ('w', 55), ('S', 73)]);
        assert!(pitch('ß').is_none());
    }

    #[test]
    fn reject_broken_structure_including_delays_inside_chords() {
        for body in [
            "[q", "q]", "[ ]", "[a[b]]", "{{q}}", "{q", "}q", "[{q}]", "[q;]", "q?", "🦀",
        ] {
            assert!(
                compile("3.0", body, 20, 5, 25, &[(';', 1)], &[]).is_err(),
                "{body}"
            );
        }
    }

    #[test]
    fn reject_corrupt_sections_and_ambiguous_rules() {
        for (from, to) in [
            ("\n1\n;", "\n65537\n;"),
            ("\n;\n", "\n;;\n"),
            ("\n;\n", "\n🦀\n"),
            ("\n43\n", "\n3600001\n"),
            ("\n43\n", "\n-1\n"),
            ("\n120\n", "\n0\n"),
            ("\n40\n", "\n0\n"),
            ("CUSTOM NOTES\n0", "CUSTOM NOTES\n513"),
            ("NOTES\n8", "NOTE\n8"),
        ] {
            assert!(parse(&SHEET.replace(from, to)).is_err(), "{to}");
        }
        assert!(parse("Version: 3.0\nDELAYS\n2\n;").is_err());
        for c in "[]{}\0\r\n\t".chars() {
            assert!(validate(&[(c, 0)], &[]).is_err());
        }
        assert!(validate(&[(';', 1), (';', 1)], &[]).is_err());
        assert!(validate(&[], &[('@', 'q'), ('"', 'w')]).is_err());
        assert!(validate(&[], &[('q', '?')]).is_err());
    }

    #[test]
    fn bounded_expansion_before_publishing_a_song() {
        let too_many = "q".repeat(crate::MAX_NOTES + 1);
        assert!(compile("3.0", &too_many, 1, 1, 1, &[], &[]).is_err());
        let too_long = " ".repeat(MAX_NOTATION + 1);
        assert!(compile("3.0", &too_long, 1, 1, 1, &[], &[]).is_err());
    }
}
