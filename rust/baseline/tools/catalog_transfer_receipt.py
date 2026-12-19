"""Strict tiny VP-card transfer evidence; independent PNPROJ07/LRT1/PNTR reader.

No PE, network request, physical audio/game input or real playlist is used.
The native proof uses production catalog, preview, editor and save routes.
"""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import re
import struct
import subprocess

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from legacy_timing_receipt import checked, integer_map, rules_blob, signed_payload
from legacy_timing_receipt import SOURCE_FILES as LEGACY_SOURCES

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.catalog-transfer.native.v1"
SUBDIR = "catalog-transfer"
PANEL_CLASS = "Pianino.Neon.Catalog.Transfer"
PANEL_CAPTION = "Pianino Studio · Перенос карточки в текст"
PANEL_METRIC = 0x8180
PROFILE = b"PNTIME1\0\x01"
TEXT = "q;w r:s"
SOURCE = ("Version: 3.0\nDELAYS\n5\n \n20\n,\n100\n:\n0\n;\n55\n@\n77\n"
          "CUSTOM NOTES\n0\nSPEEDS\n55\n95\nNOTES\n0\n" + TEXT).encode()
TIMED_URL = "https://virtualpiano.net/music-sheet/fixture-transfer-timed/"
UNTIMED_URL = "https://virtualpiano.net/music-sheet/fixture-transfer-plain/"
TIMED_HTML = ("<!doctype html><html><head><title>Transfer timing fixture | Virtual Piano</title></head>"
              "<body><h1>Transfer timing fixture</h1><span id=\"tempo\">120</span>"
              "<div id=\"sheet-content\"><p class=\"wp-block-paragraph\">a|b| c</p></div>"
              "</body></html>\n").encode()
UNTIMED_HTML = ("<!doctype html><html><head><title>Transfer plain fixture | Virtual Piano</title></head>"
                "<body><h1>Transfer plain fixture</h1>"
                "<div id=\"sheet-content\"><p class=\"wp-block-paragraph\">e|f</p></div>"
                "</body></html>\n").encode()
SEARCH = ('[{"id":318721,"title":"Transfer timing fixture","url":"' + TIMED_URL
          + '"},{"id":318722,"title":"Transfer plain fixture","url":"' + UNTIMED_URL + '"}]').encode()
TIMED_TEXT, UNTIMED_TEXT = "a;b:c\n", "e;f\n"
CHARACTERS = " ,:;@"
ORIGINAL_PAUSES = {"32": [20, 0], "44": [100, 0], "58": [0, 0], "59": [55, 0], "64": [77, 0]}
BEFORE_PAUSES = {**ORIGINAL_PAUSES, "44": [-1, -1], "59": [55, 1]}
AFTER_PAUSES = {**BEFORE_PAUSES, "44": [1500, 0], "58": [875, 0]}
PRACTICE = (0, 30, 43, 160, 161, 162, 163, 164, 165, 170, 175,
            760, 761, 762, 763, 764, 765, 766, 767, 768, 769, 772, 774, 775)
CATALOG_ACTION, CATALOG_METRIC = 0x8164, 0x8165
# SourceId discriminants, not source-directory rows or Format indices.
SOURCE_ONLINE_SEQUENCER, SOURCE_VIRTUAL_PIANO = 0, 6
CATALOG_KEYS = (0, 1, 2, 3, 4, 6, 11, 12, 20, 21, 22, 23, 24, 25, 26, 29, 32, 34, 35, 36, 37, 38, 39, 78, 79, 82, 86, 87)
PANEL_KEYS = (*range(1, 19), 22, 23, 24, 25)
PANEL_LABELS = tuple(range(1301, 1309))
PANEL_BOUNDS = {1301: [20, 104, 320, 26], 1302: [360, 104, 340, 26],
                1303: [20, 164, 680, 124], 1304: [20, 324, 680, 148],
                1305: [480, 514, 220, 36], 1306: [322, 514, 146, 36],
                1307: [20, 564, 680, 44], 1308: [20, 44, 680, 48]}
PROCESS_LABELS = ("ordinary", "valid_restart", "invalid_restart", "midi")
FILES = (
    "source.autoplay", "search.json", "timed.html", "untimed.html", "profile-before.v1",
    "before.pianino", "cancel.pianino", "replace.pianino", "undo.pianino", "redo.pianino",
    "append.pianino", "untimed.pianino", "stale-refused.pianino", "applied.pianino",
    "invalid.pianino", "profile-after.v1", "source-after.autoplay",
)
PROJECT_EXPECTATIONS = {
    "before.pianino": (TEXT, "before"), "cancel.pianino": (TEXT, "before"),
    "replace.pianino": (TIMED_TEXT, "after"), "undo.pianino": (TEXT, "before"),
    "redo.pianino": (TIMED_TEXT, "after"), "append.pianino": (TEXT + TIMED_TEXT, "before"),
    "untimed.pianino": (UNTIMED_TEXT, "after"), "stale-refused.pianino": (UNTIMED_TEXT, "stale"),
    "applied.pianino": (UNTIMED_TEXT, "after"), "invalid.pianino": (UNTIMED_TEXT + "[", "after"),
}
STEPS = (
    "source_ready", "legacy_open", "baseline_saved", "timed_ready", "preview_cancel", "cancelled",
    "preview_append", "appended", "undo_append", "preview_replace", "replaced", "undo_replace", "redo_replace",
    "untimed_ready", "preview_untimed", "untimed", "timed_stale_ready", "preview_stale", "stale_rules",
    "stale_refused", "stale_saved", "rule_restored", "music_applied", "applied_saved", "valid_restart",
    "invalid_saved", "invalid_restart", "midi_source", "midi_ready", "midi_refused",
)
PREVIEWS = {
    "preview_cancel": (0, TIMED_TEXT, "after", "before", "timed"),
    "preview_append": (1, TEXT + TIMED_TEXT, "before", "before", "timed"),
    "preview_replace": (0, TIMED_TEXT, "after", "before", "timed"),
    "preview_untimed": (0, UNTIMED_TEXT, "after", "after", "untimed"),
    "preview_stale": (0, TIMED_TEXT, "after", "after", "timed"),
    "stale_rules": (0, TIMED_TEXT, "after", "after", "timed"),
    "stale_refused": (0, TIMED_TEXT, "after", "after", "timed"),
}
FRAMES = {
    "transfer-append.png": ("preview_append", 720, 620),
    "transfer-preview.png": ("preview_replace", 720, 620),
    "transfer-editor.png": ("redo_replace", 880, 520),
    "transfer-no-timing.png": ("preview_untimed", 720, 620),
    "transfer-stale.png": ("stale_refused", 720, 620),
    "transfer-restored.png": ("invalid_restart", 880, 520),
}
SOURCE_FILES = tuple(dict.fromkeys((*LEGACY_SOURCES,
    *("rust/crates/neon/src/" + name for name in (
        "catalog.rs", "catalog/browse.rs", "catalog/query.rs", "catalog/sources.rs", "catalog/history.rs",
        "catalog_fetch.rs", "catalog_fetch/virtual_piano.rs", "catalog_fetch/html.rs",
        "catalog_browser.rs", "catalog_project.rs", "catalog_project/codec.rs", "catalog_project/virtual_piano.rs",
        "catalog_transfer.rs", "canvas/catalog.rs", "canvas/catalog/material.rs",
        "shortcuts.rs", "shortcut_bindings.rs", "canvas/shortcuts.rs", "win/shortcuts.rs",
        "catalog_virtual.rs", "catalog_virtual/notation.rs", "catalog_virtual/timing.rs",
        "catalog_virtual_fetch.rs", "catalog_virtual_fetch/html.rs", "catalog_virtual_fetch/page.rs",
        "catalog_virtual_fetch/entities.rs", "catalog_download/snapshot.rs", "win/catalog.rs",
        "win/catalog/material.rs", "win/catalog/worker.rs", "win/catalog/transfer.rs", "win/accessibility/catalog.rs",
        "notes/writing/catalog_transfer.rs", "notes/writing/catalog_transfer/tests.rs")),
    *("rust/baseline/tools/" + name for name in (
        "catalog_transfer_window.py", "catalog_transfer_receipt.py", "catalog_transfer_tests.py")),
)))


def expected_rules(stage="after"):
    table = ORIGINAL_PAUSES if stage == "original" else BEFORE_PAUSES if stage == "before" else AFTER_PAUSES
    return dict(normal=55 if stage in ("original", "before") else 501 if stage == "stale" else 500,
                fast=95 if stage in ("original", "before") else 250, hold=25, mappings=[],
                pauses=[[int(code), *pair] for code, pair in table.items() if pair[0] >= 0])


def live_text_rules(step):
    if step == "legacy_open":
        return TEXT, "original"
    if step == "appended":
        return TEXT + TIMED_TEXT, "before"
    if step in ("baseline_saved", "timed_ready", "preview_cancel", "cancelled", "preview_append",
                "undo_append", "preview_replace", "undo_replace"):
        return TEXT, "before"
    if step in ("replaced", "redo_replace", "untimed_ready", "preview_untimed"):
        return TIMED_TEXT, "after"
    if step in ("stale_rules", "stale_refused", "stale_saved"):
        return UNTIMED_TEXT, "stale"
    if step in ("invalid_saved", "invalid_restart"):
        return UNTIMED_TEXT + "[", "after"
    if step in ("untimed", "timed_stale_ready", "preview_stale", "rule_restored", "applied_saved", "valid_restart"):
        return UNTIMED_TEXT, "after"
    return None, None


def expected_editor(step):
    text, stage = live_text_rules(step)
    # Exact MIDI first opens Source for its unavailable-entry snapshot, then
    # leaves it before opening the ordinary catalog through Controls.
    values = {0: 0, 30: int(step not in ("midi_ready", "midi_refused")),
              43: 0, 160: int(text is not None), 774: 1}
    if text is None:
        values.update({key: -1 for key in (761, 762, 763, 764, 765, 766, 767, 768, 769, 772, 775)})
        return values, {str(ord(c)): [-1, -1] for c in CHARACTERS}
    rules = expected_rules(stage)
    table = {str(code): [ms, manual] for code, ms, manual in rules["pauses"]}
    pauses = {str(ord(c)): table.get(str(ord(c)), [-1, -1]) for c in CHARACTERS}
    values.update({162: len(text.encode()), 170: 0, 175: 0, 761: 1,
                   762: rules["normal"], 763: rules["fast"], 764: rules["hold"], 765: len(rules["pauses"]),
                   766: sum(p[2] for p in rules["pauses"]), 775: int(step in ("invalid_saved", "invalid_restart")),
                   772: 1055000 if step in ("applied_saved", "valid_restart", "invalid_saved", "invalid_restart") else 295000})
    if step in ("invalid_saved", "invalid_restart"):
        values[164] = len(UNTIMED_TEXT)
    if step in ("valid_restart", "invalid_restart"):
        values.update({767: 0, 768: 0, 769: 1})
    return values, pauses


def expected_panel(step):
    mode, text, stage, before_stage, source = PREVIEWS[step]
    rules, before = expected_rules(stage), expected_rules(before_stage)
    values = {1: 1, 2: 0, 3: 1, 4: mode, 5: int(step == "stale_refused"), 6: 0,
              7: rules["normal"], 8: rules["fast"], 9: len(rules["pauses"]),
              10: sum(row[2] for row in rules["pauses"]), 11: len(text.encode()), 12: 96,
              15: int(step not in ("stale_rules", "stale_refused")),
              16: int(step not in ("stale_rules", "stale_refused")), 17: 1, 18: int(source == "timed"),
              22: before["normal"], 23: before["fast"], 24: len(before["pauses"]),
              25: sum(row[2] for row in before["pauses"])}
    table = {str(code): [ms, manual] for code, ms, manual in rules["pauses"]}
    return values, {str(ord(c)): table.get(str(ord(c)), [-1, -1]) for c in CHARACTERS}


def single_project(raw):
    payload = signed_payload(raw, 92)
    require(payload[:8] == b"PNPROJ01" and payload[8:12] in (b"MIDI", b"NOTE"), "transfer nested project schema")
    plan, name_len, source_len, edits = struct.unpack_from("<4I", payload, 12)
    require(plan == 1 and 0 < name_len <= 1024 and source_len > 0 and edits == 0
            and len(payload) == 60 + name_len + source_len, "transfer nested project bounds")
    name = payload[60:60 + name_len].decode("utf-8")
    source = payload[60 + name_len:]
    require(name == "source.autoplay" and sha256(source).digest() == payload[28:60], "transfer nested source identity")
    return payload[8:12], source


def decode_project(raw):
    payload = signed_payload(raw, 108)
    require(payload[:12] == b"PNPROJ07LTXT", "transfer explicit legacy draft schema")
    flags, source_len, active_len, text_len = struct.unpack_from("<4I", payload, 12)
    anchor, caret, top, rule_len = struct.unpack_from("<4I", payload, 60)
    require(flags <= 1 and 0 < source_len <= 4 * 1024 * 1024 and active_len <= 4 * 1024 * 1024
            and text_len <= 2_000_000 and 24 <= rule_len <= 460824
            and len(payload) == 76 + source_len + active_len + text_len + rule_len, "transfer draft lengths")
    source = payload[76:76 + source_len]
    active = payload[76 + source_len:76 + source_len + active_len]
    start = 76 + source_len + active_len
    text = payload[start:start + text_len].decode("utf-8")
    require(anchor <= text_len and caret <= text_len and top <= len(text), "transfer draft view bounds")
    text.encode()[:anchor].decode("utf-8"); text.encode()[:caret].decode("utf-8")
    kind, original = single_project(source)
    require(kind == b"NOTE" and original == SOURCE and payload[28:60] == sha256(SOURCE).digest(),
            "transfer immutable original changed")
    return dict(text=text, resume=flags == 1, anchor=anchor, caret=caret, top=top,
                source=source, active=active, rules=rules_blob(payload[-rule_len:]))


def performance(raw):
    kind, data = single_project(raw)
    require(kind == b"MIDI" and len(data) >= 22 and data[:14] == b"MThd\0\0\0\x06\0\0\0\x01\x61\xa8"
            and data[14:18] == b"MTrk" and struct.unpack_from(">I", data, 18)[0] == len(data) - 22,
            "transfer PNTR track header")
    position, tick, tempo, tag, ended = 22, 0, False, None, False
    active, notes, events = {}, [], 0
    def vlq():
        nonlocal position
        value = 0
        for _ in range(4):
            require(position < len(data), "transfer truncated MIDI delta")
            byte = data[position]; position += 1
            value = value * 128 + (byte & 127)
            if byte < 128:
                return value
        raise ValueError("transfer MIDI delta exceeds four bytes")
    while position < len(data):
        tick += vlq()
        require(position < len(data), "transfer missing MIDI status")
        status = data[position]; position += 1
        if status == 255:
            require(position < len(data), "transfer missing MIDI meta kind")
            meta = data[position]; position += 1
            length = vlq()
            require(position + length <= len(data), "transfer MIDI meta length")
            value = data[position:position + length]; position += length
            if meta == 0x51:
                require(tick == 0 and value == b"\x07\xa1\x20" and not tempo, "transfer MIDI fixed clock")
                tempo = True
            elif meta == 0x7f:
                require(tick == 0 and value.startswith(b"\x7dPNTR01") and tag is None, "transfer PNTR identity")
                tag = value[7:]
            elif meta == 0x2f:
                require(length == 0 and position == len(data) and not active and not ended, "transfer MIDI ending")
                ended = True
            else:
                raise ValueError("unexpected transfer MIDI metadata")
        else:
            require(status >> 4 in (8, 9) and position + 2 <= len(data), "transfer MIDI note status")
            pitch, velocity = data[position:position + 2]; position += 2
            require(pitch < 128 and velocity < 128, "transfer MIDI note range")
            key = (status & 15, pitch); events += 1
            if status >> 4 == 9 and velocity:
                require(key not in active, "transfer MIDI overlapping key")
                active[key] = tick
            else:
                require(key in active and tick > active[key], "transfer MIDI missing attack")
                notes.append((pitch, active.pop(key) * 20, tick * 20))
    require(ended and tempo and tag == b"\0\x01" * events, "transfer PNTR channel event map")
    return dict(duration_us=tick * 20, notes=notes)


def verify_files(root, files):
    require(isinstance(files, list) and [row.get("file") for row in files] == list(FILES), "transfer retained file coverage")
    data = {row["file"]: checked(root, row) for row in files}
    for name, expected in {
        "source.autoplay": SOURCE, "source-after.autoplay": SOURCE, "search.json": SEARCH,
        "timed.html": TIMED_HTML, "untimed.html": UNTIMED_HTML,
        "profile-before.v1": PROFILE, "profile-after.v1": PROFILE,
    }.items():
        require(data[name] == expected, "transfer exact retained fixture: " + name)
    projects = {name: decode_project(raw) for name, raw in data.items() if name.endswith(".pianino")}
    expected = PROJECT_EXPECTATIONS
    for name, value in projects.items():
        text, stage = expected[name]
        require(value["resume"] and value["text"] == text and value["rules"] == expected_rules(stage),
                "transfer saved text/rules/manual bits: " + name)
        require(value["source"] == projects["before.pianino"]["source"], "transfer immutable source differs: " + name)
    require(data["before.pianino"] == data["cancel.pianino"], "transfer Cancel changed saved draft bytes")
    for name in expected:
        if name not in ("applied.pianino", "invalid.pianino"):
            require(not projects[name]["active"], "transfer preview/apply changed last-good music: " + name)
    applied, invalid = projects["applied.pianino"], projects["invalid.pianino"]
    require(applied["active"] and invalid["active"] == applied["active"], "transfer invalid draft replaced last-good")
    song = performance(applied["active"])
    require(song == dict(duration_us=1055000, notes=[(57, 0, 25000), (76, 555000, 580000)]),
            "transfer last-good absolute note timing/pitches differ")
    return projects


def subset(values, expected, label):
    require(all(values.get(str(k)) == v for k, v in expected.items()), "transfer state differs: " + label)


def catalog_source(step):
    if step in ("untimed_ready", "preview_untimed"):
        return "untimed"
    if step in ("timed_ready", "preview_cancel", "preview_append", "preview_replace",
                "timed_stale_ready", "preview_stale", "midi_ready", "midi_refused"):
        return "timed"
    return None


def verify_states(rows, projects, midi_sha256):
    original_digest = sha256(SOURCE).hexdigest()
    active_digest = sha256(single_project(projects["applied.pianino"]["active"])[1]).hexdigest()
    for step in STEPS:
        row = rows[step]
        expected, pauses = expected_editor(step)
        subset(row["values"], expected, step)
        require(row.get("pauses") == pauses, "transfer live pause table differs: " + step)
        require(row.get("source_sha256") == original_digest and row.get("profile_sha256") == sha256(PROFILE).hexdigest(),
                "transfer original or preference bytes changed: " + step)
        expected_project = (midi_sha256 if step.startswith("midi_") else active_digest
                            if STEPS.index(step) >= STEPS.index("music_applied") else original_digest)
        require(row.get("project_sha256") == expected_project, "transfer changed musical document before Apply: " + step)
        require(row.get("transfer_hwnds") == ([row["panel"]["hwnd"]] if step in PREVIEWS else []),
                "transfer unexpected or missing owned preview window: " + step)
        source = catalog_source(step)
        if source:
            html = TIMED_HTML if source == "timed" else UNTIMED_HTML
            subset(row["catalog"], {0: 1, 1: 1, 2: 2, 3: 0, 4: 0, 6: SOURCE_VIRTUAL_PIANO, 11: 7,
                    12: int(source == "untimed"), 20: 1, 21: 0, 22: 1, 23: 0,
                    24: 3 if source == "timed" else 2, 26: -1, 29: 0, 32: -1,
                    37: 0, 38: len(html), 78: 2, 79: 2, 82: 2750 if source == "timed" else 550,
                    87: int(not step.startswith("midi_"))}, step + " catalog")
            require(row.get("prepared_sha256") == sha256(html).hexdigest(), "transfer prepared HTML digest: " + step)
        else:
            require(row["catalog"] == {str(k): 0 if k == 0 else -1 for k in CATALOG_KEYS}
                    and row.get("prepared_sha256") is None, "transfer closed catalog state: " + step)
        if step in PREVIEWS:
            values, table = expected_panel(step)
            panel = row["panel"]
            subset(panel["values"], values, step + " preview")
            require(panel["pauses"] == table, "transfer proposed pauses/manual bits differ: " + step)
            html = TIMED_HTML if PREVIEWS[step][4] == "timed" else UNTIMED_HTML
            require(panel.get("captured_sha256") == sha256(html).hexdigest()
                    and panel["values"]["13"] > 0, "transfer captured material identity: " + step)
            if step in ("stale_rules", "stale_refused"):
                require(panel["values"]["14"] == -1 and panel.get("live_sha256") is None,
                        "transfer stale source is still available")
            else:
                require(panel["values"]["13"] == panel["values"]["14"] == row["catalog"]["86"]
                        and panel.get("live_sha256") == panel["captured_sha256"], "transfer material generation mismatch")
    stale = [rows[step]["panel"] for step in ("preview_stale", "stale_rules", "stale_refused")]
    require(len({p["hwnd"] for p in stale}) == 1
            and len({p["values"]["13"] for p in stale}) == 1, "transfer stale preview was replaced")
    require(rows["valid_restart"]["ms"] > rows["applied_saved"]["ms"]
            and rows["invalid_restart"]["ms"] > rows["invalid_saved"]["ms"], "transfer restart missing")


def panel_state(row, owner):
    panel = row.get("panel")
    require(isinstance(panel, dict) and type(panel.get("hwnd")) is int and panel["hwnd"] > 0
            and panel["hwnd"] != owner["hwnd"] and panel.get("pid") == owner["pid"]
            and panel.get("owner_hwnd") == owner["hwnd"], "transfer preview ownership")
    require(panel.get("class") == PANEL_CLASS and panel.get("caption") == PANEL_CAPTION
            and panel.get("client") == [720, 620] and panel.get("dpi") == 96
            and panel.get("visible") is True and panel.get("owner_enabled") is True, "transfer modeless native geometry")
    integer_map(panel.get("values"), PANEL_KEYS, "preview")
    labels = panel.get("labels")
    require(isinstance(labels, dict) and set(labels) == set(map(str, PANEL_LABELS))
            and all(isinstance(v, str) and len(v) <= 4096 for v in labels.values()), "transfer preview labels missing")
    mode, text, _, _, source = PREVIEWS[row["step"]]
    require(labels["1301"] == "Заменить текст" and labels["1302"] == "Добавить к тексту"
            and labels["1305"] == "Перенести в черновик" and labels["1306"] == "Отмена"
            and labels["1303"].replace("\r\n", "\n") == text, "transfer visible notation or actions differ")
    require((TIMED_URL if source == "timed" else UNTIMED_URL) in labels["1308"]
            and "Удержание 25 мс" in labels["1304"] and "подстановки (0)" in labels["1304"]
            and "ручная пауза сохранена" in labels["1304"], "transfer visible source/rule explanation missing")
    if mode == 1:
        require("существующей партии" in labels["1304"], "transfer Append explanation missing")
    if source == "untimed":
        require("нет рекомендации времени" in labels["1304"], "transfer absent timing explanation missing")
    if row["step"] == "stale_refused":
        require(labels["1307"] and ("измен" in labels["1307"] or "устар" in labels["1307"]),
                "transfer stale refusal not visible")
    require(panel.get("child_pids") == {str(i): owner["pid"] for i in PANEL_LABELS}
            and panel.get("bounds") == {str(i): value for i, value in PANEL_BOUNDS.items()}
            and panel.get("enabled") == {str(i): True for i in PANEL_LABELS}, "transfer native child ownership/geometry")
    handles = panel.get("child_hwnds", {})
    require(set(handles) == set(map(str, PANEL_LABELS)) and len(set(handles.values())) == len(PANEL_LABELS)
            and all(type(v) is int and v > 0 and v not in (owner["hwnd"], panel["hwnd"]) for v in handles.values()),
            "transfer native child handles")
    require(panel.get("checks") == {"1301": int(mode == 0), "1302": int(mode == 1)}, "transfer native selected mode")


def row_id(index):
    url = (TIMED_URL, UNTIMED_URL)[index]
    return "catalog.row.1." + str(index) + "." + sha256(url.encode()).hexdigest()


def expected_actions(rows, owners, timing_panels):
    actions = []
    def call(label, op, **args):
        request = dict(op=op, **args)
        if op in ("invoke", "focus", "set-value", "select"):
            request.setdefault("text", ""); request.setdefault("number", 0)
        actions.append((label, request))
    def bind(label, process="ordinary"):
        call(label, "bind", hwnd=owners[process]["hwnd"], pid=owners[process]["pid"])
    def invoke(label, identity):
        call(label, "invoke", id=identity)
    def prepare(label, index, midi=False):
        if midi:
            invoke(label + "_controls_open", "studio.controls")
        invoke(label + "_open", "studio.catalog" if midi else "source.text.catalog")
        invoke(label + "_tab", "catalog.tab.1")
        invoke(label + "_source", "catalog.source")
        call(label + "_query", "set-value", id="catalog.search", text="fixture")
        invoke(label + "_search", "catalog.go")
        call(label + "_row", "select", id=row_id(index))
        invoke(label + "_prepare", "catalog.prepare")
    def catalog_back(label):
        invoke(label + "_back_material", "catalog.material.back")
        invoke(label + "_back_catalog", "catalog.back")
    def panel_nodes(step):
        call(step + "_text", "node", id="1303")
        call(step + "_apply", "node", id="1305")
    def preview(step, append=False):
        invoke(step + "_open", "catalog.material.transfer")
        call(step + "_bind", "bind-native-settings", hwnd=rows[step]["panel"]["hwnd"], pid=owners["ordinary"]["pid"])
        if append:
            call(step + "_mode", "select", id="1302")
        panel_nodes(step)
    def timing(label):
        invoke(label + "_open", "source.text.timing")
        call(label + "_bind", "bind-native-settings", hwnd=timing_panels[label]["hwnd"], pid=owners["ordinary"]["pid"])
    def timing_close(label):
        invoke(label + "_apply", "1115"); invoke(label + "_cancel", "1116"); bind(label + "_main")
    def save(label, save_as=False):
        invoke(label, "source.text.save-as" if save_as else "source.text.save")
    bind("bind_ordinary")
    invoke("source_open", "studio.source")
    call("legacy_entry", "node", id="source.action.legacy-text")
    invoke("legacy_edit", "source.action.legacy-text")
    call("transfer_entry", "node", id="source.text.catalog")
    timing("prepare_rules")
    call("pause_character", "set-value", id="1104", text=";")
    call("pause_milliseconds", "set-value", id="1105", text="55")
    invoke("pause_set", "1106")
    call("remove_character", "set-value", id="1104", text=",")
    call("remove_milliseconds", "set-value", id="1105", text="100")
    invoke("remove_select", "1106")
    invoke("pause_remove", "1107")
    timing_close("prepare_rules")
    save("baseline_save_as", True)
    prepare("cancel_catalog", 0); preview("preview_cancel")
    invoke("cancel_preview", "1306"); bind("cancel_main"); catalog_back("cancel"); save("cancel_save")
    prepare("append_catalog", 0); preview("preview_append", True)
    invoke("append_preview_apply", "1305"); bind("append_main"); save("append_save")
    invoke("append_undo", "source.text.undo"); save("append_undo_save")
    prepare("replace_catalog", 0); preview("preview_replace")
    invoke("replace_preview_apply", "1305"); bind("replace_main"); save("replace_save")
    invoke("replace_undo", "source.text.undo"); save("replace_undo_save")
    invoke("replace_redo", "source.text.redo"); save("replace_redo_save")
    prepare("untimed_catalog", 1); preview("preview_untimed")
    invoke("untimed_preview_apply", "1305"); bind("untimed_main"); save("untimed_save")
    prepare("stale_catalog", 0); preview("preview_stale")
    bind("stale_main"); catalog_back("stale")
    timing("stale_rules_edit")
    call("stale_normal", "set-value", id="1101", text="501")
    timing_close("stale_rules_edit")
    call("stale_preview_rebind", "bind-native-settings", hwnd=rows["preview_stale"]["panel"]["hwnd"], pid=owners["ordinary"]["pid"])
    panel_nodes("stale_rules")
    invoke("stale_preview_apply", "1305"); panel_nodes("stale_refused")
    invoke("stale_preview_cancel", "1306"); bind("stale_saved_main"); save("stale_save")
    invoke("stale_rule_undo", "source.text.undo")
    invoke("music_apply", "source.text.apply")
    invoke("active_save", "source.action.save")
    invoke("active_reopen", "source.action.legacy-text")
    save("active_resume_save")
    bind("bind_valid_restart", "valid_restart")
    call("append_invalid_focus", "focus", id="source.text")
    save("invalid_save")
    bind("bind_invalid_restart", "invalid_restart")
    bind("bind_midi", "midi")
    invoke("midi_source_open", "studio.source")
    call("midi_source_tree", "snapshot")
    prepare("midi_catalog", 0, True)
    call("midi_catalog_tree", "snapshot")
    call("client_quit", "quit")
    return actions


def expected_native_actions(owners):
    actions = []
    def message(label, process, msg, wp, lp=1):
        p = owners[process]
        actions.append(dict(label=label, process=process, pid=p["pid"], hwnd=p["hwnd"], message=msg, wp=wp, lp=lp))
    def key(label, value, process):
        message(label + "_down", process, 0x100, value)
        message(label + "_up", process, 0x101, value, 0xc0000001)
    key("append_invalid_end", 0x23, "valid_restart")
    message("append_invalid_character", "valid_restart", 0x102, ord("["))
    key("midi_source_close", 27, "midi")
    message("midi_transfer_refused", "midi", CATALOG_ACTION, 44, 0)
    return actions


def verify_transcript(root, report, rows, owners, timing_panels):
    raw = checked(root, report.get("transcript"))
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(replies and replies[0] == ready and report.get("client") == ready, "transfer MTA UIA client missing")
    commands = report.get("commands")
    expected = expected_actions(rows, owners, timing_panels)
    require(isinstance(commands, list) and len(commands) == len(expected) <= 256
            and len(lines) == len(commands) + 1, "transfer exact UIA command coverage")
    by_label = {}
    for ordinal, (command, (label, request)) in enumerate(zip(commands, expected), 1):
        require(command.get("ordinal") == ordinal and command.get("label") == label and command.get("request") == request
                and command.get("response_bytes") == len(lines[ordinal])
                and command.get("response_sha256") == sha256(lines[ordinal]).hexdigest(), "transfer UIA transcript identity: " + label)
        response = replies[ordinal]
        require(response.get("ok") is True, "transfer UIA command failed: " + label)
        by_label[label] = (ordinal, response)
    require(report.get("client_exit") == 0, "transfer UIA client exit")
    for step in PREVIEWS:
        row, panel = rows[step], rows[step]["panel"]
        indices, runtime_ids = [], []
        # The Win32 provider exposes this readonly multiline EDIT as a Document
        # with Scroll/Text, not an Edit with Value. The bound native window,
        # child ID, PID and exact rectangle tie it to panel_state's Win32 text.
        for suffix, ident, control, patterns in (("text", "1303", 50030, [10004, 10014]),
                                                 ("apply", "1305", 50000, [10000])):
            ordinal, response = by_label[step + "_" + suffix]
            indices.append(ordinal)
            node = response.get("result", {})
            observed_patterns = node.get("patterns")
            require(node.get("automation_id") == ident and node.get("process_id") == row["pid"]
                    and node.get("framework") == "Win32" and node.get("control_type") == control
                    and node.get("enabled") is True and isinstance(observed_patterns, list)
                    and all(type(v) is int for v in observed_patterns) and sorted(observed_patterns) == patterns,
                    "transfer native UIA pattern binding")
            runtime_id = node.get("runtime_id")
            require(isinstance(runtime_id, list) and runtime_id and all(type(v) is int for v in runtime_id)
                    and node.get("offscreen") is False and node.get("bounds_empty") is False,
                    "transfer native UIA identity/visibility")
            runtime_ids.append(tuple(runtime_id))
            x, y, w, h = PANEL_BOUNDS[int(ident)]
            origin = panel.get("client_origin")
            require(isinstance(origin, list) and len(origin) == 2 and all(type(v) is int for v in origin)
                    and node.get("bounds") == [origin[0] + x, origin[1] + y, w, h], "transfer UIA native geometry")
            if suffix == "text":
                require(node.get("name") == "Текст после переноса · просмотр"
                        and "value" not in node and "value_readonly" not in node
                        and panel["labels"][ident].replace("\r\n", "\n") == PREVIEWS[step][1],
                        "transfer UIA Document/native candidate text differs")
            else:
                require(node.get("name") == panel["labels"][ident], "transfer UIA Apply label differs")
        require(len(set(runtime_ids)) == len(runtime_ids), "transfer duplicate native UIA identity")
        require(row.get("uia_commands") == indices, "transfer observation not bound to actual UIA replies")
    for label, identity in (("legacy_entry", "source.action.legacy-text"), ("transfer_entry", "source.text.catalog")):
        node = by_label[label][1].get("result", {})
        require(node.get("automation_id") == identity and node.get("process_id") == owners["ordinary"]["pid"]
                and node.get("enabled") is True and 10000 in node.get("patterns", []), "transfer explicit UIA entry missing")
    source_tree = tree(by_label["midi_source_tree"][1].get("result"), owners["midi"]["pid"])
    catalog_tree = tree(by_label["midi_catalog_tree"][1].get("result"), owners["midi"]["pid"])
    # An empty/filtered tree cannot prove an unavailable route. Bind this
    # negative check to visible, enabled controls of the actual prepared card.
    for identity in ("catalog.material.back", "catalog.material.preview"):
        anchor = catalog_tree.get(identity, {})
        require(anchor.get("enabled") is True and anchor.get("offscreen") is False
                and anchor.get("control_type") == 50000 and 10000 in anchor.get("patterns", []),
                "transfer MIDI catalog positive anchor missing: " + identity)
    require("source.action.legacy-text" not in source_tree and "source.text.catalog" not in source_tree
            and "catalog.material.transfer" not in catalog_tree, "transfer offered for exact MIDI")
    native = report.get("native_actions")
    expected_native = expected_native_actions(owners)
    require(isinstance(native, list) and len(native) == len(expected_native), "transfer native action coverage")
    for observed, expected_action in zip(native, expected_native):
        require({k: v for k, v in observed.items() if k != "result"} == expected_action
                and type(observed.get("result")) is int, "transfer owned native action identity")
    require(native[-1]["result"] == 1, "transfer MIDI rejection did not reach production route")


def verify_captures(root, rows, captures):
    require(isinstance(captures, list) and [row.get("file") for row in captures] == list(FRAMES), "transfer capture coverage")
    for capture in captures:
        step, width, height = FRAMES[capture["file"]]
        row = rows[step]
        hwnd = row["panel"]["hwnd"] if row["panel"] else row["hwnd"]
        require(capture.get("step") == step and capture.get("pid") == row["pid"] and capture.get("hwnd") == hwnd
                and capture.get("width") == width and capture.get("height") == height and capture.get("dpi") == 96,
                "transfer capture provenance")
        method = "PrintWindow/owned native catalog transfer" if row["panel"] else "WM_PRINTCLIENT/owned destination; exact submitted bytes"
        require(capture.get("capture") == method, "transfer capture method")
        _, _, rgb = png_pixels(checked(root, capture), frame_size=(width, height))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(len(colors) >= 16 and sum(v for c, v in colors.items() if max(c) > 150) >= 100, "transfer blank native frame")
    require(len({row["sha256"] for row in captures}) == len(FRAMES), "transfer reused screenshot")


def verify(path, exe, commit):
    path = Path(path)
    root = path.parent if path.name == "check.json" else path if path.name == SUBDIR else path / SUBDIR
    receipt = root / "check.json"
    require(receipt.is_file() and not receipt.is_symlink() and receipt.stat().st_size <= 1024 * 1024,
            "transfer receipt missing/large")
    raw = receipt.read_bytes()
    report = parse_json(raw)
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "transfer source identity")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "transfer EXE identity")
    main_raw = (root.parent / "window-check.json").read_bytes()
    main = parse_json(main_raw)
    require(report.get("main_window_bound") is True and report.get("main_window_sha256") == sha256(main_raw).hexdigest()
            and main.get("schema") == "pianino.m1.window.v1" and main.get("passed") is True and main.get("closed_cleanly") is True
            and all(report.get(k) == main.get(k) for k in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")),
            "transfer parent build/acceptance missing")
    require(report.get("passed") is True and report.get("clean_exits") == 4
            and report.get("fixture_clocked_output") is True, "transfer scenario incomplete")
    for field in ("physical_input", "physical_sound", "physical_game", "narrator_manual", "production_acceptance",
                  "diagnostic_only", "live_network", "user_playlist", "full_corpus", "rules_only_stale_native"):
        require(report.get(field) is False, "transfer claim exceeds bounded scope: " + field)
    sources = report.get("source_files")
    require(isinstance(sources, list) and [row.get("file") for row in sources] == list(SOURCE_FILES), "transfer source closure differs")
    for row in sources:
        current = (ROOT / row["file"]).read_bytes()
        pinned = subprocess.check_output(["git", "show", f"{commit}:{row['file']}"], cwd=ROOT)
        require(current == pinned and row.get("sha256") == sha256(pinned).hexdigest(), "transfer Git-bound source changed: " + row["file"])
    processes = report.get("processes")
    require(isinstance(processes, list) and [p.get("label") for p in processes] == list(PROCESS_LABELS)
            and len({p.get("pid") for p in processes}) == 4 and all(type(p.get("pid")) is int and p["pid"] > 0
            and type(p.get("hwnd")) is int and p["hwnd"] > 0 for p in processes), "transfer owned launches missing")
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], code=0) for p in processes],
            "transfer clean process exits missing")
    owners = {p["label"]: p for p in processes}
    projects = verify_files(root, report.get("files"))
    observations = report.get("observations")
    require(isinstance(observations, list) and [row.get("step") for row in observations] == list(STEPS),
            "transfer observation order/coverage")
    rows = {row["step"]: row for row in observations}
    previous = -1
    for row in observations:
        step = row["step"]
        label = ("midi" if step.startswith("midi_") else "invalid_restart" if step == "invalid_restart"
                 else "valid_restart" if step in ("valid_restart", "invalid_saved") else "ordinary")
        owner = owners[label]
        require(row.get("process") == label and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"],
                "transfer observation owner")
        require(type(row.get("ms")) is int and previous <= row["ms"] < 240000, "transfer bounded observation clock")
        previous = row["ms"]
        integer_map(row.get("values"), PRACTICE, step)
        integer_map(row.get("catalog"), CATALOG_KEYS, step + " catalog")
        require(row.get("owner_enabled") is True, "transfer owner disabled after modal exit")
        if step in PREVIEWS:
            panel_state(row, owner)
        else:
            require(row.get("panel") is None, "unexpected transfer preview")
    timing = report.get("timing_panels")
    require(isinstance(timing, list) and [p.get("label") for p in timing] == ["prepare_rules", "stale_rules_edit"],
            "transfer production timing routes missing")
    timing_panels = {p["label"]: p for p in timing}
    for panel in timing:
        require(type(panel.get("hwnd")) is int and panel["hwnd"] > 0 and panel.get("pid") == owners["ordinary"]["pid"]
                and panel.get("owner_hwnd") == owners["ordinary"]["hwnd"] and panel.get("class") == "Pianino.Neon.Legacy.Timing"
                and panel.get("client") == [680, 590] and panel.get("dpi") == 96 and panel.get("visible") is True
                and panel.get("owner_enabled") is False, "transfer timing editor ownership")
    verify_states(rows, projects, report["midi_sha256"])
    verify_transcript(root, report, rows, owners, timing_panels)
    captures = report.get("captures")
    verify_captures(root, rows, captures)
    return dict(passed=True, commit=commit, native_acceptance=True, main_window_bound=True,
                receipt_sha256=sha256(raw).hexdigest(), source_files=len(sources), observations=len(observations),
                commands=len(report["commands"]), native_actions=len(report["native_actions"]), captures=len(captures), clean_exits=4,
                saved_projects=len(projects), original_duration_us=295000, active_duration_us=1055000,
                preview_cancel=True, manual_pause_preserved=True, automatic_pauses_updated=True, removed_pause_recreated=True,
                one_undo_redo_text_and_rules=True, append_existing_music_preserves_rules=True, no_timing_preserves_rules=True,
                stale_preview_refused=True, rules_only_stale_native=False, last_good_preserved=True, restart_no_autoplay=True,
                midi_excluded=True, fixture_clocked_output=True, physical_input=False, physical_sound=False, physical_game=False,
                production_acceptance=False, live_network=False, user_playlist=False, full_corpus=False)
