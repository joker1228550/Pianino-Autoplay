//! Bounded HTTP/1.1 framing over a single authenticated connection.
use std::io::{BufRead, BufReader, Read, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(super) const INVALID: &str = "Сервер вернул некорректный ответ.";
const LOST: &str = "Не удалось полностью получить данные.";
pub(super) const BIG: &str = "Размер ответа превышает допустимый предел.";
const HEADER: usize = 32768;

#[derive(Debug)]
pub(super) struct Reply {
    pub status: u16,
    pub retry: Option<Duration>,
    pub location: Option<String>,
    pub body: Vec<u8>,
}
pub(super) fn response(status: u16, body: Vec<u8>) -> Reply {
    Reply {
        status,
        retry: None,
        location: None,
        body,
    }
}
fn line(r: &mut impl BufRead, left: &mut usize) -> Result<String, &'static str> {
    let mut data = Vec::new();
    let n = r
        .take((*left).min(8192) as u64)
        .read_until(b'\n', &mut data)
        .map_err(|_| LOST)?;
    if n < 2 || !data.ends_with(b"\r\n") {
        return Err(INVALID);
    }
    *left -= n;
    data.truncate(n - 2);
    if data.iter().any(|b| *b != 9 && (*b < 32 || *b == 127)) {
        return Err(INVALID);
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}
fn date(value: &str) -> Option<u64> {
    let [weekday, day, month, year, time, zone]: [&str; 6] = value
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    if weekday.len() != 4 || !weekday.ends_with(',') || zone != "GMT" {
        return None;
    }
    let day = day.parse::<u64>().ok()?;
    let year = year.parse::<u64>().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|v| *v == month)?;
    let [h, m, s]: [u64; 3] = time
        .split(':')
        .map(|v| v.parse().ok())
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()?;
    if !(1970..=9999).contains(&year) || h > 23 || m > 59 || s > 59 {
        return None;
    }
    let leap = |n: u64| n % 4 == 0 && (n % 100 != 0 || n % 400 == 0);
    let days = [
        31,
        28 + u64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day == 0 || day > days[month] {
        return None;
    }
    let years = |n: u64| 365 * n + n / 4 - n / 100 + n / 400;
    Some(
        (years(year - 1) - years(1969) + days[..month].iter().sum::<u64>() + day - 1) * 86400
            + h * 3600
            + m * 60
            + s,
    )
}
fn retry(value: &str) -> Option<Duration> {
    let seconds = value.parse::<u64>().ok().or_else(|| {
        Some(
            date(value)?
                .saturating_sub(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs()),
        )
    })?;
    Some(Duration::from_secs(seconds))
}
// Both bounded in-memory responses and direct-to-disk audio use the same
// parser. Never resize a buffer to a server-supplied chunk size.
const BODY_BLOCK: usize = 64 * 1024;
const WRITE: &str = "Не удалось записать полученные данные.";

fn append(
    r: &mut impl Read,
    out: &mut dyn Write,
    len: usize,
    remaining: &mut usize,
    mut progress: impl FnMut(usize),
) -> Result<(), &'static str> {
    if len > *remaining {
        return Err(BIG);
    }
    let mut buffer = [0; BODY_BLOCK];
    let mut left = len;
    while left != 0 {
        let n = left.min(buffer.len());
        r.read_exact(&mut buffer[..n]).map_err(|_| LOST)?;
        out.write_all(&buffer[..n]).map_err(|_| WRITE)?;
        left -= n;
        *remaining -= n;
        progress(n);
    }
    Ok(())
}

pub(super) fn read(r: impl Read, max: usize) -> Result<Reply, &'static str> {
    let mut body = Vec::new();
    let (mut reply, _) = read_stream(r, max, &mut body, &mut |_, _| {})?;
    reply.body = body;
    Ok(reply)
}

pub(super) fn read_stream(
    r: impl Read,
    max: usize,
    sink: &mut dyn Write,
    progress: &mut dyn FnMut(usize, Option<usize>),
) -> Result<(Reply, usize), &'static str> {
    let mut r = BufReader::new(r);
    let mut left = HEADER;
    let status = line(&mut r, &mut left)?;
    let mut tokens = status.split_ascii_whitespace();
    if !matches!(tokens.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
        return Err(INVALID);
    }
    let code = tokens
        .next()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
        .ok_or(INVALID)?;
    let status = code.parse::<u16>().map_err(|_| INVALID)?;
    let mut result = response(status, Vec::new());
    let mut length = None;
    let mut chunked = false;
    loop {
        let header = line(&mut r, &mut left)?;
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').ok_or(INVALID)?;
        if name.is_empty() || !name.is_ascii() || name.contains(char::is_whitespace) {
            return Err(INVALID);
        }
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length"
                if !chunked && length.is_none() && value.bytes().all(|v| v.is_ascii_digit()) =>
            {
                length = Some(value.parse::<usize>().map_err(|_| INVALID)?)
            }
            "transfer-encoding"
                if length.is_none() && !chunked && value.eq_ignore_ascii_case("chunked") =>
            {
                chunked = true
            }
            "location" if result.location.is_none() => result.location = Some(value.to_owned()),
            // Repeated hints must never shorten a valid server cooldown.
            "retry-after" => result.retry = result.retry.max(retry(value)),
            "content-encoding" if status == 200 && !value.eq_ignore_ascii_case("identity") => {
                return Err(INVALID);
            }
            "transfer-encoding" | "content-length" | "location" => return Err(INVALID),
            _ => {}
        }
    }
    if status != 200 {
        return Ok((result, 0));
    }
    let mut remaining = max;
    let mut received = 0;
    progress(0, length);
    if let Some(size) = length {
        append(&mut r, sink, size, &mut remaining, |n| {
            received += n;
            progress(received, length);
        })?;
    } else if chunked {
        let mut wire = 128 * 1024;
        loop {
            let size = line(&mut r, &mut wire)?;
            let digits = size.split(';').next().ok_or(INVALID)?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(INVALID);
            }
            let n = usize::from_str_radix(digits, 16).map_err(|_| INVALID)?;
            if n == 0 {
                while !line(&mut r, &mut left)?.is_empty() {}
                break;
            }
            append(&mut r, sink, n, &mut remaining, |n| {
                received += n;
                progress(received, None);
            })?;
            if !line(&mut r, &mut wire)?.is_empty() {
                return Err(INVALID);
            }
        }
    } else {
        let mut buffer = [0; BODY_BLOCK];
        loop {
            // A one-byte lookahead distinguishes exact-limit EOF from a
            // longer body without buffering or publishing the extra byte.
            let want = buffer.len().min(remaining.saturating_add(1));
            let n = match r.read(&mut buffer[..want]) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(LOST),
            };
            if n > remaining {
                return Err(BIG);
            }
            sink.write_all(&buffer[..n]).map_err(|_| WRITE)?;
            remaining -= n;
            received += n;
            progress(received, None);
        }
    }
    Ok((result, received))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_framed_body_and_enforces_total_before_allocating() {
        let fixed = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ntest";
        let chunks=b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2;foo\r\nte\r\n2\r\nst\r\n0\r\nX: y\r\n\r\n";
        let eof = b"HTTP/1.0 200 OK\r\n\r\ntest";
        for data in [&fixed[..], chunks, eof] {
            assert_eq!(read(data, 4).unwrap().body, b"test");
            assert!(read(data, 3).is_err());
        }
        for data in [&fixed[..], chunks] {
            for end in 0..data.len() {
                assert!(read(&data[..end], 4).is_err());
            }
        }
    }
    #[test]
    fn rejects_ambiguous_messages_and_unbounded_headers() {
        for headers in [
            "content-length: 1\r\nContent-length: 1",
            "Transfer-Encoding: chunked\r\nContent-Length: 3",
            "Transfer-Encoding: compress",
            "content-Encoding: gzip",
            "location: a\r\nlocation: b",
            "Content-length: 99999999999999999999999999",
            &"x".repeat(9000),
        ] {
            let data = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\nabc");
            assert!(read(data.as_bytes(), 200).is_err());
        }
    }
    #[test]
    fn captures_service_delay_and_redirect_without_consuming_error_pages() {
        let s = read(
            &b"HTTP/1.1 429 Limited\r\nRetry-After: 7\r\nContent-Length: 99999\r\n\r\n"[..],
            1,
        )
        .unwrap();
        assert_eq!(s.retry, Some(Duration::from_secs(7)));
        assert!(s.body.is_empty());
        for values in [
            "120\r\nRetry-After: 0",
            "120\r\nRetry-After: malformed",
            "120\r\nRetry-After: 0\r\nRetry-After: malformed",
            "malformed\r\nRetry-After: 120\r\nRetry-After: 0",
        ] {
            let wire = format!("HTTP/1.1 429 Limited\r\nRetry-After: {values}\r\n\r\n");
            assert_eq!(
                read(wire.as_bytes(), 1).unwrap().retry,
                Some(Duration::from_secs(120))
            );
        }
        assert_eq!(date("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784111777));
        assert!(date("Mon, 29 Feb 2021 12:00:00 GMT").is_none());
        assert_eq!(
            read(&b"HTTP/1.1 307 Found\r\nlocation: /ok\r\n\r\n"[..], 1)
                .unwrap()
                .location
                .as_deref(),
            Some("/ok")
        );
    }
}

#[cfg(test)]
mod streaming_tests {
    use super::*;

    #[derive(Default)]
    struct Counter {
        bytes: usize,
        largest: usize,
    }

    impl Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.bytes += bytes.len();
            self.largest = self.largest.max(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn fixed_and_chunked_large_bodies_are_bounded_without_body_allocation() {
        let bytes = 16 * 1024 * 1024;
        for chunked in [false, true] {
            let header = if chunked {
                format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{bytes:x}\r\n")
            } else {
                format!("HTTP/1.1 200 OK\r\nContent-Length: {bytes}\r\n\r\n")
            };
            let stream = header.as_bytes().chain(std::io::repeat(7).take(bytes as u64))
                .chain(if chunked { &b"\r\n0\r\n\r\n"[..] } else { &b""[..] });
            let mut sink = Counter::default();
            let mut last = 0;
            let (reply, received) = read_stream(stream, bytes, &mut sink, &mut |done, total| {
                assert!(done >= last && done <= bytes);
                assert_eq!(total, if chunked { None } else { Some(bytes) });
                last = done;
            }).unwrap();
            assert!(reply.body.is_empty());
            assert_eq!(received, bytes);
            assert_eq!(last, bytes);
            assert_eq!(sink.bytes, bytes);
            assert!(sink.largest <= BODY_BLOCK);
        }
    }

    #[test]
    fn eof_limit_and_sink_failure_do_not_return_a_complete_receipt() {
        let mut sink = Counter::default();
        let head = b"HTTP/1.0 200 OK\r\n\r\n";
        assert_eq!(read_stream(&head[..], 0, &mut sink, &mut |_, _| {}).unwrap().1, 0);
        let stream = head.as_slice().chain(&b"12345"[..]);
        assert!(read_stream(stream, 4, &mut sink, &mut |_, _| {}).is_err());
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("disk full"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert!(read_stream(&b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx"[..],
            10, &mut Broken, &mut |_, _| {}).is_err());
    }
}
