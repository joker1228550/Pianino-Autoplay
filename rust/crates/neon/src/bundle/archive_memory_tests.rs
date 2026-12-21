//! Studio-only memory measurement. Shared ZIP tests also compile directly
//! into the standalone Setup supervisor, which intentionally has no MIDI
//! project hashing or full application dependency.
use super::zip::{PreparedStore, tests::previous_library_write};
use std::{collections::BTreeMap, io::Write, sync::atomic::AtomicBool};

const MIB: usize = 1024 * 1024;

#[cfg(target_os = "linux")]
fn peak_working_bytes() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmHWM:")
                .and_then(|value| value.split_whitespace().next())
        })
        .unwrap()
        .parse::<u64>()
        .unwrap()
        * 1024
}

#[cfg(windows)]
fn peak_working_bytes() -> u64 {
    #[repr(C)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak_working: usize,
        working: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_nonpaged_pool: usize,
        nonpaged_pool: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            data: *mut Counters,
            cb: u32,
        ) -> i32;
    }
    // SAFETY: initialized writable PROCESS_MEMORY_COUNTERS with exact size.
    let mut data: Counters = unsafe { std::mem::zeroed() };
    data.cb = std::mem::size_of::<Counters>() as u32;
    let cb = data.cb;
    assert_ne!(
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut data, cb) },
        0
    );
    data.peak_working as u64
}

#[cfg(any(target_os = "linux", windows))]
#[test]
#[ignore = "separate process for each actual 128 MiB memory measurement"]
fn measured_archive_export_peak_memory() {
    use pianino_midi::project_file::sha256_reader;
    use std::{fs::File, time::Instant};

    let mode = std::env::var("PIANINO_ARCHIVE_MEMORY_MODE").unwrap();
    let target = std::env::var_os("PIANINO_ARCHIVE_MEMORY_OUTPUT").unwrap();
    let stop = AtomicBool::new(false);
    let mut files = BTreeMap::from([("library.json".into(), b"{}".to_vec())]);
    for i in 0..8 {
        files.insert(format!("originals/{i:064x}.mid"), vec![i as u8; 16 * MIB]);
    }
    let start = Instant::now();
    let mut out = File::options()
        .create_new(true)
        .write(true)
        .open(&target)
        .unwrap();
    let len = if mode == "previous" {
        let bytes = previous_library_write(&files).unwrap();
        out.write_all(&bytes).unwrap();
        std::hint::black_box(&files);
        bytes.len()
    } else {
        assert_eq!(mode, "stream");
        let plan = PreparedStore::new(files, &stop).unwrap();
        plan.write_to(&mut out).unwrap();
        plan.len()
    };
    out.sync_all().unwrap();
    drop(out);
    let elapsed = start.elapsed().as_nanos();
    let hash = sha256_reader(File::open(&target).unwrap(), &stop).unwrap();
    let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(std::fs::metadata(&target).unwrap().len(), len as u64);
    println!(
        "ARCHIVE_MEMORY mode={mode} bytes={len} sha256={hash} peak_working_bytes={} elapsed_ns={elapsed}",
        peak_working_bytes()
    );
}
