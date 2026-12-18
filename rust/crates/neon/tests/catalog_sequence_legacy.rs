//! A tiny opt-in probe for the already compiled, pinned .NET reference lab.
//! Raw source events are compared with legacy MidiEvents, never TimedNotes.

use pianino_midi::project_file::sha256;
use pianino_neon::catalog_sequence::{self, Error};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
#[ignore = "requires the isolated pinned .NET catalog oracle workflow"]
fn catalog_sequence_native_oracle() {
    let directory = PathBuf::from(
        std::env::var_os("PIANINO_CATALOG_SEQUENCE_ORACLE_DIR").expect("isolated oracle directory"),
    );
    assert!(directory.is_absolute() && directory.is_dir());
    let probe_hash = hex(&sha256(
        &fs::read(std::env::current_exe().unwrap()).unwrap(),
    ));
    for (bpm, digest) in [
        (
            120,
            "6c975efab5714e6d49da2ef5c8f6b2eff2d6dc5fc9f573631fc4cd471cbb95f9",
        ),
        (
            110,
            "3a24eaab9fb1337c283605afa3677371f9a70ffa61f397e9688cb439e4812db1",
        ),
    ] {
        oracle_case(&directory.join(bpm.to_string()), digest, &probe_hash);
    }
}

fn oracle_case(directory: &Path, digest: &str, probe_hash: &str) {
    let source_path = directory.join("original.sequence");
    let original = fs::read(&source_path).unwrap();
    let before = fs::metadata(&source_path).unwrap().modified().unwrap();
    assert_eq!(original.len(), 46);
    let source_hash = hex(&sha256(&original));
    assert_eq!(source_hash, digest);
    let source: Arc<[u8]> = original.into();
    let parsed = catalog_sequence::decode(source.clone(), &AtomicBool::new(false)).unwrap();
    assert!(Arc::ptr_eq(&source, &parsed.original));
    assert_eq!(
        catalog_sequence::decode(source.clone(), &AtomicBool::new(true)),
        Err(Error::Cancelled)
    );
    assert!(matches!(
        catalog_sequence::decode(Arc::from([0x12_u8, 0x40, 0x08]), &AtomicBool::new(false)),
        Err(Error::Protobuf { .. })
    ));
    let events: Vec<_> = parsed
        .events
        .iter()
        .map(|event| {
            format!(
                "{{\"time_ms\":{},\"time_ms_bits\":\"{:016x}\",\"status\":{},\"data1\":{},\"data2\":{}}}",
                event.time_ms, event.time_ms.to_bits(), event.status, event.data1, event.data2
            )
        })
        .collect();
    let receipt = format!(
        concat!(
            "{{\"schema\":\"pianino.catalog-sequence.native.v1\",",
            "\"source_sha256\":\"{}\",\"original_bytes\":{},",
            "\"base_bpm\":{},\"native_notes\":{},\"duration_ms\":{},\"duration_ms_bits\":\"{:016x}\",",
            "\"raw_events\":[{}],\"native_probe_sha256\":\"{}\",",
            "\"canceled_refused\":true,\"malformed_refused\":true,",
            "\"source_unchanged\":true,\"live_network\":false,",
            "\"physical_audio\":false,\"physical_input\":false}}\n"
        ),
        source_hash,
        source.len(),
        parsed.base_bpm,
        parsed.notes.len(),
        parsed.duration_ms,
        parsed.duration_ms.to_bits(),
        events.join(","),
        probe_hash
    );
    assert_eq!(&fs::read(&source_path).unwrap()[..], &*source);
    assert_eq!(
        fs::metadata(&source_path).unwrap().modified().unwrap(),
        before
    );
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("catalog-sequence-native.json"))
        .unwrap();
    file.write_all(receipt.as_bytes()).unwrap();
    file.sync_all().unwrap();
    println!(
        "CATALOG_SEQUENCE_NATIVE_PASS source={source_hash} notes={} events={}",
        parsed.notes.len(),
        parsed.events.len()
    );
}
