//! Test-only fixtures shared by the Assist and history native regressions.
//! Uses an original synthetic chord exercise and two-sample instrument bank.
//! No audio endpoint, game input, download or user profile is opened.
use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: Handle, bytes: i32, value: *mut std::ffi::c_void) -> i32;
}

pub(super) type Subclass = extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;
#[link(name = "comctl32")]
unsafe extern "system" {
    pub(super) fn SetWindowSubclass(hwnd: Handle, proc: Subclass, id: usize, data: usize) -> i32;
    pub(super) fn RemoveWindowSubclass(hwnd: Handle, proc: Subclass, id: usize) -> i32;
    pub(super) fn DefSubclassProc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
}

pub(super) fn font_bytes(font: Handle) -> usize {
    let mut logfont = [0u32; 23];
    // An independent GDI query observes the actual LOGFONTW allocation.
    unsafe { GetObjectW(font, 92, logfont.as_mut_ptr().cast()).max(0) as usize }
}

pub(super) struct Owner(pub(super) Handle);
impl Owner {
    pub(super) fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Modal lifetime owner").as_ptr(),
                0x00cf0000,
                0,
                0,
                400,
                300,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        Self(hwnd)
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        super::assist_settings::close_all();
        super::practice_history::close_all();
        modal_owner::drain();
        unsafe { DestroyWindow(self.0) };
        modal_owner::owner_destroyed(self.0);
    }
}

fn bank() -> std::sync::Arc<Bank> {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for n in [first, last, first, low, high, -1, -1, 2] {
                bytes.extend(n.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            bytes.extend(100_i16.to_le_bytes());
            bytes.extend((-100_i16).to_le_bytes());
        }
    }
    std::sync::Arc::new(Bank::decode(&bytes).unwrap())
}

pub(super) fn app() -> App {
    let project = crate::training::history_owner_tests::source_project();
    let path = std::env::temp_dir().join("pianino-modal-lifetime-synthetic.mid");
    let chart = Chart::new(project.song());
    let duration = chart.notes.iter().map(|note| note.end).max().unwrap_or(0);
    App {
        studio: studio_mode::State::default(),
        notifications: notifications::Service::new(true),
        notice_observer: notice_bridge::Observer::default(),
        updates_warning: None,
        player: crate::runtime::idle_player_fixture(),
        calibration: calibrate::Panel::default(),
        midi: rehearsal::Panel::new(path.clone(), true),
        sound: sound::Panel::new(path.clone()),
        game: crate::win::game::Panel::new(path.clone()),
        book: crate::notes::Book::read(&path, project.bytes()).unwrap(),
        loading: document::Loading::default(),
        bank: bank(),
        pending: None,
        audition: None,
        practice: None,
        selected_skill: None,
        saved_review_visit: None,
        selection_learning_visit: None,
        manual: None,
        focused: true,
        layer: layer::Layer::default(),
        placement: Placement::from_stored(crate::desktop_settings::Hud::default()),
        overlay: canvas::overlay::Storage::default(),
        hud_error: None,
        hud_layer_error: crate::hud::LayerError::default(),
        import: None,
        catalog: None,
        catalog_download: None,
        catalog_library_revision: 0,
        data: None,
        countdown: 0,
        cache: canvas::Cache::default(),
        chart,
        title: "Synthetic modal lifetime".into(),
        keys: sc::Bindings::default(),
        preferences: None,
        desktop: desktop_settings::State::new(true),
        appearance: crate::appearance_settings::State::new(),
        piano_edit: None,
        binding_error: None,
        trial: None,
        history: versions::History::new(true),
        music: None,
        retired_music_scan: None,
        cover_lane: music::covers::CoverLane::default(),
        quick_music: music::quick::State::new(true),
        music_link: None,
        last_import: None,
        keyboard: keys::Mapping::Studio,
        shifts: 0,
        duration,
        ci: true,
        measure_full_scan: false,
        painted_text_bytes: 0,
        text_input_start: None,
        text_paint_ns: 0,
        polling: false,
        hover: None,
        focus: None,
        state: Phase::Ready,
        frame: 0,
        scrub_frame: None,
        diagnostic: None,
        pressed: None,
    }
}
