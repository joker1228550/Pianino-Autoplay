"""Capture the real owned Studio window within the runner's virtual desktop.

The candidate proof exercises update/acknowledgement, not oversized layouts.
Use the explicitly requested scene's native palette and preserve rejected
rasters as failure evidence. A selected Library row has a different fill
from the unselected surface used by Home and the recognition window.
All Win32 bindings are obtained from the caller's recognition_window module.
"""
from collections import Counter
import hashlib
import json
import struct


CLIENT = (960, 600)
SCENES = ("home", "library-selected-one", "source-note-editor")
PALETTE = (("background", (8, 9, 20), 1000),
           ("surface", (20, 22, 43), 1000),
           ("border", (43, 48, 75), 30),
           ("cyan", (68, 255, 223), 20))


def _target(outer, client, origin, desktop):
    """Preserve measured frame margins and fit the actual client origin."""
    left, top, screen_width, screen_height = desktop
    width, height = CLIENT
    if screen_width < width or screen_height < height:
        raise AssertionError("virtual desktop cannot contain the candidate proof client")
    if outer[2] - outer[0] < client[0] or outer[3] - outer[1] < client[1]:
        raise AssertionError("invalid measured native window margins")
    x = max(left, min(origin[0], left + screen_width - width))
    y = max(top, min(origin[1], top + screen_height - height))
    return (outer[0] + x - origin[0], outer[1] + y - origin[1],
            outer[2] - outer[0] + width - client[0],
            outer[3] - outer[1] + height - client[1])


def _owner(view, win):
    import ctypes as C
    from ctypes import wintypes as W

    pid, name = W.DWORD(), C.create_unicode_buffer(128)
    win.check(view.process.poll() is None, "owned capture process has exited")
    win.check(win.window_pid(view.hwnd, C.byref(pid)) and pid.value == view.process.pid,
              "capture HWND no longer belongs to the retained process")
    win.check(win.class_name(view.hwnd, name, len(name))
              and name.value == "Pianino.Neon.Preview.M1", "capture HWND is not the main Studio window")


def _geometry(view, win):
    import ctypes as C
    from ctypes import wintypes as W

    result = view.geometry()
    origin = W.POINT()
    win.check(win.client_to_screen(view.hwnd, C.byref(origin)), "cannot read capture client origin")
    metric = win.api("GetSystemMetrics", C.c_int, C.c_int)
    return dict(client=result["client"], dpi=result["dpi"], origin=[origin.x, origin.y],
                virtual=[metric(i) for i in (76, 77, 78, 79)])


def _inside(geometry):
    x, y = geometry["origin"]
    width, height = geometry["client"]
    left, top, screen_width, screen_height = geometry["virtual"]
    return (left <= x and top <= y and x + width <= left + screen_width
            and y + height <= top + screen_height)


def fit(view, win):
    import ctypes as C
    from ctypes import wintypes as W

    _owner(view, win)
    before, outer = _geometry(view, win), W.RECT()
    win.check(win.get_rect(view.hwnd, C.byref(outer)), "cannot measure native window frame")
    target = _target((outer.left, outer.top, outer.right, outer.bottom),
                     before["client"], before["origin"], before["virtual"])
    position = win.api("SetWindowPos", W.BOOL, W.HWND, W.HWND,
                       C.c_int, C.c_int, C.c_int, C.c_int, W.UINT)
    # NOOWNERZORDER | NOCOPYBITS | NOACTIVATE | NOZORDER. Do not reuse an
    # oversized backing surface or alter the desktop/focus of another app.
    win.check(position(view.hwnd, None, *target, 0x0314), "cannot fit owned candidate window")
    redraw = win.api("RedrawWindow", W.BOOL, W.HWND, C.POINTER(W.RECT), W.HANDLE, W.UINT)
    # INVALIDATE | NOCHILDREN | UPDATENOW, followed by an owner-thread ack.
    win.check(redraw(view.hwnd, None, None, 0x0141), "cannot redraw fitted candidate window")
    view.message(view.hwnd, 0)
    _owner(view, win)
    after = _geometry(view, win)
    win.check(after["client"] == list(CLIENT) and _inside(after),
              "candidate client did not fit the measured virtual desktop")
    return dict(requested_client=list(CLIENT), before=before, after=after)


def _scene_region(rgb, width, height, scene):
    if scene not in SCENES:
        raise AssertionError("unknown candidate capture scene")
    if scene == "home":
        return None
    if scene == "source-note-editor":
        # canvas/source.rs::source_form at the fixed 960x600 proof size:
        # begin() focuses strength (field0); its rounded selection is
        # x41,y213,w428,h54 and mix(SURFACE,CYAN,1,9) = 0x192f3f.
        # The independent receipt also binds this frame to the post-Cancel
        # UIA read of velocity64 and the actual focused strength control.
        if (width, height) != CLIENT or len(rgb) != width * height * 3:
            raise AssertionError("candidate Source editor raster has unexpected geometry")
        rect, color = [41, 213, 469, 267], [25, 47, 63]
    else:
        # canvas/music.rs::music_rows: TOP=150, row height37, x36, width=w-72;
        # selected fill=0x28274b. Check its location, not matching pixels
        # elsewhere in the window. The receipt requires one marked row.
        if width <= 72 or height < 187 or len(rgb) != width * height * 3:
            raise AssertionError("candidate Library raster cannot contain its selected row")
        rect, color = [36, 150, width - 36, 187], [40, 39, 75]
    pixels = sum(rgb[offset] == color[0] and rgb[offset + 1] == color[1]
                 and rgb[offset + 2] == color[2]
                 for y in range(rect[1], rect[3])
                 for offset in range((y * width + rect[0]) * 3, (y * width + rect[2]) * 3, 3))
    return dict(rect=rect, rgb=color, pixels=pixels)


def _valid(colors, high, scene, region):
    if scene not in SCENES:
        raise AssertionError("unknown candidate capture scene")
    if scene == "home":
        if region is not None:
            return False
    else:
        if region is None:
            return False
        left, top, right, bottom = region["rect"]
        if region["pixels"] <= (right - left) * (bottom - top) // 2:
            return False
    if high:
        return len(colors) >= 8
    # Home retains the recognition palette gate. Library and Source editor
    # require their exact selected region; the unselected flat surface is
    # absent from these scenes (Source uses gradient panels).
    palette = PALETTE if scene == "home" else [row for row in PALETTE if row[0] != "surface"]
    return len(colors) >= 16 and all(colors[rgb] > floor for _, rgb, floor in palette)


def _failed(path, win, geometry, scene, attempts):
    rows = []
    for metadata, rgb in attempts:
        name = f"{path.stem}.failed-flags{metadata['capture_flags']}.png"
        data = win.png_bytes(*geometry["client"], rgb)
        with (path.parent / name).open("xb") as file:
            file.write(data)
        rows.append(dict(metadata, file=name, bytes=len(data), sha256=hashlib.sha256(data).hexdigest()))
    document = dict(schema="pianino.rust-candidate.capture-failure.v1", accepted=False,
                    scene=scene, geometry=geometry, attempts=rows)
    with (path.parent / f"{path.stem}.capture-failure.json").open("x", encoding="utf-8") as file:
        json.dump(document, file, ensure_ascii=False, indent=2)
        file.write("\n")


def capture(view, win, path, scene):
    import ctypes as C

    win.check(scene in SCENES, "unknown candidate capture scene")
    _owner(view, win)
    geometry = _geometry(view, win)
    win.check(geometry["client"] == list(CLIENT) and _inside(geometry),
              "candidate capture client no longer fits the virtual desktop")
    width, height = geometry["client"]
    dc = win.create_dc(None)
    win.check(dc, "Cannot allocate capture DC")
    bits = C.c_void_p()
    header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32,
                                               0, width * height * 4, 0, 0, 0, 0))
    bitmap, old, attempts = None, None, []
    try:
        bitmap = win.create_dib(dc, header, 0, C.byref(bits), None, 0)
        win.check(bitmap and bits.value, "Cannot allocate capture DIB")
        old = win.select_object(dc, bitmap)
        win.check(old, "Cannot select capture DIB")
        high = win.high_contrast()
        for flags in (3, 1):
            _owner(view, win)
            C.memset(bits, 0, width * height * 4)
            C.set_last_error(0)
            printed = bool(win.print_window(view.hwnd, dc, flags))
            error = C.get_last_error()
            raw = C.string_at(bits, width * height * 4)
            rgb = bytearray(width * height * 3)
            rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
            colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
            region = _scene_region(rgb, width, height, scene)
            palette = {name: colors[color] for name, color, _ in PALETTE}
            after = _geometry(view, win)
            stable = after == geometry
            if printed and stable and _valid(colors, high, scene, region):
                _owner(view, win)
                data = win.png_bytes(width, height, rgb)
                with path.open("xb") as file:
                    file.write(data)
                return dict(file=path.name, sha256=hashlib.sha256(data).hexdigest(),
                            width=width, height=height, colors=len(colors),
                            theme="system-high-contrast" if high else "neon", capture_flags=flags,
                            scene=scene, palette=palette, scene_region=region)
            attempts.append((dict(accepted=False, pid=view.process.pid, hwnd=int(view.hwnd),
                                  capture_flags=flags, print_succeeded=printed, winerror=error,
                                  geometry_after=after, geometry_stable=stable, colors=len(colors),
                                  high_contrast=high, black_pixels=colors[(0, 0, 0)],
                                  scene=scene, palette=palette, scene_region=region), rgb))
        _failed(path, win, geometry, scene, attempts)
        raise AssertionError("Blank/clipped or wrong-theme native candidate frame; rejected rasters saved")
    finally:
        if old:
            win.select_object(dc, old)
        if bitmap:
            win.delete_object(bitmap)
        win.delete_dc(dc)
