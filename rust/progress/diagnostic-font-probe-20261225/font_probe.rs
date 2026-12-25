//! Test-only observation of the exact native release, never a release retry.
//! The dedicated workflow records this module and the complete source patch.
use super::*;

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectType(object: Handle) -> u32;
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
    fn GdiFlush() -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetGuiResources(process: isize, flags: u32) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn GetCurrentThreadId() -> u32;
}

struct Snapshot {
    type_before_flush: u32,
    flush_result: i32,
    type_after_flush: u32,
    object_bytes: i32,
    // LOGFONTW is 92 bytes aligned to four bytes. Raw initialized words
    // retain every requested attribute without a lossy text conversion.
    logfont_words: [u32; 23],
    gdi_handles: u32,
}

impl Snapshot {
    fn take(font: Handle) -> Self {
        let mut logfont_words = [0u32; 23];
        // SAFETY: GDI receives exactly 92 writable, four-byte-aligned bytes.
        // Invalid/deleted handles are legitimate queries returning zero.
        unsafe {
            let type_before_flush = GetObjectType(font);
            let flush_result = GdiFlush();
            Self {
                type_before_flush,
                flush_result,
                type_after_flush: GetObjectType(font),
                object_bytes: GetObjectW(font, 92, logfont_words.as_mut_ptr().cast()),
                logfont_words,
                gdi_handles: GetGuiResources(GetCurrentProcess() as isize, 0),
            }
        }
    }

    fn json(&self) -> String {
        format!(
            "{{\"type_before_flush\":{},\"flush_result\":{},\"type_after_flush\":{},\"object_bytes\":{},\"logfont_words\":{:?},\"gdi_handles\":{}}}",
            self.type_before_flush,
            self.flush_result,
            self.type_after_flush,
            self.object_bytes,
            self.logfont_words,
            self.gdi_handles
        )
    }
}

fn release_observed(event: &str, font: Handle, serial: usize) {
    let before = Snapshot::take(font);
    // This is the one original DeleteObject call. Observation never retries,
    // steals a DC, changes a control's font or performs replacement cleanup.
    let deleted = unsafe { DeleteObject(font) };
    let after = Snapshot::take(font);
    eprintln!(
        "PIANINO_FONT_PROBE {{\"event\":\"{event}\",\"thread_id\":{},\"font\":{font},\"serial\":{serial},\"delete_result\":{deleted},\"before\":{},\"after\":{}}}",
        unsafe { GetCurrentThreadId() },
        before.json(),
        after.json()
    );
}

pub(super) fn release(font: Handle, serial: usize) {
    release_observed("panel-drop", font, serial);
}

pub(super) fn standalone_control() {
    for index in 0..2 {
        // Two different LOGFONT values, neither selected into any DC. These
        // controls execute on the scenario's actual private UI thread.
        let before_create = unsafe { GetGuiResources(GetCurrentProcess() as isize, 0) };
        let font = unsafe {
            CreateFontW(
                -37 - index,
                5 + index,
                137 + index,
                173 + index,
                463 + index,
                1,
                1,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            )
        };
        eprintln!(
            "PIANINO_FONT_PROBE {{\"event\":\"control-created\",\"index\":{index},\"font\":{font},\"gdi_before_create\":{before_create}}}"
        );
        // A failed control is reported, not promoted to a product verdict.
        if font != 0 {
            release_observed("standalone", font, index as usize);
        }
    }
}
