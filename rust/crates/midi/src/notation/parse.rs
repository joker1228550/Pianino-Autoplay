use super::{Channels, DAY, Event, Issue, OVERLAP, TICK, TOO_LONG, event, issue, round_time};
use crate::{MAX_NOTES, legacy::text::pitch};

struct Cursor<'a> {
    text: &'a str,
    at: usize,
}

struct Key {
    pitch: u8,
    start: usize,
    end: usize,
}

impl Cursor<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }
    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.rest().starts_with(c) {
            self.at += c.len_utf8();
            true
        } else {
            false
        }
    }
    fn skip(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() || c == '|' {
                self.at += c.len_utf8();
            } else if c == ';' {
                self.at += self.rest().find(['\r', '\n']).unwrap_or(self.rest().len());
            } else {
                break;
            }
        }
    }
    fn here(&self, message: &str) -> Issue {
        issue(
            self.text,
            self.at,
            self.at + self.peek().map_or(0, char::len_utf8),
            message,
        )
    }
    fn key(&mut self) -> Result<Key, Issue> {
        let start = self.at;
        let mut shift = 0i16;
        if let Some(prefix @ ('+' | '~')) = self.peek() {
            while self.eat(prefix) {
                shift += if prefix == '+' { 12 } else { -12 };
                if shift.unsigned_abs() > 36 {
                    return Err(issue(
                        self.text,
                        start,
                        self.at,
                        "Допустим сдвиг не более чем на три октавы.",
                    ));
                }
            }
        }
        let Some(base) = self.peek().and_then(pitch) else {
            if self.at != start {
                return Err(issue(
                    self.text,
                    start,
                    self.at,
                    "После знака октавы поставьте клавишу.",
                ));
            }
            return Err(
                self.here("Неизвестная клавиша. Проверьте раскладку или начните комментарий с ;")
            );
        };
        self.at += self.peek().unwrap().len_utf8();
        let value = i16::from(base) + shift;
        if !(0..=127).contains(&value) {
            return Err(issue(
                self.text,
                start,
                self.at,
                "Нота выходит за диапазон MIDI. Уменьшите сдвиг октавы.",
            ));
        }
        Ok(Key {
            pitch: value as u8,
            start,
            end: self.at,
        })
    }
    fn group(&mut self, keys: &mut Vec<Key>, remaining: usize) -> Result<(), Issue> {
        keys.clear();
        if self.eat('-') {
            return Ok(());
        }
        let start = self.at;
        let chord = self.eat('[');
        loop {
            if chord {
                self.skip();
                match self.peek() {
                    Some(']') => {
                        self.at += 1;
                        if keys.is_empty() {
                            return Err(issue(
                                self.text,
                                start,
                                self.at,
                                "Пустой аккорд. Впишите клавиши между скобками.",
                            ));
                        }
                        return Ok(());
                    }
                    None => {
                        return Err(issue(
                            self.text,
                            start,
                            start + 1,
                            "Не закрыт аккорд. Добавьте ].",
                        ));
                    }
                    Some('[') => {
                        return Err(
                            self.here("Вложенный аккорд. Сначала закройте предыдущий знаком ].")
                        );
                    }
                    Some('{' | '}' | '-' | '<') => {
                        return Err(self.here(
                            "В аккорде допустимы только клавиши. Поставьте паузу или смену темпа после ].",
                        ));
                    }
                    _ => (),
                }
            }
            if keys.len() >= remaining {
                return Err(self.here("Больше 250 000 нот. Разделите партию."));
            }
            keys.push(self.key()?);
            if !chord {
                return Ok(());
            }
        }
    }
    fn number(
        &mut self,
        message: &str,
        read: impl FnOnce(&str) -> Option<u64>,
    ) -> Result<u64, Issue> {
        let start = self.at;
        self.at += self
            .rest()
            .find([',', ';', '>', '<', '\r', '\n'])
            .unwrap_or(self.rest().len());
        if self.at == start {
            return Err(self.here(message));
        }
        read(&self.text[start..self.at]).ok_or_else(|| issue(self.text, start, self.at, message))
    }
    fn milliseconds(&mut self) -> Result<u64, Issue> {
        self.number(
            "Укажите от 0.02 до 86400000 мс, не более трёх знаков после точки.",
            |raw| {
                let (whole, fraction) = match raw.split_once('.') {
                    Some((a, b)) if !b.is_empty() && b.len() <= 3 => (a, b),
                    Some(_) => return None,
                    None => (raw, ""),
                };
                let mut us = integer(whole)?.checked_mul(1000)?;
                let mut scale = 100;
                for digit in fraction.bytes() {
                    if !digit.is_ascii_digit() {
                        return None;
                    }
                    us = us.checked_add(scale * u64::from(digit - b'0'))?;
                    scale /= 10;
                }
                (TICK..=DAY).contains(&us).then_some(us)
            },
        )
    }
    fn close(&mut self, open: usize) -> Result<(), Issue> {
        if self.eat('>') {
            Ok(())
        } else {
            Err(issue(
                self.text,
                open,
                open + 1,
                "Закройте параметры знаком >.",
            ))
        }
    }
    fn tempo(&mut self) -> Result<u64, Issue> {
        let start = self.at;
        if !self.rest().starts_with("<bpm=") {
            return Err(
                self.here("Темп задаётся как <bpm=120>. Интервалы укажите сразу после ноты.")
            );
        }
        self.at += 5;
        let value = self.number(
            "Укажите целый темп от 1 до 1000 BPM.",
            |s| integer(s).filter(|n| (1..=1000).contains(n)),
        )?;
        self.close(start)?;
        Ok(value)
    }
    fn suffix(&mut self, voices: &mut Vec<(u64, u8)>, keys: usize) -> Result<Option<u64>, Issue> {
        voices.clear();
        let open = self.at;
        if self.rest().starts_with("<bpm") || !self.eat('<') {
            return Ok(None);
        }
        let step = self.milliseconds()?;
        if self.eat(',') {
            loop {
                if voices.len() >= keys {
                    return Err(self.here("Лишняя длительность. Проверьте число клавиш в группе."));
                }
                let hold = self.milliseconds()?;
                let velocity = if self.eat(',') {
                    self.number(
                        "Сила нажатия задаётся целым числом от 1 до 127.",
                        |s| integer(s).filter(|n| (1..=127).contains(n)),
                    )? as u8
                } else {
                    100
                };
                voices.push((hold, velocity));
                if !self.eat(';') {
                    break;
                }
            }
            if voices.len() > 1 && voices.len() != keys {
                return Err(issue(
                    self.text,
                    open,
                    self.at,
                    "Укажите параметры один раз для всего аккорда или отдельно для каждой клавиши.",
                ));
            }
        }
        self.close(open)?;
        Ok(Some(step))
    }
}

fn integer(raw: &str) -> Option<u64> {
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

// Accumulate sixteenths as a ratio. Rounding each step separately would
// introduce audible drift over a long song at e.g. 137 BPM.
struct Clock {
    origin: u64,
    units: u64,
    bpm: u64,
}
impl Clock {
    fn now(&self) -> u64 {
        self.origin + (self.units * 15_000_000 + self.bpm / 2) / self.bpm
    }
}

pub(super) fn score(text: &str) -> Result<(Vec<Event>, u64), Issue> {
    let mut input = Cursor { text, at: 0 };
    input.eat('\u{feff}');
    let mut clock = Clock {
        origin: 0,
        units: 0,
        bpm: 120,
    };
    let mut quick = None;
    let mut events = Vec::new();
    let mut channels = Channels::new();
    let mut end = 0;
    let mut keys = Vec::new();
    let mut voices = Vec::new();
    loop {
        input.skip();
        let start = input.at;
        match input.peek() {
            None => break,
            Some('{') => {
                if quick.is_some() {
                    return Err(
                        input.here("Вложенный быстрый участок. Закройте предыдущий знаком }.")
                    );
                }
                quick = Some(start);
                input.at += 1;
                continue;
            }
            Some('}') => {
                if quick.take().is_none() {
                    return Err(input.here("Лишняя }. Добавьте { перед быстрым участком."));
                }
                input.at += 1;
                continue;
            }
            Some(']') => return Err(input.here("Лишняя ]. Добавьте [ перед аккордом.")),
            Some('<') => {
                let bpm = input.tempo()?;
                if bpm != clock.bpm {
                    clock = Clock {
                        origin: clock.now(),
                        units: 0,
                        bpm,
                    };
                }
                continue;
            }
            _ => (),
        }
        input.group(&mut keys, MAX_NOTES - events.len() / 2)?;
        let now = clock.now();
        if let Some(delta) = input.suffix(&mut voices, keys.len())? {
            clock.origin += delta;
        } else {
            clock.units += if quick.is_some() { 1 } else { 2 };
        }
        let next = clock.now();
        if next > DAY {
            return Err(issue(text, start, input.at, TOO_LONG));
        }
        let onset = round_time(now);
        let default = ((next - now) * 4 / 5).max(TICK);
        for (i, k) in keys.iter().enumerate() {
            let (hold, velocity) = voices
                .get(i)
                .or(voices.first())
                .copied()
                .unwrap_or((default, 100));
            if now + hold > DAY {
                return Err(issue(text, start, input.at, TOO_LONG));
            }
            let release = round_time(now + hold);
            let ch = channels
                .assign(k.pitch, onset, release)
                .ok_or_else(|| issue(text, k.start, k.end, OVERLAP))?;
            events.push(event(onset, 0x90 | ch, k.pitch, velocity));
            events.push(event(release, 0x80 | ch, k.pitch, 0));
            end = end.max(release);
        }
    }
    if let Some(start) = quick {
        return Err(issue(
            text,
            start,
            start + 1,
            "Не закрыт быстрый участок. Добавьте }.",
        ));
    }
    if events.is_empty() {
        return Err(issue(
            text,
            0,
            0,
            "Введите хотя бы одну ноту, например q или [qe].",
        ));
    }
    Ok((events, end.max(round_time(clock.now()))))
}
