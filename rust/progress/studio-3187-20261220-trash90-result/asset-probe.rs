//! Read-only validation of a private original-midi/metadata supplement.
//! The only output is aggregate counts. No source identities are printed.
#![allow(dead_code)]
#[path = "../../crates/neon/src/bundle/manifest.rs"]
mod manifest;
use pianino_midi::{legacy::JsonReader, project_file::sha256};
use std::{fs, io::Read, path::Path};

type Result<T> = std::result::Result<T, String>;

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path).map_err(|_| "input unavailable")?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err("input is not an ordinary bounded file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| "input unavailable")?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "input read failed")?;
    if bytes.len() > limit {
        return Err("input changed beyond bound".into());
    }
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn identity(bytes: &[u8]) -> Result<String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "metadata is not UTF-8")?;
    let mut reader = JsonReader::new(text);
    let mut identity = String::new();
    reader.object(&["Identity"], |reader, key| {
        if key == "Identity" {
            identity = reader.string()?.into_owned();
        } else {
            reader.skip(1)?;
        }
        Ok(())
    })?;
    reader.finish()?;
    Ok(identity)
}

fn run(root: &Path) -> Result<()> {
    let mut midi = 0;
    let mut playable = 0;
    let mut midi_bytes = 0;
    for entry in fs::read_dir(root.join("original-midi")).map_err(|_| "originals unavailable")? {
        let path = entry.map_err(|_| "original entry unavailable")?.path();
        let bytes = read(&path, 128 * 1024 * 1024)?;
        let expected = format!("{}.mid", hex(&sha256(&bytes)));
        if path.file_name().and_then(|name| name.to_str()) != Some(expected.as_str()) {
            return Err("original filename does not match its observed digest".into());
        }
        pianino_midi::validate_source_smf(&bytes).map_err(|_| "source SMF validation failed")?;
        playable += usize::from(pianino_midi::parse(&bytes).is_ok());
        midi += 1;
        midi_bytes += bytes.len();
    }
    let mut primary = 0;
    let mut backups = 0;
    let mut automatic = 0;
    let mut user = 0;
    let mut hidden = 0;
    for entry in fs::read_dir(root.join("metadata")).map_err(|_| "metadata unavailable")? {
        let path = entry.map_err(|_| "metadata entry unavailable")?.path();
        let bytes = read(&path, 32_768)?;
        let identity = identity(&bytes)?;
        let key = hex(&sha256(identity.as_bytes()));
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("invalid metadata name")?;
        let backup = name == format!("{key}.json.bak");
        if !backup && name != format!("{key}.json") {
            return Err("metadata filename does not match its identity".into());
        }
        let parsed = manifest::disk::appearance(&bytes, &identity)?;
        if backup {
            backups += 1;
        } else {
            primary += 1;
            automatic += usize::from(!parsed.auto_cover.is_empty());
            user += usize::from(!parsed.user_cover.is_empty());
            hidden += usize::from(parsed.hidden);
        }
    }
    println!(
        concat!(
            "{{\"source_smf_valid\":{},\"source_midi_bytes\":{},",
            "\"strict_playable\":{},\"archival_only\":{},",
            "\"metadata_primary_valid\":{},\"metadata_backups_valid\":{},",
            "\"identity_filename_matches\":{},\"automatic_cover_references\":{},",
            "\"user_cover_references\":{},\"hidden_covers\":{}}}"
        ),
        midi,
        midi_bytes,
        playable,
        midi - playable,
        primary,
        backups,
        primary + backups,
        automatic,
        user,
        hidden,
    );
    Ok(())
}

fn main() {
    let Some(root) = std::env::args_os().nth(1) else {
        eprintln!("expected private extracted supplement directory");
        std::process::exit(2);
    };
    if let Err(error) = run(Path::new(&root)) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
