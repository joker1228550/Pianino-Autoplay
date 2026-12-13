//! Forward-only JSON for the SongDocument reader. Validate skipped extensions
//! with the same grammar as known fields. Never build a tree of input values.
use std::{borrow::Cow, collections::HashSet};

pub(crate) type Read<T> = Result<T, &'static str>;

pub struct Reader<'a> {
    rest: &'a str,
    pub(crate) path: String,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            rest: text,
            path: String::new(),
        }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.rest.len()
    }

    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\n', '\r', '\t']);
    }

    pub fn finish(&mut self) -> Read<()> {
        self.space();
        if !self.rest.is_empty() {
            return Err("Лишние данные после документа");
        }
        Ok(())
    }

    fn take(&mut self, token: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    pub fn boolean(&mut self) -> Read<bool> {
        self.space();
        if self.take("true") {
            Ok(true)
        } else if self.take("false") {
            Ok(false)
        } else {
            Err("Ожидается логическое значение")
        }
    }

    pub fn null(&mut self) -> bool {
        self.space();
        self.take("null")
    }

    fn hex(&mut self) -> Read<u16> {
        const ERROR: &str = "Неверная запись Unicode";
        let digits = self.rest.get(..4).ok_or(ERROR)?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ERROR);
        }
        self.rest = &self.rest[4..];
        u16::from_str_radix(digits, 16).map_err(|_| ERROR)
    }

    fn escape(&mut self) -> Read<char> {
        let first = self.rest.chars().next().ok_or("Оборванная строка")?;
        self.rest = &self.rest[first.len_utf8()..];
        match first {
            '"' | '\\' | '/' => Ok(first),
            'b' => Ok('\u{8}'),
            'f' => Ok('\u{c}'),
            'n' => Ok('\n'),
            'r' => Ok('\r'),
            't' => Ok('\t'),
            'u' => {
                let high = self.hex()?;
                if (0xd800..=0xdbff).contains(&high) && self.take("\\u") {
                    let low = self.hex()?;
                    if (0xdc00..=0xdfff).contains(&low) {
                        let cp =
                            0x10000 + (u32::from(high - 0xd800) << 10) + u32::from(low - 0xdc00);
                        return char::from_u32(cp).ok_or("Недопустимый символ Unicode");
                    }
                }
                char::from_u32(u32::from(high)).ok_or("Неполная пара UTF-16")
            }
            _ => Err("Неверная escape-последовательность"),
        }
    }

    pub fn string(&mut self) -> Read<Cow<'a, str>> {
        self.space();
        if !self.take("\"") {
            return Err("Ожидается строка");
        }
        let mut decoded = String::new();
        loop {
            let i = self
                .rest
                .bytes()
                .position(|b| matches!(b, 0..=31 | b'"' | b'\\'))
                .ok_or("Незакрытая строка")?;
            // All delimiters are ASCII and therefore at UTF-8 boundaries.
            let (chunk, tail) = self.rest.split_at(i);
            self.rest = &tail[1..];
            match tail.as_bytes()[0] {
                b'"' if decoded.is_empty() => return Ok(Cow::Borrowed(chunk)),
                b'"' => {
                    decoded.push_str(chunk);
                    return Ok(Cow::Owned(decoded));
                }
                b'\\' => {
                    decoded.push_str(chunk);
                    decoded.push(self.escape()?);
                }
                _ => return Err("Управляющий символ в строке"),
            }
        }
    }

    fn digits(&mut self) -> Read<()> {
        let old = self.remaining();
        self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if old == self.remaining() {
            return Err("Ожидается цифра");
        }
        Ok(())
    }

    /// Return a validated numeric token for callers requiring an exact integer.
    pub fn number(&mut self) -> Read<&'a str> {
        self.space();
        let initial = self.rest;
        self.take("-");
        if !self.take("0") {
            self.digits()?;
        }
        if self.take(".") {
            self.digits()?;
        }
        if self.take("e") || self.take("E") {
            if !self.take("-") {
                self.take("+");
            }
            self.digits()?;
        }
        let end = initial.len() - self.remaining();
        if end > 128 {
            return Err("Слишком длинная запись числа");
        }
        Ok(&initial[..end])
    }

    pub(crate) fn int(&mut self, min: i32, max: i32) -> Read<i32> {
        let n = self.real()?;
        if n.fract() != 0. || !(f64::from(min)..=f64::from(max)).contains(&n) {
            return Err("Ожидается целое число в допустимом диапазоне");
        }
        Ok(n as i32)
    }

    pub fn real(&mut self) -> Read<f64> {
        let raw = self.number()?;
        let value = raw.parse::<f64>().map_err(|_| "Неверная запись числа")?;
        if !value.is_finite()
            || (value == 0.0
                && raw
                    .bytes()
                    .take_while(|&b| !matches!(b, b'e' | b'E'))
                    .any(|b| matches!(b, b'1'..=b'9')))
        {
            return Err("Число за пределами диапазона f64");
        }
        Ok(value)
    }

    pub fn array(&mut self, mut item: impl FnMut(&mut Self) -> Read<()>) -> Read<()> {
        self.space();
        if !self.take("[") {
            return Err("Ожидается массив");
        }
        self.space();
        if !self.take("]") {
            let mut index = 0usize;
            loop {
                item(self).inspect_err(|_| self.path.insert_str(0, &format!("[{index}]")))?;
                index += 1;
                self.space();
                if self.take("]") {
                    break;
                }
                if !self.take(",") {
                    return Err("Ожидается запятая или конец массива");
                }
            }
        }
        Ok(())
    }

    pub fn object(
        &mut self,
        required: &[&str],
        mut field: impl FnMut(&mut Self, &str) -> Read<()>,
    ) -> Read<()> {
        self.space();
        if !self.take("{") {
            return Err("Ожидается объект");
        }
        self.space();
        let mut keys = HashSet::new();
        if !self.take("}") {
            loop {
                if keys.len() >= 4096 {
                    return Err("Слишком много полей в объекте");
                }
                let key = self.string()?;
                if !keys.insert(key.clone()) {
                    return Err("Повторяющееся поле JSON");
                }
                self.space();
                if !self.take(":") {
                    return Err("Ожидается двоеточие");
                }
                field(self, &key).inspect_err(|_| {
                    let name = if key.len() <= 64 && key.chars().all(|c| c.is_ascii_alphanumeric())
                    {
                        &*key
                    } else {
                        "?"
                    };
                    self.path.insert_str(0, &format!(".{name}"));
                })?;
                self.space();
                if self.take("}") {
                    break;
                }
                if !self.take(",") {
                    return Err("Ожидается запятая или конец объекта");
                }
            }
        }
        for &key in required {
            if !keys.contains(key) {
                self.path = format!(".{key}");
                return Err("Отсутствует обязательное поле");
            }
        }
        Ok(())
    }

    /// Validate one value and retain its original UTF-8 representation.
    /// Used to preserve the exact nested legacy SongDocument in recovery.
    pub fn raw_value(&mut self) -> Read<&'a str> {
        self.space();
        let initial = self.rest;
        self.skip(0)?;
        Ok(&initial[..initial.len() - self.remaining()])
    }

    pub fn skip(&mut self, depth: usize) -> Read<()> {
        if depth >= 32 {
            return Err("Слишком глубокая вложенность JSON");
        }
        if self.null() || self.take("true") || self.take("false") {
            return Ok(());
        }
        match self.rest.as_bytes().first() {
            Some(b'"') => self.string().map(drop),
            Some(b'{') => self.object(&[], |r, _| r.skip(depth + 1)),
            Some(b'[') => self.array(|r| r.skip(depth + 1)),
            _ => self.real().map(drop),
        }
    }
}
