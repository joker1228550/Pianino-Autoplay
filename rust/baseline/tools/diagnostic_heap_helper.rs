//! Standalone, opt-in Windows heap ETW calibration and bounded ETL reader.
//! Built with the already installed rustc; it is never linked into Studio.
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(any(windows, test))]
mod schema {
    use std::io;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum HeapKind {
        Alloc,
        Realloc,
        Free,
        Destroy,
        Snapshot,
        Auxiliary,
    }

    // Explicit x64 layouts, not a version <= N fallback. Allocation operation
    // fields are the Microsoft HeapTrace layouts. The actual C25 ETL contains
    // v2 Alloc/Free/Lock/Unlock and v3 Create/Expand/Snapshot records.
    pub fn heap(version: u8, opcode: u8, bytes: usize) -> io::Result<HeapKind> {
        use HeapKind::*;
        let kind = match (version, opcode, bytes) {
            (0, 33, 28 | 32) | (2, 33, 28) => Alloc,
            (0, 34, 44 | 48) | (2, 34, 44) => Realloc,
            (0, 36, 20 | 24) | (2, 36, 20) => Free,
            (0 | 2, 35, 8) => Destroy,
            (0 | 2, 43..=46, 8) => Auxiliary,
            (0, 32, 12) | (0, 37 | 42, 52) | (0, 38, 36) => Auxiliary,
            (3, 32, 36) | (3, 37 | 42, 60) => Auxiliary,
            (3, 38, 64) => Snapshot,
            _ => {
                return Err(io::Error::other(format!(
                    "unsupported heap schema: version={version} opcode={opcode} bytes={bytes}"
                )));
            }
        };
        Ok(kind)
    }

    pub fn stack(version: u8, opcode: u8, bytes: usize) -> io::Result<()> {
        if !matches!(version, 0 | 2)
            || opcode != 32
            || bytes < 24
            || (bytes - 16) % 8 != 0
            || (bytes - 16) / 8 >= 192
        {
            return Err(io::Error::other(format!(
                "unsupported StackWalk schema: version={version} opcode={opcode} bytes={bytes}"
            )));
        }
        Ok(())
    }

    pub fn owner(
        kind: HeapKind,
        data: &[u8],
        header_pid: u32,
        target_pid: u32,
        snapshot_property_pid: Option<u32>,
    ) -> io::Result<()> {
        if target_pid == 0 || header_pid == 0 {
            return Err(io::Error::other("zero heap owner PID"));
        }
        if kind == HeapKind::Snapshot {
            // Snapshot's header can identify a different emitter. Its named
            // ProcessId property must be resolved by native TDH, match the
            // observed x64 field location, and identify this exact child.
            let bytes = data
                .get(36..40)
                .ok_or_else(|| io::Error::other("short snapshot owner"))?;
            let payload_pid = u32::from_le_bytes(bytes.try_into().unwrap());
            if snapshot_property_pid != Some(target_pid) || payload_pid != target_pid {
                return Err(io::Error::other("foreign/unresolved heap snapshot owner"));
            }
        } else if header_pid != target_pid || snapshot_property_pid.is_some() {
            return Err(io::Error::other("foreign heap PID"));
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn observed_x64_versions_are_dispatched_by_exact_operation_and_length() {
            for (version, opcode, bytes, expected) in [
                (2, 33, 28, HeapKind::Alloc),
                (2, 36, 20, HeapKind::Free),
                (2, 43, 8, HeapKind::Auxiliary),
                (2, 44, 8, HeapKind::Auxiliary),
                (3, 32, 36, HeapKind::Auxiliary),
                (3, 37, 60, HeapKind::Auxiliary),
                (3, 38, 64, HeapKind::Snapshot),
            ] {
                assert_eq!(heap(version, opcode, bytes).unwrap(), expected);
                for altered in [bytes - 1, bytes + 1, bytes + 4, 0, 65_535] {
                    assert!(heap(version, opcode, altered).is_err());
                }
            }
        }

        #[test]
        fn unknown_versions_and_operations_are_not_inferred_from_payload_length() {
            for (version, opcode, bytes) in [
                (1, 33, 28),
                (3, 33, 28),
                (255, 33, 28),
                (2, 99, 8),
                (0, 38, 64),
                (2, 38, 64),
                (4, 38, 64),
                (3, 32, 12),
            ] {
                assert!(heap(version, opcode, bytes).is_err());
            }
        }

        #[test]
        fn legacy_and_same_field_allocation_schemas_keep_exact_sizes() {
            for version in [0, 2] {
                assert_eq!(heap(version, 34, 44).unwrap(), HeapKind::Realloc);
                assert_eq!(heap(version, 35, 8).unwrap(), HeapKind::Destroy);
                assert!(heap(version, 34, 28).is_err());
                assert!(heap(version, 35, 16).is_err());
            }
        }

        #[test]
        fn snapshot_requires_both_native_named_property_and_payload_owner() {
            // Exact first Snapshot payload from run 52113634674's helper ETL.
            let data = [
                0, 0, 212, 24, 86, 1, 0, 0, 128, 45, 0, 0, 0, 0, 0, 0, 0, 192, 2, 0, 0, 0, 0, 0, 0,
                144, 17, 0, 0, 0, 0, 0, 0, 0, 0, 0, 192, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 14, 0,
                0, 0, 1, 0, 0, 0, 128, 146, 2, 0, 0, 0, 0, 0,
            ];
            assert_eq!(heap(3, 38, data.len()).unwrap(), HeapKind::Snapshot);
            assert!(owner(HeapKind::Snapshot, &data, 5984, 3264, Some(3264)).is_ok());
            for property in [None, Some(5984), Some(0)] {
                assert!(owner(HeapKind::Snapshot, &data, 5984, 3264, property).is_err());
            }
            assert!(owner(HeapKind::Snapshot, &data, 5984, 3265, Some(3265)).is_err());
            assert!(owner(HeapKind::Snapshot, &data[..39], 5984, 3264, Some(3264)).is_err());
            assert!(owner(HeapKind::Snapshot, &data, 0, 3264, Some(3264)).is_err());
        }

        #[test]
        fn foreign_operation_pid_is_never_relabelled_as_snapshot_metadata() {
            for kind in [
                HeapKind::Alloc,
                HeapKind::Realloc,
                HeapKind::Free,
                HeapKind::Destroy,
                HeapKind::Auxiliary,
            ] {
                assert!(owner(kind, &[0; 64], 77, 77, None).is_ok());
                assert!(owner(kind, &[0; 64], 78, 77, None).is_err());
                assert!(owner(kind, &[0; 64], 78, 77, Some(77)).is_err());
                assert!(owner(kind, &[0; 64], 77, 77, Some(77)).is_err());
            }
        }

        #[test]
        fn stack_versions_alignment_and_frame_cap_remain_strict() {
            assert!(stack(0, 32, 24).is_ok());
            assert!(stack(2, 32, 104).is_ok());
            for (version, opcode, bytes) in [
                (1, 32, 104),
                (3, 32, 104),
                (2, 33, 104),
                (2, 32, 16),
                (2, 32, 103),
                (2, 32, 16 + 192 * 8),
            ] {
                assert!(stack(version, opcode, bytes).is_err());
            }
        }
    }
}

#[cfg(windows)]
mod native {
    use super::schema::{self, HeapKind};
    use std::{
        ffi::c_void,
        fs::File,
        io::{self, BufRead, BufWriter, Write},
        mem::{offset_of, size_of},
        os::windows::ffi::OsStrExt,
        path::Path,
        ptr::{null, null_mut},
        sync::atomic::{AtomicU32, Ordering},
        time::{Duration, Instant},
    };

    const MAX_EVENTS: usize = 1_000_000;
    const MAX_BYTES: usize = 128 * 1024 * 1024;
    const MAX_STACK: usize = 192;

    #[repr(C)]
    struct Function {
        begin: u32,
        end: u32,
        unwind: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn HeapCreate(flags: u32, initial: usize, maximum: usize) -> *mut c_void;
        fn HeapAlloc(heap: *mut c_void, flags: u32, bytes: usize) -> *mut c_void;
        fn HeapFree(heap: *mut c_void, flags: u32, address: *mut c_void) -> i32;
        fn HeapDestroy(heap: *mut c_void) -> i32;
        fn QueryPerformanceCounter(value: *mut i64) -> i32;
        fn QueryPerformanceFrequency(value: *mut i64) -> i32;
        fn GetCurrentThreadId() -> u32;
        fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, history: *mut c_void)
        -> *const Function;
    }

    fn qpc() -> u64 {
        let mut value = 0;
        assert_ne!(unsafe { QueryPerformanceCounter(&mut value) }, 0);
        assert!(value > 0);
        value as u64
    }

    static TAG: AtomicU32 = AtomicU32::new(0);

    #[inline(never)]
    unsafe fn retained_allocation(heap: *mut c_void, size: usize) -> *mut c_void {
        let result = unsafe { HeapAlloc(heap, 0, size) };
        TAG.store(11, Ordering::Relaxed);
        result
    }

    #[inline(never)]
    unsafe fn released_allocation(heap: *mut c_void, size: usize) -> *mut c_void {
        let result = unsafe { HeapAlloc(heap, 0, size) };
        TAG.store(29, Ordering::Relaxed);
        result
    }

    fn extent(pc: usize) -> io::Result<(u64, u64)> {
        let mut base = 0;
        let table = unsafe { RtlLookupFunctionEntry(pc as u64, &mut base, null_mut()) };
        if table.is_null() {
            return Err(io::Error::other(
                "calibration function has no unwind extent",
            ));
        }
        let table = unsafe { &*table };
        let (start, end) = (base + u64::from(table.begin), base + u64::from(table.end));
        if !(start <= pc as u64 && (pc as u64) < end && end - start < 65_536) {
            return Err(io::Error::other("invalid calibration function extent"));
        }
        Ok((start, end))
    }

    struct Heap(*mut c_void);
    impl Heap {
        fn destroy(mut self) -> io::Result<()> {
            if unsafe { HeapDestroy(self.0) } == 0 {
                return Err(io::Error::other("calibration heap destroy failed"));
            }
            self.0 = null_mut();
            Ok(())
        }
    }
    impl Drop for Heap {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { HeapDestroy(self.0) };
            }
        }
    }

    fn calibration() -> io::Result<()> {
        let retained = extent(retained_allocation as *const () as usize)?;
        let released = extent(released_allocation as *const () as usize)?;
        if retained.0 < released.1 && released.0 < retained.1 {
            return Err(io::Error::other("calibration functions were folded"));
        }
        let mut frequency = 0;
        if unsafe { QueryPerformanceFrequency(&mut frequency) } == 0 || frequency <= 0 {
            return Err(io::Error::other("QPC frequency unavailable"));
        }
        println!(
            "{{\"phase\":\"ready\",\"pid\":{},\"tid\":{},\"frequency\":{},\"retained_extent\":[{},{}],\"released_extent\":[{},{}]}}",
            std::process::id(),
            unsafe { GetCurrentThreadId() },
            frequency,
            retained.0,
            retained.1,
            released.0,
            released.1
        );
        io::stdout().flush()?;
        let mut input = io::stdin().lock().lines();
        if input.next().transpose()?.as_deref() != Some("allocate") {
            return Err(io::Error::other("expected bounded allocate command"));
        }
        let heap = Heap(unsafe { HeapCreate(0, 0, 0) });
        if heap.0.is_null() {
            return Err(io::Error::other("private calibration heap unavailable"));
        }
        let mut held = Vec::new();
        let mut records = Vec::new();
        for (size, keep) in [(8193, true), (12289, true), (4097, false)] {
            let before = qpc();
            let address = unsafe {
                if keep {
                    retained_allocation(heap.0, size)
                } else {
                    released_allocation(heap.0, size)
                }
            };
            let after = qpc();
            if address.is_null() {
                return Err(io::Error::other("calibration allocation failed"));
            }
            // The post-allocation stores must have an observable consumer.
            // A never-read atomic was removed in the real optimized MSVC
            // build, leaving two folded tail jumps with no allocating frame.
            // Consume and report the actual tag; the independent reader also
            // checks it. The distinct extent and ETW stack checks stay intact.
            let tag = TAG.swap(0, Ordering::Relaxed);
            if tag != if keep { 11 } else { 29 } {
                return Err(io::Error::other("calibration allocation tag differs"));
            }
            // Touch only the helper's new block, never another process's memory.
            unsafe { address.cast::<u8>().write_volatile(0x51) };
            let freed = !keep;
            if keep {
                held.push(address);
            } else if unsafe { HeapFree(heap.0, 0, address) } == 0 {
                return Err(io::Error::other("calibration free failed"));
            }
            records.push(format!(
                "{{\"address\":{},\"size\":{},\"freed\":{},\"before_qpc\":{},\"after_qpc\":{},\"allocation_tag\":{}}}",
                address as usize, size, freed, before, after, tag
            ));
        }
        println!(
            "{{\"phase\":\"allocated\",\"pid\":{},\"heap\":{},\"blocks\":[{}]}}",
            std::process::id(),
            heap.0 as usize,
            records.join(",")
        );
        io::stdout().flush()?;
        if input.next().transpose()?.as_deref() != Some("release") {
            return Err(io::Error::other("expected bounded release command"));
        }
        for address in held {
            if unsafe { HeapFree(heap.0, 0, address) } == 0 {
                return Err(io::Error::other("retained calibration free failed"));
            }
        }
        heap.destroy()?;
        println!("{{\"phase\":\"released\",\"pid\":{}}}", std::process::id());
        io::stdout().flush()?;
        Ok(())
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(C)]
    struct Guid {
        a: u32,
        b: u16,
        c: u16,
        d: [u8; 8],
    }
    const HEAP: Guid = Guid {
        a: 0x222962ab,
        b: 0x6180,
        c: 0x4b88,
        d: [0xa8, 0x25, 0x34, 0x6b, 0x75, 0xf2, 0xa2, 0x4a],
    };
    const STACK: Guid = Guid {
        a: 0xdef2fe46,
        b: 0x7bd6,
        c: 0x4b80,
        d: [0xbd, 0x94, 0xf5, 0x7f, 0xe2, 0x0d, 0x0c, 0xe3],
    };
    const META: Guid = Guid {
        a: 0x68fdd900,
        b: 0x4a3e,
        c: 0x11d1,
        d: [0x84, 0xf4, 0x00, 0x00, 0xf8, 0x04, 0x64, 0xe3],
    };

    #[repr(C)]
    struct Descriptor {
        id: u16,
        version: u8,
        channel: u8,
        level: u8,
        opcode: u8,
        task: u16,
        keyword: u64,
    }
    #[repr(C)]
    struct EventHeader {
        size: u16,
        kind: u16,
        flags: u16,
        property: u16,
        tid: u32,
        pid: u32,
        timestamp: i64,
        provider: Guid,
        descriptor: Descriptor,
        cpu_time: u64,
        activity: Guid,
    }
    #[repr(C)]
    struct Extended {
        reserved: u16,
        kind: u16,
        linkage: u16,
        size: u16,
        data: u64,
    }
    #[repr(C)]
    struct Event {
        header: EventHeader,
        buffer: u32,
        extended_count: u16,
        length: u16,
        extended: *const Extended,
        data: *const u8,
        context: *mut c_void,
    }
    #[repr(C)]
    struct Property {
        name: u64,
        index: u32,
        reserved: u32,
    }
    #[link(name = "tdh")]
    unsafe extern "system" {
        fn TdhGetPropertySize(
            event: *const Event,
            contexts: u32,
            context: *const c_void,
            count: u32,
            properties: *const Property,
            size: *mut u32,
        ) -> u32;
        fn TdhGetProperty(
            event: *const Event,
            contexts: u32,
            context: *const c_void,
            count: u32,
            properties: *const Property,
            size: u32,
            output: *mut u8,
        ) -> u32;
    }

    fn snapshot_process(event: &Event) -> io::Result<u32> {
        // Native TDH resolves the named ProcessId from the installed event
        // metadata. A matching integer at a guessed offset is insufficient.
        let name: Vec<u16> = "ProcessId".encode_utf16().chain(Some(0)).collect();
        let property = Property {
            name: name.as_ptr() as u64,
            index: u32::MAX,
            reserved: 0,
        };
        let mut size = 0;
        let code = unsafe { TdhGetPropertySize(event, 0, null(), 1, &property, &mut size) };
        if code != 0 || size != 4 {
            return Err(io::Error::other(format!(
                "snapshot ProcessId property unavailable: code={code} bytes={size}"
            )));
        }
        let mut bytes = [0; 4];
        let code = unsafe { TdhGetProperty(event, 0, null(), 1, &property, 4, bytes.as_mut_ptr()) };
        if code != 0 {
            return Err(io::Error::other(format!(
                "snapshot ProcessId read failed: {code}"
            )));
        }
        Ok(u32::from_le_bytes(bytes))
    }
    #[repr(C)]
    struct LogHeader {
        buffer_size: u32,
        version: u32,
        provider_version: u32,
        processors: u32,
        end_time: i64,
        resolution: u32,
        maximum_file: u32,
        mode: u32,
        written: u32,
        start_buffers: u32,
        pointer_size: u32,
        events_lost: u32,
        cpu_mhz: u32,
        logger: *mut u16,
        file: *mut u16,
        timezone: [u8; 172],
        boot: i64,
        frequency: i64,
        start: i64,
        clock: u32,
        buffers_lost: u32,
    }
    #[repr(C)]
    struct Log {
        file: *mut u16,
        logger: *mut u16,
        current_time: i64,
        read: u32,
        mode: u32,
        event: [u64; 11],
        header: LogHeader,
        buffer_callback: Option<unsafe extern "system" fn(*mut Log) -> u32>,
        buffer_size: u32,
        filled: u32,
        events_lost_unused: u32,
        callback: Option<unsafe extern "system" fn(*mut Event)>,
        kernel: u32,
        context: *mut c_void,
    }
    const _: () = {
        assert!(size_of::<EventHeader>() == 80 && size_of::<Extended>() == 16);
        assert!(size_of::<Event>() == 112 && offset_of!(Event, data) == 96);
        assert!(size_of::<Property>() == 16 && offset_of!(Property, index) == 8);
        assert!(size_of::<LogHeader>() == 280 && size_of::<Log>() == 448);
        assert!(offset_of!(Log, header) == 120 && offset_of!(Log, callback) == 424);
    };

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenTraceW(log: *mut Log) -> u64;
        fn ProcessTrace(
            handles: *const u64,
            count: u32,
            start: *const c_void,
            end: *const c_void,
        ) -> u32;
        fn CloseTrace(handle: u64) -> u32;
    }

    struct Reader {
        output: BufWriter<File>,
        pid: u32,
        count: usize,
        bytes: usize,
        heaps: usize,
        snapshots: usize,
        stacks: usize,
        metadata: usize,
        error: Option<String>,
        started: Instant,
    }
    impl Reader {
        fn emit(&mut self, line: String) -> io::Result<()> {
            if self.bytes + line.len() + 1 > MAX_BYTES {
                return Err(io::Error::other("decoded byte cap"));
            }
            self.output.write_all(line.as_bytes())?;
            self.output.write_all(b"\n")?;
            self.bytes += line.len() + 1;
            Ok(())
        }
        fn record(&mut self, event: &Event) -> io::Result<()> {
            self.count += 1;
            if self.count > MAX_EVENTS || self.started.elapsed() > Duration::from_secs(45) {
                return Err(io::Error::other("ETL reader event/time cap"));
            }
            let h = &event.header;
            if h.provider == META {
                self.metadata += 1;
                return Ok(());
            }
            if h.provider != HEAP && h.provider != STACK {
                return Err(io::Error::other(format!(
                    "unexpected provider {:08x}-{:04x}-{:04x}",
                    h.provider.a, h.provider.b, h.provider.c
                )));
            }
            if event.data.is_null() || h.flags & 0x20 != 0 {
                return Err(io::Error::other(format!(
                    "unsupported event pointer/layout: provider={:08x} version={} opcode={} flags={:#x} bytes={}",
                    h.provider.a, h.descriptor.version, h.descriptor.opcode, h.flags, event.length
                )));
            }
            let data = unsafe { std::slice::from_raw_parts(event.data, event.length as usize) };
            let read64 = |offset: usize| -> io::Result<u64> {
                data.get(offset..offset + 8)
                    .map(|v| u64::from_le_bytes(v.try_into().unwrap()))
                    .ok_or_else(|| io::Error::other("short heap event"))
            };
            if h.provider == STACK {
                schema::stack(h.descriptor.version, h.descriptor.opcode, data.len())?;
                let pid = u32::from_le_bytes(data[8..12].try_into().unwrap());
                let tid = u32::from_le_bytes(data[12..16].try_into().unwrap());
                if pid != self.pid || tid == 0 {
                    return Err(io::Error::other("foreign stack PID"));
                }
                let frames = frames(&data[16..])?;
                self.stacks += 1;
                return self.emit(format!("{{\"kind\":\"stack\",\"pid\":{pid},\"tid\":{tid},\"qpc\":{},\"frames\":{frames}}}", read64(0)?));
            }
            let kind = schema::heap(h.descriptor.version, h.descriptor.opcode, data.len())?;
            let snapshot_pid = if kind == HeapKind::Snapshot {
                Some(snapshot_process(event)?)
            } else {
                None
            };
            schema::owner(kind, data, h.pid, self.pid, snapshot_pid)?;
            if h.tid == 0 || h.timestamp <= 0 {
                return Err(io::Error::other("invalid heap thread/clock"));
            }
            self.heaps += 1;
            if kind == HeapKind::Snapshot {
                self.snapshots += 1;
            }
            let heap = read64(0)?;
            if heap == 0 {
                return Err(io::Error::other("zero heap handle"));
            }
            let payload = match kind {
                HeapKind::Alloc => format!(
                    "\"kind\":\"alloc\",\"address\":{},\"size\":{}",
                    read64(16)?,
                    read64(8)?
                ),
                HeapKind::Realloc => format!(
                    "\"kind\":\"realloc\",\"address\":{},\"old_address\":{},\"size\":{},\"old_size\":{}",
                    read64(8)?,
                    read64(16)?,
                    read64(24)?,
                    read64(32)?
                ),
                HeapKind::Free => {
                    format!("\"kind\":\"free\",\"address\":{}", read64(8)?)
                }
                HeapKind::Destroy => "\"kind\":\"destroy\"".into(),
                HeapKind::Snapshot | HeapKind::Auxiliary => return Ok(()),
            };
            let mut stack = "[]".to_owned();
            if event.extended_count > 64 || (event.extended_count != 0 && event.extended.is_null())
            {
                return Err(io::Error::other("extended event bound"));
            }
            if event.extended_count != 0 {
                for item in unsafe {
                    std::slice::from_raw_parts(event.extended, event.extended_count as usize)
                } {
                    if item.kind == 6 {
                        if stack != "[]"
                            || item.data == 0
                            || item.size < 16
                            || item.size as usize > 8 + MAX_STACK * 8
                        {
                            return Err(io::Error::other("extended stack layout"));
                        }
                        let bytes = unsafe {
                            std::slice::from_raw_parts(item.data as *const u8, item.size as usize)
                        };
                        stack = frames(&bytes[8..])?;
                    } else if matches!(item.kind, 5 | 12 | 13) {
                        return Err(io::Error::other("unsupported cached/32-bit stack"));
                    }
                }
            }
            self.emit(format!(
                "{{{payload},\"pid\":{},\"tid\":{},\"qpc\":{},\"heap\":{heap},\"frames\":{stack}}}",
                h.pid, h.tid, h.timestamp
            ))
        }
    }

    fn frames(bytes: &[u8]) -> io::Result<String> {
        if bytes.is_empty() || bytes.len() % 8 != 0 || bytes.len() / 8 >= MAX_STACK {
            return Err(io::Error::other("empty, truncated or oversized stack"));
        }
        let mut result = Vec::new();
        for value in bytes.chunks_exact(8) {
            let address = u64::from_le_bytes(value.try_into().unwrap());
            if address == 0 {
                return Err(io::Error::other("zero stack address"));
            }
            result.push(address.to_string());
        }
        Ok(format!("[{}]", result.join(",")))
    }

    unsafe extern "system" fn callback(event: *mut Event) {
        if event.is_null() {
            return;
        }
        let event = unsafe { &*event };
        if event.context.is_null() {
            return;
        }
        let reader = unsafe { &mut *event.context.cast::<Reader>() };
        if reader.error.is_some() {
            return;
        }
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.record(event)));
        match result {
            Ok(Ok(())) => (),
            Ok(Err(error)) => reader.error = Some(error.to_string()),
            Err(_) => reader.error = Some("ETL callback panicked".into()),
        }
    }
    unsafe extern "system" fn buffer(log: *mut Log) -> u32 {
        if log.is_null() {
            return 0;
        }
        let log = unsafe { &*log };
        if log.context.is_null() {
            return 0;
        }
        let reader = unsafe { &mut *log.context.cast::<Reader>() };
        u32::from(reader.error.is_none() && reader.started.elapsed() <= Duration::from_secs(45))
    }

    fn decode(path: &Path, pid: u32, output: &Path) -> io::Result<()> {
        if pid == 0 || path.metadata()?.len() > 256 * 1024 * 1024 {
            return Err(io::Error::other("invalid ETL PID/size"));
        }
        let mut name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut reader = Reader {
            output: BufWriter::new(File::create_new(output)?),
            pid,
            count: 0,
            bytes: 0,
            heaps: 0,
            snapshots: 0,
            stacks: 0,
            metadata: 0,
            error: None,
            started: Instant::now(),
        };
        let mut log: Log = unsafe { std::mem::zeroed() };
        log.file = name.as_mut_ptr();
        log.mode = 0x1000_1000; // EVENT_RECORD | RAW_TIMESTAMP, never REAL_TIME.
        log.callback = Some(callback);
        log.buffer_callback = Some(buffer);
        log.context = (&mut reader as *mut Reader).cast();
        let handle = unsafe { OpenTraceW(&mut log) };
        if handle == u64::MAX {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            if log.kernel != 0
                || log.header.pointer_size != 8
                || log.header.events_lost != 0
                || log.header.buffers_lost != 0
                || log.header.end_time == 0
                || log.header.clock != 1
                || log.header.frequency <= 0
            {
                return Err(io::Error::other(
                    "kernel/unfinished/lost/unsupported ETL header",
                ));
            }
            reader.emit(format!("{{\"kind\":\"header\",\"pid\":{pid},\"events_lost\":{},\"buffers_lost\":{},\"clock\":{},\"frequency\":{},\"start_filetime\":{},\"end_filetime\":{}}}",
                log.header.events_lost, log.header.buffers_lost, log.header.clock,
                log.header.frequency, log.header.start, log.header.end_time))?;
            let code = unsafe { ProcessTrace(&handle, 1, null(), null()) };
            if let Some(error) = reader.error.take() {
                return Err(io::Error::other(error));
            }
            if code != 0 || reader.heaps == 0 {
                return Err(io::Error::other(format!(
                    "ProcessTrace failed/empty: {code}"
                )));
            }
            reader.emit(format!("{{\"kind\":\"complete\",\"events\":{},\"heap_events\":{},\"stack_events\":{},\"metadata_events\":{},\"owned_snapshot_events\":{},\"snapshot_properties_verified\":{}}}",
                reader.count, reader.heaps, reader.stacks, reader.metadata, reader.snapshots, reader.snapshots))?;
            reader.output.flush()
        })();
        let closed = unsafe { CloseTrace(handle) };
        result?;
        if closed != 0 {
            return Err(io::Error::other("CloseTrace failed"));
        }
        Ok(())
    }

    pub fn run() -> io::Result<()> {
        let args: Vec<_> = std::env::args_os().collect();
        if args.len() == 2 && args[1] == "calibrate" {
            calibration()
        } else if args.len() == 5 && args[1] == "decode" {
            let pid = args[3]
                .to_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| io::Error::other("invalid PID"))?;
            decode(Path::new(&args[2]), pid, Path::new(&args[4]))
        } else {
            Err(io::Error::other(
                "expected calibrate or decode ETL PID OUTPUT",
            ))
        }
    }
}

fn main() {
    #[cfg(windows)]
    if let Err(error) = native::run() {
        eprintln!("heap diagnostic refused: {error}");
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    {
        eprintln!("heap diagnostic requires native Windows x64");
        std::process::exit(1);
    }
}
