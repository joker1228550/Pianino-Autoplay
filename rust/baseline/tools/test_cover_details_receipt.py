"""Synthetic refusal controls for L06; no case below is native UI evidence."""
import ast
from copy import deepcopy
from hashlib import sha256
from pathlib import Path
import struct
import time
from types import SimpleNamespace
import unittest

from accessibility_receipt import require
from browser_receipt import png_bytes
from cover_details_receipt import (ACTIONS, BOUNDARIES, COVER, DETAILS, LINK, PROCESS, STATES, TITLE,
    bitmap, command_contract, cover_choice, cover_surface, fixture_bytes, normalized_pixel,
    online_surface, preview_pixels, stale_refusal)


def button(pattern=10000, enabled=True):
    return dict(patterns=[pattern], enabled=enabled, offscreen=False)


def sidecar(mode=1, png=None):
    raw = b"PNCOVER1"+struct.pack("<Q", 43)+sha256(fixture_bytes()).digest()+bytes([mode])
    if png: raw += png
    return raw+sha256(raw).digest()


def cover(current="auto", candidate="manual", dirty=True):
    nodes = {COVER+name: button() for name in ("file", "clipboard", "hide", "automatic", "archive", "search", "link", "cancel")}
    nodes[COVER+"apply"] = dict(button(enabled=dirty), help="Отмена сведений не отменит эту обложку.")
    a, b = {"auto": ("Авто", "нет"), "manual": ("Вручную", "есть"), "hidden": ("Скрыта", "нет")}[current]
    c, d = {"auto": ("Авто", "нет"), "manual": ("Вручную", "есть"), "hidden": ("Скрыта", "нет")}[candidate]
    nodes[COVER+"current"] = dict(name=f"Сохранённая обложка: {a}. Изображение: {b}.")
    nodes[COVER+"preview"] = dict(name=f"Предпросмотр обложки: {c}. Изображение: {d}. {'Есть неприменённый выбор' if dirty else 'Выбор не изменён'}.")
    nodes[COVER+"summary"] = dict(name="Обложка композиции: "+TITLE, help="Черновик сведений сохранён. Обложка применяется отдельно.")
    return nodes


class CoverDetailsControls(unittest.TestCase):
    def test_bitmap_is_bounded_red_codec_fixture_and_sidecars_bind_exact_source(self):
        bmp = bitmap()
        self.assertEqual((len(bmp), bmp[:2], bmp[-4:]), (58, b"BM", b"\0\0\xff\0"))
        png = png_bytes(1, 1, b"\xff\0\0")
        normalized_pixel(png); cover_choice(sidecar(1, png), "manual"); cover_choice(sidecar(2), "hidden")
        for raw, mode in ((sidecar(2), "manual"), (sidecar(1, png), "hidden"),
                          (sidecar(1, png_bytes(1, 1, b"\0\xff\0")), "manual"), (sidecar(1, png)[:-1], "manual")):
            with self.subTest(mode=mode), self.assertRaises(ValueError): cover_choice(raw, mode)
        for offset in (8, 16, 48):
            raw = bytearray(sidecar(2)); raw[offset] ^= 1; raw[-32:] = sha256(raw[:-32]).digest()
            with self.subTest(offset=offset), self.assertRaises(ValueError): cover_choice(raw, "hidden")
        for png in (png_bytes(2, 1, b"\xff\0\0"*2), png_bytes(1, 1, b"\xff\0\0")+b"trailing"):
            with self.assertRaises(ValueError): normalized_pixel(png)

    def test_cover_surface_requires_separate_current_and_candidate_and_no_parent_commands(self):
        nodes = cover(); cover_surface(nodes, "auto", "manual", True)
        for identity, key, value in ((COVER+"apply", "enabled", False), (COVER+"apply", "help", "Сохранить всё"),
                (COVER+"current", "name", nodes[COVER+"preview"]["name"]), (COVER+"summary", "help", "Другой родитель"),
                (COVER+"file", "patterns", [])):
            changed = deepcopy(nodes); changed[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): cover_surface(changed, "auto", "manual", True)
        for identity in (DETAILS+"save", "library.action.details", COVER+"online.submit"):
            changed = deepcopy(nodes); changed[identity] = button()
            with self.subTest(identity=identity), self.assertRaises(ValueError): cover_surface(changed, "auto", "manual", True)

    def test_online_fields_use_real_value_pattern_and_never_show_fetched_results(self):
        nodes = {COVER+"online.field.0": dict(button(10002), value=LINK, value_readonly=False),
            COVER+"online.submit": button(), COVER+"online.cancel": button(), COVER+"online.choose": button(enabled=False),
            COVER+"online.direct": button(), COVER+"online.page": button()}
        online_surface(nodes, True, LINK)
        for identity, value in ((COVER+"apply", button()), (DETAILS+"value", button()),
                                (COVER+"online.result.0", button()), (COVER+"online.field.1", button())):
            changed = deepcopy(nodes); changed[identity] = value
            with self.subTest(identity=identity), self.assertRaises(ValueError): online_surface(changed, True, LINK)
        changed = deepcopy(nodes); changed[COVER+"online.field.0"]["value"] = "MUST NOT APPLY"
        with self.assertRaises(ValueError): online_surface(changed, True, LINK)

    def test_pixel_reader_distinguishes_both_actual_preview_regions_with_window_offset(self):
        nodes = {"pianino.studio": dict(bounds=[20, 30, 880, 520]), COVER+"current": dict(bounds=[80, 162, 104, 104]),
                 COVER+"preview": dict(bounds=[204, 162, 104, 104])}
        pixels = bytearray(880*520*3)
        for y in range(132, 236):
            for x in range(184, 288): pixels[(y*880+x)*3:(y*880+x)*3+3] = b"\xff\0\0"
        raw = png_bytes(880, 520, bytes(pixels))
        preview_pixels(raw, nodes, False, True)
        with self.assertRaises(ValueError): preview_pixels(raw, nodes, True, False)
        changed = deepcopy(nodes); changed[COVER+"preview"]["bounds"] = nodes[COVER+"current"]["bounds"]
        with self.assertRaises(ValueError): preview_pixels(raw, changed, False, True)

    def test_producer_recipe_matches_independent_action_and_observation_contract(self):
        # Compile only the action recipe, with recording IO. This catches a
        # renamed/misordered native command without importing Windows libraries.
        source = ast.parse(Path(__file__).with_name("cover_details_window.py").read_text(encoding="utf-8"))
        cls = next(node for node in source.body if isinstance(node, ast.ClassDef) and node.name == "Proof")
        cls.body = [node for node in cls.body if isinstance(node, ast.FunctionDef) and node.name in ("run", "invoke")]
        context = dict(PersonalProof=object, COVER=COVER, DETAILS=DETAILS, PROCESS=PROCESS, TITLE=TITLE, LINK=LINK,
                       stale_refusal=stale_refusal, require=require, time=time)
        exec(compile(ast.Module(body=[cls], type_ignores=[]), "<L06 recipe>", "exec"), context)
        class Recipe(context["Proof"]):
            def __init__(self):
                self.commands, self.rows, self.evidence = [], [], {}
                self.deadline = float("inf")
                self.midi = self.variant = self.corrupt = self.profile = None
                self.client = SimpleNamespace(finish=lambda: self.call("client_quit", "quit"))
            def call(self, label, op, **args):
                args.pop("allow_error", None)
                if op in ("invoke", "focus", "select", "set-value"):
                    args.setdefault("text", ""); args.setdefault("number", 0)
                self.commands.append(dict(label=label, request=dict(op=op, **args)))
                return dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991) if op.startswith("retained-") else dict(ok=True, result=True)
            def launch(self, label): self.call(label+"-bind", "bind", pid=7, hwnd=17)
            def observe(self, step):
                self.call(step+"-snapshot-0", "snapshot"); self.rows.append(dict(step=step, command=len(self.commands)))
            def owned(self): pass
            def shot(self, name): pass
            def escape(self): pass
            def close(self): pass
            def retain(self, path, name): pass
        recipe = Recipe(); recipe.run(); command_contract(recipe.commands, recipe.rows)
        self.assertEqual(len(recipe.rows), len(STATES))
        for label, key, value in (("save-cover", "id", DETAILS+"save"), ("stale-search-value", "key", "parent-value"),
                                 ("open-link", "id", COVER+"online.submit"), ("type-title", "text", "Different draft")):
            changed = deepcopy(recipe.commands); next(row for row in changed if row["label"] == label)["request"][key] = value
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(changed, recipe.rows)
        changed = deepcopy(recipe.rows); changed[-1]["command"] = changed[-2]["command"]
        with self.assertRaises(ValueError): command_contract(recipe.commands, changed)


if __name__ == "__main__": unittest.main()
