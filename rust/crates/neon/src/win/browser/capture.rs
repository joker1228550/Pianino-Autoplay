//! Fixed extraction programs and bounded data-only replies. Pages cannot invoke
//! host actions. Native navigation/source/status checks remain outside this codec.
use pianino_midi::legacy::JsonReader;

pub(super) const HTML_LIMIT: usize = 6 * 1024 * 1024;
pub(super) const SEQUENCE_LIMIT: usize = 32 * 1024 * 1024;
pub(super) const CHUNK_LIMIT: usize = 32 * 1024;
pub(super) const MESSAGE_LIMIT: usize = 96 * 1024;
pub(super) const HTML_JSON_LIMIT: usize = HTML_LIMIT * 6 + 64 * 1024;
const BAD: &str = "Браузер вернул неполный или несогласованный материал.";

#[cfg(windows)]
pub(super) fn nonce() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    if unsafe { super::ffi::BCryptGenRandom(0, bytes.as_mut_ptr(), 16, 2) } < 0 {
        return Err("Не удалось создать идентификатор чтения страницы.".into());
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
pub(super) fn html_script(token: &str) -> String {
    format!(
        r#"(() => {{
        const token = {token};
        const html = document.documentElement && document.documentElement.outerHTML;
        if (typeof html !== 'string' || !html.length) return {{token,error:'empty'}};
        if (html.length > {limit} || new TextEncoder().encode(html).length > {limit}) return {{token,error:'oversize'}};
        return {{token,url:String(location.href),html}};
    }})()"#,
        token = quoted(token),
        limit = HTML_LIMIT
    )
}
pub(super) fn html(text: &str, token: &str) -> Result<(String, Vec<u8>), String> {
    if text.len() > HTML_JSON_LIMIT {
        return Err(BAD.into());
    }
    let mut reader = JsonReader::new(text);
    let (mut actual_token, mut url, mut html, mut error) = (None, None, None, None);
    reader
        .object(&["token"], |r, key| {
            match key {
                "token" => actual_token = Some(r.string()?.into_owned()),
                "url" => url = Some(r.string()?.into_owned()),
                "html" => html = Some(r.string()?.into_owned()),
                "error" => error = Some(r.string()?.into_owned()),
                _ => return Err(BAD),
            }
            Ok(())
        })
        .map_err(str::to_owned)?;
    reader.finish().map_err(str::to_owned)?;
    if actual_token.as_deref() != Some(token) {
        return Err(BAD.into());
    }
    if let Some(error) = error {
        return Err(if error == "oversize" {
            "HTML страницы превышает допустимые 6 МиБ."
        } else {
            "Страница ещё не содержит доступный HTML."
        }
        .into());
    }
    let html = html.ok_or(BAD)?;
    if html.is_empty() || html.len() > HTML_LIMIT {
        return Err(BAD.into());
    }
    let url = url
        .filter(|url| url.len() <= super::policy::URL_LIMIT)
        .ok_or(BAD)?;
    Ok((url, html.into_bytes()))
}

pub(super) enum Message {
    Begin { url: String, status: u16 },
    Chunk { index: u32, bytes: Vec<u8> },
    Done { bytes: usize, chunks: u32 },
    Failed(String),
}
fn integer(reader: &mut JsonReader<'_>, maximum: usize) -> Result<usize, &'static str> {
    let raw = reader.number()?;
    if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(BAD);
    }
    raw.parse::<usize>()
        .ok()
        .filter(|value| *value <= maximum)
        .ok_or(BAD)
}
pub(super) fn message(text: &str, token: &str) -> Result<Option<Message>, String> {
    if text.len() > MESSAGE_LIMIT {
        return Err(BAD.into());
    }
    if !text.contains("PIANINO-BROWSER-1") || !text.contains(token) {
        return Ok(None);
    }
    let mut r = JsonReader::new(text);
    let (mut tag, mut actual_token, mut kind, mut url, mut data, mut error) =
        (None, None, None, None, None, None);
    let (mut status, mut index, mut bytes, mut chunks) = (None, None, None, None);
    r.object(&["tag", "token", "kind"], |r, key| {
        match key {
            "tag" => tag = Some(r.string()?.into_owned()),
            "token" => actual_token = Some(r.string()?.into_owned()),
            "kind" => kind = Some(r.string()?.into_owned()),
            "url" => url = Some(r.string()?.into_owned()),
            "data" => data = Some(r.string()?.into_owned()),
            "error" => error = Some(r.string()?.into_owned()),
            "status" => status = Some(integer(r, 599)? as u16),
            "index" => index = Some(integer(r, SEQUENCE_LIMIT)? as u32),
            "bytes" => bytes = Some(integer(r, SEQUENCE_LIMIT)?),
            "chunks" => chunks = Some(integer(r, SEQUENCE_LIMIT)? as u32),
            _ => return Err(BAD),
        }
        Ok(())
    })
    .map_err(str::to_owned)?;
    r.finish().map_err(str::to_owned)?;
    if tag.as_deref() != Some("PIANINO-BROWSER-1") || actual_token.as_deref() != Some(token) {
        return Ok(None);
    }
    let result = match kind.as_deref() {
        Some("begin") => Message::Begin { url: url.filter(|u| u.len() <= super::policy::URL_LIMIT).ok_or(BAD)?, status: status.ok_or(BAD)? },
        Some("chunk") => Message::Chunk { index: index.ok_or(BAD)?, bytes: decode(&data.ok_or(BAD)?)? },
        Some("done") => Message::Done { bytes: bytes.ok_or(BAD)?, chunks: chunks.ok_or(BAD)? },
        Some("failed") => Message::Failed(match error.as_deref() {
            Some("oversize") => "Материал Online Sequencer превышает допустимые 32 МиБ.",
            Some("cancelled") => "Чтение материала в браузере отменено или истекло время ожидания.",
            Some("http") => "Сайт отказал в передаче материала. Завершите вход или проверку посетителя и повторите чтение.",
            _ => "Не удалось прочитать материал в текущей браузерной сессии.",
        }.into()),
        _ => return Err(BAD.into()),
    };
    Ok(Some(result))
}
fn decode(value: &str) -> Result<Vec<u8>, String> {
    if value.is_empty() || value.len() > CHUNK_LIMIT.div_ceil(3) * 4 || value.len() % 4 != 0 {
        return Err(BAD.into());
    }
    fn digit(value: u8) -> Option<u8> {
        match value {
            b'A'..=b'Z' => Some(value - b'A'),
            b'a'..=b'z' => Some(value - b'a' + 26),
            b'0'..=b'9' => Some(value - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut result = Vec::with_capacity(value.len() / 4 * 3);
    let blocks = value.len() / 4;
    for (index, chunk) in value.as_bytes().chunks_exact(4).enumerate() {
        let a = digit(chunk[0]).ok_or(BAD)?;
        let b = digit(chunk[1]).ok_or(BAD)?;
        result.push(a << 2 | b >> 4);
        if chunk[2] == b'=' {
            if index + 1 != blocks || chunk[3] != b'=' || b & 15 != 0 {
                return Err(BAD.into());
            }
        } else {
            let c = digit(chunk[2]).ok_or(BAD)?;
            result.push(b << 4 | c >> 2);
            if chunk[3] == b'=' {
                if index + 1 != blocks || c & 3 != 0 {
                    return Err(BAD.into());
                }
            } else {
                result.push(c << 6 | digit(chunk[3]).ok_or(BAD)?);
            }
        }
    }
    if result.len() > CHUNK_LIMIT {
        return Err(BAD.into());
    }
    Ok(result)
}

pub(super) fn sequence_script(token: &str, url: &str) -> String {
    // One chunk awaits an ACK before the next read. A page receives no host
    // object or action API; the only reply is the acknowledged chunk index.
    let template = include_str!("sequence.js");
    template
        .replace("__TOKEN__", &quoted(token))
        .replace("__URL__", &quoted(url))
}
pub(super) fn ack(token: &str, index: u32) -> String {
    format!(
        r#"{{"tag":"PIANINO-BROWSER-ACK-1","token":{},"index":{index}}}"#,
        quoted(token)
    )
}
pub(super) fn abort_script(token: &str) -> String {
    format!(
        "(() => {{ const c=window[{}]; if(c) c.abort(); }})()",
        quoted(&format!("__pianino_browser_capture_{token}"))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    fn envelope(body: &str) -> String {
        format!(r#"{{"tag":"PIANINO-BROWSER-1","token":"{TOKEN}",{body}}}"#)
    }

    #[test]
    fn html_reply_preserves_utf8_but_rejects_stale_or_ambiguous_envelopes() {
        let input = format!(
            r#"{{"token":"{TOKEN}","url":"https://onlinesequencer.net/318701","html":"<html>Ноты \uD834\uDD1E</html>"}}"#
        );
        let (url, bytes) = html(&input, TOKEN).unwrap();
        assert_eq!(url, "https://onlinesequencer.net/318701");
        assert_eq!(String::from_utf8(bytes).unwrap(), "<html>Ноты 𝄞</html>");
        assert!(html(&input, "stale-token").is_err());
        for body in [
            r#""url":"https://onlinesequencer.net/318701","html":"""#,
            r#""html":"<html></html>""#,
            r#""url":"https://onlinesequencer.net/318701","html":"x","html":"y""#,
            r#""url":"https://onlinesequencer.net/318701","html":"x","command":"open""#,
            r#""error":"oversize""#,
            r#""url":"https://onlinesequencer.net/318701","html":"\uD800""#,
        ] {
            assert!(html(&format!(r#"{{"token":"{TOKEN}",{body}}}"#), TOKEN).is_err());
        }
    }

    #[test]
    fn sequence_messages_require_nonce_and_exact_bounded_integers() {
        let begin = envelope(
            r#""kind":"begin","url":"https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7","status":200"#,
        );
        assert!(matches!(
            message(&begin, TOKEN).unwrap(),
            Some(Message::Begin { status: 200, .. })
        ));
        assert!(message(&begin, "other-token").unwrap().is_none());
        assert!(
            message(r#"{"unrelated":"page data"}"#, TOKEN)
                .unwrap()
                .is_none()
        );
        let chunk = envelope(r#""kind":"chunk","index":0,"data":"AAECA/7/""#);
        match message(&chunk, TOKEN).unwrap() {
            Some(Message::Chunk { index, bytes }) => {
                assert_eq!(index, 0);
                assert_eq!(bytes, [0, 1, 2, 3, 254, 255]);
            }
            _ => panic!("expected one data-only chunk"),
        }
        for count in [
            "-1",
            "1.0",
            "1e1",
            "33554433",
            "184467440737095516160",
            "\"1\"",
        ] {
            let done = envelope(&format!(r#""kind":"done","bytes":{count},"chunks":1"#));
            assert!(message(&done, TOKEN).is_err(), "{count}");
        }
        assert!(
            message(
                &envelope(r#""kind":"chunk","index":0,"index":1,"data":"AA==""#),
                TOKEN
            )
            .is_err()
        );
        assert!(message(&envelope(r#""kind":"invoke","command":"play""#), TOKEN).is_err());
    }

    #[test]
    fn chunk_decoder_rejects_truncation_padding_aliases_and_oversize_chunks() {
        assert_eq!(decode("TQ==").unwrap(), b"M");
        assert_eq!(decode("TWE=").unwrap(), b"Ma");
        assert_eq!(decode("TWFu").unwrap(), b"Man");
        for text in [
            "", "TQ=", "TR==", "TWF=", "TQ==AAAA", "AA-A", "A==A", "====", "TQ==\n",
        ] {
            assert!(decode(text).is_err(), "{text}");
        }
        // A single transport chunk, not a full 32 MiB material workload.
        let last = "AAAA".repeat(CHUNK_LIMIT.div_ceil(3));
        assert!(decode(&last).is_err());
        let exact = format!("{}AAA=", "AAAA".repeat(CHUNK_LIMIT / 3));
        assert_eq!(decode(&exact).unwrap().len(), CHUNK_LIMIT);
    }

    #[test]
    fn script_arguments_are_json_data_and_acknowledgments_have_no_host_actions() {
        let value = "quote\" slash\\ newline\n\r\t\u{0001}";
        let quoted = quoted(value);
        let mut reader = JsonReader::new(&quoted);
        assert_eq!(reader.string().unwrap(), value);
        reader.finish().unwrap();
        let ack = ack(TOKEN, 17);
        let mut reader = JsonReader::new(&ack);
        let mut index = None;
        reader
            .object(&["tag", "token", "index"], |r, key| {
                match key {
                    "tag" => assert_eq!(r.string()?, "PIANINO-BROWSER-ACK-1"),
                    "token" => assert_eq!(r.string()?, TOKEN),
                    "index" => index = Some(integer(r, 17)?),
                    _ => return Err(BAD),
                }
                Ok(())
            })
            .unwrap();
        reader.finish().unwrap();
        assert_eq!(index, Some(17));
    }
}
