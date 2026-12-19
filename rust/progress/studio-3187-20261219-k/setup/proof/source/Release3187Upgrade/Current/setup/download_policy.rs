//! Deliberately small direct-download grammar. No URL rewriting, discovery,
//! credentials, redirect, query-token, or runtime transport/trust override.

pub const MAX_URL: usize = 2048;
pub const MAX_HEADERS: usize = 16 * 1024;
pub const MAX_PACKAGE: u64 = 512 << 20;

#[derive(Debug, Eq, PartialEq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub secure: bool,
}

pub fn parse(value: &str) -> Result<Url, &'static str> {
    if value.len() > MAX_URL || !value.is_ascii() {
        return Err("Нужна прямая ASCII HTTPS-ссылка длиной не более 2048 знаков.");
    }
    let (secure, rest) = if let Some(rest) = value.strip_prefix("https://") {
        (true, rest)
    } else if cfg!(current_setup_test)
        && let Some(rest) = value.strip_prefix("http://")
    {
        (false, rest)
    } else {
        return Err("Получение пакета разрешено только по прямой HTTPS-ссылке.");
    };
    let (authority, tail) = rest
        .split_once('/')
        .ok_or("В ссылке нет пути к Portable ZIP.")?;
    let (host, port) = if let Some((host, port)) = authority.split_once(':') {
        let parsed = port.parse::<u16>().map_err(|_| "Некорректный порт.")?;
        if parsed == 0 || parsed.to_string() != port {
            return Err("Некорректный порт.");
        }
        (host, parsed)
    } else {
        (authority, if secure { 443 } else { 80 })
    };
    if host.len() > 253
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || (!secure && (host != "127.0.0.1" || !authority.contains(':')))
    {
        return Err("Нужен явный DNS-адрес; тестовый HTTP разрешён только для 127.0.0.1 с портом.");
    }
    if !tail.ends_with(".zip")
        || tail.split('/').any(|part| {
            part.is_empty()
                || part == "."
                || part == ".."
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
        })
    {
        return Err(
            "Нужен прямой путь .zip без пробелов, кодирования, параметров, фрагмента или переходов каталогов.",
        );
    }
    Ok(Url {
        host: host.into(),
        port,
        path: format!("/{tail}"),
        secure,
    })
}

/// WinHTTP has already parsed the response, but its complete original header
/// view is still checked for an unambiguous, bounded, identity-coded entity.
pub fn content_length(
    headers: &str,
    maximum: u64,
    exact: Option<u64>,
) -> Result<u64, &'static str> {
    if headers.len() > MAX_HEADERS || !headers.is_ascii() {
        return Err("Заголовки ответа превышают ограничение или имеют неверный формат.");
    }
    let mut lines = headers.split("\r\n");
    let status = lines.next().ok_or("Нет строки состояния HTTP.")?;
    if !status.starts_with("HTTP/") || !status.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) {
        return Err("Некорректная строка состояния HTTP.");
    }
    let mut length = None;
    let mut ended = false;
    for line in lines {
        if line.is_empty() {
            ended = true;
            continue;
        }
        if ended || line.starts_with([' ', '\t']) {
            return Err("Продолжение или неоднозначность заголовков не разрешены.");
        }
        let (name, value) = line.split_once(':').ok_or("Некорректный заголовок HTTP.")?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !value.bytes().all(|b| b == b'\t' || (32..=126).contains(&b))
        {
            return Err("Некорректный заголовок HTTP.");
        }
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("content-length") {
            let parsed = value
                .parse::<u64>()
                .map_err(|_| "Некорректная длина ответа.")?;
            if length.is_some() || parsed.to_string() != value {
                return Err("Повторная или неоднозначная длина ответа.");
            }
            length = Some(parsed);
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || (name.eq_ignore_ascii_case("content-encoding")
                && !value.eq_ignore_ascii_case("identity"))
        {
            return Err("Сжатый или потоковый ответ без точной длины не разрешён.");
        }
    }
    let length = length.ok_or("Сервер не сообщил точную длину файла.")?;
    if !(1..=maximum).contains(&length) || exact.is_some_and(|n| n != length) {
        return Err("Длина файла не совпадает с ограничением или подписанным размером.");
    }
    Ok(length)
}

/// One suffix range, ending at the signed final byte. A server may ignore
/// Range and send 200; that response replaces this owned partial from byte 0.
/// https://www.rfc-editor.org/rfc/rfc9110.html#section-14.4
pub fn archive_body(
    headers: &str,
    status: u32,
    signed: u64,
    offset: u64,
) -> Result<(u64, u64), &'static str> {
    if !(1..=MAX_PACKAGE).contains(&signed) || offset >= signed {
        return Err("Недопустимая граница продолжения подписанного ZIP.");
    }
    let length = content_length(headers, signed, None)?;
    let mut range = None;
    for line in headers
        .split("\r\n")
        .skip(1)
        .filter(|line| !line.is_empty())
    {
        let (name, value) = line
            .split_once(':')
            .ok_or("Повреждён заголовок диапазона.")?;
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("content-range") {
            if range.replace(value).is_some() {
                return Err("Повторный Content-Range запрещён.");
            }
        }
        if name.eq_ignore_ascii_case("content-type")
            && value.to_ascii_lowercase().starts_with("multipart/")
        {
            return Err("Multipart-диапазоны не поддерживаются.");
        }
    }
    if status == 200 && range.is_none() && length == signed {
        return Ok((0, signed));
    }
    if status == 206
        && offset > 0
        && length == signed - offset
        && range == Some(format!("bytes {offset}-{}/{signed}", signed - 1).as_str())
    {
        return Ok((offset, length));
    }
    Err("Ответ не совпал с точным диапазоном и подписанным размером ZIP.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_urls_have_one_explicit_transport_origin_and_zip_path() {
        let url = parse("https://downloads.example.org:8443/studio/portable.zip").unwrap();
        assert_eq!(
            (url.host.as_str(), url.port, url.path.as_str(), url.secure),
            ("downloads.example.org", 8443, "/studio/portable.zip", true)
        );
        for invalid in [
            "http://example.org/p.zip",
            "HTTPS://example.org/p.zip",
            "https://u:p@example.org/p.zip",
            "https://example.org/p.zip?token=x",
            "https://example.org/p.zip#fragment",
            "https://example.org:0/p.zip",
            "https://example.org:0443/p.zip",
            "https://[::1]/p.zip",
            "https://example.org//p.zip",
            "https://example.org/a/../p.zip",
            "https://example.org/./p.zip",
            "https://example.org/%2e%2e/p.zip",
            "https://example.org/p%20x.zip",
            "https://example.org/p.zip\n",
            "https://example.org/p\\x.zip",
            "https://example.org./p.zip",
            "https://-example.org/p.zip",
            "https://example.org/p.exe",
            "https://пример.рф/p.zip",
            "file:///tmp/p.zip",
        ] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
        assert!(parse(&format!("https://example.org/{}.zip", "x".repeat(MAX_URL))).is_err());
    }

    #[test]
    fn download_plaintext_fixture_has_no_runtime_or_dns_alias_escape() {
        assert_eq!(
            parse("http://127.0.0.1:8123/p.zip").is_ok(),
            cfg!(current_setup_test)
        );
        for value in [
            "http://localhost:8123/p.zip",
            "http://127.1:8123/p.zip",
            "http://127.0.0.2:8123/p.zip",
            "http://127.0.0.1/p.zip",
            "http://127.0.0.1.example.org:8123/p.zip",
        ] {
            assert!(parse(value).is_err());
        }
    }

    #[test]
    fn download_lengths_refuse_ambiguous_encoded_unbounded_or_unsigned_bodies() {
        let response = |line: &str| format!("HTTP/1.1 200 OK\r\n{line}\r\n\r\n");
        assert_eq!(
            content_length(&response("Content-Length: 384"), 384, Some(384)),
            Ok(384)
        );
        assert_eq!(
            content_length(
                &response("content-length: 12\r\nContent-Encoding: identity"),
                1024,
                None
            ),
            Ok(12)
        );
        for lines in [
            "Content-Length: 0",
            "Content-Length: 385",
            "Content-Length: 0384",
            "Content-Length: +384",
            "Content-Length: 384, 384",
            "Content-Length: 384\r\nContent-Length: 384",
            "Content-Length: 384\r\nTransfer-Encoding: chunked",
            "Content-Length: 384\r\nContent-Encoding: gzip",
            "Content-Length: 384\r\n folded",
            "Date: now",
            "Content-Length: 18446744073709551616",
        ] {
            assert!(
                content_length(&response(lines), 384, Some(384)).is_err(),
                "{lines}"
            );
        }
        assert!(content_length(&response("Content-Length: 383"), 384, Some(384)).is_err());
        assert!(content_length(&response(&"X".repeat(MAX_HEADERS)), 384, None).is_err());
        let range = |value: &str, length: u64| {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {length}\r\nContent-Range: {value}\r\n\r\n"
            )
        };
        assert_eq!(
            archive_body(&range("bytes 4-11/12", 8), 206, 12, 4),
            Ok((4, 8))
        );
        assert_eq!(
            archive_body(&response("Content-Length: 12"), 200, 12, 4),
            Ok((0, 12))
        );
        assert_eq!(
            archive_body(&response("Content-Length: 12"), 200, 12, 0),
            Ok((0, 12))
        );
        for (value, length, status, offset) in [
            ("bytes 3-11/12", 8, 206, 4),
            ("bytes 4-10/12", 8, 206, 4),
            ("bytes 4-11/13", 8, 206, 4),
            ("bytes 04-11/12", 8, 206, 4),
            ("bytes */12", 8, 206, 4),
            ("bytes 4-11/*", 8, 206, 4),
            ("bytes 4-11/12", 9, 206, 4),
            ("bytes 4-11/12", 8, 200, 4),
            ("bytes 0-11/12", 12, 206, 0),
            ("bytes 4-11/12", 8, 416, 4),
        ] {
            assert!(archive_body(&range(value, length), status, 12, offset).is_err());
        }
        for extra in [
            "Content-Range: bytes 4-11/12",
            "Content-Type: multipart/byteranges",
            "Content-Encoding: gzip",
            "Transfer-Encoding: chunked",
        ] {
            let raw =
                range("bytes 4-11/12", 8).replace("\r\n\r\n", &format!("\r\n{extra}\r\n\r\n"));
            assert!(archive_body(&raw, 206, 12, 4).is_err());
        }
    }
}
