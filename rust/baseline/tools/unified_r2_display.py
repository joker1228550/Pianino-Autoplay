#!/usr/bin/env python3
"""A bounded, reversible display visit for the actual R2 wide-window proof.

DisplayScope(ui, hwnd).prepare() either sizes the real owned client completely
inside its monitor work area at 96 DPI, or records an explicit unsupported
reason. The caller must call restore() in finally, including after a failure.
Only a GitHub-hosted Windows Actions runner may temporarily change a mode.
No registry flag, invented mode, application message, or replacement image is
used. Portable self-tests exercise selection/cleanup; they are not UI evidence.

Win32 contracts: https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-devmodew
https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-changedisplaysettingsexw
https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-monitorinfoexw
"""
import copy
import ctypes as C
import os
import sys
import time


MIN_CLIENT = (1464, 680)  # 1280 logical content + the approved 184-pixel rail.
MAX_CLIENT = (1600, 900)
MAX_MODE = (1920, 1080)
MODE_LIMIT = 512
TEST_LIMIT = 8
CDS_TEST, CDS_FULLSCREEN = 2, 4
CURRENT_SETTINGS = 0xffffffff
WINDOW_CLASS = "Pianino.Neon.Preview.M1"

# Fixed Win32 widths also make ABI/selection tests meaningful on Linux.
U16, U32, I16, I32 = C.c_uint16, C.c_uint32, C.c_int16, C.c_int32


class _Rect(C.Structure):
    _fields_ = [(name, I32) for name in ("left", "top", "right", "bottom")]

    def values(self):
        return [self.left, self.top, self.right, self.bottom]


class _MonitorInfo(C.Structure):
    _fields_ = [("size", U32), ("monitor", _Rect), ("work", _Rect),
                ("flags", U32), ("device", U16 * 32)]


class _DisplayDevice(C.Structure):
    _fields_ = [("size", U32), ("name", U16 * 32), ("description", U16 * 128),
                ("flags", U32), ("identifier", U16 * 128), ("key", U16 * 128)]


class _DevMode(C.Structure):
    # The first union is represented by its display member (16 bytes). Its
    # printer alternative has the same size; no printer/private data is read.
    _fields_ = [("device", U16 * 32), ("spec_version", U16), ("driver_version", U16),
                ("size", U16), ("driver_extra", U16), ("fields", U32),
                ("x", I32), ("y", I32), ("orientation", U32), ("fixed_output", U32),
                ("color", I16), ("duplex", I16), ("y_resolution", I16),
                ("tt_option", I16), ("collate", I16), ("form", U16 * 32),
                ("log_pixels", U16), ("bpp", U32), ("width", U32), ("height", U32),
                ("display_flags", U32), ("frequency", U32), ("icm_method", U32),
                ("icm_intent", U32), ("media_type", U32), ("dither_type", U32),
                ("reserved1", U32), ("reserved2", U32),
                ("panning_width", U32), ("panning_height", U32)]


def _wide(array):
    return bytes(array).decode("utf-16-le").split("\0", 1)[0]


def _mode_record(mode):
    result = {name: int(getattr(mode, name)) for name in
              ("size", "driver_extra", "fields", "spec_version", "driver_version",
               "width", "height", "bpp", "frequency", "orientation", "fixed_output",
               "display_flags", "log_pixels")}
    result.update(device=_wide(mode.device), position=[mode.x, mode.y],
                  public_bytes_hex=bytes(mode).hex())
    return result


def _mode_key(mode):
    return tuple(mode[key] for key in
                 ("width", "height", "bpp", "frequency", "orientation",
                  "fixed_output", "display_flags")) + tuple(mode["position"])


def _client_for(work, frame, maximum):
    width = min(MAX_CLIENT[0], work[2] - work[0] - frame[0], maximum[0] - frame[0])
    height = min(MAX_CLIENT[1], work[3] - work[1] - frame[1], maximum[1] - frame[1])
    if frame[0] < 0 or frame[1] < 0 or width < MIN_CLIENT[0] or height < MIN_CLIENT[1]:
        return None
    return [width, height]


def _eligible(mode, original, frame):
    return (MIN_CLIENT[0] + frame[0] <= mode["width"] <= MAX_MODE[0]
            and MIN_CLIENT[1] + frame[1] <= mode["height"] <= MAX_MODE[1]
            and mode["bpp"] == original["bpp"] and mode["bpp"] >= 32
            and mode["orientation"] == original["orientation"]
            and mode["fixed_output"] == original["fixed_output"]
            and mode["display_flags"] == original["display_flags"]
            and mode["position"] == original["position"]
            and mode["driver_extra"] == 0)


class _Native:
    def __init__(self):
        if sys.platform != "win32":
            raise RuntimeError("wide native display requires Windows")
        if (C.sizeof(_DevMode), C.sizeof(_MonitorInfo), C.sizeof(_DisplayDevice)) != (220, 104, 840):
            raise RuntimeError("unexpected Win32 display ABI")
        # A separate DLL wrapper does not change the shared ui object's ctypes
        # function signatures (its RECT uses ctypes.wintypes).
        self.user = C.WinDLL("user32", use_last_error=True)

        def api(name, result, *args):
            fn = getattr(self.user, name)
            fn.restype, fn.argtypes = result, args
            return fn

        handle = C.c_void_p
        self.is_window = api("IsWindow", I32, handle)
        self.visible = api("IsWindowVisible", I32, handle)
        self.iconic = api("IsIconic", I32, handle)
        self.zoomed = api("IsZoomed", I32, handle)
        self.pid = api("GetWindowThreadProcessId", U32, handle, C.POINTER(U32))
        self.class_name = api("GetClassNameW", I32, handle, C.c_wchar_p, I32)
        self.client = api("GetClientRect", I32, handle, C.POINTER(_Rect))
        self.outer = api("GetWindowRect", I32, handle, C.POINTER(_Rect))
        self.dpi = api("GetDpiForWindow", U32, handle)
        self.monitor = api("MonitorFromWindow", handle, handle, U32)
        self.monitor_info = api("GetMonitorInfoW", I32, handle, C.POINTER(_MonitorInfo))
        self.device = api("EnumDisplayDevicesW", I32, C.c_wchar_p, U32,
                          C.POINTER(_DisplayDevice), U32)
        self.settings = api("EnumDisplaySettingsExW", I32, C.c_wchar_p, U32,
                            C.POINTER(_DevMode), U32)
        self.change_settings = api("ChangeDisplaySettingsExW", I32, C.c_wchar_p,
                                  C.POINTER(_DevMode), handle, U32, handle)
        self.metric = api("GetSystemMetrics", I32, I32)
        self.set_pos = api("SetWindowPos", I32, handle, handle, I32, I32, I32, I32, U32)

    def alive(self, hwnd):
        return bool(self.is_window(hwnd))

    def window(self, hwnd):
        client, outer, pid = _Rect(), _Rect(), U32()
        name = C.create_unicode_buffer(128)
        thread = self.pid(hwnd, C.byref(pid))
        if not (self.is_window(hwnd) and thread and self.visible(hwnd)
                and self.class_name(hwnd, name, len(name)) and name.value == WINDOW_CLASS
                and self.client(hwnd, C.byref(client)) and self.outer(hwnd, C.byref(outer))):
            raise RuntimeError("owned Studio window unavailable")
        if client.left or client.top or self.iconic(hwnd) or self.zoomed(hwnd):
            raise RuntimeError("wide proof needs the normal owned Studio window")
        return dict(hwnd=int(hwnd), pid=pid.value, thread=thread, class_name=name.value,
                    client=[client.right, client.bottom], window_outer=outer.values(),
                    dpi=int(self.dpi(hwnd)))

    def desktop(self, hwnd):
        info = _MonitorInfo()
        info.size = C.sizeof(info)
        monitor = self.monitor(hwnd, 2)
        if not (monitor and self.monitor_info(monitor, C.byref(info))):
            raise RuntimeError("monitor work area unavailable")
        device = _wide(info.device)
        attached = False
        for index in range(32):
            row = _DisplayDevice()
            row.size = C.sizeof(row)
            if not self.device(None, index, C.byref(row), 0):
                break
            if _wide(row.name) == device and row.flags & 1:
                attached = True
                break
        if not attached:
            raise RuntimeError("owned monitor is not an enumerated attached display")
        return dict(device=device, monitor_area=info.monitor.values(), work_area=info.work.values(),
                    monitor_flags=int(info.flags), max_track=[self.metric(59), self.metric(60)])

    def mode(self, device, index=CURRENT_SETTINGS):
        mode = _DevMode()
        mode.size = C.sizeof(mode)
        if not self.settings(device, index, C.byref(mode), 0):
            return None
        if mode.size != C.sizeof(mode) or mode.driver_extra:
            raise RuntimeError("display mode requires unsupported private driver data")
        return _mode_record(mode)

    def change(self, device, record, flags):
        if flags not in (0, CDS_TEST, CDS_FULLSCREEN):
            raise ValueError("display changes must not write registry settings")
        mode = _DevMode.from_buffer_copy(bytes.fromhex(record["public_bytes_hex"]))
        return int(self.change_settings(device, C.byref(mode), None, flags, None))

    def resize(self, hwnd, rect):
        if not self.set_pos(hwnd, None, rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1], 0x14):
            raise RuntimeError("exact owned window resize refused")


def monitor_work_area(hwnd):
    """Read the actual owner's attached monitor without changing its mode."""
    return _Native().desktop(hwnd)["work_area"]


class DisplayScope:
    def __init__(self, ui, hwnd, *, _api=None, _environment=None):
        self.ui, self.hwnd = ui, int(hwnd)
        self.api = _api
        environment = os.environ if _environment is None else _environment
        self.environment = {key: environment.get(key) for key in
                            ("GITHUB_ACTIONS", "RUNNER_ENVIRONMENT", "RUNNER_OS")}
        self.original = None
        self.touched_mode = self.moved_window = False
        self.prepared = self.restoration = None
        self.report = dict(schema="pianino-r2-display-v1", supported=False, reason="not_prepared",
                           changed=False, client=None, work_area=None, window_outer=None, dpi=None,
                           original=None, selected_mode=None, actual_mode=None, modes=[],
                           enumeration_exhausted=False, test_results=[], change_result=None)
        self.report["change_authorized"] = (self.environment["GITHUB_ACTIONS"] == "true"
                                            and self.environment["RUNNER_ENVIRONMENT"] == "github-hosted"
                                            and self.environment["RUNNER_OS"] == "Windows")

    def _window(self):
        window = self.api.window(self.hwnd)
        if self.original and any(window[key] != self.original["window"][key]
                                 for key in ("hwnd", "pid", "thread", "class_name")):
            raise RuntimeError("owned Studio window identity changed")
        return window

    @staticmethod
    def _frame(window):
        rect = window["window_outer"]
        frame = [rect[2] - rect[0] - window["client"][0],
                 rect[3] - rect[1] - window["client"][1]]
        if min(window["client"]) <= 0 or min(frame) < 0:
            raise RuntimeError("owned window client/frame geometry is inconsistent")
        return frame

    def _settled_mode(self, expected):
        for _ in range(30):
            actual = self.api.mode(self.original["desktop"]["device"])
            if actual and _mode_key(actual) == _mode_key(expected):
                return actual
            time.sleep(.05)
        raise RuntimeError("display mode readback differs from the requested enumerated mode")

    def _size(self):
        window, desktop = self._window(), self.api.desktop(self.hwnd)
        if window["dpi"] != 96:
            raise RuntimeError("wide proof requires actual 96 DPI")
        frame, work = self._frame(window), desktop["work_area"]
        client = _client_for(work, frame, desktop["max_track"])
        if client is None:
            return False
        width, height = client[0] + frame[0], client[1] + frame[1]
        left, top = work[0] + (work[2] - work[0] - width) // 2, work[1] + (work[3] - work[1] - height) // 2
        self.moved_window = True
        self.api.resize(self.hwnd, [left, top, left + width, top + height])
        for _ in range(30):
            actual = self._window()
            rect = actual["window_outer"]
            current = self.api.desktop(self.hwnd)
            bounds = current["work_area"]
            if (actual["client"] == client and actual["dpi"] == 96
                    and current["device"] == self.original["desktop"]["device"]
                    and bounds[0] <= rect[0] < rect[2] <= bounds[2]
                    and bounds[1] <= rect[1] < rect[3] <= bounds[3]):
                self.report.update(client=client, window_outer=rect, work_area=bounds, dpi=96,
                                   actual_mode=self.api.mode(current["device"]))
                return True
            time.sleep(.05)
        raise RuntimeError("window did not retain the exact wide client inside its work area")

    def prepare(self):
        if self.prepared is not None:
            return copy.deepcopy(self.prepared)
        try:
            if self.api is None:
                self.api = _Native()
            window, desktop = self._window(), self.api.desktop(self.hwnd)
            original = self.api.mode(desktop["device"])
            if original is None:
                raise RuntimeError("current display mode unavailable")
            self.original = dict(window=window, desktop=desktop, mode=original)
            self.report.update(original=copy.deepcopy(self.original), client=window["client"],
                               window_outer=window["window_outer"], work_area=desktop["work_area"],
                               dpi=window["dpi"], actual_mode=original)
            if self._size():
                self.report.update(supported=True, reason="existing_work_area")
            else:
                if not self.report["change_authorized"]:
                    raise RuntimeError("temporary display change is restricted to a GitHub-hosted Windows runner")
                for index in range(MODE_LIMIT):
                    mode = self.api.mode(desktop["device"], index)
                    if mode is None:
                        self.report["enumeration_exhausted"] = True
                        break
                    self.report["modes"].append(dict(index=index, **mode))
                if not self.report["enumeration_exhausted"]:
                    raise RuntimeError("display mode enumeration reached its 512-mode bound")
                candidates = [mode for mode in self.report["modes"]
                              if _eligible(mode, original, self._frame(window))]
                candidates.sort(key=lambda mode: (mode["frequency"] != original["frequency"],
                                                  mode["width"] * mode["height"], mode["index"]))
                for mode in candidates[:TEST_LIMIT]:
                    result = self.api.change(desktop["device"], mode, CDS_TEST)
                    self.report["test_results"].append(dict(index=mode["index"], result=result))
                    if result == 0:
                        self.report["selected_mode"] = mode
                        break
                selected = self.report["selected_mode"]
                if selected is None:
                    raise RuntimeError("no enumerated bounded display mode passed CDS_TEST")
                self.touched_mode = True
                result = self.api.change(desktop["device"], selected, CDS_FULLSCREEN)
                self.report["change_result"] = result
                self.report["changed"] = result == 0
                if result != 0:
                    raise RuntimeError("temporary display change refused: " + str(result))
                self.report["actual_mode"] = self._settled_mode(selected)
                if not self._size():
                    raise RuntimeError("supported display mode still has insufficient work area")
                self.report.update(supported=True, reason="temporary_enumerated_mode")
        except (OSError, RuntimeError, ValueError) as error:
            self.report.update(supported=False, reason=str(error))
            if self.touched_mode or self.moved_window:
                self.report["rollback"] = self.restore()
        self.prepared = copy.deepcopy(self.report)
        return copy.deepcopy(self.prepared)

    def restore(self):
        if self.restoration is not None and self.restoration["ok"]:
            return copy.deepcopy(self.restoration)
        result = dict(ok=True, changed=self.report["changed"], change_result=None,
                      display_matches_original=None, actual_mode=None, window_restored=None, errors=[])
        if self.original is not None:
            try:
                if self.touched_mode:
                    code = self.api.change(self.original["desktop"]["device"], self.original["mode"], 0)
                    result["change_result"] = code
                    if code != 0:
                        raise RuntimeError("original display restore refused: " + str(code))
                actual = self._settled_mode(self.original["mode"])
                result.update(display_matches_original=True, actual_mode=actual)
            except (OSError, RuntimeError, ValueError) as error:
                result["errors"].append(str(error))
                result["display_matches_original"] = False
            try:
                if (self.moved_window or self.touched_mode) and self.api.alive(self.hwnd):
                    self._window()  # Never resize a recycled HWND of another owner.
                    self.api.resize(self.hwnd, self.original["window"]["window_outer"])
                    window = self._window()
                    result["window_restored"] = all(window[key] == self.original["window"][key]
                                                     for key in ("client", "window_outer", "dpi"))
                    if not result["window_restored"]:
                        raise RuntimeError("original window geometry was not restored exactly")
            except (OSError, RuntimeError, ValueError) as error:
                result["errors"].append(str(error))
                result["window_restored"] = False
        result["ok"] = not result["errors"]
        self.restoration = copy.deepcopy(result)
        return result


def _self_test_suite():
    import unittest

    class Fake:
        def __init__(self, width=1280, height=720, *, fail_apply=False):
            self.original = dict(width=width, height=height, bpp=32, frequency=60,
                                 orientation=0, fixed_output=0, display_flags=0,
                                 position=[0, 0], driver_extra=0)
            self.current = dict(self.original)
            self.modes = [dict(self.original), dict(self.original, width=1920, height=1080)]
            self.rect, self.changes, self.fail_apply = [20, 20, 1316, 779], [], fail_apply
            self.reads = 0

        def alive(self, hwnd):
            return True

        def window(self, hwnd):
            return dict(hwnd=hwnd, pid=73, thread=19, class_name=WINDOW_CLASS, dpi=96,
                        client=[self.rect[2] - self.rect[0] - 16, self.rect[3] - self.rect[1] - 39],
                        window_outer=list(self.rect))

        def desktop(self, hwnd):
            width, height = self.current["width"], self.current["height"]
            return dict(device="fixture-display", monitor_area=[0, 0, width, height],
                        work_area=[0, 0, width, height - 40], max_track=[width + 16, height + 16])

        def mode(self, device, index=CURRENT_SETTINGS):
            if index == CURRENT_SETTINGS:
                return dict(self.current)
            self.reads += 1
            return dict(self.modes[index]) if index < len(self.modes) else None

        def change(self, device, mode, flags):
            self.changes.append(flags)
            if flags == CDS_TEST:
                return 0
            if self.fail_apply and flags == CDS_FULLSCREEN:
                return -2
            self.current = dict(mode)
            return 0

        def resize(self, hwnd, rect):
            self.rect = list(rect)

    class Tests(unittest.TestCase):
        authorized = dict(GITHUB_ACTIONS="true", RUNNER_ENVIRONMENT="github-hosted", RUNNER_OS="Windows")

        def test_windows_abi_uses_fixed_widths(self):
            self.assertEqual((C.sizeof(_DevMode), C.sizeof(_MonitorInfo), C.sizeof(_DisplayDevice)), (220, 104, 840))
            self.assertEqual((_DevMode.fields.offset, _DevMode.bpp.offset, _DevMode.width.offset), (72, 168, 172))

        def test_existing_work_area_needs_no_display_change(self):
            api = Fake(1920, 1080)
            visit = DisplayScope(None, 1, _api=api, _environment={})
            prepared = visit.prepare()
            self.assertTrue(prepared["supported"])
            self.assertEqual(prepared["client"], [1600, 900])
            self.assertEqual(api.changes, [])
            self.assertTrue(visit.restore()["ok"])

        def test_external_or_self_hosted_runner_never_changes_display(self):
            for environment in ({}, dict(self.authorized, RUNNER_ENVIRONMENT="self-hosted")):
                api = Fake()
                visit = DisplayScope(None, 1, _api=api, _environment=environment)
                self.assertFalse(visit.prepare()["supported"])
                self.assertEqual(api.changes, [])
                self.assertTrue(visit.restore()["ok"])

        def test_temporary_mode_and_window_restore_exact_original(self):
            api = Fake()
            original_window = api.window(1)
            visit = DisplayScope(None, 1, _api=api, _environment=self.authorized)
            self.assertTrue(visit.prepare()["supported"])
            self.assertEqual(api.changes, [CDS_TEST, CDS_FULLSCREEN])
            self.assertTrue(visit.restore()["ok"])
            self.assertEqual(api.changes, [CDS_TEST, CDS_FULLSCREEN, 0])
            self.assertEqual(api.window(1), original_window)
            self.assertEqual(_mode_key(api.current), _mode_key(api.original))

        def test_refused_apply_rolls_back_without_success_claim(self):
            api = Fake(fail_apply=True)
            visit = DisplayScope(None, 1, _api=api, _environment=self.authorized)
            result = visit.prepare()
            self.assertFalse(result["supported"])
            self.assertEqual(result["change_result"], -2)
            self.assertTrue(result["rollback"]["ok"])
            self.assertEqual(api.changes, [CDS_TEST, CDS_FULLSCREEN, 0])

        def test_mode_moved_window_restores_when_sizing_fails_before_resize(self):
            class ModeMovedBeforeSizing(Fake):
                dpi = 96

                def window(self, hwnd):
                    return dict(super().window(hwnd), dpi=self.dpi)

                def change(self, device, mode, flags):
                    result = super().change(device, mode, flags)
                    if flags == CDS_FULLSCREEN and result == 0:
                        self.rect = [120, 100, 1416, 859]
                        self.dpi = 120
                    elif flags == 0 and result == 0:
                        self.dpi = 96
                    return result

            api = ModeMovedBeforeSizing()
            original_window = api.window(1)
            visit = DisplayScope(None, 1, _api=api, _environment=self.authorized)
            result = visit.prepare()
            self.assertFalse(result["supported"])
            self.assertEqual(result["reason"], "wide proof requires actual 96 DPI")
            self.assertFalse(visit.moved_window)
            self.assertTrue(result["rollback"]["ok"])
            self.assertTrue(result["rollback"]["window_restored"])
            self.assertEqual(api.window(1), original_window)
            self.assertEqual(_mode_key(api.current), _mode_key(api.original))
            self.assertEqual(api.changes, [CDS_TEST, CDS_FULLSCREEN, 0])

        def test_mode_enumeration_is_bounded_and_never_invents_a_mode(self):
            api = Fake()
            api.modes = [dict(api.original, width=800)] * 600
            visit = DisplayScope(None, 1, _api=api, _environment=self.authorized)
            result = visit.prepare()
            self.assertFalse(result["supported"])
            self.assertEqual(api.reads, MODE_LIMIT)
            self.assertEqual(api.changes, [])

        def test_rotated_depth_changed_and_oversize_modes_are_ineligible(self):
            original = Fake().original
            for change in (dict(bpp=16), dict(orientation=1), dict(width=2000), dict(height=1200)):
                candidate = dict(original, width=1920, height=1080)
                candidate.update(change)
                self.assertFalse(_eligible(candidate, original, [16, 39]))

        def test_clamped_window_is_unsupported_and_restores_geometry(self):
            from unittest.mock import patch

            class Clamped(Fake):
                def resize(self, hwnd, rect):
                    super().resize(hwnd, rect)
                    if rect[2] - rect[0] > 1500:
                        self.rect[2] -= 1

            api = Clamped(1920, 1080)
            original = api.window(1)
            visit = DisplayScope(None, 1, _api=api, _environment=self.authorized)
            with patch.object(time, "sleep", return_value=None):
                result = visit.prepare()
            self.assertFalse(result["supported"])
            self.assertTrue(result["rollback"]["ok"])
            self.assertEqual(api.window(1), original)
            self.assertEqual(api.changes, [])

    return unittest.defaultTestLoader.loadTestsFromTestCase(Tests)


if __name__ == "__main__":
    import unittest

    if sys.argv[1:] != ["--self-test"]:
        raise SystemExit("Use --self-test for portable checks; the native runner imports DisplayScope.")
    result = unittest.TextTestRunner(verbosity=2).run(_self_test_suite())
    raise SystemExit(0 if result.wasSuccessful() else 1)
