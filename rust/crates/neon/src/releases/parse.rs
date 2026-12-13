//! Offline MusicBrainz Recording Search reader. Count input rows before
//! filtering them, so even discarded entries consume the shared limits.
use pianino_midi::legacy::JsonReader as Reader;

type Read<T> = Result<T, &'static str>;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_RECORDINGS: usize = 100;
const MAX_RELEASES: usize = 1000;
// A single recording's title and joined credits are cloned per edition.
// Bound their decoded UTF-8 before that expansion, without truncating names
// that determine whether the editor can safely select a release.
const MAX_FIELD_BYTES: usize = 4 * 1024;
const MAX_CREDIT_BYTES: usize = 8 * 1024;
const MAX_KINDS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// A partial page can provide manual choices, never evidence of uniqueness.
    pub complete: bool,
    pub recordings: Vec<Recording>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recording {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub disambiguation: String,
    pub video: bool,
    pub releases: Vec<Release>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub id: String,
    pub group: String,
    pub title: String,
    pub status: String,
    pub date: String,
    pub kinds: Vec<String>,
}

fn mbid(id: &str) -> bool {
    id.len() == 36
        && id != "00000000-0000-0000-0000-000000000000"
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

fn text(r: &mut Reader<'_>) -> Read<String> {
    if r.null() {
        return Ok(String::new());
    }
    let value = r.string()?;
    if value.len() > MAX_FIELD_BYTES {
        return Err("Поле MusicBrainz превышает 4 КиБ.");
    }
    if value.chars().any(char::is_control) {
        return Err("Управляющий символ в поле MusicBrainz.");
    }
    Ok(value.into_owned())
}

fn count(r: &mut Reader<'_>) -> Read<Option<usize>> {
    if r.null() {
        return Ok(None);
    }
    r.number()?
        .parse()
        .map(Some)
        .map_err(|_| "Ожидается неотрицательное целое число.")
}

// The credit name can differ from the artist's canonical name. Join phrases
// belong to the preceding credit and their spaces are significant.
fn credits(r: &mut Reader<'_>) -> Read<String> {
    let mut credited = String::new();
    let mut intact = true;
    r.array(|r| {
        if r.null() {
            intact = false;
            return Ok(());
        }
        let (mut name, mut fallback, mut join) = (String::new(), String::new(), String::new());
        r.object(&[], |r, key| {
            match key {
                "name" => name = text(r)?,
                "joinphrase" => join = text(r)?,
                "artist" if !r.null() => r.object(&[], |r, key| {
                    if key == "name" {
                        fallback = text(r)?;
                        Ok(())
                    } else {
                        r.skip(6)
                    }
                })?,
                "artist" => (),
                _ => r.skip(5)?,
            }
            Ok(())
        })?;
        if name.trim().is_empty() {
            name = fallback;
        }
        intact &= !name.trim().is_empty();
        if credited.len() + name.len() + join.len() > MAX_CREDIT_BYTES {
            return Err("Список исполнителей MusicBrainz превышает 8 КиБ.");
        }
        credited.push_str(&name);
        credited.push_str(&join);
        Ok(())
    })?;
    // Do not turn an incomplete collaboration into a solo credit.
    if !intact {
        credited.clear();
    }
    Ok(credited)
}

fn group(r: &mut Reader<'_>, release: &mut Release) -> Read<()> {
    let mut primary = String::new();
    let mut kinds = 0;
    let mut read_kind = |r: &mut Reader<'_>| {
        if kinds == MAX_KINDS {
            return Err("У релиза более 32 типов MusicBrainz.");
        }
        kinds += 1;
        text(r)
    };
    r.object(&[], |r, key| {
        match key {
            "id" => release.group = text(r)?,
            "primary-type" => primary = read_kind(r)?,
            "secondary-types" if !r.null() => r.array(|r| {
                let kind = read_kind(r)?;
                if !kind.trim().is_empty() {
                    release.kinds.push(kind);
                }
                Ok(())
            })?,
            "secondary-types" => (),
            _ => r.skip(6)?,
        }
        Ok(())
    })?;
    if !primary.trim().is_empty() {
        release.kinds.insert(0, primary);
    }
    Ok(())
}

fn release(r: &mut Reader<'_>, complete: &mut bool) -> Read<Option<Release>> {
    if r.null() {
        return Ok(None);
    }
    let mut item = Release::default();
    r.object(&[], |r, key| {
        match key {
            "id" => item.id = text(r)?,
            "title" => item.title = text(r)?,
            "status" => item.status = text(r)?,
            "date" => item.date = text(r)?,
            "release-group" if !r.null() => group(r, &mut item)?,
            "release-group" => (),
            _ => r.skip(5)?,
        }
        Ok(())
    })?;
    if !mbid(&item.id) || item.title.trim().is_empty() {
        return Ok(None);
    }
    if !mbid(&item.group) {
        item.group.clone_from(&item.id);
        *complete = false;
    }
    Ok(Some(item))
}

fn recording(
    r: &mut Reader<'_>,
    remaining: &mut usize,
    complete: &mut bool,
) -> Read<Option<Recording>> {
    if r.null() {
        return Ok(None);
    }
    let mut row = Recording::default();
    let mut has_releases = false;
    let mut total = None;
    r.object(&[], |r, key| {
        match key {
            "id" => row.id = text(r)?,
            "title" => row.title = text(r)?,
            "disambiguation" => row.disambiguation = text(r)?,
            "video" if !r.null() => row.video = r.boolean()?,
            "artist-credit" if !r.null() => row.artist = credits(r)?,
            "release-offset" => *complete &= count(r)? == Some(0),
            "release-count" => {
                total = count(r)?;
                *complete &= total.is_some();
            }
            "releases" if !r.null() => {
                has_releases = true;
                r.array(|r| {
                    *remaining = remaining
                        .checked_sub(1)
                        .ok_or("В ответе более 1000 релизов.")?;
                    if let Some(item) = release(r, complete)? {
                        row.releases.push(item);
                    } else {
                        *complete = false;
                    }
                    Ok(())
                })?;
            }
            "artist-credit" | "releases" | "video" => (),
            _ => r.skip(3)?,
        }
        Ok(())
    })?;
    if !mbid(&row.id) || row.title.trim().is_empty() {
        return Ok(None);
    }
    *complete &= has_releases
        && !row.artist.trim().is_empty()
        && total.is_none_or(|n| n == row.releases.len());
    Ok(Some(row))
}

pub fn parse(data: &[u8]) -> Result<Page, &'static str> {
    if data.len() > MAX_BYTES {
        return Err("Ответ MusicBrainz превышает 2 МиБ.");
    }
    let json = std::str::from_utf8(data).map_err(|_| "Ожидается ответ MusicBrainz в UTF-8.")?;
    let mut reader = Reader::new(json.strip_prefix('\u{feff}').unwrap_or(json));
    let mut recordings = Vec::new();
    let mut complete = true;
    let mut total = None;
    let mut rows = None;
    let mut remaining = MAX_RELEASES;
    reader.object(&[], |r, key| {
        match key {
            "count" => total = count(r)?,
            "offset" => complete &= count(r)? == Some(0),
            "recordings" if !r.null() => {
                let mut seen = 0;
                r.array(|r| {
                    if seen == MAX_RECORDINGS {
                        return Err("В ответе более 100 записей.");
                    }
                    seen += 1;
                    if let Some(row) = recording(r, &mut remaining, &mut complete)? {
                        recordings.push(row);
                    } else {
                        complete = false;
                    }
                    Ok(())
                })?;
                rows = Some(seen);
            }
            "recordings" => (),
            _ => r.skip(1)?,
        }
        Ok(())
    })?;
    reader.finish()?;
    complete &= rows.is_some() && rows == total;
    Ok(Page {
        complete,
        recordings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDING: &str = "aaaaaaaa-1111-1111-1111-111111111111";
    const RELEASE: &str = "bbbbbbbb-2222-2222-2222-222222222222";
    const GROUP: &str = "cccccccc-3333-3333-3333-333333333333";
    const SAMPLE: &str = r#"{
      "recordings": [{
        "title": "Тема \ud83c\udfb9",
        "id": "aaaaaaaa-1111-1111-1111-111111111111",
        "video": true, "disambiguation": "live",
        "uploader": "Other name",
        "artist-credit": [
          {"artist":{"name":"Canonical"},"joinphrase":" & ","name":"A."},
          {"artist":{"name":"Б."}}
        ],
        "releases": [{
          "id":"bbbbbbbb-2222-2222-2222-222222222222",
          "title":"Concert", "status":"Official", "date":"2018-06",
          "release-group": {
            "secondary-types":["Live","Compilation"],
            "id":"cccccccc-3333-3333-3333-333333333333",
            "primary-type":"Album"
          }
        }],
        "release-count":1, "release-offset":0
      }],
      "offset":0, "count":1,
      "future":[null,true,{"score":1.5}]
    }"#;

    #[test]
    fn preserves_credit_and_release_metadata_independent_of_field_order() {
        let page = parse(SAMPLE.as_bytes()).unwrap();
        assert!(page.complete);
        assert_eq!(
            page.recordings,
            [Recording {
                id: RECORDING.into(),
                title: "Тема 🎹".into(),
                artist: "A. & Б.".into(),
                video: true,
                disambiguation: "live".into(),
                releases: vec![Release {
                    id: RELEASE.into(),
                    group: GROUP.into(),
                    title: "Concert".into(),
                    status: "Official".into(),
                    date: "2018-06".into(),
                    kinds: vec!["Album".into(), "Live".into(), "Compilation".into()],
                }]
            }]
        );
    }

    #[test]
    fn partial_pages_keep_manual_options_without_proving_uniqueness() {
        let empty = br#"{"recordings":[],"count":0}"#;
        assert!(parse(empty).unwrap().complete);
        for data in [
            r#"{}"#,
            r#"{"count":0}"#,
            r#"{"count":0,"recordings":null}"#,
            r#"{"recordings":[]}"#,
        ] {
            assert!(!parse(data.as_bytes()).unwrap().complete);
        }
        for (from, to) in [
            (r#""count":1"#, r#""count":2"#),
            (r#""count":1"#, r#""count":0"#),
            (r#""offset":0"#, r#""offset":1"#),
            (r#""release-count":1"#, r#""release-count":2"#),
            (r#""release-offset":0"#, r#""release-offset":1"#),
            (r#""recordings": ["#, r#""recordings": [null,"#),
            (r#""releases": ["#, r#""releases": [{},"#),
            (GROUP, "../bad-group"),
        ] {
            let page = parse(SAMPLE.replace(from, to).as_bytes()).unwrap();
            assert!(!page.complete, "{from}");
            assert_eq!(page.recordings[0].releases[0].id, RELEASE);
            if from == GROUP {
                assert_eq!(page.recordings[0].releases[0].group, RELEASE);
            }
        }
    }

    #[test]
    fn partial_credit_is_not_relabelled_as_a_solo_or_as_the_uploader() {
        let damaged = SAMPLE.replace(r#"{"artist":{"name":"Б."}}"#, "{}");
        let page = parse(damaged.as_bytes()).unwrap();
        assert!(!page.complete);
        assert!(page.recordings[0].artist.is_empty());
    }

    #[test]
    fn only_canonical_nonzero_ids_survive() {
        for id in [
            "",
            "../unsafe",
            "00000000-0000-0000-0000-000000000000",
            "AAAAAAAA-1111-1111-1111-111111111111",
            "aaaaaaaa-1111-1111-1111-11111111111z",
            "aaaaaaaa1111-1111-1111-1111111111111",
            "aaaaaaaa-1111-1111-1111-11111111111/",
        ] {
            let page = parse(SAMPLE.replace(RECORDING, id).as_bytes()).unwrap();
            assert!(!page.complete && page.recordings.is_empty());
            let page = parse(SAMPLE.replace(RELEASE, id).as_bytes()).unwrap();
            assert!(!page.complete && page.recordings[0].releases.is_empty());
        }
    }

    #[test]
    fn malformed_json_repeated_keys_and_invalid_counts_fail_even_in_extensions() {
        assert!(parse(&[0xff]).is_err());
        for data in [
            r#"{"unknown":{"n":1,"n":2}}"#,
            r#"{"recordings":[{"artist-credit":[{"name":"a","\u006eame":"b"}]}]}"#,
            r#"{"recordings":[{"releases":[{"id":null,"id":null}]}]}"#,
            r#"{"count":0,"count":0}"#,
            r#"{"count":-1}"#,
            r#"{"count":0.5}"#,
            r#"{"count":01}"#,
            r#"{"recordings":[null,]}"#,
            r#"{"ignored":"\ud800"}"#,
            r#"{"recordings":[{"title":"\u0000"}]}"#,
            r#"{}{}"#,
        ] {
            assert!(parse(data.as_bytes()).is_err(), "{data}");
        }
        for i in 0..SAMPLE.len() {
            assert!(parse(&SAMPLE.as_bytes()[..i]).is_err());
        }
    }

    #[test]
    fn byte_and_row_limits_include_discarded_entries_across_recordings() {
        let mut bytes = br#"{"recordings":[],"count":0}"#.to_vec();
        bytes.resize(MAX_BYTES, b' ');
        assert!(parse(&bytes).unwrap().complete);
        bytes.push(b' ');
        assert!(parse(&bytes).is_err());
        let rows = |n| format!(r#"{{"recordings":[{}]}}"#, vec!["{}"; n].join(","));
        assert!(parse(rows(100).as_bytes()).is_ok());
        assert!(parse(rows(101).as_bytes()).is_err());
        let releases = |n| format!(r#"{{"releases":[{}]}}"#, vec!["null"; n].join(","));
        let page = |n| format!(r#"{{"recordings":[{},{}]}}"#, releases(500), releases(n));
        assert!(parse(page(500).as_bytes()).is_ok());
        assert!(parse(page(501).as_bytes()).is_err());
    }

    #[test]
    fn bounds_decoded_fields_and_joined_credits_before_expanding_releases() {
        let title = r#"\u0411"#.repeat(MAX_FIELD_BYTES / 2);
        let original = r#"Тема \ud83c\udfb9"#;
        let data = SAMPLE.replace(original, &title);
        let page = parse(data.as_bytes()).unwrap();
        assert_eq!(page.recordings[0].title.len(), MAX_FIELD_BYTES);
        assert!(parse(SAMPLE.replace(original, &(title + "x")).as_bytes()).is_err());

        // The second name is read from the nested artist. Keep the spaces
        // in the joining phrase, including the last byte at the boundary.
        let first = "Б".repeat(MAX_FIELD_BYTES / 2);
        let last = "a".repeat(MAX_CREDIT_BYTES - first.len() - " & ".len());
        let data = SAMPLE.replace("A.", &first).replace("Б.", &last);
        let page = parse(data.as_bytes()).unwrap();
        assert_eq!(page.recordings[0].artist, format!("{first} & {last}"));
        assert!(parse(data.replace(" & ", " &  ").as_bytes()).is_err());
    }

    #[test]
    fn kinds_share_one_limit_including_empty_entries_and_late_primary() {
        let sample = |n| SAMPLE.replace(r#""Live","Compilation""#, &vec!["null"; n].join(","));
        let page = parse(sample(MAX_KINDS - 1).as_bytes()).unwrap();
        assert_eq!(page.recordings[0].releases[0].kinds, ["Album"]);
        assert!(parse(sample(MAX_KINDS).as_bytes()).is_err());
    }
}
