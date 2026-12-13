//! Restrict outbound HTTPS to public DNS names on port 443. Resolve once,
//! reject mixed answers and hand the checked SocketAddr directly to TCP.
use std::net::{IpAddr, Ipv4Addr};

pub(super) const BAD: &str = "Укажите прямую HTTPS-ссылку на изображение публичного сайта.";
pub(super) const BLOCKED: &str = "Ссылки на локальные и служебные адреса недоступны.";
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Address {
    pub host: String,
    pub path: String,
}
impl Address {
    pub fn new(url: &str) -> Result<Self, &'static str> {
        if url.len() > 8192
            || !url.is_ascii()
            || url
                .bytes()
                .any(|b| !(33..=126).contains(&b) || matches!(b, b'\\' | b'#' | b'"' | b'<' | b'>'))
        {
            return Err(BAD);
        }
        let tail = url
            .get(..8)
            .filter(|s| s.eq_ignore_ascii_case("https://"))
            .and_then(|_| url.get(8..))
            .ok_or(BAD)?;
        let pos = tail.find(['/', '?']).unwrap_or(tail.len());
        let (authority, path) = tail.split_at(pos);
        let host = authority
            .strip_suffix(":443")
            .unwrap_or(authority)
            .to_ascii_lowercase();
        if !(3..=253).contains(&host.len())
            || !host.contains('.')
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(BAD);
        }
        let tld = host.rsplit('.').next().unwrap();
        if !tld.bytes().any(|b| b.is_ascii_alphabetic())
            || tld.starts_with("0x")
            || matches!(
                tld,
                "localhost"
                    | "local"
                    | "internal"
                    | "home"
                    | "lan"
                    | "arpa"
                    | "onion"
                    | "invalid"
                    | "test"
                    | "corp"
                    | "alt"
            )
        {
            return Err(BLOCKED);
        }
        for (i, c) in path.bytes().enumerate() {
            if c == b'%'
                && !path
                    .as_bytes()
                    .get(i + 1..i + 3)
                    .is_some_and(|v| v.iter().all(u8::is_ascii_hexdigit))
            {
                return Err(BAD);
            }
        }
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Ok(Self { host, path })
    }
    pub fn follow(&self, location: &str) -> Result<Self, &'static str> {
        let next = if location.starts_with('/') && !location.starts_with("//") {
            Self::new(&format!("https://{}{location}", self.host))?
        } else {
            Self::new(location)?
        };
        if !(matches!(next.host.as_str(), "coverartarchive.org" | "archive.org")
            || next.host.ends_with(".archive.org"))
        {
            return Err(BAD);
        }
        Ok(next)
    }
}

fn global4(ip: Ipv4Addr) -> bool {
    !matches!(
        ip.octets(),
        [0 | 10 | 127 | 224..=255, ..]
            | [100, 64..=127, ..]
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 0, 0 | 2, _]
            | [192, 88, 99, _]
            | [192, 168, ..]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
            | [168, 63, 129, 16]
    )
}
pub(super) fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => global4(ip),
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002 | 0x3ffe | 0x3fff, _)
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_is_origin_form_without_authority_ambiguity() {
        let v = Address::new("HTTPS://Art.Example.org:443?key=%23x").unwrap();
        assert_eq!(v.host, "art.example.org");
        assert_eq!(v.path, "/?key=%23x");
        for s in [
            "http://art.org/img",
            "https://127.0.0.1/",
            "https://user@art.org/a",
            "https://[::1]/",
            "https://host.local/",
            "https://abc.internal/x",
            "https://127.0x1/",
            "https://a.com.:443",
            "https://a.b:444/q",
            "https://a.b/\r\n",
            "https://a.b/a\\b",
            "https://ab..cd/",
            "https://a.b/%xy",
            "https://a.b/path#fragment",
            "https://a.b/x y",
        ] {
            assert!(Address::new(s).is_err(), "{s}");
        }
    }
    #[test]
    fn archive_hops_do_not_escape_the_trusted_hosts() {
        let url = Address::new("https://coverartarchive.org/release/a/front-500").unwrap();
        for s in [
            "https://archive.org/download/x",
            "https://ia801234.us.archive.org/x",
            "/release/abc",
        ] {
            assert!(url.follow(s).is_ok(), "{s}");
        }
        for s in [
            "http://archive.org/x",
            "https://archive.org.other.org/",
            "https://maliciousarchive.org/",
            "//elsewhere.org/x",
            "https://archive.org@elsewhere.org/",
        ] {
            assert!(url.follow(s).is_err(), "{s}");
        }
    }
    #[test]
    fn rejects_nonpublic_and_transition_ranges() {
        for ip in [
            "0.0.0.0",
            "127.0.0.1",
            "10.1.1.1",
            "169.254.169.254",
            "168.63.129.16",
            "100.127.0.1",
            "172.31.0.1",
            "192.168.0.1",
            "198.19.0.1",
            "224.0.0.1",
            "::",
            "::ffff:127.0.0.1",
            "::1",
            "64:ff9b::1",
            "fc00::1",
            "fe80::1",
            "2001:db8::1",
            "2002:7f00:1::1",
            "ff02::1",
        ] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            assert!(public(ip.parse().unwrap()));
        }
    }
}
