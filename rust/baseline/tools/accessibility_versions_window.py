#!/usr/bin/env python3
"""Focused native Versions route through real UIA patterns and owned key messages.

Usage: python -B accessibility_versions_window.py EXE BANK MIDI OUTPUTDIR COMMIT
No physical keyboard, audio endpoint, game or user's version directory is used.
The ordinary version store, name validation, snapshot retirement and explicit
Restore command remain production paths. Main UIA evidence is never replaced.
"""
import argparse
from collections import Counter
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require, tree
from accessibility_versions_fixture import (CANCEL_NAME, COUNT, REFRESHED_NAME, SAVED_NAME,
    decode_version, filename, fixture_files, item_id, project_bytes, restored_bytes, version_bytes)
from accessibility_versions_receipt import (ARGUMENT, FRAMES, METRICS, PROJECT_METRICS, ROOT,
    CALLBACK_ACTIONS, CALLBACK_METRICS, DIAGNOSTIC_SCHEMA, INVALID_OPERATION, SCHEMA,
    SOURCE_FILES, STALE, SUBDIR, callback_trace, com_selection, verify)
from browser_receipt import png_bytes
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof

TOP, OTHER, LAST = item_id(COUNT), item_id(COUNT - 1), item_id(1)


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit, diagnostic_only=False):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR
        require(not self.output.exists(), "Versions output already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.last_snapshot = None
        self.started = time.monotonic()
        self.diagnostic_only = diagnostic_only
        self.evidence = dict(schema=DIAGNOSTIC_SCHEMA if diagnostic_only else SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            narrator_manual=False, shipped_managed_client=False, passed=False,
            clean_exits=0, processes=[], source_files=[], commands=[], observations=[],
            captures=[], protected_files=[], history=[], copies=[], keyboard=[], provider_callbacks=[],
            diagnostic_only=diagnostic_only, main_window_bound=False)
        if diagnostic_only:
            self.evidence["native_acceptance"] = False
        else:
            main = parse_json((parent / "window-check.json").read_bytes())
            for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
                require(main[key] == self.evidence[key], f"main/Versions proof {key} differs")
            self.evidence["main_window_bound"] = True
        for name in SOURCE_FILES:
            data = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
            require(data == pinned, f"uncommitted Versions source: {name}")
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def launch(self, work):
        self.work = work
        self.versions = work / "Versions"
        self.versions.mkdir()
        for name, raw in fixture_files().items():
            (self.versions / name).write_bytes(raw)
        (work / "Music").mkdir()
        raw = self.midi.read_bytes()
        self.midi = work / "owned-input.mid"
        self.midi.write_bytes(raw)
        self.original = raw
        self.restore_target = work / "restored-copy.pianino"
        self.history("before")
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"),
            PIANINO_DESKTOP_PROFILE=str(work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_RECOVERY_DIR=str(self.versions),
            PIANINO_RESTORE_PROJECT=str(self.restore_target), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(self.midi)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "Versions window creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned Versions window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690),
                  "Versions initial document", 20)
        self.resize(960, 600)
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(self.process.pid)

    def call(self, label, op, **args):
        self.waiting_for = label
        if label not in CALLBACK_ACTIONS:
            return self.client.call(label, op, **args)
        record = dict(label=label, command=len(self.evidence["commands"]) + 1,
                      before=self.provider_trace())
        self.evidence["provider_callbacks"].append(record)
        callback_trace(record["before"])
        try:
            response = self.client.call(label, op, **args)
        finally:
            try:
                record["after"] = self.provider_trace()
            except Exception as error:
                record["trace_read_error"] = f"{type(error).__name__}: {error}"
        callback_trace(record.get("after"))
        return response

    def provider_trace(self):
        return {str(key): self.metric(key) for key in CALLBACK_METRICS}

    def key(self, label, key):
        require(key in (9, 27, 0x23, 0x24), "unplanned Versions keyboard route")
        require(self.process.poll() is None and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd],
                "Versions keyboard escaped owned window")
        self.evidence["keyboard"].append(dict(label=label, key=key, hwnd=int(self.hwnd),
            pid=self.process.pid, physical=False, after_command=len(self.evidence["commands"]),
            before_observation=self.evidence["observations"][-1]["step"]))
        NativeProof.key(self, key)

    def click(self, *args):
        raise AssertionError("Versions actions must use UIA patterns or explicit keyboard navigation")

    def source_hash(self):
        return b"".join(struct.pack("<I", self.ui.message(self.hwnd, 0x8165, index) & 0xffffffff)
                        for index in range(48, 56)).hex()

    def observe(self, step, check, expected=None):
        latest = None
        def matches():
            nonlocal latest
            response = self.call(step, "snapshot", allow_error=True)
            self.last_snapshot = dict(step=step, command=len(self.evidence["commands"]),
                                      ok=response.get("ok"))
            if response.get("ok") is not True:
                self.last_snapshot.update(error=response.get("error"), message=str(response.get("message", ""))[:512])
                return False
            latest = tree(response["result"], self.process.pid)
            self.last_snapshot.update(node_count=len(latest), ids=list(latest)[:64],
                focused=[key for key, node in latest.items() if node["focused"]][:64],
                client_focus=response["result"].get("focused"),
                selection=latest.get("versions.list", {}).get("selection"),
                scroll=latest.get("versions.list", {}).get("scroll"))
            return check(latest) and all(self.metric(key) == value for key, value in (expected or {}).items())
        self.wait(matches, step, expected=expected)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == 0, "Versions unexpectedly started playback")
        source = self.source_hash()
        if step != "studio_restored":
            require(source == self.evidence["midi_sha256"], "Versions changed source before explicit Restore")
            if self.evidence["observations"]:
                before = self.evidence["observations"][0]["values"]
                require(all(values[str(key)] == before[str(key)] for key in PROJECT_METRICS),
                        "Versions browsing/naming changed the current Book")
        self.evidence["observations"].append(dict(step=step, command=len(self.evidence["commands"]),
                                                 values=values, source_sha256=source))
        return latest

    def negative(self, label, op, error, **args):
        response = self.call(label, op, allow_error=True, **args)
        require(response.get("ok") is False and response.get("error") in error,
                f"wrong Versions refusal at {label}: {response}")
        return response

    def retain(self, name, raw):
        with (self.output / name).open("xb") as target:
            target.write(raw)
        return dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest())

    def history(self, stage):
        files = {}
        for path in sorted(self.versions.iterdir()):
            require(path.is_file() and not path.is_symlink() and re.fullmatch(r"pn-[0-9a-f]{16}\.pnversion", path.name),
                    "unexpected file in isolated Versions store")
            raw = path.read_bytes()
            entry = decode_version(raw)
            require(path.name == filename(entry["serial"]), "version filename and header differ")
            files[path.name] = raw
        require(len(files) <= COUNT + 3, "unbounded or duplicate version writes")
        self.evidence["history"].append(dict(stage=stage, files=[
            dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()) for name, raw in files.items()]))
        return files

    def unchanged(self, files):
        actual = {path.name: path.read_bytes() for path in self.versions.iterdir()}
        require(actual == files and self.midi.read_bytes() == self.original
                and not self.midi.with_suffix(".pianino").exists() and not self.restore_target.exists(),
                "Versions Cancel/Back/browsing created a copy or replaced current project")

    def created(self, previous, current, kind, reason, payload):
        added = set(current) - set(previous)
        require(len(added) == 1 and all(current.get(name) == raw for name, raw in previous.items()),
                "Versions changed history beyond the explicit copy")
        name = added.pop()
        entry = decode_version(current[name])
        require(entry["reason"] == reason and entry["payload"] == payload, "Versions saved wrong party/reason")
        if kind == "named":
            require(entry["title"] == SAVED_NAME, "Versions Unicode title did not persist")
        self.evidence["copies"].append(dict(kind=kind, **self.retain(name, current[name])))

    def capture(self, name):
        width, height = self.size
        def geometry():
            owner, client = W.DWORD(), W.RECT()
            require(self.ui.pid(self.hwnd, C.byref(owner)) and owner.value == self.process.pid
                    and self.ui.get_client(self.hwnd, C.byref(client))
                    and (client.right, client.bottom) == self.size and self.ui.get_dpi(self.hwnd) == 96
                    and self.ui.visible(self.hwnd) and self.ui.get_foreground() == self.hwnd,
                    "Versions capture ownership/geometry/visibility differs")
        geometry()
        paths = [self.work / name for name in ("direct.bgra", "submitted.bgra")]
        for path in paths:
            path.unlink(missing_ok=True)
        captured = self.ui.message(self.hwnd, 0x815a)
        rows, buffers = {}, {}
        for label, path in zip(("direct", "submitted"), paths):
            if path.is_file():
                raw = path.read_bytes()
                rows[label] = self.retain(Path(name).with_suffix(f".{label}.bgra").name, raw)
                buffers[label] = raw
        raw = buffers.get("direct")
        rgb = png = None
        if raw is not None and len(raw) == width * height * 4:
            rgb = bytearray(width * height * 3)
            rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
            png = png_bytes(width, height, rgb)
            self.retain(name, png)
        require(captured == 1 and png is not None and raw == buffers.get("submitted"),
                "Versions native destination differs; diagnostic bytes retained")
        geometry()
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(len(colors) >= 16 and colors[(8, 9, 20)] > 1000, "Versions blank raster; diagnostic PNG retained")
        self.evidence["captures"].append(dict(file=name, width=width, height=height, dpi=96,
            sha256=sha256(png).hexdigest(), colors=len(colors), owner_pid=self.process.pid,
            same_owner_capture=True, foreground=True, visible=True, matched_pixels=width * height,
            capture="WM_PRINTCLIENT/owned destination; exact submitted bytes", **rows))

    def failure_state(self):
        state = dict(step=self.waiting_for, expected=self.expected,
                     child_exit_code=self.process.poll() if self.process else None,
                     last_snapshot=self.last_snapshot, provider_callbacks=self.evidence["provider_callbacks"])
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(values={str(key): self.metric(key) for key in METRICS}, source_sha256=self.source_hash(),
                             provider_trace=self.provider_trace())
            except Exception as error:
                state["readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def run(self, work):
        self.launch(work)
        self.client = Client(self.output, self.evidence)
        self.ui.foreground(self.hwnd)
        self.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call("watch", "watch")
        self.observe("studio_ready", lambda nodes: "studio.versions" in nodes, {180: 0, 315: 0})
        require(self.metric(70) > 2, "Versions fixture must differ from current party")
        current = fixture_files()
        self.unchanged(current)
        self.call("open_versions", "invoke", id="studio.versions")
        self.wait(lambda: self.metric(180) == 1, "Versions panel opened")
        self.call("focus_first", "focus", id=TOP)
        initial = self.observe("versions_open", lambda nodes: TOP in nodes and OTHER in nodes
            and nodes[TOP]["focused"], {181: COUNT, 182: 0, 183: 0})
        require(initial[TOP]["runtime_id"] != initial[OTHER]["runtime_id"], "equal-digest versions alias")
        self.call("retain_original", "keep", id=TOP, key="original-version")
        self.capture(FRAMES[0])
        self.call("versions_to_bottom", "scroll-percent", id="versions.list", horizontal=-1, vertical=100)
        self.observe("versions_bottom", lambda nodes: nodes[TOP]["offscreen"]
            and nodes["versions.list"]["scroll"]["vertical_percent"] == 100, {182: 0})
        self.call("retained_offscreen", "retained", key="original-version")
        self.capture(FRAMES[1])
        self.key("tab_from_offscreen", 9)
        self.observe("versions_tab_offscreen", lambda nodes: nodes["versions.action.restore"]["focused"], {182: 0})
        self.call("versions_reveal", "retained-scroll-item", key="original-version")
        self.observe("versions_revealed", lambda nodes: not nodes[TOP]["offscreen"]
            and nodes["versions.list"]["scroll"]["vertical_percent"] == 0, {182: 0})
        self.call("focus_for_navigation", "focus", id=TOP)
        self.key("end_of_versions", 0x23)
        self.observe("versions_end", lambda nodes: LAST in nodes and nodes[LAST]["focused"], {182: COUNT - 1})
        self.key("home_of_versions", 0x24)
        self.observe("versions_home", lambda nodes: TOP in nodes and nodes[TOP]["focused"], {182: 0})
        self.call("focus_unselected", "focus", id=OTHER)
        self.observe("versions_focus_independent", lambda nodes: nodes[OTHER]["focused"]
            and nodes[OTHER]["selected"] is False and nodes[TOP]["selected"] is True
            and nodes[TOP]["focused"] is False, {182: 0})
        self.capture(FRAMES[2])
        self.key("tab_to_restore", 9)
        before_selection = self.observe("versions_tab_restore",
            lambda nodes: nodes["versions.action.restore"]["focused"], {182: 0})
        added = self.call("selected_add_is_idempotent", "com-add-selection", id=TOP)
        com_selection(added, int(self.hwnd), self.process.pid, TOP,
                      before_selection[TOP]["runtime_id"], 0)
        self.negative("required_selection", "remove-selection", ("System.InvalidOperationException",), id=TOP)
        refused = self.negative("second_selection", "com-add-selection", ("System.InvalidOperationException",), id=OTHER)
        com_selection(refused, int(self.hwnd), self.process.pid, OTHER,
                      before_selection[OTHER]["runtime_id"], INVALID_OPERATION)
        self.negative("percent_out_of_range", "scroll-percent", ARGUMENT, id="versions.list", horizontal=-1, vertical=101)
        self.observe("versions_refusals", lambda nodes: nodes["versions.list"]["selection"] == [TOP]
            and nodes["versions.list"]["scroll"]["vertical_percent"] == 0, {182: 0})
        self.unchanged(current)
        held_for_refresh = self.call("retain_for_refresh", "keep", id=TOP, key="refresh-version")["result"]
        replacement = version_bytes(COUNT, REFRESHED_NAME)
        self.evidence["fixture_replacement"] = dict(file=filename(COUNT), owned_fixture_only=True,
            after_command=len(self.evidence["commands"]),
            before=self.retain("refresh-before.pnversion", current[filename(COUNT)]),
            after=self.retain("refresh-after.pnversion", replacement))
        # A test-owned external header replacement is deliberately distinct
        # from application writes. Equal payload/serial, changed title/header.
        (self.versions / filename(COUNT)).write_bytes(replacement)
        current[filename(COUNT)] = replacement
        self.call("refresh_versions", "invoke", id="versions.action.refresh")
        refreshed = self.observe("versions_refreshed", lambda nodes: nodes[TOP]["name"] == REFRESHED_NAME, {181: COUNT, 182: 0})
        require(refreshed[TOP]["runtime_id"] != held_for_refresh["runtime_id"], "replaced snapshot reused old provider")
        self.negative("stale_refreshed_element", "retained", STALE, key="refresh-version")
        self.negative("stale_refreshed_pattern", "retained-scroll-item", STALE, key="refresh-version")
        self.call("begin_cancelled_name", "invoke", id="versions.action.name")
        self.observe("versions_name_empty", lambda nodes: "versions.name" in nodes
            and nodes["versions.name"]["value"] == "" and not nodes["versions.action.save"]["enabled"], {183: 1})
        self.negative("disabled_empty_save", "invoke", ("System.Windows.Automation.ElementNotEnabledException",),
                      id="versions.action.save")
        self.call("set_cancelled_name", "set-value", id="versions.name", text=CANCEL_NAME)
        self.observe("versions_name_draft", lambda nodes: nodes["versions.name"]["value"] == CANCEL_NAME
            and nodes["versions.action.save"]["enabled"], {183: 1})
        self.capture(FRAMES[3])
        self.negative("oversized_name", "set-value", ARGUMENT, id="versions.name", text="я" * 65)
        self.negative("control_in_name", "set-value", ARGUMENT, id="versions.name", text="line\nbreak")
        self.observe("versions_name_refusals", lambda nodes: nodes["versions.name"]["value"] == CANCEL_NAME, {183: 1})
        self.key("tab_to_save", 9)
        self.observe("versions_name_tab_save", lambda nodes: nodes["versions.action.save"]["focused"], {183: 1})
        self.key("cancel_name", 27)
        self.observe("versions_cancelled", lambda nodes: TOP in nodes and "versions.name" not in nodes, {181: COUNT, 183: 0})
        self.unchanged(current)
        self.history("after_cancel")
        self.call("back_to_studio", "invoke", id="versions.action.back")
        self.observe("studio_back", lambda nodes: "studio.versions" in nodes and "versions.list" not in nodes, {180: 0})
        self.unchanged(current)
        self.history("after_back")
        self.call("reopen_versions", "invoke", id="studio.versions")
        self.observe("versions_reopened", lambda nodes: TOP in nodes and nodes[TOP]["name"] == REFRESHED_NAME, {181: COUNT})
        self.call("begin_saved_name", "invoke", id="versions.action.name")
        self.wait(lambda: self.metric(183) == 1, "Versions second name opened")
        self.call("set_saved_name", "set-value", id="versions.name", text=SAVED_NAME)
        self.observe("versions_save_ready", lambda nodes: nodes["versions.name"]["value"] == SAVED_NAME
            and nodes["versions.action.save"]["enabled"], {183: 1})
        self.unchanged(current)
        self.call("save_named_copy", "invoke", id="versions.action.save")
        self.observe("versions_saved", lambda nodes: "versions.list" in nodes and any(
            node.get("selected") is True and node["name"] == SAVED_NAME for node in nodes.values()),
            {181: COUNT + 1, 182: 0, 183: 0})
        saved = self.history("after_save")
        self.created(current, saved, "named", 4, project_bytes(self.original))
        require(not self.midi.with_suffix(".pianino").exists() and not self.restore_target.exists(),
                "naming replaced a working project")
        self.call("select_restore_version", "select", id=TOP)
        self.observe("versions_restore_selected", lambda nodes: nodes[TOP]["selected"] is True, {181: COUNT + 1, 182: 1})
        self.call("retain_restored", "keep", id=TOP, key="restored-version")
        self.call("explicit_restore", "invoke", id="versions.action.restore")
        self.observe("studio_restored", lambda nodes: "studio.versions" in nodes and "versions.list" not in nodes,
            {180: 0, 70: 2, 47: 60, 33: 90, 37: 1, 38: 0, 39: 0, 42: 0})
        require(self.restore_target.read_bytes() == restored_bytes(), "Restore wrote the wrong selected project")
        restored = self.history("after_restore")
        self.created(saved, restored, "before_restore", 5, project_bytes(self.original))
        self.capture(FRAMES[4])
        self.negative("stale_closed_element", "retained", STALE, key="restored-version")
        self.negative("stale_closed_pattern", "retained-scroll-item", STALE, key="restored-version")
        def events_ready():
            event = self.call("version_events", "events")["result"]
            require(event.get("overflow") is False, "Versions event flood")
            return {row["kind"] for row in event["records"]} >= {"focus", "structure", "property"}
        self.wait(events_ready, "Versions semantic events", seconds=5)
        self.close()
        closed = self.history("after_close")
        self.created(restored, closed, "close", 3, restored_bytes())
        require(self.restore_target.read_bytes() == restored_bytes() and self.midi.read_bytes() == self.original
                and not self.midi.with_suffix(".pianino").exists(), "close rewrote original or restored project")
        self.evidence["restored_file"] = self.retain("restored-copy.pianino", self.restore_target.read_bytes())
        self.evidence["original_working_file_absent"] = True
        for name, data in [("versions-input.mid", self.original)] + [
                (filename(index), fixture_files()[filename(index)]) for index in range(1, COUNT)]:
            actual = self.midi.read_bytes() if name == "versions-input.mid" else (self.versions / name).read_bytes()
            require(actual == data, "Versions changed protected bytes: " + name)
            row = self.retain(name, data)
            self.evidence["protected_files"].append(dict(row, before_sha256=row["sha256"], after_sha256=row["sha256"]))
        self.client.finish()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--diagnostic-only", action="store_true",
                        help="isolated diagnosis; does not satisfy the packaged native gate")
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, args.diagnostic_only)
    work = tempfile.TemporaryDirectory(prefix="pianino-versions-uia-")
    try:
        proof.run(Path(work.name))
    except BaseException as error:
        proof.evidence["failure"] = f"{type(error).__name__}: {error}"
        proof.evidence["failure_state"] = proof.failure_state()
        print("M1_VERSIONS_FAILURE " + json.dumps(dict(failure=proof.evidence["failure"],
            state=proof.evidence["failure_state"]), ensure_ascii=False, allow_nan=False), flush=True)
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            proof.process.kill()
            proof.process.wait(timeout=10)
        if proof.client is not None:
            proof.client.cleanup()
        proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        work.cleanup()
    if args.diagnostic_only:
        print("M1_VERSIONS_DIAGNOSTIC " + json.dumps(dict(schema=DIAGNOSTIC_SCHEMA,
            scenario_completed=proof.evidence["passed"], native_acceptance=False,
            main_window_bound=False, provider_callbacks=proof.evidence["provider_callbacks"])), flush=True)
    else:
        verify(proof.output / "check.json", proof.exe, args.commit)


if __name__ == "__main__":
    main()
