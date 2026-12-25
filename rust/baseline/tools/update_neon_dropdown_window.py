#!/usr/bin/env python3
"""Add actual update ComboBox paint/ownership proof to the ordinary route."""
import ctypes as C
from ctypes import wintypes as W

import recognition_window as win
import update_settings_window as base
from update_settings_receipt import MODE, require


class ComboInfo(C.Structure):
    _fields_ = [
        ("size", W.DWORD), ("item", W.RECT), ("button", W.RECT),
        ("state", W.DWORD), ("combo", W.HWND), ("edit", W.HWND),
        ("list", W.HWND),
    ]


get_info = win.api("GetComboBoxInfo", W.BOOL, W.HWND, C.POINTER(ComboInfo))


class ArrowProof(base.Proof):
    def combo_geometry(self):
        panel = self.panel
        control = panel.control(MODE)
        info = ComboInfo()
        info.size = C.sizeof(info)
        require(get_info(control, C.byref(info)) and info.combo == control and info.list,
                "actual update ComboBox geometry missing")
        origin, child, client = W.POINT(), W.POINT(), W.RECT()
        require(win.client_to_screen(panel.hwnd, C.byref(origin))
                and win.client_to_screen(control, C.byref(child))
                and self.ui.get_client(control, C.byref(client)), "update field coordinates missing")
        pid = W.DWORD()
        require(win.window_pid(info.list, C.byref(pid)) and pid.value == self.process.pid,
                "update ComboBox list escaped owner")
        x, y = child.x - origin.x, child.y - origin.y
        a = info.button
        return dict(control_hwnd=int(control), list_hwnd=int(info.list), list_pid=pid.value,
                    client=[x, y, x + client.right, y + client.bottom],
                    arrow=[x + a.left, y + a.top, x + a.right, y + a.bottom],
                    enabled=bool(self.ui.enabled(control)),
                    expanded=bool(panel.message(control, 0x157)),
                    selection=panel.message(control, 0x147))

    def shot(self, name):
        if name == "updates-initial.png":
            before = self.combo_geometry()
            control = self.panel.control(MODE)
            require(before["enabled"] and not before["expanded"], "initial update field state")
            self.panel.message(control, 0x14f, 1)
            self.wait(lambda: self.panel.message(control, 0x157) != 0, "actual update list open")
            opened = self.combo_geometry()
            require(opened["expanded"] and win.is_visible(opened["list_hwnd"]),
                    "actual native update popup not visible")
            self.panel.message(control, 0x14f, 0)
            self.wait(lambda: self.panel.message(control, 0x157) == 0, "actual update list closed")
            closed = self.combo_geometry()
            require(closed == before and not win.is_visible(closed["list_hwnd"]),
                    "native update popup changed the selected preference")
            self.evidence["dropdown_popup"] = dict(before=before, opened=opened, closed=closed)
        before = self.combo_geometry()
        require(not before["expanded"], "cannot capture an open native update field")
        super().shot(name)
        require(self.combo_geometry() == before, "update field changed during capture")
        self.evidence["captures"][-1]["dropdown"] = before


if __name__ == "__main__":
    base.Proof = ArrowProof
    base.main()
