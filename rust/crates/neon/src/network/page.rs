//! Read Open Graph hints from a bounded UTF-8 page. Never follow links, use
//! the document base, execute scripts or treat the result as a trusted URL.
//! The caller still validates the HTTPS address and its DNS answers.
const BAD: &str = "Не удалось прочитать страницу композиции.";
const LOCKED: &str = "Сайт требует входа или проверки. Укажите прямую ссылку на изображение.";
const MISSING: &str = "На странице нет доступной обложки.";
const MAX_PAGE: usize = 2 * 1024 * 1024;
const MAX_URL: usize = 8192;

// Decode once, within the ASCII URL subset. A plain '&' between query
// parameters is common. Never scan the remaining query again for each '&'.
fn url(raw: &str) -> Option<String> {
    let mut s = raw.trim_ascii();
    if s.len() > MAX_URL * 8 || !s.is_ascii() {
        return None;
    }
    let mut out = String::new();
    while let Some((part, after)) = s.split_once('&') {
        out.push_str(part);
        if out.len() >= MAX_URL {
            return None;
        }
        let bounded = &after[..after.len().min(16)];
        let Some((key, _)) = bounded.split_once(';').filter(|(key, _)| {
            !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#')
        }) else {
            if after.starts_with('#') {
                return None;
            }
            out.push('&');
            s = after;
            continue;
        };
        let c = match key {
            "amp" | "AMP" => '&',
            "colon" => ':',
            "sol" => '/',
            "quest" => '?',
            "equals" => '=',
            "percnt" => '%',
            "plus" => '+',
            "period" => '.',
            "apos" => '\'',
            _ => {
                let n = key.strip_prefix('#')?;
                let (digits, radix) = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => (hex, 16),
                    None => (n, 10),
                };
                char::from(u8::from_str_radix(digits, radix).ok()?)
            }
        };
        out.push(c);
        s = &after[key.len() + 1..];
    }
    out.push_str(s);
    (out.len() > 8
        && out.len() <= MAX_URL
        && out.get(..8)?.eq_ignore_ascii_case("https://")
        && out
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'<' | b'>' | b'\\')))
    .then_some(out)
}

fn token<'a>(s: &mut &'a str, sep: impl Fn(char) -> bool) -> &'a str {
    let (part, rest) = s.split_at(s.find(sep).unwrap_or(s.len()));
    *s = rest;
    part
}

#[derive(Default)]
struct Meta<'a> {
    property: Option<&'a str>,
    name: Option<&'a str>,
    content: Option<&'a str>,
}

// Consume *all* attributes, including on unrelated elements. A quoted '>'
// or literal '<meta ...>' in another attribute is not a tag boundary.
fn attributes<'a>(s: &mut &'a str) -> Result<Meta<'a>, &'static str> {
    let mut meta = Meta::default();
    for _ in 0..128 {
        *s = s.trim_ascii_start();
        if let Some(rest) = s.strip_prefix('>').or_else(|| s.strip_prefix("/>")) {
            *s = rest;
            return Ok(meta);
        }
        let key = token(s, |c| c.is_ascii_whitespace() || "=<>/\"'".contains(c));
        if key.is_empty() {
            return Err(BAD);
        }
        let value = if let Some(rest) = s.trim_ascii_start().strip_prefix('=') {
            *s = rest.trim_ascii_start();
            if let Some(quote @ ('\'' | '"')) = s.chars().next() {
                let (value, rest) = s[1..].split_once(quote).ok_or(BAD)?;
                *s = rest;
                value
            } else {
                token(s, |c| c.is_ascii_whitespace() || c == '>')
            }
        } else {
            ""
        };
        // HTML uses the first occurrence of an attribute.
        if key.eq_ignore_ascii_case("property") {
            meta.property.get_or_insert(value);
        } else if key.eq_ignore_ascii_case("name") {
            meta.name.get_or_insert(value);
        } else if key.eq_ignore_ascii_case("content") {
            meta.content.get_or_insert(value);
        }
    }
    Err(BAD)
}

// Skip raw text up to an exact closing name. Leave the actual closing
// tag to the main scanner so it too respects quotes and the attribute cap.
fn raw_text<'a>(s: &mut &'a str, tag: &str) -> Result<&'a str, &'static str> {
    let mut scan = *s;
    while let Some((_, tail)) = scan.split_once("</") {
        if tail
            .get(..tag.len())
            .is_some_and(|n| n.eq_ignore_ascii_case(tag))
            && tail
                .as_bytes()
                .get(tag.len())
                .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
        {
            let (text, rest) = s.split_at(s.len() - tail.len() - 2);
            *s = rest;
            return Ok(text);
        }
        scan = tail;
    }
    Err(BAD)
}

fn restricted(title: &str) -> bool {
    let title = title
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    [
        "just a moment",
        "please wait",
        "checking your browser",
        "checking if the site connection is secure",
        "verify you are human",
        "verify that you are human",
        "verify you're human",
        "verifying you are human",
        "attention required",
        "security check",
        "access denied",
        "captcha",
        "login",
        "log in",
        "sign in",
        "sign-in",
        "вход",
        "войти",
        "авторизация",
        "проверка браузера",
        "подтвердите, что вы человек",
    ]
    .iter()
    .any(|v| {
        title.match_indices(v).any(|(i, _)| {
            !title[..i].ends_with(char::is_alphanumeric)
                && !title[i + v.len()..].starts_with(char::is_alphanumeric)
        })
    })
}

pub(super) fn extract(data: &[u8]) -> Result<String, &'static str> {
    if data.len() > MAX_PAGE || data.contains(&0) {
        return Err(BAD);
    }
    let mut s = std::str::from_utf8(data).map_err(|_| BAD)?;
    // A challenge can carry a plausible default og:image before its marker.
    let folded = s.to_ascii_lowercase();
    if [
        "/cdn-cgi/challenge-platform/",
        "cf-chl-",
        "cf_chl_opt",
        "challenge-form",
    ]
    .iter()
    .any(|m| folded.contains(m))
    {
        return Err(LOCKED);
    }

    let (mut regular, mut secure) = (None, None);
    let mut inert = Vec::<&str>::new();
    let mut budget = 32768;
    while let Some((_, after)) = s.split_once('<') {
        if budget == 0 {
            return Err(BAD);
        }
        budget -= 1;
        s = after;
        if let Some(comment) = s.strip_prefix("!--") {
            s = comment.split_once("-->").ok_or(BAD)?.1;
            continue;
        }
        if let Some(cdata) = s.strip_prefix("![CDATA[") {
            s = cdata.split_once("]]>").ok_or(BAD)?.1;
            continue;
        }
        if s.starts_with(['!', '?']) {
            s = s.split_once('>').ok_or(BAD)?.1;
            continue;
        }
        let closing = s.starts_with('/');
        if closing {
            s = &s[1..];
        }
        if !s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        let tag = token(&mut s, |c| {
            c.is_ascii_whitespace() || matches!(c, '/' | '>')
        });
        let meta = attributes(&mut s)?;
        if closing
            && inert
                .last()
                .is_some_and(|name| name.eq_ignore_ascii_case(tag))
        {
            inert.pop();
            continue;
        }
        if inert.is_empty()
            && (tag.eq_ignore_ascii_case("body") || closing && tag.eq_ignore_ascii_case("head"))
        {
            break;
        }
        if closing {
            continue;
        }
        match tag.to_ascii_lowercase().as_str() {
            "plaintext" => break,
            "template" | "object" | "svg" | "math" => {
                if inert.len() == 64 {
                    return Err(BAD);
                }
                inert.push(tag);
            }
            "script" | "style" | "title" | "textarea" | "iframe" | "noscript" | "noembed"
            | "noframes" | "xmp" => {
                let text = raw_text(&mut s, tag)?;
                if inert.is_empty()
                    && tag.eq_ignore_ascii_case("title")
                    && (text.len() > 8192 || restricted(text))
                {
                    return Err(LOCKED);
                }
            }
            "meta" if inert.is_empty() => {
                let Some(name) = meta.property.or(meta.name).map(str::trim_ascii) else {
                    continue;
                };
                let slot = if name.eq_ignore_ascii_case("og:image:secure_url") {
                    &mut secure
                } else if name.eq_ignore_ascii_case("og:image") {
                    &mut regular
                } else {
                    continue;
                };
                if slot.is_none() {
                    *slot = meta.content.and_then(url);
                }
            }
            _ => {}
        }
    }
    secure.or(regular).ok_or(MISSING)
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = r#"<meta property="og:image" content="https://img.example/Art.png">"#;

    #[test]
    fn both_attribute_orders_and_html_entities_preserve_image_path() {
        let html = r#"<!doctype html><HTML><head>
            <title>Фортепиано — Virtual Piano</title>
            <META data-info='x > y' CONTENT = 'https&colon;//img.example/A&#x2F;B?a=1&amp;b=2&#38;c=3&raw=4'
                PROPERTY="OG:IMAGE" />
            </head><body></body></HTML>"#;
        assert_eq!(
            extract(html.as_bytes()).unwrap(),
            "https://img.example/A/B?a=1&b=2&c=3&raw=4"
        );
        assert_eq!(
            extract(b"<meta name=og:image content='https://img.example/?Q=&amp;amp;'>").unwrap(),
            "https://img.example/?Q=&amp;"
        );
        let html = format!(
            "{META}<meta CONTENT='HTTPS://img.example/B' Name='og:image:secure_url'>{META}"
        );
        assert_eq!(extract(html.as_bytes()).unwrap(), "HTTPS://img.example/B");
    }

    #[test]
    fn inactive_markup_and_attribute_lookalikes_cannot_supply_images() {
        let hidden = format!(
            r#"
            <!-- {META} --><script>let text='</scripted>{META}'</ScRipt >
            <style>{META}</style><title>{META}</title>
            <noscript>{META}</noscript><iframe>{META}</iframe>
            <textarea>{META}</textarea><xmp>{META}</xmp>
            <template><template></template><script>'</template>'</script>{META}</template>
            <svg><title>{META}</title>{META}</svg>
            <link title='other > {META}'>
            <meta data-property="og:image" content="https://img.example/fake">
            <meta property="other" property="og:image" content="https://img.example/fake">
            <meta name="og:image" data-content="https://img.example/fake">
            <meta property="og:image:width" content="https://img.example/fake">
            <metadata property="og:image" content="https://img.example/fake">
        "#
        );
        assert_eq!(extract(hidden.as_bytes()), Err(MISSING));
        let html = format!("{hidden}<meta name='og:image' content='https://img.example/real'>");
        assert_eq!(
            extract(html.as_bytes()).unwrap(),
            "https://img.example/real"
        );
        assert_eq!(
            extract(format!("</head><body>{META}").as_bytes()),
            Err(MISSING)
        );
    }

    #[test]
    fn service_pages_reject_even_an_earlier_default_cover() {
        for marker in [
            "<title>Just a moment...</title>",
            "<title> Please  \n wait </title>",
            "<title>LoG IN | Online Sequencer</title>",
            "<title>Вход — Virtual Piano</title>",
            "<title>Verify you are human</title>",
            "</head><form id='challenge-form'>",
            "<script>window._cf_chl_opt = {}</script>",
            "</head><body><script src='/cdn-cgi/challenge-platform/h/g'></script>",
        ] {
            assert_eq!(extract(format!("{META}{marker}").as_bytes()), Err(LOCKED));
        }
        let ok = format!("<title>Prolog in A minor</title>{META}<body><a href='/login'>Log in</a>");
        assert!(extract(ok.as_bytes()).is_ok());
    }

    #[test]
    fn rejects_non_ascii_or_malformed_addresses_without_echoing_them() {
        for value in [
            "//example.org/img",
            "http://img.example/a",
            "https://img.example/я",
            "https://img.example/&#x100;",
            "https://img.example/&#10;b",
            "https://img.example/&#x;",
            "https://img.example/&unknown;",
            "https://img.example/secret token",
            "https://img.example/&#13",
        ] {
            let html = format!("<meta property='og:image' content='{value}'>");
            assert_eq!(extract(html.as_bytes()), Err(MISSING));
        }
    }

    #[test]
    fn bounds_utf8_markup_and_url_lengths() {
        let mut data = META.as_bytes().to_vec();
        data.push(0xff);
        assert_eq!(extract(&data), Err(BAD));
        data.pop();
        data.resize(MAX_PAGE, b' ');
        assert!(extract(&data).is_ok());
        data.push(b' ');
        assert_eq!(extract(&data), Err(BAD));
        for broken in [
            "<!--",
            "<script>ф</scripted>",
            "<meta content='",
            "<template></x>",
        ] {
            assert!(extract(format!("{broken}{META}").as_bytes()).is_err());
        }
        for limit in [
            "<template>".repeat(65),
            "<a>".repeat(32769),
            format!("<a {}>", "b ".repeat(129)),
        ] {
            assert_eq!(extract(format!("{limit}{META}").as_bytes()), Err(BAD));
        }
        let url = format!(
            "https://img.example/{}",
            "a".repeat(MAX_URL - "https://img.example/".len())
        );
        for (suffix, valid) in [("", true), ("b", false)] {
            let html = format!("<meta name=og:image content='{url}{suffix}'>");
            assert_eq!(extract(html.as_bytes()).is_ok(), valid);
        }
    }
}
