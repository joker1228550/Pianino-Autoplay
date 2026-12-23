#!/usr/bin/env python3
"""Bounded cross-process UI Automation proof on three isolated native windows.

The managed client is CI instrumentation only. Every action under test uses a
real UIA pattern. Native messages only read state, size/close the owned window,
or capture its actual submitted pixels; they cannot perform these UIA actions.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import tempfile
import threading
import time

from browser_window import Win32
from desktop_settings_window import Proof as NativeProof
from accessibility_receipt import (SCHEMA, SOURCE_FILES, METRICS, frames, parse_json,
                                   require, tree, verify)
from accessibility_fixture import COUNT, FILTER_QUERY, evidence_files

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / ".github/scripts"))
from rust_candidate_receipt import PROFILE, fixture_files  # noqa: E402


class Client:
    # Subclasses select the actual transport and its fixed command bound.
    # All use this constructor so no proof can omit a required channel field.
    script = "accessibility_client.ps1"
    ready_message = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    supported_limits = (256, 8192)

    def __init__(self, output, evidence, *, startup_timeout=12, command_limit=256):
        require(type(startup_timeout) is int and 1 <= startup_timeout <= 60,
                "UIA bootstrap timeout must be bounded")
        require(type(command_limit) is int and command_limit in self.supported_limits,
                "UIA command budget must be explicit and bounded")
        self.command_limit = command_limit
        self.evidence = evidence
        self.path = output / "accessibility-client-transcript.jsonl"
        self.log = self.path.open("xb")
        self.errors = (output / "accessibility-client-stderr.txt").open("xb")
        self.lines = queue.Queue(maxsize=2)
        self.process = None
        started = time.monotonic()
        startup = dict(phase="client-bootstrap", timeout_ms=startup_timeout * 1000,
                       startup_ms=0, pid=None, exit_code=None, ready=False)
        self.evidence["client_startup"] = startup
        try:
            self.process = subprocess.Popen(
                ["powershell.exe", "-NoLogo", "-NoProfile", "-NonInteractive", "-Mta",
                 "-File", str(Path(__file__).with_name(self.script)),
                 "-MaxCommands", str(command_limit)],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.errors)
            startup["pid"] = self.process.pid
            self.reader = threading.Thread(target=self._read, daemon=True)
            self.reader.start()
            # The bootstrap includes starting PowerShell and loading/compiling
            # the managed probe. Later UIA requests retain their 12-second
            # deadline; a longer bootstrap never retries a user action.
            remaining = max(0, started + startup_timeout - time.monotonic())
            ready = self.receive(timeout=remaining, phase="client bootstrap")
            startup["startup_ms"] = int((time.monotonic() - started) * 1000)
            startup["exit_code"] = self.process.poll()
            require(startup["startup_ms"] <= startup["timeout_ms"], "UIA bootstrap exceeded its deadline")
            require(ready == self.ready_message,
                    "real MTA UIA client did not initialize")
            self.evidence["client"] = ready
            startup["ready"] = True
        except BaseException as error:
            startup["startup_ms"] = int((time.monotonic() - started) * 1000)
            startup["exit_code"] = self.process.poll() if self.process is not None else None
            startup["error"] = f"{type(error).__name__}: {error}"
            self.cleanup()
            data = self.errors.name
            raw = Path(data).read_bytes()
            startup["stderr"] = dict(file=Path(data).name, bytes=len(raw), sha256=sha256(raw).hexdigest())
            raise

    def _read(self):
        try:
            while True:
                raw = self.process.stdout.readline(1024 * 1024 + 1)
                self.lines.put(raw, timeout=12)
                if not raw or len(raw) > 1024 * 1024:
                    return
        except Exception as error:
            self.lines.put(error, timeout=12)

    def receive(self, timeout=12, phase="cross-process call"):
        try:
            raw = self.lines.get(timeout=timeout)
        except queue.Empty as error:
            raise ValueError(f"UIA {phase} timed out") from error
        require(isinstance(raw, bytes) and 0 < len(raw) <= 1024 * 1024
                and raw.endswith(b"\n"), "UIA client closed or exceeded line bound")
        self.log.write(raw)
        self.log.flush()
        self.raw = raw
        return parse_json(raw)

    def call(self, label, op, allow_error=False, **args):
        commands = self.evidence["commands"]
        require(len(commands) < self.command_limit, "UIA command limit")
        request = dict(op=op, **args)
        if op in ("focus", "invoke", "toggle", "select", "add-selection", "com-add-selection",
                  "remove-selection", "set-value", "range"):
            request.setdefault("text", "")
            request.setdefault("number", 0)
        data = (json.dumps(request, ensure_ascii=False) + "\n").encode("utf-8")
        require(len(data) <= 4096, "UIA request limit")
        self.process.stdin.write(data)
        self.process.stdin.flush()
        response = self.receive()
        commands.append(dict(ordinal=len(commands) + 1, label=label, request=request,
                             response_bytes=len(self.raw),
                             response_sha256=sha256(self.raw).hexdigest()))
        if not allow_error:
            require(response.get("ok") is True, f"UIA {label}: {response}")
        return response

    def finish(self):
        self.call("client_quit", "quit")
        self.process.stdin.close()
        code = self.process.wait(timeout=10)
        require(code == 0, "UIA client exit failed")
        self.evidence["client_exit"] = code
        self.cleanup()

    def cleanup(self):
        if self.process is not None and self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=10)
        self.log.close()
        self.errors.close()
        data = self.path.read_bytes()
        self.evidence["transcript"] = dict(file=self.path.name, bytes=len(data),
                                           sha256=sha256(data).hexdigest())


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.ui, self.process, self.hwnd = Win32(), None, None
        self.client = None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            narrator_manual=False, shipped_managed_client=False,
            passed=False, clean_exits=0, processes=[], source_files=[],
            commands=[], observations=[], captures=[], protected_files=[])
        main = parse_json((self.output / "window-check.json").read_bytes())
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(main[key] == self.evidence[key], f"main proof {key} differs")
        for name in SOURCE_FILES:
            data = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
            require(data == pinned, f"uncommitted UIA proof source: {name}")
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def key(self, *args):
        raise AssertionError("This proof must use UIA patterns")

    def click(self, *args):
        raise AssertionError("This proof must use UIA patterns")

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def observe(self, step, check, expected=None, playback=False, seconds=8):
        latest = None
        def matches():
            nonlocal latest
            response = self.call(step, "snapshot", allow_error=True)
            if response.get("ok") is not True:
                return False
            latest = response["result"]
            nodes = tree(latest, self.process.pid)
            return check(nodes) and all(self.metric(k) == v for k, v in (expected or {}).items())
        self.wait(matches, step, seconds=seconds)
        values = {str(k): self.metric(k) for k in METRICS}
        require(values["0"] >= 0 and values["43"] == 0 and (playback or values["0"] == 0),
                "UIA unexpectedly started playback")
        self.evidence["observations"].append(dict(step=step,
            command=len(self.evidence["commands"]), values=values))
        return {n["automation_id"]: n for n in latest["nodes"]}

    def bind(self):
        self.resize(960, 600)
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(self.process.pid)
        self.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call("watch", "watch")

    def negative(self, label, op, error, **args):
        result = self.call(label, op, allow_error=True, **args)
        require(result.get("ok") is False and result.get("error") in error,
                f"wrong UIA refusal at {label}: {result}")

    def events(self, label):
        def complete():
            value = self.call(label, "events")["result"]
            require(value.get("overflow") is False, "UIA event flood")
            return {r["kind"] for r in value["records"]} >= {"focus", "structure", "property"}
        self.wait(complete, label, seconds=5)

    def protect(self, path, name, original):
        require(path.read_bytes() == original, f"UIA changed protected bytes: {name}")
        (self.output / name).write_bytes(original)
        digest = sha256(original).hexdigest()
        self.evidence["protected_files"].append(dict(file=name, bytes=len(original),
            sha256=digest, before_sha256=digest, after_sha256=digest))

    def run(self, work):
        index = None
        score = None
        for name, data in fixture_files().items():
            if name.startswith(PROFILE + "/Music/"):
                path = work / "Music" / name.removeprefix(PROFILE + "/Music/")
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
                if path.name == "music.pnlib":
                    index = (path, data)
                else:
                    score = (path, data)
        require(index and score, "synthetic one-song library missing")
        midi_bytes = self.midi.read_bytes()
        self.midi = work / "owned-input.mid"
        self.midi.write_bytes(midi_bytes)
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.client = Client(self.output, self.evidence)
        stale = ("System.Windows.Automation.ElementNotAvailableException",)
        self.launch(work, profile, song=False)
        self.bind()
        self.call("retain_first_root", "keep", id="pianino.studio", key="first-root")
        self.call("retain_home", "keep", id="home.music", key="home-control")
        self.call("focus_home", "focus", id="home.music")
        home = self.observe("home_focus", lambda n: "home.music" in n and n["home.music"]["focused"])
        x, y, width, height = home["home.music"]["bounds"]
        point = self.call("home_hit_test", "point", x=x + width / 2, y=y + height / 2)
        require(point["result"]["automation_id"] == "home.music", "UIA hit test differs")
        self.capture(frames[0])
        self.call("open_library", "invoke", id="home.music")
        self.observe("library_open", lambda n: "library.song.1" in n, {190:1, 192:1})
        self.negative("stale_home", "retained", stale, key="home-control")
        self.call("search_empty", "set-value", id="library.search", text="неттакойкомпозиции")
        self.observe("library_empty_search", lambda n: n.get("library.search", {}).get("value") == "неттакойкомпозиции"
                     and not any(k.startswith("library.song.") for k in n), {192:0})
        self.call("search_clear", "set-value", id="library.search", text="")
        self.observe("library_search_restored", lambda n: "library.song.1" in n, {192:1})
        self.call("select_song", "select", id="library.song.1")
        self.observe("library_selection", lambda n: n["library.song.1"].get("selected") is True
                     and n["library.list"].get("selection") == ["library.song.1"])
        self.capture(frames[1])
        self.call("retain_song", "keep", id="library.song.1", key="library-song")
        self.call("open_song", "invoke", id="library.song.1")
        self.observe("library_document_loaded", lambda n: "studio.play" in n and "library.list" not in n,
                     {190:0})
        require(self.metric(70) > 0, "UIA song invoke did not load notes")
        self.negative("stale_song", "retained", stale, key="library-song")
        self.events("first_events")
        self.close()
        self.negative("closed_first_root", "retained", stale, key="first-root")
        self.call("first_unwatch", "unwatch")

        self.launch(work, profile)
        self.bind()
        self.call("retain_second_root", "keep", id="pianino.studio", key="second-root")
        self.call("focus_volume", "focus", id="studio.volume")
        self.observe("studio_ready", lambda n: "studio.volume" in n and n["studio.volume"]["focused"])
        self.call("set_volume", "range", id="studio.volume", number=55)
        self.observe("volume_changed", lambda n: n["studio.volume"]["range"][0] == 55, {717:55})
        self.negative("volume_out_of_range", "range",
            ("System.ArgumentException", "System.ArgumentOutOfRangeException"), id="studio.volume", number=101)
        self.negative("disabled_pause", "invoke",
            ("System.Windows.Automation.ElementNotEnabledException",), id="studio.pause")
        self.observe("invalid_actions_unchanged", lambda n: n["studio.volume"]["range"][0] == 55
                     and n["studio.pause"]["enabled"] is False, {717:55})
        self.call("open_source", "invoke", id="studio.source")
        notes = self.observe("source_open", lambda n: "source.notes" in n)
        first_note = next(k for k in notes if k.startswith("source.note."))
        self.call("select_note", "select", id=first_note)
        self.call("retain_source_note", "keep", id=first_note, key="source-note")
        selected = self.observe("source_selected", lambda n: n["source.notes"].get("selection") == [first_note])
        self.call("source_to_bottom", "scroll-percent", id="source.notes", horizontal=-1, vertical=100)
        self.observe("source_scroll_bottom", lambda n: n["source.notes"]["scroll"]["vertical_percent"] == 100
                     and n[first_note]["offscreen"] and n[first_note]["selected"])
        self.capture("accessibility-source-scroll-bottom.png")
        held = self.call("source_retained_offscreen", "retained", key="source-note")["result"]
        require(held["offscreen"] and held["runtime_id"] == selected[first_note]["runtime_id"],
                "scroll invalidated the selected source note")
        self.call("source_reveal", "retained-scroll-item", key="source-note")
        self.observe("source_scroll_restored", lambda n: not n[first_note]["offscreen"]
                     and n["source.notes"]["scroll"]["vertical_percent"] == 0)
        self.capture("accessibility-source-scroll-restored.png")
        self.call("source_one_row", "scroll", id="source.notes", horizontal=2, vertical=4)
        self.observe("source_scroll_small", lambda n: 0 < n["source.notes"]["scroll"]["vertical_percent"] < 100
                     and n["source.notes"]["selection"] == [first_note])
        self.call("source_to_top", "scroll-percent", id="source.notes", horizontal=-1, vertical=0)
        self.observe("source_scroll_top", lambda n: not n[first_note]["offscreen"]
                     and n["source.notes"]["scroll"]["vertical_percent"] == 0)
        self.call("edit_note", "invoke", id="source.action.edit")
        draft = self.observe("source_draft", lambda n: "source.field.velocity" in n)
        old = draft["source.field.velocity"]["range"][0]
        value = 64 if old != 64 else 65
        self.call("set_velocity", "range", id="source.field.velocity", number=value)
        self.observe("source_velocity_changed", lambda n: n["source.field.velocity"]["range"][0] == value)
        self.capture("accessibility-source-draft.png")
        self.call("cancel_note", "invoke", id="source.action.back")
        self.observe("source_cancelled", lambda n: "source.notes" in n and "source.field.velocity" not in n)
        self.call("reopen_note", "invoke", id="source.action.edit")
        self.observe("source_original_restored", lambda n: n.get("source.field.velocity", {}).get("range", [None])[0] == old)
        self.call("cancel_reopened_note", "invoke", id="source.action.back")
        self.observe("source_second_cancel", lambda n: "source.notes" in n)
        self.call("close_source", "invoke", id="source.action.back")
        self.observe("studio_after_source", lambda n: "studio.controls" in n and "source.notes" not in n)
        self.negative("stale_source_scroll_item", "retained-scroll-item", stale, key="source-note")
        self.call("open_controls", "invoke", id="studio.controls")
        self.observe("controls_open", lambda n: "studio.hud-settings" in n)
        self.call("open_hud", "invoke", id="studio.hud-settings")
        self.observe("hud_open", lambda n: "hud.right" in n, {710:1, 712:50, 716:0})
        self.call("retain_hud", "keep", id="hud.right", key="hud-control")
        self.call("move_hud", "invoke", id="hud.right")
        self.call("toggle_motion", "toggle", id="hud.motion")
        self.observe("hud_draft", lambda n: n.get("hud.motion", {}).get("toggle") == 0,
                     {710:1, 712:55, 716:1})
        self.capture("accessibility-hud-draft.png")
        self.call("cancel_hud", "invoke", id="hud.cancel")
        self.observe("hud_cancelled", lambda n: "hud.right" not in n, {710:0, 712:50, 716:0, 717:55})
        self.negative("stale_hud", "retained", stale, key="hud-control")
        # The existing --ci clocked output never opens a physical audio device.
        # No click, resize or capture may refresh the provider after Play. The
        # read-only frame metric is excluded from semantic publication, so the
        # final timer itself must publish Finished even when it then stops.
        duration = self.metric(316)
        require(0 < duration <= 4_800_000, "unbounded clocked transport fixture")
        self.call("play_clocked_transport", "invoke", id="studio.play")
        self.observe("transport_playing", lambda n: n.get("studio.pause", {}).get("enabled") is True
                     and n.get("screen.status", {}).get("name") == "Воспроизведение",
                     playback=True, seconds=20)
        self.wait(lambda: self.metric(0) >= duration, "natural clocked transport completion", seconds=45)
        self.observe("transport_finished", lambda n: n.get("studio.play", {}).get("name") == "Повторить"
                     and n.get("studio.pause", {}).get("enabled") is False
                     and n.get("screen.status", {}).get("name") == "Завершено", playback=True)
        self.evidence["clocked_transport"] = dict(duration_frames=duration, completed_frames=self.metric(0))
        self.events("second_events")
        self.close()
        self.negative("closed_second_root", "retained", stale, key="second-root")
        self.call("second_unwatch", "unwatch")

        long_work = work / "scroll-library"
        long_work.mkdir()
        scroll_files = evidence_files()
        for _, relative, data in scroll_files:
            path = long_work / "Music" / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        long_profile = long_work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.launch(long_work, long_profile, song=False)
        self.bind()
        self.call("retain_third_root", "keep", id="pianino.studio", key="third-root")
        self.call("focus_scroll_home", "focus", id="home.music")
        self.call("open_scroll_library", "invoke", id="home.music")
        self.observe("scroll_library_open", lambda n: "library.song.1" in n
                     and n["library.list"]["scroll"]["vertical_scrollable"], {190:1, 192:COUNT})
        self.call("select_scroll_song", "select", id="library.song.1")
        self.call("retain_scroll_song", "keep", id="library.song.1", key="scroll-song")
        self.observe("scroll_library_selected", lambda n: n["library.list"]["selection"] == ["library.song.1"]
                     and n["library.list"]["scroll"]["vertical_percent"] == 0)
        self.capture("accessibility-scroll-library-top.png")
        self.call("library_one_page", "scroll", id="library.list", horizontal=2, vertical=3)
        self.observe("scroll_library_page", lambda n: 0 < n["library.list"]["scroll"]["vertical_percent"] < 100)
        self.call("library_to_bottom", "scroll-percent", id="library.list", horizontal=-1, vertical=100)
        self.observe("scroll_library_bottom", lambda n: n["library.list"]["scroll"]["vertical_percent"] == 100
                     and n["library.song.1"]["offscreen"] and f"library.song.{COUNT}" in n)
        self.capture("accessibility-scroll-library-bottom.png")
        self.call("library_retained_offscreen", "retained", key="scroll-song")
        self.negative("scroll_percent_out_of_range", "scroll-percent",
            ("System.ArgumentException", "System.ArgumentOutOfRangeException"),
            id="library.list", horizontal=-1, vertical=101)
        self.negative("scroll_horizontal_unsupported", "scroll-percent", ("System.InvalidOperationException",),
            id="library.list", horizontal=0, vertical=0)
        self.observe("scroll_library_refusals_unchanged", lambda n: n["library.list"]["scroll"]["vertical_percent"] == 100
                     and n["library.list"]["selection"] == ["library.song.1"])
        self.call("library_reveal", "scroll-item", id="library.song.1")
        self.observe("scroll_library_restored", lambda n: not n["library.song.1"]["offscreen"]
                     and n["library.list"]["scroll"]["vertical_percent"] == 0)
        self.call("scroll_library_filter", "set-value", id="library.search", text=FILTER_QUERY)
        self.observe("scroll_library_filtered", lambda n: "library.song.48" in n and "library.song.1" not in n
                     and not n["library.list"]["scroll"]["vertical_scrollable"], {192:1})
        self.call("scroll_library_clear", "set-value", id="library.search", text="")
        self.observe("scroll_library_clear", lambda n: n["library.search"]["value"] == ""
                     and n["library.list"]["scroll"]["vertical_scrollable"], {192:COUNT})
        self.events("third_events")
        self.close()
        self.negative("closed_third_root", "retained", stale, key="third-root")
        self.negative("closed_library_scroll_item", "retained-scroll-item", stale, key="scroll-song")
        self.client.finish()
        self.protect(index[0], "accessibility-library-index.pnlib", index[1])
        self.protect(score[0], "accessibility-score.autoplay", score[1])
        self.protect(self.midi, "accessibility-input.mid", midi_bytes)
        for name, relative, data in scroll_files:
            self.protect(long_work / "Music" / relative, name, data)
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    work = tempfile.TemporaryDirectory(prefix="pianino-accessibility-")
    try:
        proof.run(Path(work.name))
    except BaseException as error:
        proof.evidence["failure"] = f"{type(error).__name__}: {error}"
        proof.evidence["failure_state"] = proof.failure_state()
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            proof.process.kill()
            proof.process.wait(timeout=10)
        if proof.client is not None:
            proof.client.cleanup()
        proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
        (proof.output / "accessibility-check.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        work.cleanup()
    verify(proof.output, proof.exe, args.commit)


if __name__ == "__main__":
    main()
