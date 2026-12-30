"""Verify manual recognition help on actual native controls, with no audio input."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import sys
import json
import tempfile

import recognition_window as native

HELP = 202
get_text = native.api("GetWindowTextW", C.c_int, W.HWND, W.LPWSTR, C.c_int)
enum_children = native.api("EnumChildWindows", W.BOOL, W.HWND, native.ENUM, W.LPARAM)


def text(hwnd):
    value = C.create_unicode_buffer(32768)
    get_text(hwnd, value, len(value))
    return value.value


def help_dialog(window):
    found = []

    @native.ENUM
    def inspect(hwnd, _):
        pid = W.DWORD()
        native.window_pid(hwnd, C.byref(pid))
        if pid.value == window.process.pid and native.is_visible(hwnd):
            if text(hwnd) == "Как выбрать движок распознавания?":
                found.append(hwnd)
        return True

    native.enum_windows(inspect, 0)
    return found[0] if found else None


def main(exe):
    geometries = []
    for dpi in (96, 120, 144):
        with native.Window(exe, dpi) as window:
            geometry = window.geometry()
            native.check(geometry["controls"] == 38, "Recognition child closure changed")
            native.check("Как выбрать" in window.text(HELP), "Missing visible guidance")
            geometries.append(geometry)

    with native.Window(exe) as window:
        native.check(window.enabled(HELP), "Guidance unavailable without a queue")
        # BM_CLICK must be posted instead of synchronously sent: a modal help
        # dialog runs the owner message loop until explicitly dismissed.
        native.check(native.post(window.control(HELP), 0x00F5, 0, 0), "Cannot click guidance")
        window.wait(lambda: help_dialog(window), "accessible help dialog")
        dialog = help_dialog(window)
        labels = []

        @native.ENUM
        def inspect(hwnd, _):
            buf = C.create_unicode_buffer(32768)
            window.message(hwnd, 0x000D, len(buf), C.addressof(buf))
            labels.append(buf.value)
            return True

        enum_children(dialog, inspect, 0)
        body = "\n".join(labels)
        for hint in ("вручную", "Basic Pitch", "Dettato", "ещё не допущены",
                     "Моя музыка", "YouTube", "Модели…",
                     "При распознавании аудио оба движка создают MIDI без педали сустейна (CC64)",
                     "не точное время отпускания клавиши", "Сила нажатия (velocity) условная",
                     "Basic Pitch использует активацию нот модели",
                     "Dettato для мелодических нот — уверенность распознавания",
                     "Готовый MIDI (.mid/.midi) откройте через «Моя музыка» без распознавания"):
            native.check(hint in body, f"Missing guidance text: {hint}")
        # Windows' themed message-box implementation need not expose an
        # IDOK child through GetDlgItem. Exercise its standard Close route.
        native.check(native.post(dialog, 0x0010, 0, 0), "Cannot close help dialog")
        window.wait(lambda: help_dialog(window) is None, "dismissed help dialog")
        native.check(not window.enabled(native.PLAN), "Help unexpectedly enabled queue work")
        native.check(window.enabled(HELP), "Guidance did not return owner focus")

    bound = []
    with tempfile.TemporaryDirectory(prefix="recognition-guidance-") as temporary:
        with native.Window(exe) as window:
            for button, engine in ((native.INIT, "Basic Pitch"),
                                   (native.INIT_DETTATO, "Dettato")):
                root = Path(temporary) / str(button)
                window.set(native.ROOT, root)
                window.click(button)
                window.wait(lambda: window.enabled(native.PLAN) and
                            engine in window.text(HELP), f"bound {engine} queue")
                native.check("Корень очереди" in window.text(HELP),
                             "Bound engine guidance lost the queue-root label")
                bound.append({"engine": engine, "layout": window.geometry()})
                native.check(not window.enabled(native.RUN), "Empty queue unexpectedly runnable")

    print(json.dumps({"layout": geometries, "bound": bound, "native_help": True,
                      "inference_started": False},
                     ensure_ascii=False))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
