"""Read back an owned Windows launch of the delivered fifteen-file Portable ZIP.

No PE is executed by this reader. The three submitted paints, GDI Cyrillic
advances and UIA trees belong to two processes launched from the extracted ZIP.
This does not claim physical input, audio, a clean Windows install or all DPI.
"""
import argparse
import copy
import json
from pathlib import Path, PureWindowsPath
import re
import sys
import tempfile
import zipfile

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import ROOT, checked, digest
from browser_receipt import png_pixels
from midi_output_receipt import snapshot_attempts, snapshot_reply
from text_scale_receipt import (CI, SIZE, fixture_bytes, geometry, glyph_contract, ruler_contract,
                                sources as text_sources)

sys.path.insert(0, str(ROOT / "Release3187Package"))
sys.path.insert(0, str(ROOT / ".github/scripts"))
import rust_contract as contract
import rust_candidate_receipt as payload


SCHEMA = "pianino.portable-zip.native.v1"
SUBDIR = "portable-zip"
STAGES = (("home_125", "home", 0), ("studio_125", "studio", 1), ("source_125", "source", 1))
METRICS = (0, 30, 37, 38, 39, 42, 43, 70, 315, 690, 695, 697, 740, 741, 743, 744)
FLAGS = ("physical_input", "physical_sound", "physical_game", "physical_monitor_dpi",
         "os_settings_changed", "user_playlist", "full_corpus", "production_acceptance",
         "clean_windows_install", "dependencies_copied", "parent_window_bound")
SETTINGS_BYTES = b"PNAPPR1\0\x7d"


def sources():
    return tuple(dict.fromkeys((*text_sources(), "Release3187Package/rust_contract.py",
        "rust/baseline/tools/midi_output_receipt.py",
        "rust/baseline/tools/portable_zip_window.py", "rust/baseline/tools/portable_zip_receipt.py")))


def portable_input(path, commit):
    require(type(commit) is str and re.fullmatch(r"[0-9a-f]{40}", commit), "Portable exact source commit")
    raw = contract.bounded_file(Path(path))
    value = contract.inspect_portable(raw, digest(raw), commit, schema=contract.CURRENT_SCHEMA)
    require(value.schema == "pianino-rust-portable-15-v1"
            and contract.inventory_header(value.schema) == "PNFILES3\n"
            and value.inventory_sha256 == payload.inventory(value.files, value.schema),
            "Portable new versioned inventory")
    fonts(value.files)
    return value


def fonts(files):
    payload.payload_order(files, contract.CURRENT_SCHEMA)
    result = {name: dict(bytes=len(files[name]), sha256=digest(files[name]))
              for name in sorted(contract.FONT_ASSETS)}
    require(result == contract.FONT_ASSETS, "Portable exact released fonts, licenses and provenance")
    return result


def zip_binding(value):
    return dict(bytes=len(value.raw), sha256=value.sha256, source_commit=value.source_commit,
                portable_schema=value.schema, inventory_sha256=value.inventory_sha256)


def inventory(files):
    order = payload.payload_order(files, contract.CURRENT_SCHEMA)
    return dict(portable_schema=contract.CURRENT_SCHEMA, inventory_sha256=payload.inventory(files, contract.CURRENT_SCHEMA),
                files=[dict(path=name, bytes=len(files[name]), sha256=digest(files[name])) for name in order])


def win_path(value):
    require(type(value) is str and 3 <= len(value) <= 1024 and "\0" not in value,
            "Portable actual Windows path bound")
    path = PureWindowsPath(value)
    require(path.is_absolute() and re.fullmatch(r"[A-Za-z]:", path.drive)
            and ".." not in path.parts and str(path) == value,
            "Portable actual path is not an absolute normalized drive path")
    return path


def extraction_contract(report, value):
    payload.exact(report.get("portable"), zip_binding(value), "Portable ZIP identity")
    payload.exact(report.get("fonts"), fonts(value.files), "Portable captured font bytes")
    wanted = inventory(value.files)
    payload.exact(report.get("inventory_before"), wanted, "Portable exact inventory before launch")
    payload.exact(report.get("inventory_after"), wanted, "Portable exact inventory after exit")
    location = report.get("extraction", {})
    require(set(location) == {"private_root", "bundle", "profile", "fixture", "new_private_directory",
                              "method", "copied_dependency_files"}, "Portable extraction fields")
    root = win_path(location["private_root"])
    bundle, profile, fixture = (win_path(location[key]) for key in ("bundle", "profile", "fixture"))
    require(bundle == root / "bundle" and profile == root / "profile" and fixture == root / "fixture.mid"
            and location["new_private_directory"] is True
            and location["method"] == "strict-inspect-then-create-new-known-members"
            and type(location["copied_dependency_files"]) is int and location["copied_dependency_files"] == 0,
            "Portable did not use its new isolated extraction/profile")
    require(report.get("exe_sha256") == digest(value.files["Pianino_Studio.exe"])
            and report.get("bank_sha256") == digest(value.files["bank.bin"]), "Portable executable/bank binding")
    return bundle, profile, fixture


def owners_contract(report, value):
    bundle, profile, fixture = extraction_contract(report, value)
    owners = report.get("processes", [])
    require(type(owners) is list and [row.get("label") for row in owners] == ["home", "document"],
            "Portable exactly two owned processes")
    pids = set()
    for index, row in enumerate(owners):
        require(set(row) == {"label", "ci", "pid", "hwnd", "window_pid", "process_handle_pid",
                             "window_class", "image_path", "image_sha256", "identity_api", "cwd", "argv",
                             "local_app_data", "roaming_app_data", "initial_scale"}, "Portable process fields")
        pid, hwnd = row.get("pid"), row.get("hwnd")
        require(type(pid) is int and 0 < pid <= 0xffffffff and pid not in pids
                and type(hwnd) is int and 0 < hwnd <= 0xffffffffffffffff
                and type(row["window_pid"]) is int and type(row["process_handle_pid"]) is int
                and row["window_pid"] == row["process_handle_pid"] == pid and row["ci"] is True,
                "Portable actual process/HWND owner differs")
        pids.add(pid)
        require(row["window_class"] == "Pianino.Neon.Preview.M1"
                and row["identity_api"] == "GetProcessId/QueryFullProcessImageNameW/GetWindowThreadProcessId"
                and row["image_sha256"] == digest(value.files["Pianino_Studio.exe"])
                and win_path(row["image_path"]) == bundle / "Pianino_Studio.exe"
                and win_path(row["cwd"]) == bundle
                and win_path(row["local_app_data"]) == profile / "LocalAppData"
                and win_path(row["roaming_app_data"]) == profile / "Roaming"
                and row["initial_scale"] == (100 if index == 0 else 125),
                "Portable process did not run the extracted application/profile")
        args = row["argv"]
        require(type(args) is list and len(args) == (4 if index == 0 else 5)
                and win_path(args[0]) == bundle / "Pianino_Studio.exe"
                and args[1:3] == ["--ci", "--extended-keys"]
                and win_path(args[3]) == bundle / "bank.bin"
                and (index == 0 or win_path(args[4]) == fixture), "Portable exact native invocation")
    require(type(report.get("clean_exits")) is int and report["clean_exits"] == 2, "Portable two clean exits")
    payload.exact(report.get("process_exits"),
                  [dict(label=row["label"], pid=row["pid"], hwnd=row["hwnd"], code=0) for row in owners],
                  "Portable two observed process exits")
    return owners


def expected_actions():
    return [
        ("scale_controls", "invoke", "home.controls", ""),
        ("scale_find", "invoke", "controls.find", ""),
        ("scale_query", "set-value", "controls.find", "масштаб текст"),
        ("scale_open", "invoke", "controls.open-appearance", ""),
        ("scale_choose", "select", "appearance.scale.125", ""),
        ("scale_save", "invoke", "appearance.save", ""),
        ("scale_return", "invoke", "controls.cancel", ""),
        ("source_open", "invoke", "studio.source", ""),
    ]


def transcript_contract(root, report, owners):
    raw = checked(root, report.get("transcript", {}), 16 << 20)
    lines = raw.splitlines(keepends=True)
    require(all(line.endswith(b"\n") and 0 < len(line) <= 1 << 20 for line in lines), "Portable UIA line bound")
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands", [])
    require(type(commands) is list and 1 <= len(commands) <= 256 and len(replies) == len(commands) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "Portable real UIA client transcript")
    stale = snapshot_attempts(commands, replies[1:])
    labels, bound, bindings, command_owner, actions = set(), None, [], {}, []
    for index, row in enumerate(commands, 1):
        label, request, reply = row.get("label"), row.get("request", {}), replies[index]
        require(type(label) is str and label not in labels and row.get("ordinal") == index
                and row.get("response_bytes") == len(lines[index]) and row.get("response_sha256") == digest(lines[index]),
                "Portable UIA command/reply bytes")
        labels.add(label)
        op = request.get("op")
        require(op in ("bind", "snapshot", "invoke", "select", "set-value", "quit"), "Portable unexpected UIA operation")
        if op == "snapshot":
            snapshot_reply(reply)
        else:
            require(reply.get("ok") is True, "Portable non-read action failed")
        if op == "bind":
            require(len(bindings) < 2, "Portable extra binding")
            bound = owners[len(bindings)]
            require(request == dict(op="bind", pid=bound["pid"], hwnd=bound["hwnd"])
                    and label == bound["label"] + "_bind", "Portable UIA bind owner")
            require(reply.get("result", {}).get("automation_id") == "pianino.studio"
                    and reply["result"].get("process_id") == bound["pid"], "Portable UIA bound root")
            bindings.append(index)
        command_owner[index] = bound
        if op == "snapshot":
            require(bound is not None, "Portable unbound snapshot")
            if reply["ok"]:
                tree(reply["result"], bound["pid"])
        elif op in ("invoke", "select", "set-value"):
            require(bound is not None and request.keys() == {"op", "id", "text", "number"}
                    and type(request["number"]) is int and request["number"] == 0,
                    "Portable unexpected action payload")
            actions.append((label, op, request["id"], request["text"]))
            require(bound == owners[0 if label.startswith("scale_") else 1], "Portable action owned by another process")
        elif op == "quit":
            require(index == len(commands) and request == {"op": "quit"} and label == "client_quit", "Portable premature UIA close")
    require(len(bindings) == 2 and commands[-1]["request"] == {"op": "quit"}
            and actions == expected_actions(), "Portable real settings/source action sequence")
    return commands, replies, command_owner, stale


def observation_nodes(row, step, owner, commands, replies, command_owner):
    command = row.get("command")
    require(type(command) is int and 1 <= command <= len(commands) and command_owner[command] == owner
            and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
            and commands[command - 1]["request"] == {"op": "snapshot"}
            and commands[command - 1]["label"].startswith(step + "_snapshot_")
            and replies[command].get("ok") is True, "Portable observed snapshot/owner differs")
    return tree(replies[command]["result"], owner["pid"])


def verify_report(root, report, value, commit):
    require(report.get("schema") == SCHEMA and report.get("commit") == commit == value.source_commit
            and report.get("origin") == "delivered-portable-zip"
            and report.get("glyph_measurement_origin") == "extracted-application-same-submitted-paint"
            and report.get("passed") is True and report.get("cleanup_errors") == []
            and all(report.get(flag) is False for flag in FLAGS), "Portable unsupported success/origin claim")
    require([row.get("file") for row in report.get("source_files", [])] == list(sources()), "Portable source closure")
    for row in report["source_files"]:
        raw = (ROOT / row["file"]).read_bytes()
        require(row.get("bytes") == len(raw) and row.get("sha256") == digest(raw), "Portable source bytes: " + row["file"])
    owners = owners_contract(report, value)
    require(checked(root, report.get("fixture", {}), 4096) == fixture_bytes()
            and report.get("fixture_after_sha256") == digest(fixture_bytes()), "Portable synthetic ten-note source changed")
    require(checked(root, report.get("saved_settings", {}), 9) == SETTINGS_BYTES, "Portable actual settings save/restart")
    commands, replies, command_owner, stale = transcript_contract(root, report, owners)
    transition = report.get("scale_change", {})
    payload.exact(transition.get("before"), {"file_exists": False, "applied": 100}, "Portable initially empty settings")
    payload.exact(transition.get("draft", {}).get("appearance"), {"31": 100, "34": 125, "35": 1, "36": 1},
                  "Portable real uncommitted scale draft")
    draft = transition["draft"]
    nodes = observation_nodes(draft, "scale_chosen", owners[0], commands, replies, command_owner)
    require(nodes.get("appearance.scales", {}).get("selection") == ["appearance.scale.125"]
            and nodes.get("appearance.scale.125", {}).get("selected") is True,
            "Portable selected 125 percent through the actual UI")
    observations, captures = report.get("observations", []), report.get("captures", [])
    require([row.get("step") for row in observations] == [row[0] for row in STAGES]
            and [row.get("file") for row in captures] == [row[0] + ".png" for row in STAGES],
            "Portable exactly three actual surfaces/frames")
    glyphs, frames, core = {}, [], None
    for row, capture, (step, page, owner_index) in zip(observations, captures, STAGES):
        owner = owners[owner_index]
        nodes = observation_nodes(row, step, owner, commands, replies, command_owner)
        geometry(nodes, page, 125)
        payload.exact(row.get("appearance"), {"31": 125, "32": 125, "33": {"home": 1, "studio": 2, "source": 3}[page],
                                             "34": 0, "35": 0, "36": 0}, "Portable applied scale/surface")
        values = row.get("values", {})
        require(set(values) == {str(key) for key in METRICS} and all(type(v) is int for v in values.values())
                and all(values[str(key)] == 0 for key in (0, 43, 740, 741, 743, 744))
                and values["30"] == int(page == "source") and values["315"] == int(page == "home")
                and type(row.get("sound_open")) is int and row["sound_open"] == 0,
                "Portable activated transport/audio or changed surface")
        if page != "home":
            require(values["70"] == 10 and values["690"] == 0 and values["695"] == 3 and values["697"] == 1,
                    "Portable synthetic document did not finish loading")
            current = {key: value for key, value in values.items() if key not in ("30", "315")}
            core = current if core is None else core
            require(current == core, "Portable Source navigation changed the document")
        require(row.get("settings_sha256") == digest(SETTINGS_BYTES)
                and capture.get("step") == step and capture.get("command") == row["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and (capture.get("width"), capture.get("height")) == SIZE and capture.get("dpi") == 96
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "Portable actual captured frame binding")
        raw = checked(root, capture, 4 << 20)
        _, _, rgb = png_pixels(raw, SIZE)
        colors = len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3])))
        require(colors >= 8 and capture.get("colors") == colors, "Portable blank or stale submitted frame")
        frames.append(digest(raw))
        layout = row.get("layout", {})
        require(layout.get("capture") == capture["file"], "Portable GDI measurements are not from the same paint")
        layout_raw = checked(root, layout, 256 << 10)
        glyphs[step] = glyph_contract(layout_raw, nodes, page, 125)
        if page == "studio":
            glyphs[step]["ruler"] = ruler_contract(layout_raw, nodes, 125)
        require(sum(bool(re.search("[А-Яа-яЁё]", action["text"])) for action in glyphs[step]["actions"].values()) >= 5,
                "Portable measured Cyrillic action coverage")
    require(len(set(frames)) == 3, "Portable distinct Home/Studio/Source frames")
    return dict(schema=SCHEMA, passed=True, commit=commit, origin="delivered-portable-zip",
                portable=value.binding(), extracted_files=15, font_assets=fonts(value.files),
                exe_sha256=report["exe_sha256"], bank_sha256=report["bank_sha256"],
                native_processes=2, clean_exits=2, frames=3, client=list(SIZE), dpi=96,
                text_scale=125, explicit_settings_save=True, profile_outside_bundle=True,
                actual_image_paths=[row["image_path"] for row in owners], commands=len(commands),
                transient_snapshot_reads=stale, glyph_measurements=glyphs, dependencies_copied=False,
                glyph_measurement_origin="extracted-application-same-submitted-paint",
                production_acceptance=False)


def report_path(path):
    path = Path(path)
    return path if path.name == "check.json" else path / "check.json"


def verify(path, archive, commit):
    path = report_path(path)
    report = parse_json(contract.bounded_file(path, 2 << 20))
    result = verify_report(path.parent, report, portable_input(archive, commit), commit)
    result["receipt_sha256"] = digest(path.read_bytes())
    return result


def _reject(call, label):
    try:
        call()
    except (ValueError, OSError, KeyError, TypeError, UnicodeError, zipfile.BadZipFile):
        return dict(case=label, rejected=True)
    raise AssertionError("Portable damaged evidence was accepted: " + label)


def negative_controls(path, archive, commit):
    """Small readback cases; ZIP variants are sequential and never executed."""
    path = report_path(path)
    original = parse_json(contract.bounded_file(path, 2 << 20))
    value = portable_input(archive, commit)
    verify_report(path.parent, original, value, commit)
    results = []
    with tempfile.TemporaryDirectory(prefix="pianino-portable-reader-") as directory:
        changed_zip = Path(directory) / "changed.zip"
        for case in ("missing_font", "replaced_font", "extra_font"):
            changed = dict(value.files)
            if case == "missing_font":
                changed.pop("fonts/Manrope-Regular.ttf")
            elif case == "replaced_font":
                raw = changed["fonts/Manrope-Regular.ttf"]
                changed["fonts/Manrope-Regular.ttf"] = bytes([raw[0] ^ 1]) + raw[1:]
            else:
                changed["fonts/extra.ttf"] = b"small unexpected font"
            with zipfile.ZipFile(changed_zip, "w", compression=zipfile.ZIP_STORED) as stream:
                for name, raw in changed.items():
                    stream.writestr(name, raw)
            results.append(_reject(lambda: portable_input(changed_zip, commit), case))
            changed_zip.unlink()
        changed_zip.write_bytes(value.raw + b"\0")
        results.append(_reject(lambda: verify(path, changed_zip, commit), "wrong_zip"))
        changed_zip.unlink()
    for case in ("wrong_owner", "wrong_image_path", "changed_after_inventory", "profile_in_bundle", "unbound_glyphs"):
        report = copy.deepcopy(original)
        if case == "wrong_owner":
            report["observations"][1]["pid"] += 1
        elif case == "wrong_image_path":
            report["processes"][1]["image_path"] = str(PureWindowsPath(report["extraction"]["profile"]) / "Pianino_Studio.exe")
        elif case == "changed_after_inventory":
            report["inventory_after"]["files"][7]["sha256"] = "0" * 64
        elif case == "profile_in_bundle":
            report["extraction"]["profile"] = report["extraction"]["bundle"]
        else:
            report["observations"][2]["layout"]["capture"] = "studio_125.png"
        results.append(_reject(lambda: verify_report(path.parent, report, value, commit), case))
    return results


def self_test():
    """Bounded path/inventory/owner parser checks, with no native success claim."""
    import struct
    from types import SimpleNamespace
    from unittest.mock import patch
    small = {name: ("small fixture " + name).encode() for name in payload.CURRENT_PAYLOAD_ORDER}
    small_pins = {name: dict(bytes=len(small[name]), sha256=digest(small[name])) for name in contract.FONT_ASSETS}
    value = SimpleNamespace(raw=b"synthetic transport", sha256=digest(b"synthetic transport"),
        source_commit="a" * 40, schema=contract.CURRENT_SCHEMA, files=small,
        inventory_sha256=payload.inventory(small, contract.CURRENT_SCHEMA))
    base = PureWindowsPath(r"C:\private\pianino-portable-fixture")
    report = dict(portable=zip_binding(value), fonts=small_pins, inventory_before=inventory(small),
        inventory_after=inventory(small), exe_sha256=digest(small["Pianino_Studio.exe"]), bank_sha256=digest(small["bank.bin"]),
        extraction=dict(private_root=str(base), bundle=str(base / "bundle"), profile=str(base / "profile"),
            fixture=str(base / "fixture.mid"), new_private_directory=True,
            method="strict-inspect-then-create-new-known-members", copied_dependency_files=0),
        processes=[], process_exits=[], clean_exits=2)
    for index, label in enumerate(("home", "document")):
        pid, hwnd = 101 + index, 5001 + index
        exe, bank = str(base / "bundle/Pianino_Studio.exe"), str(base / "bundle/bank.bin")
        row = dict(label=label, ci=True, pid=pid, hwnd=hwnd, window_pid=pid, process_handle_pid=pid,
            window_class="Pianino.Neon.Preview.M1", image_path=exe, image_sha256=report["exe_sha256"],
            identity_api="GetProcessId/QueryFullProcessImageNameW/GetWindowThreadProcessId", cwd=str(base / "bundle"),
            argv=[exe, "--ci", "--extended-keys", bank] + ([str(base / "fixture.mid")] if index else []),
            local_app_data=str(base / "profile/LocalAppData"), roaming_app_data=str(base / "profile/Roaming"),
            initial_scale=100 if index == 0 else 125)
        report["processes"].append(row)
        report["process_exits"].append(dict(label=label, pid=pid, hwnd=hwnd, code=0))
    results = []
    with patch.object(contract, "FONT_ASSETS", small_pins):
        owners_contract(report, value)
        for case in ("missing_font", "replaced_font", "extra_font", "wrong_zip", "wrong_owner", "wrong_image_path", "changed_after_inventory", "profile_in_bundle"):
            altered = copy.deepcopy(report)
            if case == "missing_font": altered["inventory_before"]["files"].pop(7)
            elif case == "replaced_font": altered["fonts"]["fonts/Manrope-Regular.ttf"]["sha256"] = "0" * 64
            elif case == "extra_font": altered["inventory_before"]["files"].append(dict(path="fonts/extra.ttf", bytes=1, sha256="0" * 64))
            elif case == "wrong_zip": altered["portable"]["sha256"] = "0" * 64
            elif case == "wrong_owner": altered["processes"][0]["window_pid"] += 1
            elif case == "wrong_image_path": altered["processes"][1]["image_path"] = str(base / "other.exe")
            elif case == "changed_after_inventory": altered["inventory_after"]["files"][7]["bytes"] += 1
            else: altered["extraction"]["profile"] = altered["extraction"]["bundle"]
            results.append(_reject(lambda: owners_contract(altered, value), case))
    for name in ("relative", r"C:\private\..\foreign", r"C:/private/bundle", r"\\server\share\bundle"):
        results.append(_reject(lambda name=name: win_path(name), "unsafe_path"))
    # A few kilobytes exercise the real ZIP entry point. Only this explicit
    # parser test substitutes synthetic pins; the native route has no override.
    pe = bytearray(128)
    pe[:2] = b"MZ"; struct.pack_into("<I", pe, 60, 64)
    pe[64:68] = b"PE\0\0"; struct.pack_into("<H", pe, 68, 0x8664); struct.pack_into("<H", pe, 88, 0x20b)
    archive_files = dict(small)
    archive_files.update({"Pianino_Studio.exe": bytes(pe) + b"synthetic-main",
        "pianino-profile.exe": bytes(pe) + b"synthetic-worker",
        "WebView2Loader.dll": bytes(pe) + b"synthetic-loader", "bank.bin": b"PNPIANO1small owned fixture"})
    build = dict(commit=value.source_commit, version="3.18.7", unsigned=True,
        ordinary_start_without_external_midi=True, dettato_real_model_accepted=False, release_accepted=False,
        portable_schema=contract.CURRENT_SCHEMA, font_assets={name: pin["sha256"] for name, pin in small_pins.items()},
        exe_sha256=digest(archive_files["Pianino_Studio.exe"]),
        recognition_worker_sha256=digest(archive_files["pianino-profile.exe"]),
        webview2_loader_sha256=digest(archive_files["WebView2Loader.dll"]), bank_sha256=digest(archive_files["bank.bin"]))
    archive_files["build.json"] = json.dumps(build).encode()
    archive_files["SHA256SUMS.txt"] = "".join(digest(raw) + "  " + name + "\n"
        for name, raw in archive_files.items() if name != "SHA256SUMS.txt").encode("ascii")
    with tempfile.TemporaryDirectory(prefix="pianino-portable-parser-") as directory, \
            patch.object(contract, "FONT_ASSETS", small_pins), \
            patch.object(contract, "BANK_SHA256", build["bank_sha256"]), \
            patch.object(contract, "LOADER_SHA256", build["webview2_loader_sha256"]):
        archive = Path(directory) / "fixture.zip"

        def write_zip(files):
            with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_STORED) as stream:
                for name, raw in reversed(list(files.items())):
                    stream.writestr(name, raw)

        write_zip(archive_files)
        parsed = portable_input(archive, value.source_commit)
        require(parsed.files == archive_files and inventory(parsed.files) == inventory(archive_files),
                "Portable tiny ZIP round trip")
        results.append(_reject(lambda: portable_input(archive, "b" * 40), "wrong_source_commit"))
        for case in ("missing_font", "replaced_font", "extra_font"):
            changed = dict(archive_files)
            if case == "missing_font": changed.pop("fonts/Manrope-Regular.ttf")
            elif case == "replaced_font": changed["fonts/Manrope-Regular.ttf"] += b"changed"
            else: changed["fonts/extra.ttf"] = b"unexpected"
            write_zip(changed)
            results.append(_reject(lambda: portable_input(archive, value.source_commit), "zip_" + case))
    return dict(passed=True, scope="bounded-parser-only-no-native-claim", negative_controls=len(results),
                exact_fifteen=True, tiny_zip_roundtrip=True, pinned_font_assets=7, processes=2, fixture_notes=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("output", "zip", "commit"):
        parser.add_argument(name, nargs="?")
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        require(not any((args.output, args.zip, args.commit, args.negative_controls)), "self-test takes no native proof")
        result = self_test()
    else:
        require(all((args.output, args.zip, args.commit)), "reader requires OUTPUT ZIP COMMIT")
        result = verify(args.output, args.zip, args.commit)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(args.output, args.zip, args.commit)
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
