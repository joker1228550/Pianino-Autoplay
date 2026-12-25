//! Normal Panel selection/admission around the existing owned-target probe.
//! Commands use the real handler; the consent dialog receives native BM_CLICK.
//! This is not a physical mouse/keyboard or game acceptance test.
use super::*;
use crate::win::game::acapella::{ARM_MANUAL, LIVE_STOP, Page, Panel, SHOW_LIVE, TARGET, picker};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindow(hwnd: Handle, command: u32) -> Handle;
    fn GetParent(hwnd: Handle) -> Handle;
    fn GetClassNameW(hwnd: Handle, text: *mut u16, count: i32) -> i32;
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnumThreadWindows(
        thread: u32,
        callback: extern "system" fn(Handle, isize) -> i32,
        value: isize,
    ) -> i32;
    fn SendMessageTimeoutW(
        hwnd: Handle,
        message: u32,
        wp: usize,
        lp: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    fn EnumChildWindows(
        hwnd: Handle,
        callback: extern "system" fn(Handle, isize) -> i32,
        value: isize,
    ) -> i32;
}

const CAPTION: &str = "Игра · Вручную без MP3";

#[derive(Default)]
struct Consent {
    owner: Handle,
    choice: usize,
    target: String,
    dialog: Handle,
    button: Handle,
    owner_pid: u32,
    owner_tid: u32,
    dialog_pid: u32,
    dialog_tid: u32,
    default_id: usize,
    visible: bool,
    identity: bool,
    prompt: String,
    prompt_matches: bool,
    clicked: usize,
    index: usize,
    error: Option<&'static str>,
    // WM_GETTEXT buffers must remain stable even if a bounded send times out.
    // The result is retained until the UI thread has left MessageBox and joined
    // the observer, so an in-flight native read cannot outlive its storage.
    buffers: Vec<Box<[u16]>>,
}

fn native_class(hwnd: Handle) -> String {
    let mut value = [0u16; 80];
    let size = unsafe { GetClassNameW(hwnd, value.as_mut_ptr(), value.len() as i32) };
    if size <= 0 || size as usize >= value.len() - 1 {
        return String::new();
    }
    String::from_utf16_lossy(&value[..size as usize])
}

fn bounded_message(hwnd: Handle, message: u32, wp: usize, lp: isize) -> Option<usize> {
    let mut value = 0;
    // BLOCK | ABORTIFHUNG | ERRORONEXIT. No unbounded cross-thread SendMessage.
    (unsafe { SendMessageTimeoutW(hwnd, message, wp, lp, 0x23, 250, &mut value) } != 0)
        .then_some(value)
}

fn bounded_text(request: &mut Consent, hwnd: Handle) -> String {
    let index = request.buffers.len();
    let mut value = vec![0u16; 4096].into_boxed_slice();
    let ptr = value.as_mut_ptr();
    let size = value.len();
    request.buffers.push(value);
    match bounded_message(hwnd, 0xd, size, ptr as isize) {
        Some(count) if count < size - 1 => {
            String::from_utf16_lossy(&request.buffers[index][..count])
        }
        _ => {
            request.error = Some("Native consent text read timed out or was truncated");
            String::new()
        }
    }
}

fn owned_dialog(request: &Consent, hwnd: Handle) -> bool {
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid == request.owner_pid
        && tid == request.owner_tid
        && tid != 0
        && unsafe { GetWindow(hwnd, 4) } == request.owner
        && native_class(hwnd) == "#32770"
}

fn post_button(request: &Consent, choice: usize) -> bool {
    if !owned_dialog(request, request.dialog)
        || unsafe { GetForegroundWindow() } != request.dialog
        || unsafe { IsWindowVisible(request.dialog) } == 0
    {
        return false;
    }
    let button = unsafe { GetDlgItem(request.dialog, choice as i32) };
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(button, &mut pid) };
    button != 0
        && unsafe { GetParent(button) } == request.dialog
        && pid == request.owner_pid
        && tid == request.owner_tid
        && native_class(button) == "Button"
        && unsafe { PostMessageW(button, 0xf5, 0, 0) } != 0
}

extern "system" fn collect_prompt(hwnd: Handle, value: isize) -> i32 {
    let request = unsafe { &mut *(value as *mut Consent) };
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == request.owner_pid && tid == request.owner_tid && native_class(hwnd) == "Static" {
        let text = bounded_text(request, hwnd);
        request.prompt.push_str(&text);
        request.prompt.push('\n');
    }
    1
}

extern "system" fn observe_dialog(hwnd: Handle, value: isize) -> i32 {
    let request = unsafe { &mut *(value as *mut Consent) };
    if !owned_dialog(request, hwnd)
        || unsafe { IsWindowVisible(hwnd) } == 0
        || unsafe { GetForegroundWindow() } != hwnd
    {
        return 1;
    }
    request.dialog = hwnd;
    request.visible = true;
    request.dialog_tid = unsafe { GetWindowThreadProcessId(hwnd, &mut request.dialog_pid) };
    eprintln!("PN_MANUAL_PANEL_DIALOG_OBSERVED {}", request.index);
    let default = bounded_message(hwnd, 0x400, 0, 0).unwrap_or_else(|| {
        request.error = Some("Native default-button read timed out");
        0
    });
    request.default_id = if default >> 16 == 0x534b {
        default & 0xffff
    } else {
        0
    };
    request.button = unsafe { GetDlgItem(hwnd, request.choice as i32) };
    request.identity = bounded_text(request, hwnd) == CAPTION
        && request.button != 0
        && unsafe { GetParent(request.button) } == hwnd
        && native_class(request.button) == "Button";
    unsafe { EnumChildWindows(hwnd, collect_prompt, request as *mut Consent as isize) };
    request.prompt_matches = request.prompt.contains(&request.target)
        && request.prompt.contains("правила сервера разрешают")
        && request.prompt.contains("Pianino не отправляет нажатия")
        && request
            .prompt
            .contains("не включает микрофон, MP3 или посадку")
        && request
            .prompt
            .contains("При потере фокуса сеанс остановится")
        && request.prompt.contains("Разрешить только этот сеанс?");
    let choice = if request.error.is_none()
        && request.identity
        && request.prompt_matches
        && request.default_id == 7
    {
        request.choice
    } else {
        7
    };
    if post_button(request, choice) {
        request.clicked = choice;
        eprintln!("PN_MANUAL_PANEL_DIALOG_QUEUED {} {choice}", request.index);
    } else {
        request.error = Some("Owned active consent button could not receive BM_CLICK");
    }
    0
}

fn observe_consent(mut request: Consent, root: &Path) -> Consent {
    let start = Instant::now();
    let deadline = Duration::from_secs(5);
    while request.dialog == 0 && start.elapsed() < deadline {
        unsafe {
            EnumThreadWindows(
                request.owner_tid,
                observe_dialog,
                &mut request as *mut Consent as isize,
            )
        };
        if request.dialog == 0 {
            thread::sleep(Duration::from_millis(5));
        }
    }
    if request.dialog == 0 {
        request.error = Some("Owned native consent was not observed before the deadline");
    } else {
        while owned_dialog(&request, request.dialog) && start.elapsed() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        if owned_dialog(&request, request.dialog) {
            request.error = Some("Owned native consent did not close before the deadline");
            // Failure may cancel only the same currently active owned dialog.
            let _ = post_button(&request, 7);
        }
    }
    if let Some(error) = request.error {
        eprintln!(
            "PN_MANUAL_PANEL_DIALOG_OBSERVER_FAILED {} {error}",
            request.index
        );
        // The child polls only this fixture's already-verified private root.
        // Do not send input or a close command to a foreign foreground window.
        let _ = fs::write(root.join("target.stop"), b"owned consent observer failed\n");
    }
    let mut evidence = new_file(&root.join(format!("consent-{}-observer.tsv", request.index)));
    writeln!(
        evidence,
        "{}\t{}\t{}\t{}\t{}\t{}",
        request.index,
        request.dialog,
        request.default_id,
        request.clicked,
        u8::from(request.prompt_matches),
        request.error.unwrap_or("none")
    )
    .unwrap();
    evidence.sync_all().unwrap();
    request
}

extern "system" fn owner_proc(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize {
    unsafe { DefWindowProcW(hwnd, message, wp, lp) }
}

struct Owner(Handle);

impl Owner {
    fn new() -> Self {
        let name = wide(&format!("Pianino.ManualAdmission.{}", std::process::id()));
        let module = unsafe { GetModuleHandleW(null()) };
        let class = Class {
            size: size_of::<Class>() as u32,
            style: 0,
            proc: owner_proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: unsafe { LoadCursorW(0, 32512) },
            background: 6,
            menu: null(),
            name: name.as_ptr(),
            small: 0,
        };
        assert_ne!(unsafe { RegisterClassExW(&class) }, 0);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                name.as_ptr(),
                wide("Pianino owned manual admission owner").as_ptr(),
                0x00cf0000,
                32,
                32,
                640,
                480,
                0,
                0,
                module,
                0,
            )
        };
        assert_ne!(hwnd, 0);
        unsafe {
            ShowWindow(hwnd, 5);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }
        assert_eq!(unsafe { GetForegroundWindow() }, hwnd);
        Self(hwnd)
    }

    fn activate_target(&self, controller: &mut Controller) {
        assert!(controller.child.try_wait().unwrap().is_none());
        assert!(controller.identity(controller.hwnd) && controller.identity(controller.other));
        let foreground = unsafe { GetForegroundWindow() };
        if foreground == self.0 {
            let mut pid = 0;
            assert_ne!(unsafe { GetWindowThreadProcessId(self.0, &mut pid) }, 0);
            assert_eq!(pid, std::process::id());
            // The new normal-Panel owner is a different process from the
            // target. Transfer foreground permission only from this actual
            // foreground owner to its still-live, retained child. The old
            // controller already grants the reverse permission on ACTIVATE.
            assert_ne!(
                unsafe { AllowSetForegroundWindow(controller.child.id()) },
                0
            );
        } else {
            assert!([controller.hwnd, controller.other].contains(&foreground));
            assert!(controller.identity(foreground));
        }
        // Wait for the pointer-free owned callback to finish, including
        // its reverse foreground grant. Foreground alone can be observed
        // before that grant; a queued repeat could also outlive this call.
        // Without BLOCK, this owner may process synchronous focus messages.
        let mut acknowledged = 0;
        assert_ne!(
            unsafe {
                SendMessageTimeoutW(
                    controller.hwnd,
                    ACTIVATE,
                    0,
                    0,
                    0x22,
                    250,
                    &mut acknowledged,
                )
            },
            0,
            "owned target activation was not acknowledged"
        );
        assert_eq!(acknowledged, 0);
        assert!(controller.child.try_wait().unwrap().is_none());
        assert!(controller.identity(controller.hwnd) && controller.identity(controller.other));
        assert_eq!(unsafe { GetForegroundWindow() }, controller.hwnd);
        eprintln!(
            "PN_MANUAL_PANEL_TARGET_ACK {} {}",
            controller.hwnd,
            controller.child.id()
        );
    }

    fn confirm(&self, panel: &mut Panel, choice: usize, root: &Path, index: usize) {
        assert!(matches!(choice, 6 | 7));
        assert!(!panel.busy());
        assert!(panel.button_enabled(ARM_MANUAL));
        let mut request = Consent {
            owner: self.0,
            choice,
            target: panel.target_label(),
            index,
            ..Consent::default()
        };
        request.owner_tid = unsafe { GetWindowThreadProcessId(self.0, &mut request.owner_pid) };
        assert_ne!(request.owner_tid, 0);
        assert_eq!(request.owner_pid, std::process::id());
        unsafe {
            SetForegroundWindow(self.0);
            SetFocus(self.0);
        }
        assert_eq!(unsafe { GetForegroundWindow() }, self.0);
        let observer_root = root.to_owned();
        let observer = thread::spawn(move || observe_consent(request, &observer_root));
        eprintln!("PN_MANUAL_PANEL_DIALOG_BEFORE {index}");
        assert!(!panel.command(self.0, false, ARM_MANUAL));
        eprintln!("PN_MANUAL_PANEL_DIALOG_RETURNED {index}");
        let result = observer.join().expect("owned consent observer panicked");
        fs::write(
            root.join(format!("consent-{index}-prompt.txt")),
            &result.prompt,
        )
        .unwrap();
        writeln!(
            new_file(&root.join(format!("consent-{index}.tsv"))),
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            result.choice,
            result.clicked,
            result.owner,
            result.dialog,
            result.button,
            result.owner_pid,
            result.owner_tid,
            result.dialog_pid,
            result.dialog_tid,
            result.default_id,
            u8::from(result.visible),
            u8::from(result.identity),
            u8::from(result.prompt_matches)
        )
        .unwrap();
        assert!(
            result.error.is_none(),
            "consent observer failed: {:?}",
            result.error
        );
        assert_ne!(result.dialog, 0, "normal consent dialog was not observed");
        assert!(result.visible && result.identity && result.prompt_matches);
        assert_eq!(result.default_id, 7, "consent must default to No");
        assert_eq!(result.clicked, choice);
        assert_eq!(panel.focus, ARM_MANUAL);
        assert_eq!(panel.manual_job.is_some(), choice == 6);
        eprintln!("PN_MANUAL_PANEL_CONSENT {index} {choice}");
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

fn no_other_route(panel: &Panel) {
    assert!(panel.live_job.is_none() && panel.midi_job.is_none() && panel.preview.is_none());
    assert!(panel.job.is_none() && panel.pending_picker.is_none());
    assert!(panel.live_status.is_none() && panel.midi_status.is_none());
    assert!(panel.binding.is_none() && panel.report.is_none() && panel.outputs.is_none());
    assert!(panel.profile.vocal.is_none() && panel.profile.monitor.is_none());
    assert!(!panel.saved_receipt && !panel.uncertain_cleanup);
    assert!(!panel.manual_status.as_ref().is_some_and(|s| s.completed));
}

fn until(panel: &mut Panel, predicate: impl Fn(&Panel) -> bool) {
    let start = Instant::now();
    loop {
        panel.poll();
        pump();
        if predicate(panel) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "Panel timeout: {}",
            panel.status
        );
        thread::sleep(Duration::from_millis(3));
    }
}

fn phase(panel: &Panel, expected: manual::Phase) -> bool {
    panel
        .manual_status
        .as_ref()
        .is_some_and(|s| s.phase == expected)
        && (expected != manual::Phase::Closed || panel.manual_job.is_none())
}

fn idle(panel: &mut Panel) {
    let before = panel.manual_status.clone();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(90) {
        panel.poll();
        pump();
        assert_eq!(panel.manual_status, before, "idle input changed the guide");
        thread::sleep(Duration::from_millis(3));
    }
}

fn key_phase(
    controller: &mut Controller,
    input: &WindowInput,
    panel: &mut Panel,
    scan: u16,
    expected: manual::Phase,
) {
    controller.send(input, scan, true).unwrap();
    until(panel, |panel| phase(panel, expected));
    controller.send(input, scan, false).unwrap();
    idle(panel);
}

fn note(
    controller: &mut Controller,
    input: &WindowInput,
    panel: &mut Panel,
    scan: u16,
    hits: usize,
) {
    controller.send(input, scan, true).unwrap();
    until(panel, |panel| {
        panel
            .manual_status
            .as_ref()
            .and_then(|s| s.progress)
            .is_some_and(|p| p.hits == hits)
    });
    controller.send(input, scan, false).unwrap();
    idle(panel);
}

fn row(log: &mut File, stage: &str, panel: &Panel, controller: &Controller) {
    no_other_route(panel);
    assert_eq!(panel.page, Page::Live);
    let state = panel.manual_status.as_ref();
    let progress = state.and_then(|s| s.progress);
    let phase = state.map_or_else(|| "None".into(), |s| format!("{:?}", s.phase));
    let hits = progress.map_or(-1, |p| p.hits as isize);
    let remaining = progress
        .and_then(|p| p.chord_keys)
        .map_or(-1, |k| k.remaining() as isize);
    let visible = panel
        .live_controls
        .as_ref()
        .is_some_and(|s| s.visible && unsafe { IsWindowVisible(s.popup.hwnd) } != 0);
    let cleanup = state.is_some_and(|s| s.cleanup_confirmed);
    let error = state.is_some_and(|s| s.error.is_some());
    writeln!(
        log,
        "{stage}\t{}\t{}\t{}\t{}\t{phase}\t{hits}\t{remaining}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}",
        panel.focus,
        u8::from(panel.target.is_some()),
        u8::from(panel.busy()),
        u8::from(panel.manual_job.is_some()),
        u8::from(visible),
        u8::from(unsafe { GetForegroundWindow() } == controller.hwnd),
        u8::from(cleanup),
        recovery::status(&panel.diagnostic_root),
        u8::from(panel.error),
        u8::from(error),
        panel.ui_owner
    )
    .unwrap();
    log.flush().unwrap();
    eprintln!("PN_MANUAL_PANEL_STAGE {stage}");
}

fn arm(owner: &Owner, controller: &mut Controller, panel: &mut Panel, root: &Path, index: usize) {
    owner.activate_target(controller);
    owner.confirm(panel, 6, root, index);
    owner.activate_target(controller);
    until(panel, |panel| phase(panel, manual::Phase::AwaitingStart));
    assert_eq!(
        panel.manual_status.as_ref().unwrap().progress.unwrap().hits,
        0
    );
    let strip = panel.live_controls.as_ref().unwrap();
    assert_ne!(
        unsafe { GetWindowLongPtrW(strip.popup.hwnd, -20) } & 0x08000000,
        0
    );
    assert_eq!(
        unsafe { SendMessageW(strip.popup.hwnd, 0x21, controller.hwnd, 0) },
        3
    );
    idle(panel);
}

#[test]
#[ignore = "requires isolated LOCALAPPDATA and an owned interactive Windows target"]
fn native_manual_panel_admission_owned_target() {
    let root = PathBuf::from(std::env::var_os("PIANINO_MANUAL_NATIVE_DIR").unwrap());
    let profile = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    assert!(root.is_absolute() && !root.exists());
    assert_eq!(profile, root.parent().unwrap().join("profile"));
    assert_eq!(std::env::var_os("APPDATA").unwrap(), profile.as_os_str());
    assert!(profile.is_dir() && fs::read_dir(&profile).unwrap().next().is_none());
    assert!(std::env::var_os("PIANINO_P09_EXPLICIT_PICKER").is_none());
    fs::create_dir(&root).unwrap();
    let mut controller = Controller::start(&root);
    let owned = controller.selection();
    let input = WindowInput::selected(&owned).unwrap();
    for scan in TEST_KEYS
        .into_iter()
        .chain([0x1d, 0xe01d, 0x38, 0xe038, 0xe05b, 0xe05c])
    {
        assert!(!input.already_down(PhysicalKey(scan)).unwrap());
    }
    let owner = Owner::new();
    let project = Project::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/t10-chords.mid"
    )))
    .unwrap();
    let review = Arc::new(
        majestic::prepare(&project, &Mapping::Virtual.preparation(), Tempo::Keep).unwrap(),
    );
    let mut panel = Panel::open(
        None,
        "Owned basic exercise".into(),
        false,
        review,
        Mapping::Virtual,
        [0x71, 0x72, 0x73],
    )
    .unwrap();
    assert_eq!(
        panel.diagnostic_root,
        profile.join("PianinoStudio/NeonPreview/Music/P09")
    );
    let mut log = new_file(&root.join("panel.tsv"));
    assert!(!panel.command(owner.0, false, SHOW_LIVE));
    assert!(!panel.command(owner.0, false, ARM_MANUAL));
    assert!(panel.error && panel.status.contains("Сначала выберите игровое окно"));
    row(&mut log, "no_target_refused", &panel, &controller);

    assert!(!panel.command(owner.0, false, TARGET));
    until(&mut panel, |panel| panel.picker.is_some());
    let chosen = loop {
        let choices = panel.picker.as_ref().unwrap();
        assert_eq!(choices.kind, picker::Kind::Target);
        if let Some(key) = choices.visible().map(|i| picker::ROW + i).find(|&key| {
            choices
                .label(key)
                .is_some_and(|s| s.ends_with(&owned.label()))
        }) {
            break key;
        }
        assert!(
            choices.enabled(picker::NEXT),
            "owned target missing from normal picker"
        );
        assert!(!panel.command(owner.0, false, picker::NEXT));
    };
    let chosen_label = panel.picker.as_ref().unwrap().label(chosen).unwrap();
    assert!(!panel.command(owner.0, false, chosen));
    assert!(panel.picker.is_none() && panel.manual_readiness().is_ok());
    assert!(panel.target.as_ref().unwrap().same_window(&owned));
    writeln!(
        new_file(&root.join("picker.tsv")),
        "{chosen}\t{}\t{}\t{chosen_label}",
        controller.hwnd,
        controller.child.id()
    )
    .unwrap();
    row(&mut log, "owned_target_selected", &panel, &controller);
    owner.activate_target(&mut controller);
    owner.confirm(&mut panel, 7, &root, 0);
    row(&mut log, "consent_no_idle", &panel, &controller);
    assert!(panel.manual_status.is_none() && panel.live_controls.is_none());

    arm(&owner, &mut controller, &mut panel, &root, 1);
    row(&mut log, "first_armed", &panel, &controller);
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3c,
        manual::Phase::Playing,
    );
    row(&mut log, "first_started", &panel, &controller);
    note(&mut controller, &input, &mut panel, 0x14, 1);
    row(&mut log, "first_partial", &panel, &controller);
    capture_strip(
        &root,
        "panel-partial-live-strip",
        panel.live_controls.as_ref().unwrap(),
        controller.hwnd,
    );
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3d,
        manual::Phase::Paused,
    );
    row(&mut log, "first_paused", &panel, &controller);
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3d,
        manual::Phase::Playing,
    );
    row(&mut log, "first_resumed", &panel, &controller);
    note(&mut controller, &input, &mut panel, 0x16, 2);
    row(&mut log, "first_second_note", &panel, &controller);
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3e,
        manual::Phase::Closed,
    );
    row(&mut log, "hotkey_stop_clean", &panel, &controller);

    arm(&owner, &mut controller, &mut panel, &root, 2);
    row(&mut log, "second_armed_fresh", &panel, &controller);
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3c,
        manual::Phase::Playing,
    );
    note(&mut controller, &input, &mut panel, 0x14, 1);
    row(&mut log, "second_partial", &panel, &controller);
    assert!(!panel.command(owner.0, false, LIVE_STOP));
    until(&mut panel, |panel| phase(panel, manual::Phase::Closed));
    row(&mut log, "panel_stop_clean", &panel, &controller);

    arm(&owner, &mut controller, &mut panel, &root, 3);
    row(&mut log, "third_armed_fresh", &panel, &controller);
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3c,
        manual::Phase::Playing,
    );
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3d,
        manual::Phase::Paused,
    );
    key_phase(
        &mut controller,
        &input,
        &mut panel,
        0x3d,
        manual::Phase::Playing,
    );
    row(&mut log, "third_resumed", &panel, &controller);
    controller.activate(1);
    until(&mut panel, |panel| phase(panel, manual::Phase::Closed));
    row(&mut log, "focus_loss_clean", &panel, &controller);
    assert!(panel.error && panel.manual_status.as_ref().unwrap().error.is_some());
    assert!(controller.send(&input, 0x14, true).is_err());
    assert!(!panel.request_window_close(true));
    assert_eq!(
        recovery::status(&panel.diagnostic_root),
        RecoveryState::Ready
    );
    drop(panel);
    drop(owner);
    controller.finish();
    assert!(!input.target_exists() && owned.refresh().is_none());
    log.sync_all().unwrap();
    fs::write(root.join("completed.txt"), b"normal_panel_ci_false\nnormal_target_picker\nconsent_no_then_three_yes\nno_other_route_or_vocal_binding\nthree_panel_jobs_clean\nretained_process_closed\n").unwrap();
    eprintln!("PN_MANUAL_PANEL_ADMISSION_COMPLETE");
}
