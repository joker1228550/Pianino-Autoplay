"""Independent readback of the compact library on the exact R2 Portable.

No Windows code is executed here. This scope covers the filtered deferred Open
and its owned UIA/bytes/display evidence, not physical input or all manual QA.
"""
from hashlib import sha256
import re

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from browser_receipt import png_pixels
from playback_repeat_receipt import library_files
from unified_r2_receipt import wide_scope


SCHEMA = "pianino.compact-library.native.v1"
READY = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
STAGES = ("before_open", "during_decode", "after_open",
          "after_explicit_filter_clear", "restored")
CAPTURES = ("compact-filtered-ready.png", "compact-library.png")
ERRORS = {"hidden transport", "bad search", "retired search"}


def scope(report, portable, commit):
    require(isinstance(report, dict) and report.get("schema") == SCHEMA
            and report.get("scope") == "compact-library-only" and report.get("passed") is True
            and type(report.get("clean_exits")) is int and report["clean_exits"] == 1
            and report.get("commit") == commit and re.fullmatch(r"[0-9a-f]{40}", commit)
            and report.get("portable_sha256") == portable.sha256
            and report.get("exe_sha256") == sha256(portable.files["Pianino_Studio.exe"]).hexdigest()
            and report.get("fixture_clocked_output") is True
            and all(report.get(key) is False for key in ("physical_audio", "physical_sound", "physical_game", "physical_input"))
            and all(report.get(key) is False for key in
                    ("full_tz_accepted", "production_acceptance", "forced_completion")),
            "compact library scope/source/completion differs")


def transcript(root, owner):
    require(isinstance(owner, dict) and owner.get("schema") == "pianino.compact-uia.owner-barriers.v1"
            and all(type(owner.get(key)) is int and owner[key] > 0 for key in ("pid", "hwnd"))
            and owner.get("selected_song") == 1 and owner.get("loaded_song") == 2
            and owner.get("client") == READY and type(owner.get("client_exit")) is int
            and owner["client_exit"] == 0, "compact library owned UIA client did not exit normally")
    raw = checked(root / "compact-uia", owner.get("transcript", {}), maximum=8 * 1024 * 1024)
    lines = raw.splitlines(keepends=True)
    commands = owner.get("commands")
    require(isinstance(commands, list) and 1 < len(commands) <= 256 and len(lines) == len(commands) + 1
            and parse_json(lines[0]) == READY, "compact library UIA transcript is incomplete")
    labels, ordered = {}, {}
    allowed = {"bind", "invoke", "select", "keep", "range", "node", "set-value", "retained-invoke", "retained", "quit"}
    for ordinal, (command, line) in enumerate(zip(commands, lines[1:]), 1):
        label, request = command.get("label"), command.get("request", {})
        response = parse_json(line)
        require(isinstance(label, str) and label not in labels and command.get("ordinal") == ordinal
                and line.endswith(b"\n") and command.get("response_bytes") == len(line)
                and command.get("response_sha256") == sha256(line).hexdigest()
                and request.get("op") in allowed, "compact library command/reply identity differs")
        require(response.get("ok") is (label not in ERRORS), "compact library UIA action unexpectedly failed or succeeded")
        if label in ERRORS:
            require(isinstance(response.get("error"), str) and response["error"]
                    and type(response.get("hresult")) is int and response["hresult"] < 0,
                    "compact library refusal lacks its actual UIA error")
        if request["op"] == "bind":
            node = response.get("result", {})
            require(ordinal == 1 and request.get("pid") == owner["pid"] and request.get("hwnd") == owner["hwnd"]
                    and node.get("process_id") == owner["pid"] and node.get("native_window_handle") == owner["hwnd"]
                    and node.get("automation_id") == "pianino.studio", "compact library UIA bound another process")
        if request["op"] == "node":
            node = response.get("result", {})
            require(node.get("process_id") == owner["pid"] and node.get("automation_id") == request.get("id"),
                    "compact library node belongs to another owner or control")
        labels[label] = (ordinal, request, response)
        ordered[ordinal] = (request, response)
    require(commands[0]["request"].get("op") == "bind"
            and commands[-1]["request"].get("op") == "quit"
            and set(ERRORS).issubset(labels), "compact library UIA binding/refusals/quit are missing")
    for label, op, ident, text in (
        ("filter deferred switch", "set-value", "studio.compact.editor.value", "A"),
        ("apply switch filter", "invoke", "studio.compact.editor.accept", None),
        ("open filtered A while B paused", "invoke", "studio.compact.open", None),
        ("restore B after filtered switch", "invoke", "studio.compact.song.2", None),
        ("restore selected A after filtered switch", "select", "studio.compact.song.1", None),
    ):
        require(label in labels, "compact library required action is missing: " + label)
        request = labels[label][1]
        require(request.get("op") == op and request.get("id") == ident
                and (text is None or request.get("text") == text), "compact library performed a different action")
    return labels, ordered


def filtered_switch(observation, labels, ordered):
    require(isinstance(observation, dict)
            and observation.get("schema") == "pianino.compact-library.filtered-deferred-open.v1"
            and observation.get("filter_query") == "A" and observation.get("target_id") == 1
            and observation.get("original_loaded_id") == 2, "compact library switch source/filter differs")
    previous, cancellations = 0, None
    # The old source clears the query as soon as deferred Open consumes Stop.
    # Both the loading boundary and the committed Ready state must retain A.
    expected = (([1], 2, 3, 0, 0, "A"), ([1], 2, 4, 1, 1, "A"),
                ([1], 1, 0, 0, 0, "A"), ([1, 2], 1, 0, 0, 0, ""), ([1, 2], 2, 0, 0, 0, ""))
    for name, (rows, loaded, phase, loading, decode, query) in zip(STAGES, expected):
        row = observation.get(name, {})
        keys = ("row_count", "selected_id", "loaded_id", "pending_or_import", "player_phase",
                "load_active", "decode_waiting", "load_cancellations", "editor_kind", "menu_open", "command")
        require(all(type(row.get(key)) is int for key in keys)
                and row["row_count"] == len(rows) and row.get("row_ids") == rows
                and all(type(value) is int for value in row["row_ids"])
                and row["selected_id"] == 1 and row["loaded_id"] == loaded
                and row["pending_or_import"] == row["editor_kind"] == row["menu_open"] == 0
                and row["player_phase"] == phase and row["load_active"] == loading
                and row["decode_waiting"] == decode and row["load_cancellations"] >= 0
                and row.get("filter_query") == query,
                "compact library switch state differs: " + name)
        if cancellations is None:
            cancellations = row["load_cancellations"]
        require(row["load_cancellations"] == cancellations, "compact library switch unexpectedly cancelled a load")
        ordinal = row["command"]
        require(previous < ordinal and ordinal in ordered, "compact library snapshot is reused, missing or out of order")
        request, response = ordered[ordinal]
        node = response.get("result", {})
        help_text = "Фильтр по названию: " + query if query else ""
        require(request.get("op") == "node" and request.get("id") == "studio.compact"
                and node.get("help") == row.get("filter_help") == help_text
                and node.get("offscreen") is False and node.get("bounds_empty") is False,
                "compact library filter is not backed by its actual visible UIA reply")
        previous = ordinal
    before, during, after, clear, restored = (observation[name]["command"] for name in STAGES)
    require(labels["filter deferred switch"][0] < labels["apply switch filter"][0] < before
            < labels["open filtered A while B paused"][0] < during < after < clear
            < labels["restore B after filtered switch"][0]
            < labels["restore selected A after filtered switch"][0] < restored,
            "compact library switch skipped its actual deferred Open or restore")
    first = observation.get("library_before_sha256")
    require(isinstance(first, str) and re.fullmatch(r"[0-9a-f]{64}", first)
            and first == observation.get("library_after_sha256"), "compact library saved index changed during Open")


def retained_files(root, report):
    rows = report.get("files", [])
    require(isinstance(rows, list) and len(rows) <= 16, "compact library retained files exceed their bound")
    files = {}
    for row in rows:
        raw = checked(root, row, maximum=1024 * 1024)
        require(row["file"] not in files, "compact library repeated a retained file")
        files[row["file"]] = raw
    before, after = files.get("compact-before.pnlib"), files.get("compact-after.pnlib")
    observation = report["filtered_deferred_open"]
    require(before is not None and before == after == library_files()["music.pnlib"]
            and sha256(before).hexdigest() == observation["library_before_sha256"],
            "compact library saved bytes do not support the reported unchanged index")


def captures(root, report):
    rows = report.get("captures", [])
    require(isinstance(rows, list) and len(rows) == len(CAPTURES)
            and {row.get("file") for row in rows} == set(CAPTURES), "compact library native captures are incomplete")
    size = report["compact_display"]["prepared"]["client"]
    for row in rows:
        path = root / row["file"]
        require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 16 * 1024 * 1024,
                "compact library native capture is missing or too large")
        raw = path.read_bytes()
        require(sha256(raw).hexdigest() == row.get("sha256") and row.get("dpi") == 96
                and [row.get("width"), row.get("height")] == size
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "compact library native capture identity differs")
        width, height, rgb = png_pixels(raw, tuple(size))
        require([width, height] == size and len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 8,
                "compact library capture is blank or has different geometry")


def verify(root, portable, commit):
    path = root / "check.json"
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 8 * 1024 * 1024,
            "compact library native report is missing or unbounded")
    report = parse_json(path.read_bytes())
    scope(report, portable, commit)
    owner = report.get("compact_uia", {})
    labels, ordered = transcript(root, owner)
    filtered_switch(report.get("filtered_deferred_open"), labels, ordered)
    retained_files(root, report)
    display = report.get("compact_display", {})
    require(wide_scope(dict(wide_learning=display.get("prepared"),
                            wide_learning_restore=display.get("restored")), owner, original_client=(880, 520)),
            "compact library was not tested in a supported wide work area")
    captures(root, report)
    return dict(schema="pianino.compact-library.readback.v1", passed=True, source_commit=commit,
                portable_sha256=portable.sha256, scope="compact-library-only", clean_exits=1,
                ui_commands=len(owner["commands"]), captures=len(report["captures"]),
                library_sha256=report["filtered_deferred_open"]["library_before_sha256"],
                checks=["filtered-deferred-open", "explicit-filter-clear", "saved-library-bytes",
                        "owned-uia", "normal-exit", "display-restored"],
                physical_input=False, physical_sound=False, physical_game=False,
                full_tz_accepted=False, production_acceptance=False)
