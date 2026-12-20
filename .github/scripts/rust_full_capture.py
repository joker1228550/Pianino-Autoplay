"""Capture only the owned Full proof's saved-trash review and ready scenes.

The legacy pane has no border-colored checkbox outlines when both rows are
marked. Its actual row, checkbox and action regions define this capture gate;
palette totals remain diagnostics, including the optional border color.
"""
from collections import Counter
import hashlib
import struct

import rust_candidate_capture as owned


def raster(rgb, width, height, marked):
    if (width, height) != (960, 600) or len(rgb) != width * height * 3 or type(marked) is not bool:
        raise AssertionError("unexpected saved-trash raster geometry or stage")
    colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    palette = {name: colors[color] for name, color in (
        ("background", (8, 9, 20)), ("surface", (20, 22, 43)),
        ("border", (43, 48, 75)), ("cyan", (68, 255, 223)), ("marked", (40, 39, 75)))}
    row = (40, 39, 75) if marked else (20, 22, 43)
    checkbox = (68, 255, 223) if marked else (20, 22, 43)
    outline = (68, 255, 223) if marked else (43, 48, 75)
    # canvas/legacy.rs: TOP154, STEP48; two fixed public trash identities.
    regions = [(f"row-{i}", (82, top + 2, 920, top + 44), row, 838 * 42 // 2)
               for i, top in enumerate((154, 202), 1)]
    regions += [(f"checkbox-{i}", (51, top + 16, 65, top + 30), checkbox, 14 * 14 // 2)
                for i, top in enumerate((154, 202), 1)]
    regions += [(f"outline-{i}", (49, top + 14, 67, top + 32), outline, 18 * 18 // 2 if marked else 20)
                for i, top in enumerate((154, 202), 1)]
    regions += [("apply", (668, 538, 916, 566), checkbox, 248 * 28 // 2),
                ("back", (44, 538, 154, 566), (20, 22, 43), 110 * 28 // 2)]
    measured, fitted = [], True
    for name, rect, color, minimum in regions:
        left, top, right, bottom = rect
        count = sum(rgb[offset] == color[0] and rgb[offset + 1] == color[1]
                    and rgb[offset + 2] == color[2] for y in range(top, bottom)
                    for offset in range((y * width + left) * 3, (y * width + right) * 3, 3))
        measured.append(dict(name=name, rect=list(rect), rgb=list(color), pixels=count))
        fitted = fitted and count > minimum
    valid = (fitted and len(colors) >= 16 and palette["background"] > 1000
             and palette["surface"] > 1000 and palette["cyan"] > 20)
    return dict(colors=len(colors), palette=palette, regions=measured), valid


def capture(view, win, path, marked):
    import ctypes as C

    win.check(type(marked) is bool, "explicit saved-trash capture stage required")
    owned._owner(view, win)
    geometry = owned._geometry(view, win)
    win.check(geometry["client"] == [960, 600] and geometry["dpi"] == 96 and owned._inside(geometry),
              "saved-trash capture client must fit the measured virtual desktop at 96 DPI")
    width, height = geometry["client"]
    dc = win.create_dc(None)
    win.check(dc, "Cannot allocate Full capture DC")
    bits = C.c_void_p()
    header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32,
                                               0, width * height * 4, 0, 0, 0, 0))
    bitmap, old, attempts = None, None, []
    scene = "saved-trash-confirm" if marked else "saved-trash-ready"
    try:
        bitmap = win.create_dib(dc, header, 0, C.byref(bits), None, 0)
        win.check(bitmap and bits.value, "Cannot allocate Full capture DIB")
        old = win.select_object(dc, bitmap)
        win.check(old, "Cannot select Full capture DIB")
        high = win.high_contrast()
        for flags in (3, 1):
            owned._owner(view, win)
            C.memset(bits, 0, width * height * 4)
            C.set_last_error(0)
            printed = bool(win.print_window(view.hwnd, dc, flags))
            error = C.get_last_error()
            raw = C.string_at(bits, width * height * 4)
            rgb = bytearray(width * height * 3)
            rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
            measured, valid = raster(rgb, width, height, marked)
            after = owned._geometry(view, win)
            stable = after == geometry
            if printed and stable and not high and valid:
                owned._owner(view, win)
                data = win.png_bytes(width, height, rgb)
                with path.open("xb") as file:
                    file.write(data)
                return dict(file=path.name, sha256=hashlib.sha256(data).hexdigest(),
                    width=width, height=height, theme="neon", capture_flags=flags,
                    geometry=geometry, **measured)
            attempts.append((dict(accepted=False, pid=view.process.pid, hwnd=int(view.hwnd),
                capture_flags=flags, print_succeeded=printed, winerror=error,
                geometry_after=after, geometry_stable=stable, high_contrast=high,
                scene=scene, marked=marked, **measured), rgb))
        owned._failed(path, win, geometry, scene, attempts)
        raise AssertionError("Blank/clipped or wrong-state native Full frame; rejected rasters saved")
    finally:
        if old:
            win.select_object(dc, old)
        if bitmap:
            win.delete_object(bitmap)
        win.delete_dc(dc)
