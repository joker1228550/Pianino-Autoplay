//! Opt-in peer of LegacyVirtualProbe.cs. The workflow compares both JSON
//! receipts and pins the verified C# source, corpus, and probe hashes.
use super::*;
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
};

const CASES: &str = include_str!("oracle-cases.tsv");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn text(raw: &str) -> Option<String> {
    if raw == "-" {
        return None;
    }
    assert!(raw.is_ascii() && raw.len().is_multiple_of(2));
    Some(
        String::from_utf8(
            (0..raw.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).unwrap())
                .collect(),
        )
        .unwrap(),
    )
}

fn number(raw: &str) -> Option<u32> {
    (raw != "-").then(|| raw.parse().unwrap())
}

fn rows() -> Vec<String> {
    let mut lines = CASES.lines();
    assert_eq!(
        lines.next().unwrap(),
        "id\traw_hex\tdifficulty_hex\tduration_ms\ttempo"
    );
    let rows: Vec<_> = lines
        .map(|line| {
            let row: Vec<_> = line.split('\t').collect();
            assert_eq!(row.len(), 5);
            assert!(row[0].bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'));
            let raw = text(row[1]).unwrap();
            let difficulty = text(row[2]);
            let duration = number(row[3]);
            let tempo = number(row[4]);
            let c = convert(&raw, difficulty.as_deref(), duration, tempo, &AtomicBool::new(false)).unwrap();
            let duration_json = duration.map_or_else(|| "null".into(), |n| n.to_string());
            let tempo_json = tempo.map_or_else(|| "null".into(), |n| n.to_string());
            format!(
                concat!(
                    "{{\"id\":\"{}\",\"raw_hex\":\"{}\",\"difficulty_hex\":\"{}\",",
                    "\"duration_ms\":{},\"tempo\":{},\"notation_hex\":\"{}\",",
                    "\"chords\":{},\"fast_groups\":{},\"pauses\":{},\"skipped\":{},",
                    "\"normal_events\":{},\"fast_events\":{},\"pause_weight_bits\":\"{:016x}\",",
                    "\"speed_suggestion_applied\":{},\"normal_ms\":{},\"fast_ms\":{},\"bpm\":{},",
                    "\"short_ms\":{},\"long_ms\":{},\"extended_ms\":{},\"delay_source_hex\":\"{}\"}}"
                ),
                row[0], row[1], row[2], duration_json, tempo_json, hex(c.notation.as_bytes()),
                c.stats.chords, c.stats.fast_groups, c.stats.pauses, c.stats.skipped,
                c.stats.normal_events, c.stats.fast_events, c.stats.pause_weight.to_bits(),
                c.speed_suggestion_applied, c.normal_ms, c.fast_ms, c.bpm, c.short_ms,
                c.long_ms, c.extended_ms,
                if c.speed_suggestion_applied { hex(c.delay_source.as_bytes()) } else { String::new() }
            )
        })
        .collect();
    assert_eq!(rows.len(), 24);
    rows
}

#[test]
fn oracle_corpus_remains_convertible() {
    let receipt = rows().join(",");
    assert!(receipt.contains("\"id\":\"utf16-skipped\""));
    assert!(receipt.contains("\"id\":\"zero-duration-suppresses-tempo\""));
}

#[test]
#[ignore = "requires the isolated pinned .NET Virtual Piano oracle workflow"]
fn native_legacy_oracle() {
    let directory = PathBuf::from(
        std::env::var_os("PIANINO_CATALOG_VIRTUAL_ORACLE_DIR").expect("isolated oracle directory"),
    );
    assert!(directory.is_absolute() && directory.is_dir());
    let input = directory.join("oracle-cases.tsv");
    let original = fs::read(&input).unwrap();
    let before = fs::metadata(&input).unwrap().modified().unwrap();
    assert_eq!(original, CASES.as_bytes());
    let probe_hash = hex(&sha256(
        &fs::read(std::env::current_exe().unwrap()).unwrap(),
    ));
    let receipt = format!(
        concat!(
            "{{\"schema\":\"pianino.catalog-virtual.native.v1\",",
            "\"source_sha256\":\"c532d06d5f07f67c7e2acb12cfc981e9b4db9726257a1e2e741f81dc40d451e5\",",
            "\"input_sha256\":\"{}\",\"probe_sha256\":\"{}\",\"cases\":[{}],",
            "\"source_unchanged\":true,\"default_normal_ms\":200,\"default_fast_ms\":100,",
            "\"live_network\":false,\"physical_audio\":false,\"physical_input\":false}}\n"
        ),
        hex(&sha256(&original)),
        probe_hash,
        rows().join(",")
    );
    assert_eq!(fs::read(&input).unwrap(), original);
    assert_eq!(fs::metadata(&input).unwrap().modified().unwrap(), before);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("catalog-virtual-native.json"))
        .unwrap();
    file.write_all(receipt.as_bytes()).unwrap();
    file.sync_all().unwrap();
    println!("CATALOG_VIRTUAL_NATIVE_PASS cases=24");
}
