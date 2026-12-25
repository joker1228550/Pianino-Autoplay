//! A native draft editor. Apply changes only future plans; Cancel, closing the
//! panel and Defaults never write a queue or alter a captured job specification.
use super::*;
use pianino_recognition::options::{BasicPitch, Dettato, Milliseconds, Options, Probability};

#[cfg(test)]
mod lifetime_tests;
#[cfg(test)]
mod native_tests;

const WIDTH: i32 = 700;
const HEIGHT: i32 = 492;
const ONSET: usize = 1001;
const FRAME: usize = 1002;
const MINIMUM: usize = 1003;
const LOW: usize = 1004;
const HIGH: usize = 1005;
const THREADS: usize = 1006;
const INFER: usize = 1010;
const MELODIA: usize = 1011;
const TAIL: usize = 1012;
const APPLY: usize = 1020;
const CANCEL: usize = 1021;
const RESET: usize = 1022;
const STATUS: usize = 1100;
const CURRENT: usize = 1101;

struct Editor {
    hwnd: Handle,
    owner: Handle,
    root: Option<PathBuf>,
    draft: Options,
    font: Handle,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    // One editor remains owned until its native callbacks and active layout
    // release it. Reopening cannot replace WINDOW during that interval.
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    static RETIRED: Cell<bool> = const { Cell::new(false) };
    static OPENING: Cell<bool> = const { Cell::new(false) };
    static LAYOUT_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static LAYOUT_PENDING: Cell<bool> = const { Cell::new(false) };
}

fn current(hwnd: Handle) -> bool {
    hwnd != 0 && WINDOW.get() == hwnd && !RETIRED.get()
}

fn wake() {
    unsafe { PostThreadMessageW(GetCurrentThreadId(), modal_owner::WAKE, 0, 0) };
}

fn request_layout() {
    if !LAYOUT_PENDING.replace(true) {
        // The same translator serves hosted and standalone queues. A DPI
        // change inside native layout must not wait for another user action.
        wake();
    }
}

fn reap() {
    if !RETIRED.get() || OPENING.get() || LAYOUT_ACTIVE.get() {
        return;
    }
    let taken = EDITOR.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        if slot.as_ref().is_some_and(|p| p.hwnd != WINDOW.get()) {
            return None;
        }
        Some(slot.take())
    });
    if let Some(editor) = taken {
        WINDOW.set(0);
        RETIRED.set(false);
        LAYOUT_PENDING.set(false);
        drop(editor);
    }
}

fn drain() {
    reap();
    if OPENING.get() || LAYOUT_ACTIVE.get() || RETIRED.get() || !LAYOUT_PENDING.get() {
        return;
    }
    let target = EDITOR.with(|slot| {
        let slot = slot.try_borrow_mut().ok()?;
        slot.as_ref().map(|p| (p.hwnd, p.owner))
    });
    if let Some((hwnd, owner)) = target {
        LAYOUT_PENDING.set(false);
        layout(hwnd, owner);
        reap();
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if self.font != 0 {
            unsafe { DeleteObject(self.font) };
        }
    }
}

fn check(hwnd: Handle, id: usize, yes: bool) {
    unsafe { SendMessageW(item(hwnd, id), 0xf1, usize::from(yes), 0) };
}
fn checked(hwnd: Handle, id: usize) -> bool {
    unsafe { SendMessageW(item(hwnd, id), 0xf0, 0, 0) == 1 }
}
fn text(hwnd: Handle, id: usize) -> String {
    let mut bytes = [0u16; 34];
    let count = unsafe { GetWindowTextW(item(hwnd, id), bytes.as_mut_ptr(), bytes.len() as i32) };
    String::from_utf16_lossy(&bytes[..count.max(0) as usize])
}

impl Editor {
    fn paint(&self) {
        let (basic, tail, threads) = match self.draft {
            Options::BasicPitch(value) => (value, value.suppress_quiet_tail, value.threads),
            Options::Dettato(value) => (
                BasicPitch::default(),
                value.suppress_quiet_tail,
                value.threads,
            ),
        };
        for (id, value) in [
            (ONSET, basic.onset.value().to_string()),
            (FRAME, basic.frame.value().to_string()),
            (MINIMUM, basic.minimum_ms.value().to_string()),
            (LOW, basic.midi_min.to_string()),
            (HIGH, basic.midi_max.to_string()),
            (THREADS, threads.to_string()),
        ] {
            if !current(self.hwnd) {
                return;
            }
            put(self.hwnd, id, &value);
        }
        for (id, yes) in [
            (INFER, basic.infer_onsets),
            (MELODIA, basic.melodia),
            (TAIL, tail),
        ] {
            if !current(self.hwnd) {
                return;
            }
            check(self.hwnd, id, yes);
        }
        let editable = matches!(self.draft, Options::BasicPitch(_));
        for id in [ONSET, FRAME, MINIMUM, LOW, HIGH, INFER, MELODIA] {
            if !current(self.hwnd) {
                return;
            }
            enabled(self.hwnd, id, editable);
        }
        if !current(self.hwnd) {
            return;
        }
        put(
            self.hwnd,
            201,
            if editable {
                "Basic Pitch · параметры новой задачи"
            } else {
                "Dettato · параметры новой задачи"
            },
        );
        if !current(self.hwnd) {
            return;
        }
        put(
            self.hwnd,
            STATUS,
            if editable {
                "Basic Pitch: один инструмент, без разделения партий. Пороги относятся к модели; длительность округляется по кадрам."
            } else {
                "Dettato: смешанные записи, партии приблизительны. Пороги модели закреплены; автоматический выбор ещё не допущен."
            },
        );
    }

    fn read(&self) -> Result<Options> {
        let threads = text(self.hwnd, THREADS)
            .trim()
            .parse()
            .map_err(|_| "Введите целое число потоков от 1 до 8.")?;
        let suppress_quiet_tail = checked(self.hwnd, TAIL);
        let options = match self.draft {
            Options::Dettato(_) => Options::Dettato(Dettato {
                suppress_quiet_tail,
                threads,
            }),
            Options::BasicPitch(_) => Options::BasicPitch(BasicPitch {
                onset: Probability::parse(&text(self.hwnd, ONSET))?,
                frame: Probability::parse(&text(self.hwnd, FRAME))?,
                minimum_ms: Milliseconds::parse(&text(self.hwnd, MINIMUM))?,
                midi_min: text(self.hwnd, LOW)
                    .trim()
                    .parse()
                    .map_err(|_| "Введите целый номер MIDI 21–108.")?,
                midi_max: text(self.hwnd, HIGH)
                    .trim()
                    .parse()
                    .map_err(|_| "Введите целый номер MIDI 21–108.")?,
                infer_onsets: checked(self.hwnd, INFER),
                melodia: checked(self.hwnd, MELODIA),
                suppress_quiet_tail,
                threads,
            }),
        };
        options.validate().map_err(str::to_owned)
    }
}

fn controls() -> Vec<Control> {
    let c = |id, class, label, style, rect| Control {
        id,
        class,
        label,
        style,
        rect,
    };
    let mut out = vec![
        c(201, "STATIC", "", 0, [18, 12, 664, 25]),
        c(
            202,
            "STATIC",
            "Черновик применяется к следующей проверке записи. Созданные задачи, попытки и результаты сохраняют свои параметры.",
            0,
            [18, 44, 664, 42],
        ),
        c(CURRENT, "STATIC", "", 0, [18, 90, 664, 52]),
    ];
    for (i, (id, title)) in [
        (ONSET, "Порог атаки (0,05–0,95)"),
        (FRAME, "Порог удержания (0,05–0,95)"),
        (MINIMUM, "Минимум ноты, мс (20–1000)"),
        (THREADS, "Предел потоков CPU (1–8)"),
        (LOW, "Нижняя нота MIDI (21–108)"),
        (HIGH, "Верхняя нота MIDI (21–108)"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 18 + (i % 2) as i32 * 338;
        let y = 152 + (i / 2) as i32 * 38;
        out.push(c(210 + i, "STATIC", title, 0, [x, y + 4, 246, 23]));
        out.push(c(id, "EDIT", "", EDIT, [x + 250, y, 76, 28]));
    }
    out.extend([
        c(INFER, "BUTTON", "Дополнять атаки по росту энергии", TAB | 3, [18, 270, 326, 27]),
        c(MELODIA, "BUTTON", "Искать ноты в оставшейся энергии", TAB | 3, [356, 270, 326, 27]),
        c(TAIL, "BUTTON", "Убирать неподтверждённые атаки в тихой концовке", TAB | 3, [18, 307, 664, 28]),
        c(203, "STATIC", "Тихая концовка: от 0,8 с, ниже −40 дБ относительно записи; новая атака с ростом от 6 дБ сохраняется. CPU — верхний предел, фактических потоков может быть меньше.", 0, [18, 345, 664, 42]),
        c(RESET, "BUTTON", "По умолчанию", BUTTON, [18, 397, 170, 32]),
        c(CANCEL, "BUTTON", "Отмена", BUTTON, [382, 397, 140, 32]),
        c(APPLY, "BUTTON", "Применить", BUTTON, [532, 397, 150, 32]),
        c(STATUS, "STATIC", "", 0, [18, 442, 664, 42]),
    ]);
    out
}

fn layout(hwnd: Handle, owner: Handle) {
    if !current(hwnd) {
        return;
    }
    if LAYOUT_ACTIVE.get() || EDITOR.with(|slot| slot.try_borrow_mut().is_err()) {
        request_layout();
        return;
    }
    struct LayoutGuard;
    impl Drop for LayoutGuard {
        fn drop(&mut self) {
            LAYOUT_ACTIVE.set(false);
        }
    }
    LAYOUT_ACTIVE.set(true);
    let _guard = LayoutGuard;
    let os_dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let mut frame = Rect::default();
    let area = work_area(owner).unwrap_or(Rect {
        l: 0,
        t: 0,
        r: 1280,
        b: 720,
    });
    unsafe { AdjustWindowRectExForDpi(&mut frame, WINDOW_STYLE, 0, WINDOW_EX, os_dpi) };
    let dpi = os_dpi
        .min(((area.r - area.l - (frame.r - frame.l) - 8).max(1) * 96 / WIDTH) as u32)
        .min(((area.b - area.t - (frame.b - frame.t) - 8).max(1) * 96 / HEIGHT) as u32)
        .max(48);
    let width = scale(WIDTH, dpi) + frame.r - frame.l;
    let height = scale(HEIGHT, dpi) + frame.b - frame.t;
    unsafe {
        SetWindowPos(
            hwnd,
            0,
            area.l + (area.r - area.l - width) / 2,
            area.t + (area.b - area.t - height) / 2,
            width,
            height,
            0x14,
        )
    };
    if !current(hwnd) {
        return;
    }
    let font = unsafe {
        CreateFontW(
            -scale(14, dpi),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    };
    for c in controls() {
        if !current(hwnd) {
            break;
        }
        let [x, y, w, h] = c.rect.map(|v| scale(v, dpi));
        unsafe {
            MoveWindow(item(hwnd, c.id), x, y, w, h, 1);
        }
        if !current(hwnd) {
            break;
        }
        unsafe {
            SendMessageW(
                item(hwnd, c.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    let adopted = EDITOR.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        slot.as_mut()
            .filter(|p| p.hwnd == hwnd && current(hwnd))
            .map(|p| std::mem::replace(&mut p.font, font))
    });
    let discard = adopted.unwrap_or(font);
    if discard != 0 {
        unsafe { DeleteObject(discard) };
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp) {
        return value;
    }
    match msg {
        0x111 if wp >> 16 == 0 => {
            if !current(hwnd) || OPENING.get() {
                return 0;
            }
            if matches!(wp & 0xffff, CANCEL | 2) {
                close();
                return 0;
            }
            let close = EDITOR.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    return false;
                };
                let Some(editor) = slot.as_mut().filter(|p| p.hwnd == hwnd) else {
                    return false;
                };
                match wp & 0xffff {
                    RESET => {
                        editor.draft =
                            Options::for_engine(editor.draft.engine()).expect("known engine");
                        editor.paint();
                        false
                    }
                    APPLY | 1 => {
                        let result = editor.read().and_then(|options| {
                            if current(hwnd) {
                                apply_options(editor.owner, editor.root.as_deref(), options)
                            } else {
                                Err("Окно параметров закрыто.".into())
                            }
                        });
                        if let Err(error) = result {
                            put(hwnd, STATUS, &error);
                            false
                        } else {
                            true
                        }
                    }
                    _ => false,
                }
            });
            if close && current(hwnd) {
                unsafe { DestroyWindow(hwnd) };
            }
            drain();
            0
        }
        0x10 => {
            if current(hwnd) {
                close();
            }
            0
        }
        0x82 => {
            if WINDOW.get() == hwnd {
                RETIRED.set(true);
                reap();
                if RETIRED.get() {
                    wake();
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            if current(hwnd) {
                request_layout();
                drain();
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(
    owner: Handle,
    root: Option<PathBuf>,
    draft: Options,
    selected: Option<(String, Options)>,
) -> Result<()> {
    drain();
    if OPENING.get() || LAYOUT_ACTIVE.get() || RETIRED.get() {
        return Err("Дождитесь завершения обновления параметров.".into());
    }
    let existing = EDITOR.with(|slot| {
        slot.try_borrow()
            .map(|slot| slot.as_ref().map(|p| p.hwnd))
            .map_err(|_| "Дождитесь завершения обновления параметров.")
    })?;
    if let Some(hwnd) = existing {
        unsafe { SetForegroundWindow(hwnd) };
        return Ok(());
    }
    struct OpeningGuard;
    impl Drop for OpeningGuard {
        fn drop(&mut self) {
            OPENING.set(false);
            drain();
        }
    }
    OPENING.set(true);
    let _opening = OpeningGuard;
    let class = wide("Pianino.Neon.Recognition.Options");
    let module = unsafe { GetModuleHandleW(null()) };
    if !REGISTERED.get() {
        let class = Class {
            size: size_of::<Class>() as u32,
            style: 3,
            proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: unsafe { LoadCursorW(0, 32512) },
            background: 0,
            menu: null(),
            name: class.as_ptr(),
            small: 0,
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err("Не удалось создать окно параметров.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX,
            class.as_ptr(),
            wide("Pianino Studio · Параметры распознавания").as_ptr(),
            WINDOW_STYLE,
            i32::MIN,
            i32::MIN,
            WIDTH,
            HEIGHT,
            owner,
            0,
            module,
            0,
        )
    };
    if hwnd == 0 {
        return Err("Не удалось открыть параметры распознавания.".into());
    }
    EDITOR.with(|slot| {
        slot.replace(Some(Editor {
            hwnd,
            owner,
            root,
            draft,
            font: 0,
        }))
    });
    WINDOW.set(hwnd);
    for c in controls() {
        if !current(hwnd) {
            return Err("Окно параметров закрыто во время открытия.".into());
        }
        if unsafe {
            CreateWindowExW(
                0,
                wide(c.class).as_ptr(),
                wide(c.label).as_ptr(),
                BASE | c.style,
                0,
                0,
                0,
                0,
                hwnd,
                c.id,
                module,
                0,
            )
        } == 0
        {
            unsafe { DestroyWindow(hwnd) };
            return Err("Не удалось создать элементы параметров.".into());
        }
    }
    for id in [ONSET, FRAME, MINIMUM, LOW, HIGH, THREADS] {
        unsafe { SendMessageW(item(hwnd, id), 0xc5, 32, 0) };
    }
    put(hwnd,CURRENT,&selected.map_or_else(||"Параметры выбранной готовой задачи появятся после «Проверить MIDI». Прежние задания сохраняют исходную версию обработки.".into(),|(_,options)|format!("Проверенный результат: {}",options.label())));
    theme::refresh(hwnd);
    layout(hwnd, owner);
    EDITOR.with(|slot| {
        if let Some(editor) = slot.borrow().as_ref() {
            editor.paint();
        }
    });
    if !current(hwnd) {
        return Err("Окно параметров закрыто во время открытия.".into());
    }
    unsafe {
        ShowWindow(hwnd, 5);
    }
    if !current(hwnd) {
        return Err("Окно параметров закрыто во время открытия.".into());
    }
    unsafe {
        SetForegroundWindow(hwnd);
    }
    Ok(())
}

pub(super) fn translate(message: &mut Msg) -> bool {
    drain();
    let hwnd = WINDOW.get();
    // IsDialogMessageW synchronously sends WM_COMMAND for Enter and Escape.
    // Retain only the handle across native dispatch, never an EDITOR borrow.
    let handled = current(hwnd)
        && unsafe { GetAncestor(message.hwnd, 2) == hwnd && IsDialogMessageW(hwnd, message) != 0 };
    drain();
    handled
}
pub(super) fn close() {
    let hwnd = WINDOW.get();
    if current(hwnd) {
        unsafe { DestroyWindow(hwnd) };
    }
    drain();
}
