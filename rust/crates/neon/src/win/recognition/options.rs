//! A native draft editor. Apply changes only future plans; Cancel, closing the
//! panel and Defaults never write a queue or alter a captured job specification.
use super::*;
use pianino_recognition::options::{BasicPitch, Dettato, Milliseconds, Options, Probability};

#[cfg(test)]
mod lifetime_tests;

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
            put(self.hwnd, id, &value);
        }
        for (id, yes) in [
            (INFER, basic.infer_onsets),
            (MELODIA, basic.melodia),
            (TAIL, tail),
        ] {
            check(self.hwnd, id, yes);
        }
        let editable = matches!(self.draft, Options::BasicPitch(_));
        for id in [ONSET, FRAME, MINIMUM, LOW, HIGH, INFER, MELODIA] {
            enabled(self.hwnd, id, editable);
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
        let [x, y, w, h] = c.rect.map(|v| scale(v, dpi));
        unsafe {
            MoveWindow(item(hwnd, c.id), x, y, w, h, 1);
            SendMessageW(
                item(hwnd, c.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    let old = EDITOR.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(0, |p| std::mem::replace(&mut p.font, font))
    });
    if old != 0 {
        unsafe { DeleteObject(old) };
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp) {
        return value;
    }
    match msg {
        0x111 if wp >> 16 == 0 => {
            let close = EDITOR.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(editor) = slot.as_mut() else {
                    return false;
                };
                match wp & 0xffff {
                    CANCEL | 2 => true,
                    RESET => {
                        editor.draft =
                            Options::for_engine(editor.draft.engine()).expect("known engine");
                        editor.paint();
                        false
                    }
                    APPLY | 1 => {
                        let result = editor.read().and_then(|options| {
                            apply_options(editor.owner, editor.root.as_deref(), options)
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
            if close {
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        0x10 => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        0x82 => {
            EDITOR.with(|slot| slot.take());
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            if let Some(owner) = EDITOR.with(|slot| slot.borrow().as_ref().map(|p| p.owner)) {
                layout(hwnd, owner);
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
    if let Some(hwnd) = EDITOR.with(|slot| slot.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe { SetForegroundWindow(hwnd) };
        return Ok(());
    }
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
    for c in controls() {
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
    unsafe {
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
    }
    Ok(())
}

pub(super) fn translate(message: &mut Msg) -> bool {
    EDITOR.with(|slot| {
        slot.borrow().as_ref().is_some_and(|p| unsafe {
            GetAncestor(message.hwnd, 2) == p.hwnd && IsDialogMessageW(p.hwnd, message) != 0
        })
    })
}
pub(super) fn close() {
    if let Some(hwnd) = EDITOR.with(|slot| slot.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe { DestroyWindow(hwnd) };
    }
}
