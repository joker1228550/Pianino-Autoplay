//! M1.57. Decide from a bounded Recording Search response without doing I/O.
//! Only the parser can construct a release link. Keep the full identity for a
//! future preview so a page change cannot retarget an earlier selection.
mod parse;
pub mod requests;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Credit<'a> {
    Performer(&'a str),
    #[allow(dead_code)]
    Uploader(&'a str),
    Unknown,
}
#[derive(Debug, Clone, Copy)]
pub struct Query<'a> {
    pub title: &'a str,
    pub artist: Credit<'a>,
    pub album: &'a str,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Reason {
    Incomplete,
    UnknownArtist,
    NoExactMatch,
    MultipleRecordings,
    MultipleGroups,
    Version,
    Unofficial,
    MultipleEditions,
}
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Decision {
    Automatic,
    Confirm(Reason),
    Empty,
}
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Candidate {
    pub recording: String,
    pub title: String,
    pub artist: String,
    pub group: String,
    pub album: String,
    pub date: String,
    pub exact_title: bool,
    pub exact_artist: bool,
    pub official: bool,
    pub version: bool,
    release: String,
}
impl Candidate {
    pub fn release(&self) -> &str {
        &self.release
    }
    pub fn front(&self) -> String {
        format!(
            "https://coverartarchive.org/release/{}/front-500",
            self.release
        )
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Search {
    pub decision: Decision,
    pub candidates: Vec<Candidate>,
}

fn identity(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn version(value: &str) -> bool {
    let value = value.to_lowercase();
    value.split(|c: char| !c.is_alphanumeric()).any(|w| {
        matches!(
            w,
            "cover"
                | "covers"
                | "remix"
                | "remixes"
                | "mix"
                | "live"
                | "bootleg"
                | "version"
                | "karaoke"
                | "acoustic"
                | "instrumental"
                | "demo"
                | "remaster"
                | "remastered"
                | "edit"
                | "tribute"
                | "кавер"
                | "каверы"
                | "ремикс"
                | "ремиксы"
                | "микс"
                | "концерт"
                | "концертная"
                | "лайв"
                | "версия"
                | "караоке"
                | "инструментал"
                | "аранжировка"
                | "демо"
        )
    })
}

impl<'a> Query<'a> {
    fn fields(&self) -> Result<[&'a str; 3], &'static str> {
        let artist = match self.artist {
            Credit::Performer(s)
                if !matches!(
                    identity(s).as_str(),
                    "" | "unknown"
                        | "unknown artist"
                        | "[unknown]"
                        | "неизвестен"
                        | "неизвестный исполнитель"
                        | "неизвестно"
                        | "various artists"
                ) =>
            {
                s
            }
            _ => "",
        };
        let values = [self.title, artist, self.album];
        if self.title.trim().is_empty()
            || values
                .iter()
                .any(|v| v.encode_utf16().count() > 256 || v.chars().any(char::is_control))
        {
            return Err(
                "Проверьте название, исполнителя и альбом. Предел каждого поля — 256 знаков UTF-16.",
            );
        }
        Ok(values.map(str::trim))
    }
    pub fn url(&self) -> Result<String, &'static str> {
        let mut terms = Vec::new();
        for (field, value) in ["recording", "artist", "release"]
            .into_iter()
            .zip(self.fields()?)
        {
            if value.is_empty() {
                continue;
            }
            let text = value.replace('\\', "\\\\").replace('"', "\\\"");
            terms.push(format!("{field}:\"{text}\""));
        }
        let mut url =
            String::from("https://musicbrainz.org/ws/2/recording?fmt=json&limit=30&query=");
        for byte in terms.join(" AND ").bytes() {
            match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    url.push(char::from(byte))
                }
                _ => write!(url, "%{byte:02X}").unwrap(),
            }
        }
        Ok(url)
    }
    pub fn decide(&self, bytes: &[u8]) -> Result<Search, &'static str> {
        let [title, artist, album] = self.fields()?.map(identity);
        let page = parse::parse(bytes)?;
        let mut unique = BTreeMap::new();
        let mut complete = page.complete;
        let mut exact_ids = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut editions = BTreeSet::new();
        for r in page.recordings {
            let exact_title = title == identity(&r.title);
            let exact_artist = !artist.is_empty() && artist == identity(&r.artist);
            // A duplicate row can displace another recording in the returned
            // page. Never let deduplication prove a unique identity.
            if !seen.insert(r.id.clone()) {
                complete = false;
            }
            if exact_title && exact_artist {
                exact_ids.insert(r.id.clone());
            }
            let alternate = r.video || !r.disambiguation.trim().is_empty() || version(&r.title);
            for rel in r.releases {
                // Repetition can hide an omitted edition, including one that
                // does not survive the local album filter.
                if !editions.insert((r.id.clone(), rel.id.clone())) || rel.status.trim().is_empty()
                {
                    complete = false;
                }
                if !album.is_empty() && album != identity(&rel.title) {
                    continue;
                }
                let item = Candidate {
                    recording: r.id.clone(),
                    title: r.title.clone(),
                    artist: r.artist.clone(),
                    group: rel.group,
                    exact_title,
                    exact_artist,
                    official: rel.status.eq_ignore_ascii_case("Official"),
                    version: alternate
                        || version(&rel.title)
                        || rel.kinds.iter().any(|k| version(k)),
                    album: rel.title,
                    date: rel.date,
                    release: rel.id,
                };
                let key = (item.recording.clone(), item.release.clone());
                unique.entry(key).or_insert(item);
            }
        }
        let mut candidates: Vec<Candidate> = unique.into_values().collect();
        candidates.sort_by_key(|c| {
            (
                !c.exact_title,
                !c.exact_artist,
                !c.official,
                c.date.is_empty(),
                c.date.clone(),
            )
        });
        let decision = if !complete || candidates.len() > 24 {
            Decision::Confirm(Reason::Incomplete)
        } else if candidates.is_empty() {
            Decision::Empty
        } else if artist.is_empty() {
            Decision::Confirm(Reason::UnknownArtist)
        } else {
            choose(&candidates, exact_ids.len())
        };
        candidates.truncate(24);
        Ok(Search {
            decision,
            candidates,
        })
    }
}

// The first candidate is automatic only when there is one possible official
// edition. An earlier date alone cannot identify the correct sleeve.
fn choose(rows: &[Candidate], recordings: usize) -> Decision {
    use Decision::Confirm;
    use Reason::*;
    let exact: Vec<_> = rows
        .iter()
        .filter(|c| c.exact_title && c.exact_artist)
        .collect();
    if exact.is_empty() {
        return Confirm(NoExactMatch);
    }
    if recordings != 1 {
        return Confirm(MultipleRecordings);
    }
    if exact.iter().any(|e| e.group != exact[0].group) {
        return Confirm(MultipleGroups);
    }
    if exact.iter().any(|e| e.version) {
        return Confirm(Version);
    }
    match exact.iter().filter(|e| e.official).count() {
        0 => Confirm(Unofficial),
        1 => Decision::Automatic,
        _ => Confirm(MultipleEditions),
    }
}

#[cfg(test)]
mod tests;
