"""Read back reviewed future-preparation timing, source oracle and native frames."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import struct

from browser_receipt import png_pixels, require
from midi_import_settings_receipt import SOURCE_FILES as MIDI_SOURCES, owned_pointer_contract
from preparation_settings_receipt import DESKTOP, FIELDS

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.keyboard-timing-settings.native.v1"
ORACLE = "keyboard-timing-legacy-oracle.json"
SOURCE_FILES = tuple(dict.fromkeys((*MIDI_SOURCES,
    "rust/crates/neon/src/keyboard_timing_settings.rs",
    "rust/crates/neon/src/keyboard_timing_settings/tests.rs",
    "rust/crates/neon/src/win/keyboard_timing_settings.rs",
    "rust/crates/neon/src/win/keyboard_timing_settings/theme.rs",
    "rust/crates/neon/src/win/game.rs", "rust/crates/neon/src/canvas/game.rs",
    "rust/crates/neon/src/preparation_settings.rs", "rust/crates/neon/src/win/preparation_settings.rs",
    "rust/crates/neon/src/keys.rs", "rust/crates/neon/src/acapella/scheduler.rs",
    "rust/crates/assist/src/majestic.rs", "rust/crates/assist/src/majestic/timing.rs",
    "rust/crates/assist/src/majestic/timing/dispatch.rs", "rust/crates/assist/src/majestic/file.rs",
    "rust/crates/assist/src/majestic/projection.rs", "rust/crates/assist/src/majestic/sustain.rs",
    "rust/crates/assist/tests/manual_timing.rs", "rust/crates/assist/tests/execution.rs",
    "rust/fixtures/neon-etude.mid",
    "rust/baseline/tools/keyboard_timing_settings_window.py",
    "rust/baseline/tools/keyboard_timing_settings_receipt.py",
    "rust/baseline/tools/test_keyboard_timing_settings_receipt.py",
    "rust/baseline/tools/keyboard_timing_legacy.ps1",
    "Release3178/Overlay/files/Tower Unite Instrument Autoplayer/Core/KeyboardPlaybackPlan.cs",
)))
LEGACY_FILES = {
    "Core/KeyboardPlaybackPlan.cs": "8b21699330059fd1dae1f8dedb30a5fe5718474d3b770e6eb2edbe60020cae00",
    "Core/Autoplayer.cs": "9307fb0c365a1b9fd70fda48292c1b104cf4ba1b1b0360ee4a9cb61ddc993e0b",
    "GUI/PlaybackControls.cs": "dc8831d72a2de9e4d4dbb8d24d5ce0624c802e7d94ee5c7ab54a3387c181c973",
    "Core/PlaybackEngine.cs": "3bf33436a706b89d24309e39b719ecebc0307f1a4f7d3a6bd3dbbfbca6538e0f",
    "GUI/GraphicalUserInterface.Settings311.cs": "cbbe7be7e538564e75bb0cae09a0bab54d0ec85f6dc03e44e46e1d548b508d75",
    "Properties/Settings.settings": "5ef838ad989e451bfb92d5a08f278444cfb1b3dbc2e5c84010bb5de4bf81a7bb",
    "GUI/GraphicalUserInterface.Designer.cs": "bba5074a7a0ae6db2f2b7b79b3a8fb55c93661e15492be914e9480bd503eb907",
}
MODE, IMPORT, SAVE, CANCEL, RESET = 1001, 1010, 1011, 1012, 1013
NUMBERS = (1002, 1003, 1004, 1005)
LABELS = tuple(range(1100, 1105)) + tuple(range(1200, 1205)) + (1300, 1301)
CONTROLS = tuple(range(201, 206)) + tuple(range(210, 215)) + (220,) + tuple(range(230, 234)) + (MODE,) + NUMBERS + tuple(range(1010, 1014)) + LABELS
FRAMES = {
    "keyboard-timing-settings-review.png": (760, 600),
    "keyboard-timing-settings-saved.png": (760, 600),
    "keyboard-timing-settings-source-changed.png": (760, 600),
    "keyboard-timing-settings-manual.png": (880, 520),
    "keyboard-timing-settings-overload.png": (880, 520),
    "keyboard-timing-settings-corrupt.png": (760, 600),
}
POINTER_SEQUENCE = (
    (1, "shortcuts"), (1, "keyboard-timing"), (1, "keyboard-timing"), (1, "keyboard-timing"),
    (1, "reliable"),
    (2, "shortcuts"), (2, "keyboard-timing"), (2, "shortcuts"), (2, "keyboard-timing"),
    (2, "shortcuts"), (2, "keyboard-timing"),
    (3, "shortcuts"), (3, "keyboard-timing"), (3, "keyboard-timing"),
    (3, "keyboard-timing"), (3, "keyboard-timing"),
)
POINTER_POINTS = {"shortcuts": "studio.controls", "keyboard-timing": [415, 401], "reliable": [470, 99]}


def pointer_contract(rows, processes, root=None):
    return owned_pointer_contract(rows, processes, POINTER_SEQUENCE, POINTER_POINTS, root, SCHEMA)


DEFAULT = (True, (25, 8, 5, 15))
CHOSEN = (False, (35, 6, 4, 12))
ZEROS = (False, (1, 0, 128, 0))
MAXIMUM = (False, (10000, 10000, 1, 10000))
COMPETING = (True, (45, 1, 2, 3))
PARTIAL = (False, (41, 6, 7, 14))


def settings_bytes(automatic, values):
    require(type(automatic) is bool and len(values) == 4
            and 1 <= values[0] <= 10000 and 0 <= values[1] <= 10000
            and 1 <= values[2] <= 128 and 0 <= values[3] <= 10000, "invalid timing fixture")
    return b"PNTIME1\0" + bytes([int(automatic)]) + struct.pack("<4H", *values)


def legacy_bytes(changed=False, partial=False):
    values = {"AutoTuneKeyboard": "review:" + ("true" if changed else "false"),
        "ChordInternalDelayMs": "review:6"}
    if not partial:
        values.update(SingleKeyHoldMs="review:" + ("40" if changed else "35"),
            MaxNotesPerBurst="review:4", BurstGapMs="review:12")
    rows = ["PIANINO-SETTINGS-REVIEW-1", "scope=shortcuts-and-empty-queue-options",
            "release=3.18.7.0", "backup=1", "unknown=0", "playback=absent"]
    rows += [key + "=" + values.get(key, "absent") for key in FIELDS]
    return ("\n".join(rows + ["active-jobs=excluded", "remaining-profile-data=deferred"]) + "\n").encode()


FILES = {
    "keyboard-timing-settings-saved.v1": settings_bytes(*CHOSEN),
    "keyboard-timing-settings-zero.v1": settings_bytes(*ZEROS),
    "keyboard-timing-settings-maximum.v1": settings_bytes(*MAXIMUM),
    "keyboard-timing-settings-reset.v1": settings_bytes(*DEFAULT),
    "keyboard-timing-settings-competing.v1": settings_bytes(*COMPETING),
    "keyboard-timing-settings-partial.v1": settings_bytes(*PARTIAL),
    "keyboard-timing-settings-desktop.v1": DESKTOP,
    "keyboard-timing-settings-legacy.v1": legacy_bytes(),
    "keyboard-timing-settings-changed-legacy.v1": legacy_bytes(changed=True),
    "keyboard-timing-settings-partial-legacy.v1": legacy_bytes(partial=True),
    "keyboard-timing-settings-corrupt.v1": b"future keyboard timing schema",
}
EXPORT_NAME = "keyboard-timing-settings-prepared.mid"
EXPORT_SHA = "005d5a4681c27f1397fa65e5c0b94293b4055015e5ce09ea98d734437eff4376"


def panel(draft, current, legacy=1, imported=0, saved=0, error=0, available=1):
    result = {2:available, 13:legacy, 14:imported, 15:saved, 16:error, 18:int(draft is not None)}
    for start, value in ((3, draft), (8, current)):
        result.update({key:-1 for key in range(start, start + 5)} if value is None else
                      dict(zip(range(start, start + 5), [int(value[0]), *value[1]])))
    return result


# Expected observed controls, and the exact on-disk default at this point.
EXPECTED = (
    ("legacy_review", panel(DEFAULT, DEFAULT), None),
    ("legacy_draft", panel(CHOSEN, DEFAULT, imported=1), None),
    ("cancel_reopened", panel(DEFAULT, DEFAULT), None),
    ("save_refused", panel(CHOSEN, DEFAULT, imported=1, error=1), None),
    ("saved", panel(CHOSEN, CHOSEN, saved=1), CHOSEN),
    ("invalid_input_refused", panel(None, CHOSEN, saved=1, error=1), CHOSEN),
    ("reset_draft", panel(DEFAULT, CHOSEN, saved=1), CHOSEN),
    ("reset_cancelled", panel(CHOSEN, CHOSEN), CHOSEN),
    ("source_changed", panel(CHOSEN, CHOSEN, imported=1, error=1), CHOSEN),
    ("same_profile_restart", panel(CHOSEN, CHOSEN), CHOSEN),
    ("zero_saved", panel(ZEROS, ZEROS, saved=1), ZEROS),
    ("maximum_saved", panel(MAXIMUM, MAXIMUM, saved=1), MAXIMUM),
    ("automatic_reset_saved", panel(DEFAULT, DEFAULT, saved=1), DEFAULT),
    ("separate_profile_defaults", panel(DEFAULT, DEFAULT, legacy=0), None),
    ("cas_refused", panel(CHOSEN, DEFAULT, legacy=0, error=1), COMPETING),
    ("reset_saved", panel(DEFAULT, DEFAULT, legacy=0, saved=1), DEFAULT),
    ("partial_import_keeps_typed", panel(PARTIAL, DEFAULT, imported=1), DEFAULT),
    ("partial_saved", panel(PARTIAL, PARTIAL, saved=1), PARTIAL),
    ("corrupt_settings_visible", panel(None, None, legacy=0, error=1, available=0), "corrupt"),
)
MAIN_KEYS = (100, 101, 102, 104, 105, 106, 108, 109, 110, 111, 114, 115, 116, 117, 118, 150, *range(350, 360))
AUTO_PLAN = {100:1, 101:1, 102:100, 104:1, 105:0, 108:0, 109:0, 111:83, 114:0,
    115:0, 116:20, 117:0, 118:26000, 150:0, 350:1, 351:2, 352:128, 353:2, 354:8, 355:2, 356:2, 359:1}
MANUAL_PLAN = {**AUTO_PLAN, 116:35, 117:1, 118:48175, 350:0, 351:6, 352:4, 353:12, 354:6, 355:0, 359:0}
READY_AUTO = {100:0, 101:0, 106:1, 108:0, 109:0, 111:83, 114:0, 115:0, 150:0, 350:1, 357:1, 358:20}
MAIN_EXPECTED = (
    ("initial_auto", {**AUTO_PLAN, 106:0, 357:-1, 358:-1}),
    ("ready_before_settings", READY_AUTO),
    ("ready_after_settings", READY_AUTO),
    ("ready_reopened", {**AUTO_PLAN, 106:1, 357:1, 358:20}),
    ("future_manual", {**MANUAL_PLAN, 106:0, 357:-1, 358:-1}),
    ("manual_exported", {**MANUAL_PLAN, 106:0, 110:1}),
    ("manual_reliable", {**MANUAL_PLAN, 106:0, 110:1, 115:1, 150:1, 354:20}),
    ("manual_slower_refused", {**MANUAL_PLAN, 106:0, 110:1, 115:1, 150:1, 354:20, 109:1}),
    ("restart_manual", {**MANUAL_PLAN, 106:0, 110:0, 357:-1, 358:-1}),
    ("zero_preparation", {**MANUAL_PLAN, 106:0, 116:1, 118:6075, 351:0, 352:128, 353:0, 354:2}),
    ("maximum_refused", {**MANUAL_PLAN, 106:0, 104:0, 116:10000, 117:0, 118:674322178,
        351:10000, 352:1, 353:10000, 354:10}),
    ("maximum_apply_refused", {**MANUAL_PLAN, 106:0, 104:0, 109:1, 116:10000, 117:0, 118:674322178,
        351:10000, 352:1, 353:10000, 354:10}),
    ("automatic_after_reset", {**AUTO_PLAN, 106:0, 357:-1, 358:-1}),
    ("separate_profile", {100:0, 101:0, 106:0, 108:0, 109:0, 111:83, 114:0, 115:0, 150:-1, 350:1, 357:-1, 358:-1}),
    ("corrupt_preparation_refused", {100:1, 101:0, 106:0, 109:1, 150:-1}),
)


def strict_json(data):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate JSON evidence key")
            result[key] = value
        return result
    def constant(value):
        raise AssertionError("nonfinite JSON evidence: " + value)
    return json.loads(data, object_pairs_hook=pairs, parse_constant=constant)


def checked(root, row, maximum):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and name not in (".", ".."), "invalid timing evidence path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= maximum, "missing timing evidence: " + name)
    data = path.read_bytes()
    require(sha256(data).hexdigest() == row.get("sha256"), "timing evidence hash differs: " + name)
    return data


def verify_oracle(report):
    require(report.get("schema") == "pianino-keyboard-timing-legacy-oracle-v1"
            and report.get("version") == "3.18.7.0" and report.get("scope") == "actual-source-initialization-only"
            and report.get("passed") is True, "legacy timing oracle identity differs")
    require(all(report.get(k) is False for k in ("physical_input", "physical_sound", "physical_game", "production_acceptance")), "legacy oracle scope differs")
    require(report.get("source_files") == [dict(file="Tower Unite Instrument Autoplayer/" + name, sha256=digest)
            for name, digest in LEGACY_FILES.items()], "legacy timing source chain differs")
    source_path = ROOT / "Release3178/Overlay/files/Tower Unite Instrument Autoplayer/Core/KeyboardPlaybackPlan.cs"
    source_bytes = source_path.read_bytes()
    require(sha256(source_bytes).hexdigest() == LEGACY_FILES["Core/KeyboardPlaybackPlan.cs"], "local oracle source anchor differs")
    source = source_bytes.decode("utf-8")
    build = source.index("private static KeyboardPlaybackPlan Build(")
    start = source.index("            KeyboardPlaybackPlan plan =", build)
    end = source.index("            double[] releasedAt =", start)
    sliced = source[start:end]
    constants = re.findall(r"internal const int StableMinimum(?:Hold|KeyGap|ModifierLead|BurstGap)Ms = \d+;", source)
    require(len(constants) == 4, "oracle stable minima differ")
    script = (ROOT / "rust/baseline/tools/keyboard_timing_legacy.ps1").read_text(encoding="utf-8")
    adapter = script.split("$adapter = @'\n",1)[1].split("\n'@",1)[0]
    adapter = adapter.replace("__CONSTANTS__", "\n".join(constants)).replace("__SLICE__",sliced).replace("\r\n","\n")
    require(report.get("executed_slice_sha256") == sha256(sliced.encode()).hexdigest()
            and report.get("adapter_sha256") == sha256(adapter.encode()).hexdigest(), "legacy executed slice or adapter differs")
    rows = report.get("cases", [])
    require(len(rows) == 10, "legacy timing oracle cases incomplete")
    cases = [("defaults", (25,8,5,15), False), ("zeros", (1,0,128,0), False),
             ("maximum", (10000,10000,1,10000), False), ("profile", (25,6,5,15), True),
             ("reviewed", (35,6,4,12), False)]
    index = 0
    for name, values, saved in cases:
        for stable in (False, True):
            mode = "ReliableInput" if stable else "PreserveTempo"
            hold, lead, burst, gap = values
            hold, lead, gap = max(hold, 20 if stable else 1), max(lead, 2 if stable else 0), max(gap, 4 if stable else 0)
            if saved:
                hold, lead, burst, gap = max(hold,40), max(lead,9), min(burst,3), max(gap,22)
            actual = dict(hold_ms=hold, key_gap_ms=max(min(max(lead,2),10),20 if stable else 0,21 if saved else 0),
                modifier_lead_ms=lead, max_notes_per_burst=burst, burst_gap_ms=gap, headroom_ms=0, jitter_ms=4 if saved else 2)
            row = rows[index]; index += 1
            require(isinstance(row.get("actual"),dict)
                    and all(type(value) in (int,float) for value in row["actual"].values()),
                    "legacy initializer returned a nonnumeric field")
            require(row.get("id") == name + "-" + mode and row.get("mode") == mode
                    and row.get("manual") == list(values) and row.get("saved_profile") is saved
                    and row.get("actual") == actual, "legacy executed initialization differs: " + name + "-" + mode)
    return len(rows)


def observations(report, source_sha):
    rows = report.get("observations", [])
    require(len(rows) == len(EXPECTED), "timing panel observations incomplete")
    count = 0
    for row, (step, expected, disk) in zip(rows, EXPECTED):
        values = row.get("values", {})
        require(row.get("step") == step and row.get("frame") == row.get("audition") == 0, "timing panel order/playback differs")
        require(set(values) == {str(i) for i in range(1,19)} and all(type(v) is int for v in values.values()), "timing panel metric shape differs")
        require(values["1"] == 1 and values["17"] == 96, "timing panel HWND identity differs")
        require(all(values[str(k)] == v for k,v in expected.items()), "timing panel metrics differ: " + step)
        count += len(expected)
        labels = row.get("labels", {})
        require(set(labels) == {str(k) for k in LABELS} and all(isinstance(v,str) and 0 < len(v) <= 4096 for v in labels.values()), "timing labels missing")
        current = ["Недоступно"] * 5 if not values["2"] else ["Автоматически" if values["8"] else "Вручную", *[str(values[str(i)]) for i in range(9,13)]]
        require([labels[str(k)] for k in range(1100,1105)] == current, "timing current values not visible: " + step)
        hint = {"legacy_review":"Отмена", "legacy_draft":"черновик", "save_refused":"keyboard-timing-settings.v1.writing",
            "saved":"только при новой подготовке", "invalid_input_refused":"1–10000", "source_changed":"Прежние настройки изменились",
            "cas_refused":"Профиль или параметры уже изменились", "corrupt_settings_visible":"повреждён"}.get(step)
        require(hint is None or hint in labels["1301"], "timing visible status differs: " + step)
        if step == "legacy_review":
            require([labels[str(k)] for k in range(1200,1205)] == ["Вручную","35","6","4","12"]
                    and "3.18.7.0" in labels["1300"] and "резервная копия" in labels["1300"], "five legacy values not reviewed")
        enabled = row.get("enabled", {})
        require(set(enabled) == {str(k) for k in (MODE,*NUMBERS,IMPORT,SAVE,CANCEL,RESET)}
                and all(type(v) is bool for v in enabled.values()) and enabled[str(CANCEL)], "timing native enabled states missing")
        automatic = row.get("automatic_checked")
        require(type(automatic) is bool and (values["3"] == -1 or automatic == bool(values["3"])), "timing checkbox differs")
        require(all(enabled[str(k)] == bool(values["2"]) for k in (MODE,SAVE,RESET))
                and enabled[str(IMPORT)] == bool(values["13"])
                and all(enabled[str(k)] == (bool(values["2"]) and not automatic) for k in NUMBERS), "timing enabled controls differ")
        expected_sha = None if disk is None else sha256(FILES["keyboard-timing-settings-corrupt.v1"] if disk == "corrupt" else settings_bytes(*disk)).hexdigest()
        require(row.get("profile_sha256") == expected_sha, "timing observed disk state differs: " + step)
    rows = report.get("main_observations", [])
    require(len(rows) == len(MAIN_EXPECTED), "timing main observations incomplete")
    for row, (step, expected) in zip(rows, MAIN_EXPECTED):
        values = row.get("values", {})
        require(row.get("step") == step and row.get("frame") == row.get("audition") == 0, "timing main order/playback differs")
        require(set(values) == {str(k) for k in MAIN_KEYS} and all(type(v) is int for v in values.values()), "timing main metric shape differs")
        require(all(values[str(k)] == v for k,v in expected.items()), "timing main metrics differ: " + step)
        require(row.get("source_sha256") == source_sha, "timing changed the actual source bytes")
        count += len(expected)
    return count


def verify(path, exe, commit):
    path = Path(path)
    receipt = path if path.name == "keyboard-timing-settings-check.json" else path / "keyboard-timing-settings-check.json"
    require(receipt.is_file() and receipt.stat().st_size <= 512*1024, "timing receipt missing or large")
    report = strict_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and re.fullmatch("[0-9a-f]{40}",commit), "timing source identity differs")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "timing EXE differs")
    main = strict_json((receipt.parent/"window-check.json").read_bytes())
    require(all(report.get(k) == main.get(k) for k in ("commit","exe_sha256","bank_sha256","midi_sha256")), "timing package differs")
    source_sha = sha256((ROOT/"rust/fixtures/neon-etude.mid").read_bytes()).hexdigest()
    require(report.get("midi_sha256") == source_sha, "timing public fixture differs")
    require(report.get("passed") is True and report.get("clean_exits") == 3, "timing scenario incomplete")
    require(all(report.get(k) is False for k in ("physical_input","physical_sound","physical_game","production_acceptance","full_legacy_timing_parity")), "timing scope exceeds observation")
    count = observations(report,source_sha)
    processes = report.get("processes",[])
    require(len(processes) == len(set(processes)) == 3 and all(type(p) is int and p>0 for p in processes), "timing owned processes differ")
    require(report.get("process_exits") == [dict(pid=p,code=0) for p in processes], "timing process exits incomplete")
    pointers = pointer_contract(report.get("pointers"), processes, receipt.parent)
    sources = report.get("source_files",[])
    require([r.get("file") for r in sources] == list(SOURCE_FILES), "timing source closure differs")
    for row in sources:
        p=ROOT/row["file"]
        require(p.is_file() and not p.is_symlink() and sha256(p.read_bytes()).hexdigest() == row.get("sha256"), "timing source changed: " + row["file"])
    captures=report.get("captures",[])
    require([r.get("file") for r in captures] == list(FRAMES), "timing capture inventory differs")
    for row in captures:
        width,height,rgb=png_pixels(checked(receipt.parent,row,4*1024*1024),frame_size=FRAMES[row["file"]])
        colors=Counter(zip(rgb[0::3],rgb[1::3],rgb[2::3]))
        require(row.get("width") == width and row.get("height") == height and row.get("colors") == len(colors) and len(colors)>=16, "timing frame pixels differ")
        geometry=row.get("geometry",{})
        require(geometry.get("client") == [width,height] and geometry.get("dpi") ==96, "timing frame geometry differs")
        if width==760:
            require(row.get("capture_flags") in (1,3) and geometry.get("controls") == len(CONTROLS)
                and geometry.get("labels_fitted") == len(CONTROLS) and geometry.get("overlaps") == 0, "timing native controls differ")
        else:
            pid=processes[0 if row["file"].endswith("manual.png") else 1]
            require(row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes"
                and row.get("owner_pid") == pid and row.get("same_owner_capture") is True and row.get("foreground") is True
                and row.get("visible") is True and row.get("matched_pixels") == width*height and row.get("theme") == "neon"
                and colors[(8,9,20)]>1000, "timing Studio capture origin differs")
            raw=[]
            for label in ("direct","submitted"):
                part=row.get(label,{})
                require(part.get("file") == str(Path(row["file"]).with_suffix(f".{label}.bgra")) and part.get("bytes") == width*height*4, "timing raw capture path differs")
                raw.append(checked(receipt.parent,part,width*height*4))
            require(len(raw[0]) == width*height*4 and raw[0] == raw[1], "timing canvas differs from actual submitted pixels")
            actual=bytearray(width*height*3);actual[0::3],actual[1::3],actual[2::3]=raw[0][2::4],raw[0][1::4],raw[0][0::4]
            require(rgb == actual,"timing PNG differs from native bytes")
    files=report.get("files",[])
    require([r.get("file") for r in files] == list(FILES), "timing retained files differ")
    for row in files:
        require(checked(receipt.parent,row,16384) == FILES[row["file"]], "timing retained file changed: " + row["file"])
    export=report.get("prepared_copy",{})
    require(export.get("file") == EXPORT_NAME and export.get("sha256") == EXPORT_SHA and len(checked(receipt.parent,export,16384)) == 888, "manual native export differs")
    oracle=report.get("legacy_oracle",{})
    require(oracle.get("file") == ORACLE, "timing legacy oracle missing")
    cases=verify_oracle(strict_json(checked(receipt.parent,oracle,65536)))
    for key in ("desktop_unchanged","legacy_cancel_unchanged","reset_cancel_unchanged","source_changed_refused",
                "cas_preserved_competing","source_midi_unchanged","profile_isolation"):
        require(report.get(key) is True,"timing preservation evidence missing: " + key)
    return dict(schema=SCHEMA,commit=commit,exe_sha256=report["exe_sha256"],observations=len(EXPECTED),
        main_observations=len(MAIN_EXPECTED),checked_values=count,captures=len(FRAMES),files=len(FILES),
        oracle_cases=cases,legacy_sources=len(LEGACY_FILES),pointers=pointers,clean_exits=3,passed=True,receipt_sha256=sha256(receipt.read_bytes()).hexdigest())
