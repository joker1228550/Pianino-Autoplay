#!/usr/bin/env python3
"""Owned native P05 saved-take selection on an original local exercise.

The two takes come from the existing, explicitly marked --ci MIDI input.
Every file selection uses the real system dialog and its verified Studio
owner. No physical device, game input, downloaded song or audible claim.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import traceback

from accessibility_receipt import require
from accessibility_window import Client
from attempt_review_receipt import fixture_bytes
from studio_owner_workflow_window import Proof as OwnerProof

ROOT = Path(__file__).resolve().parents[3]
SOURCES = (
    "rust/crates/neon/src/lib.rs",
    "rust/crates/neon/src/rehearsal_monitor.rs",
    "rust/crates/neon/src/rehearsal_monitor/tests.rs",
    "rust/crates/neon/src/rehearsal_take.rs",
    "rust/crates/neon/src/rehearsal_take/tests.rs",
    "rust/crates/neon/src/win/rehearsal.rs",
    "rust/crates/neon/src/win.rs",
    "rust/crates/neon/src/midi_in.rs",
    "rust/crates/neon/src/runtime.rs",
    "rust/crates/neon/src/canvas/rehearsal.rs",
    "rust/crates/neon/src/win/accessibility/rehearsal.rs",
    "rust/crates/neon/src/accessibility.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs",
    "rust/crates/neon/src/win/accessibility/actions.rs",
    "rust/crates/neon/src/win/shortcuts.rs",
    "rust/crates/neon/src/win/notice_bridge.rs",
    "rust/crates/neon/src/win/notifications.rs",
    "rust/crates/neon/src/win/notifications/native.rs",
    "rust/crates/neon/src/canvas/notifications.rs",
    "rust/crates/neon/src/win/updates.rs",
    "rust/crates/neon/src/shortcut_bindings.rs",
    "rust/crates/neon/src/win/document.rs",
    "rust/crates/midi/src/take.rs",
    "rust/crates/midi/src/take/smf.rs",
    "rust/baseline/tools/rehearsal_take_window.py",
    "rust/baseline/tools/test_rehearsal_count_in.py",
    "rust/baseline/tools/attempt_review_receipt.py",
    "rust/baseline/tools/library_dialog.ps1",
)


def fingerprint(data):
    return int.from_bytes(sha256(data).digest()[:8], "little", signed=True)


def recording_identity(data, source):
    """Read the saved file's source binding independently of the live metric."""
    head = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk"
    prefix = b"\0\xff\x51\x03\x07\xa1\x20\0\xff\x7f\x5a\x7dPNTK01"
    start = len(head) + 4
    at = start + len(prefix)
    require(data.startswith(head) and len(data) >= at + 83
            and int.from_bytes(data[len(head):start], "big") == len(data) - start
            and data[start:at] == prefix, "saved take framing differs")
    digest = data[at:at + 32]
    payload = data[at + 32:]
    require(digest == sha256(payload).digest() and payload[:32] == sha256(source).digest(),
            "saved take is not bound to the actual opened source bytes")
    require(payload[42] in (0, 1), "saved take outcome is invalid")
    return dict(source_sha256=payload[:32].hex(), payload_sha256=digest.hex(),
                port=int.from_bytes(payload[32:40], "big"),
                channel_mask=int.from_bytes(payload[40:42], "big"),
                interrupted=bool(payload[42]), input_events=int.from_bytes(payload[43:47], "big"))


class Proof(OwnerProof):
    def rehearsal_metric(self, key):
        # Dedicated read-only channel: 0x8153 keys 80..99 belong to Sound.
        return self.ui.message(self.hwnd, 0x81b0, key)

    def source_snapshot(self):
        return tuple(self.metric(key) for key in (0, 316, 740, 741, 747, 981, 43))

    def take_snapshot(self):
        return {str(key): self.rehearsal_metric(key) for key in
                (60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 78,
                 83, 84, 85)}

    def monitor_state(self, step, verified, pedal, held, sounding):
        actual = {name: self.rehearsal_metric(key) for name, key in
                  (("verified", 63), ("pedal", 83), ("held", 84), ("sounding", 85),
                   ("recorded_attacks", 64), ("recorded_events", 73))}
        expected = dict(verified=verified, pedal=pedal, held=held, sounding=sounding,
                        recorded_attacks=0, recorded_events=0)
        self.evidence["observations"].append(dict(step=step, monitor=actual, expected=expected))
        require(actual == expected, "live monitor state or recording boundary differs: " + step)

    def retained_source(self, step):
        require(self.source_snapshot() == self.original,
                "saved-take selection replaced or started the source Player: " + step)
        require(self.midi.read_bytes() == self.source,
                "rehearsal changed the original MIDI: " + step)

    def assign_data_shortcut(self):
        # This optional global action is configured through the ordinary
        # editor, only inside this proof's isolated profile. F24 has no
        # default assignment and avoids changing the transport keys.
        self.invoke("studio.controls", "open ordinary shortcut editor")
        self.until("ordinary shortcut groups", lambda rows: "controls.group.0" in rows)
        require(self.metric(122, 72) == 0 and self.metric(122, 2) == 0x73,
                "isolated profile does not have the original Data/Stop bindings")
        # The initial sidebar is paged. Ordinary Left from its first group
        # reveals the last Data group; never invoke an offscreen provider.
        require(self.metric(134) == 0, "shortcut editor did not open its first group")
        self.key(0x25)
        self.until("Data binding exposed", lambda rows:
                   "controls.bind.72" in rows and self.metric(134) == 13)
        self.invoke("controls.bind.72", "assign optional Data shortcut")
        self.wait(lambda: self.metric(124) == 72, "ordinary Data key capture")
        self.key(0x87)
        self.wait(lambda: self.metric(124) == -1 and self.metric(126, 72) == 0x87,
                  "F24 assigned to Data")
        self.invoke("controls.save", "save isolated Data shortcut")
        self.wait(lambda: self.metric(120) == 0 and self.metric(122, 72) == 0x87,
                  "Data shortcut explicitly saved")
        require(self.metric(122, 2) == 0x73, "assigning Data changed emergency Stop")
        self.evidence["data_shortcut"] = dict(key=0x87, action=72,
            assigned_via="UIA shortcut editor and paired WM_KEYDOWN/WM_KEYUP",
            isolated_profile=True, stop_key=0x73)

    def data_gate(self, step, allowed):
        before = self.take_snapshot()
        # A count-in may decrement while ordinary native reads run. Every
        # other recorded/monitor/ownership field must remain unchanged.
        before.pop("75")
        self.key(0x87)
        self.wait(lambda: self.ui.message(self.hwnd, 0x8166, 0) == int(allowed), step)
        after = self.take_snapshot()
        after.pop("75")
        require(after == before, "Data shortcut changed the MIDI owner: " + step)
        self.retained_source(step)
        self.evidence["ownership_checks"].append(dict(step=step, data_open=allowed,
            before=before, after=after, source=list(self.original)))
        if allowed:
            self.key(27)
            self.wait(lambda: self.ui.message(self.hwnd, 0x8166, 0) == 0,
                      step + " return to MIDI owner")
            require(self.take_snapshot() == dict(before, **{"75": 0}),
                    "closing idle Data changed the MIDI state: " + step)
            self.retained_source(step + " returned")

    def begin_count_in(self, step):
        require(self.rehearsal_metric(60) == 2 and self.rehearsal_metric(63) == 1
                and self.rehearsal_metric(75) == 0,
                "count-in requires a verified idle monitor: " + step)
        started = time.monotonic()
        receipt = dict(step=step, reads=[], acknowledged=False)
        self.evidence["count_in_checks"].append(receipt)
        # Invoke reports that the ordinary action was queued. It does not
        # promise that the owner has dispatched its posted WAKE yet. Read
        # the destination without repeating the action or moving its clock.
        self.invoke("rehearsal.record", step)
        receipt["invoke_returned_ms"] = (time.monotonic() - started) * 1000

        def acknowledged():
            state, count = self.rehearsal_metric(60), self.rehearsal_metric(75)
            receipt["reads"].append(dict(step=state, count=count,
                elapsed_ms=(time.monotonic() - started) * 1000))
            require(state == 2 and 0 <= count <= 3,
                    "record left its monitor without an observed count-in: " + step)
            return count != 0

        self.wait(acknowledged, step + " actual count-in acknowledgement", 3)
        receipt["acknowledged"] = True
        # This observation is after the real origin was assigned. Waiting
        # another 3.25 s after Stop therefore passes even a delayed origin's
        # original deadline; the Invoke request time alone would not.
        return time.monotonic()

    def ownership_cancellation(self):
        self.data_gate("idle setup permits Data", True)
        self.invoke("rehearsal.verify", "monitor owns input before a control note")
        self.wait(lambda: self.rehearsal_metric(60) == 2, "unverified input monitor")
        self.data_gate("unverified monitor refuses Data", False)
        self.packet("monitor ownership control note", 0, 0x92, 55, 77)
        self.packet("monitor ownership pedal", 1, 0xb2, 64, 127)
        self.data_gate("verified monitor refuses Data", False)
        self.key(0x73)
        self.wait(lambda: self.rehearsal_metric(60) == 1, "emergency Stop cancels monitor")
        self.monitor_state("monitor Stop clears all input state", 0, -1, 0, 0)
        self.data_gate("stopped monitor permits Data", True)

        self.invoke("rehearsal.verify", "start input for count-in cancellation")
        self.wait(lambda: self.rehearsal_metric(60) == 2, "count-in cancellation monitor")
        self.packet("count-in ownership control note", 0, 0x92, 60, 83)
        started = self.begin_count_in("explicit cancellable count-in")
        self.data_gate("count-in refuses Data", False)
        self.updates_gate("count-in refuses the synchronous Updates dialog", False)
        self.key(0x73)
        self.wait(lambda: self.rehearsal_metric(60) == 1 and self.rehearsal_metric(75) == 0,
                  "emergency Stop cancels count-in")
        self.packet("cancelled count-in refuses late input", 0, 0x92, 64, 91, expected=0)
        self.wait(lambda: time.monotonic() - started >= 3.25,
                  "cancelled count-in passed its original recording deadline", 5)
        require(self.rehearsal_metric(60) == 1 and self.rehearsal_metric(75) == 0,
                "queued count-in timer armed a hidden recording after Stop")
        self.monitor_state("cancelled count-in cannot create a take", 0, -1, 0, 0)
        self.data_gate("cancelled count-in permits Data", True)
        self.capture("count-in-cancelled-without-a-take.png")

    def updates_gate(self, step, allowed):
        before = self.take_snapshot()
        before.pop("75")
        require(not self.ui.find(self.process, "Pianino.Neon.Updates")
                and self.ui.enabled(self.hwnd) and self.ui.get_foreground() == self.hwnd,
                "Updates navigation requires its enabled foreground Studio: " + step)
        # Use the existing bounded notification producer, then click its
        # ordinary nonactivating action. The fixture never opens the dialog.
        require(self.ui.message(self.hwnd, 0x8163, 3, 2 if allowed else 1) == 1,
                "owned Updates notification fixture refused")
        self.wait(lambda: self.ui.message(self.hwnd, 0x8162, 5) == 1,
                  step + " real nonactivating toast")
        toast = self.ui.message(self.hwnd, 0x8162, 4)
        rect = W.RECT()
        require(self.ui.find(self.process, "Pianino.Neon.Notifications.Toast") == [toast]
                and self.ui.get_client(toast, C.byref(rect))
                and (rect.right, rect.bottom, self.ui.get_dpi(toast)) == (368, 148, 96),
                "Updates toast ownership or actual client geometry differs")
        history = self.ui.message(self.hwnd, 0x8162, 0)
        point = 80 | (123 << 16)
        self.ui.message(toast, 0x201, 1, point)
        self.ui.message(toast, 0x202, 0, point)
        if allowed:
            self.wait(lambda: len(self.ui.find(self.process, "Pianino.Neon.Updates")) == 1,
                      step + " actual native Updates settings")
            dialog = self.ui.find(self.process, "Pianino.Neon.Updates")[0]
            require(not self.ui.enabled(self.hwnd), "Updates settings did not own its native parent")
            self.ui.message(dialog, 0x10)
            self.wait(lambda: not self.ui.find(self.process, "Pianino.Neon.Updates")
                      and self.ui.enabled(self.hwnd), step + " closed without checking or installing")
        else:
            # A fresh refusal history entry acknowledges execution of the
            # posted navigation intent, so absence alone cannot pass early.
            self.wait(lambda: self.ui.message(self.hwnd, 0x8162, 0) > history,
                      step + " actual refusal recorded")
            require(not self.ui.find(self.process, "Pianino.Neon.Updates")
                    and self.ui.enabled(self.hwnd)
                    and self.rehearsal_metric(60) == 2 and self.rehearsal_metric(75) != 0,
                    "Updates hid, interrupted or outlived the visible MIDI count-in")
        after = self.take_snapshot()
        after.pop("75")
        require(after == before, "Updates navigation changed the MIDI session: " + step)
        self.retained_source(step)
        self.evidence["ownership_checks"].append(dict(step=step, updates_open=allowed,
            native_toast_clicked=True, owner_enabled=bool(self.ui.enabled(self.hwnd)),
            check_or_install_invoked=False, before=before, after=after,
            source=list(self.original)))

    def failure_state(self):
        state = super().failure_state()
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state["rehearsal"] = self.take_snapshot()
                state["notice_fingerprint"] = self.rehearsal_metric(79)
            except Exception as error:
                state["rehearsal_readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def choose(self, step, path=None, via="keyboard"):
        # GetOpenFileName runs a nested modal loop: post the ordinary R key,
        # then address only its owned system dialog through the shared helper.
        if via == "uia":
            self.invoke("rehearsal.open", step + " Invoke picker")
        else:
            require(via == "keyboard", "unknown picker entry")
            require(self.ui.post(self.hwnd, 0x100, 0x52, 1), "cannot request saved-take picker")
        command = r"""
        $ErrorActionPreference = 'Stop'
        . $env:PN_HELPER
        $process = Get-Process -Id ([int]$env:PN_PID)
        $owner = [IntPtr]([long]$env:PN_OWNER)
        if ($env:PN_INPUT) {
            $result = Invoke-PianinoLibraryDialog -Process $process -Owner $owner -Take -Paths @($env:PN_INPUT)
        } else {
            $result = Invoke-PianinoLibraryDialog -Process $process -Owner $owner -Take -Cancel
        }
        $result | ConvertTo-Json -Compress
        """
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", command],
            env=dict(os.environ, PN_HELPER=str(ROOT / "rust/baseline/tools/library_dialog.ps1"),
                     PN_PID=str(self.process.pid), PN_OWNER=str(self.hwnd),
                     PN_INPUT=str(path) if path is not None else ""),
            capture_output=True, text=True, timeout=35)
        self.evidence["picker_calls"].append(dict(step=step, entry=via, path=str(path) if path else None,
            exit_code=result.returncode, stdout=result.stdout, stderr=result.stderr))
        require(result.returncode == 0, "owned saved-take picker failed: " + step)
        receipt = json.loads(result.stdout.strip())
        require(receipt.get("system_dialog") is True and receipt.get("owner_verified") is True
                and receipt.get("cancelled") is (path is None)
                and receipt.get("command") == (2 if path is None else 1)
                and receipt.get("file_count") == (0 if path is None else 1)
                and receipt.get("names_verified") is (path is not None),
                "saved-take picker receipt differs: " + step)
        if via == "keyboard":
            self.ui.message(self.hwnd, 0x101, 0x52, 0xc0000001)
        self.wait(lambda: not self.ui.find(self.process, "#32770"), step + " returned to owner")
        self.retained_source(step)

    def packet(self, label, ms, status, key=0, value=0, expected=1):
        word = status | (key << 8) | (value << 16)
        accepted = self.ui.message(self.hwnd, 0x8154, word, ms)
        self.evidence["input_packets"].append(dict(step=label, ms=ms,
            data=[status, key, value], accepted=accepted, expected=expected, synthetic_ci_input=True))
        require(accepted == expected, "owned CI input acceptance differs: " + label)

    def monitor_disconnect(self):
        self.invoke("rehearsal.verify", "verify the first same-named input")
        self.wait(lambda: self.rehearsal_metric(60) == 2, "first input monitor")
        self.packet("first input control note", 0, 0x92, 55, 77)
        self.packet("first input pedal down", 1, 0xb2, 64, 64)
        self.packet("first input release under pedal", 2, 0x92, 55, 0)
        self.monitor_state("first input before disconnect", 1, 1, 0, 1)
        self.packet("explicit monitor-only fixture disconnect", 3, 0)
        self.wait(lambda: self.rehearsal_metric(60) == 1, "disconnect returned to input setup")
        self.monitor_state("monitor disconnect cleared keys and pedal", 0, -1, 0, 0)
        self.retained_source("monitor-only disconnect")
        self.capture("monitor-disconnected-without-a-take.png")

    def record(self, label, interrupted):
        if self.rehearsal_metric(60) == 4:
            self.key(27)
        self.wait(lambda: self.rehearsal_metric(60) == 1, label + " input setup")
        self.invoke("rehearsal.verify", label + " verify input")
        self.wait(lambda: self.rehearsal_metric(60) == 2, label + " monitor")
        require(self.rehearsal_metric(61) == 1 and self.rehearsal_metric(62) == 3,
                "verification changed the explicitly selected second port or channel 3")
        self.monitor_state(label + " fresh monitor", 0, -1, 0, 0)
        self.packet(label + " refuse another channel note", 0, 0x91, 60, 80, expected=0)
        self.packet(label + " refuse another channel pedal", 0, 0xb1, 64, 127, expected=0)
        self.packet(label + " refuse unowned release", 0, 0x82, 60, 31, expected=0)
        self.monitor_state(label + " other channel did not authorize Record", 0, -1, 0, 0)
        self.packet(label + " pedal boundary 63", 0, 0xb2, 64, 63)
        self.monitor_state(label + " pedal released before note", 0, 0, 0, 0)
        self.packet(label + " pedal boundary 64", 1, 0xb2, 64, 64)
        self.monitor_state(label + " pedal cannot authorize Record", 0, 1, 0, 0)
        self.until(label + " pedal visible without enabling Record", lambda rows:
                   rows.get("rehearsal.record", {}).get("enabled") is False
                   and "Педаль нажата" in rows.get("rehearsal.summary", {}).get("name", ""))
        self.packet(label + " control note", 2, 0x92, 60, 80)
        self.wait(lambda: self.rehearsal_metric(63) == 1, label + " input verified")
        self.monitor_state(label + " real control note held", 1, 1, 1, 1)
        self.packet(label + " NoteOn zero releases control note", 3, 0x92, 60, 0)
        self.monitor_state(label + " control note only sustained", 1, 1, 0, 1)
        self.until(label + " port channel velocity and pedal exposed", lambda rows:
                   rows.get("rehearsal.record", {}).get("enabled") is True
                   and all(value in rows.get("rehearsal.summary", {}).get("name", "")
                           for value in ("MIDI-вход №2", "C4", "канал 3", "сила 80", "Педаль нажата")))
        self.capture(label + "-monitor-sustain.png")
        self.packet(label + " lift pedal at 63", 4, 0xb2, 64, 63)
        self.monitor_state(label + " pedal released sounding keys", 1, 0, 0, 0)
        self.packet(label + " leave control key held", 5, 0x92, 67, 83)
        self.packet(label + " leave control pedal held", 6, 0xb2, 64, 64)
        self.begin_count_in(label + " explicit record")
        self.monitor_state(label + " count-in cleared monitor state", 1, -1, 0, 0)
        self.packet(label + " count-in note excluded", 7, 0x92, 72, 87, expected=0)
        self.packet(label + " count-in pedal excluded", 8, 0xb2, 64, 127, expected=0)
        self.wait(lambda: self.rehearsal_metric(60) == 3, label + " actual count-in finished", 8)
        self.monitor_state(label + " recording starts with an empty take", 1, -1, 0, 0)
        require(self.rehearsal_metric(66) == 0, "the control pedal leaked into the recorded take")
        self.packet(label + " old control release excluded", 0, 0x82, 67, 31, expected=0)
        if interrupted:
            events = ((0, 0x92, 64, 91), (50, 0x92, 67, 73),
                      (100, 0xb2, 64, 127), (200, 0x82, 64, 19))
        else:
            events = ((0, 0x92, 60, 83), (100, 0xb2, 64, 127),
                      (4500, 0x82, 60, 31), (5000, 0xb2, 64, 0))
        for ms, status, key, value in events:
            self.packet(label, ms, status, key, value)
        self.data_gate(label + " recording refuses Data", False)
        if interrupted:
            self.packet(label + " explicit fixture disconnect", 5500, 0)
        else:
            self.key(0x73)
        self.wait(lambda: self.rehearsal_metric(60) == 4, label + " compare")
        require(self.rehearsal_metric(67) == int(interrupted), "interrupted outcome differs")
        require(self.rehearsal_metric(64) == (2 if interrupted else 1), "recorded attacks differ")
        self.data_gate(label + " idle unsaved review permits Data", True)
        # Unsaved material must not be discarded just by opening a file.
        before = self.take_snapshot()
        self.key(27)
        require(self.take_snapshot() == before
                and self.rehearsal_metric(79) == fingerprint("Ещё раз Esc — отказаться от дубля. «Сохранить» — записать в файл".encode()),
                "first Escape discarded a recorded take")
        self.key(0x52)
        require(not self.ui.find(self.process, "#32770") and self.take_snapshot() == before
                and self.rehearsal_metric(79) == fingerprint("Сначала сохраните дубль или отмените его".encode()),
                "unsaved take was replaced or its refusal was hidden")
        self.key(27)
        require(self.take_snapshot() == before
                and self.rehearsal_metric(79) == fingerprint("Ещё раз Esc — отказаться от дубля. «Сохранить» — записать в файл".encode()),
                "intervening file request did not cancel the earlier discard confirmation")
        self.invoke("rehearsal.save", label + " save separately")
        self.wait(lambda: self.rehearsal_metric(68) == 1, label + " explicit separate save")
        self.retained_source(label)
        self.capture(label + ".png")

    def selected(self, step, path, expected, interrupted):
        self.choose(step, path, via="uia")
        self.wait(lambda: self.rehearsal_metric(60) == 4 and self.rehearsal_metric(74) == 1, step + " restored")
        require(self.rehearsal_metric(78) == fingerprint(expected), "selected take content differs: " + step)
        require(self.rehearsal_metric(67) == int(interrupted) and self.rehearsal_metric(68) == 1
                and self.rehearsal_metric(69) == 0 and self.rehearsal_metric(76) == -1,
                "opening a saved take started or changed its outcome: " + step)
        require(path.read_bytes() == expected, "opening rewrote the selected take: " + step)
        self.evidence["observations"].append(dict(step=step, source=list(self.original),
            take=self.take_snapshot(), selected_file_sha256=sha256(expected).hexdigest(),
            playback_started=False))
        self.capture(step + ".png")

    def run(self):
        self.evidence.update(schema="pianino.rehearsal-take.native.v4",
            scope="P05 live MIDI ownership, count-in cancellation, selected channel, saved-take chooser, retained source and common-position paused A/B",
            picker_calls=[], input_packets=[], source_files=[], ownership_checks=[], count_in_checks=[], physical_midi=False,
            physical_sound=False, full_acceptance=False)
        for name in SOURCES:
            data = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{self.evidence['commit']}:{name}"], cwd=ROOT)
            require(data == pinned, "uncommitted saved-take source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))
        work = self.output / "work"
        work.mkdir()
        self.source = fixture_bytes()
        self.midi = work / "Original-nine-note-exercise.mid"
        self.midi.write_bytes(self.source)
        self.evidence["argument_midi_sha256"] = self.evidence["midi_sha256"]
        self.evidence["midi_sha256"] = sha256(self.source).hexdigest()
        self.evidence["fixture_sha256"] = sha256(self.source).hexdigest()
        notice_profile = work / "notification-settings.json"
        notice_profile.write_text(json.dumps(dict(NoticePopupMask3187=2,
            NoticeQuietDuringPlayback3187=False, NoticeSound3187=False,
            NoticeSeconds3187=15)) + "\n", encoding="utf-8")
        self.retain(notice_profile, "isolated-notification-settings.json")
        self.extra_environment = {"PIANINO_REHEARSAL_NATIVE": "1",
            "PIANINO_NOTICE_PROFILE": str(notice_profile),
            "PIANINO_UPDATES_PROFILE": str(work / "updates-settings.json")}
        self.launch(work, work / "desktop-settings.v1")
        require(self.ui.foreground(self.hwnd), "cannot foreground the owned rehearsal Studio")
        require(self.ui.message(self.hwnd, 0x8162, 8) == 2
                and self.ui.message(self.hwnd, 0x8162, 13) == 0,
                "isolated Updates popup policy was not loaded")
        # The shared managed client accepts only its two fixed budgets.
        # Keep this multi-stage route within the supported bounded transport.
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call("bind ordinary source", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.until("source ready", lambda rows: "studio.seek" in rows)
        self.assign_data_shortcut()
        self.call("nonzero retained source cue", "range", id="studio.seek", number=0.125)
        self.wait(lambda: self.metric(0) > 0, "source cue set")
        self.original = self.source_snapshot()
        require(self.original[2] == 0 and self.original[3] == 0 and self.original[5] == 0,
                "rehearsal fixture unexpectedly started or enabled Assist")
        self.invoke("studio.learning", "open Learning from the ordinary source")
        self.until("MIDI rehearsal entry available", lambda rows:
                   rows.get("learning.step.5", {}).get("enabled") is True)
        self.invoke("learning.step.5", "open MIDI rehearsal through the R2 entry")
        self.wait(lambda: self.rehearsal_metric(60) == 1, "ordinary MIDI input panel")
        controls = self.until("MIDI input controls exposed", lambda rows: "rehearsal.verify" in rows)
        self.check_visible("native MIDI input geometry", controls,
            ("rehearsal.back", "rehearsal.open", "rehearsal.refresh", "rehearsal.verify",
             "rehearsal.previous-port", "rehearsal.next-port",
             "rehearsal.previous-channel", "rehearsal.next-channel"))
        for name in ("rehearsal.dynamics", "rehearsal.pedal"):
            require(10015 in controls[name]["patterns"] and controls[name]["enabled"],
                    "rehearsal option does not expose Toggle: " + name)
        self.key(9)
        self.until("ordinary Tab selects Back", lambda rows: rows["rehearsal.back"]["focused"])
        self.key(9)
        self.until("ordinary Tab selects dynamics", lambda rows: rows["rehearsal.dynamics"]["focused"])
        self.key(13)
        self.wait(lambda: self.rehearsal_metric(71) == 0, "Enter toggles focused dynamics")
        self.call("restore dynamics through UIA", "toggle", id="rehearsal.dynamics")
        self.wait(lambda: self.rehearsal_metric(71) == 1, "dynamics restored")
        self.capture("input-controls-accessible.png")
        empty = self.take_snapshot()
        self.choose("cancel-from-input")
        require(self.take_snapshot() == empty, "Cancel changed the input setup")
        for channel in range(1, 4):
            self.invoke("rehearsal.next-channel", f"select MIDI channel {channel}")
            self.wait(lambda: self.rehearsal_metric(62) == channel, f"selected channel {channel}")
        self.ownership_cancellation()
        self.monitor_disconnect()
        self.invoke("rehearsal.next-port", "explicitly select the second same-named input")
        self.wait(lambda: self.rehearsal_metric(61) == 1, "second same-named input selected")
        self.monitor_state("different input still requires its own control note", 0, -1, 0, 0)
        self.call("retain input command before recording", "keep", id="rehearsal.verify", key="input-verify")

        first = self.midi.with_suffix(".take.mid")
        later = self.midi.with_suffix(".take-2.mid")
        self.record("first-saved-take", False)
        stale = self.call("retained input cannot reopen after recording", "retained-invoke",
                          key="input-verify", allow_error=True)
        require(stale.get("ok") is False
                and stale.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "retained input provider controlled a later take")
        original_first = first.read_bytes()
        require(self.rehearsal_metric(78) == fingerprint(original_first), "first saved content differs")
        self.record("later-interrupted-take", True)
        original_later = later.read_bytes()
        require(self.rehearsal_metric(78) == fingerprint(original_later), "later saved content differs")
        require(original_first != original_later, "two recorded fixture takes unexpectedly match")
        first_identity = recording_identity(original_first, self.source)
        later_identity = recording_identity(original_later, self.source)
        require(first_identity["interrupted"] is False and later_identity["interrupted"] is True
                and first_identity["input_events"] == later_identity["input_events"] == 4
                and first_identity["port"] == later_identity["port"] == 1
                and first_identity["channel_mask"] == later_identity["channel_mask"] == 4,
                "saved take outcome, selected input/channel or actual input count differs")
        self.evidence["recorded_source_bindings"] = [first_identity, later_identity]
        self.retain(first, "first-recorded-take.mid")
        self.retain(later, "later-recorded-take.mid")

        moved_folder = work / "Moved recordings"
        moved_folder.mkdir()
        moved = moved_folder / "Earlier rehearsal.midi"
        shutil.move(str(first), moved)
        require(not first.exists() and later.exists(), "fixture did not create the numbered gap")
        self.key(27)
        self.wait(lambda: self.rehearsal_metric(60) == 1, "input after recorded take")
        self.selected("open-after-first-number-gap", later, original_later, True)
        self.selected("choose-older-moved-take", moved, original_first, False)

        retained = self.take_snapshot()
        notice = self.rehearsal_metric(79)
        self.choose("cancel-with-retained-take")
        require(self.take_snapshot() == retained and self.rehearsal_metric(79) == notice,
                "Cancel replaced the selected take or its status")
        corrupt = moved_folder / "Damaged take.mid"
        corrupt.write_bytes(original_later[:-1])
        damaged = corrupt.read_bytes()
        self.choose("refuse-corrupt-selected-file", corrupt)
        require(self.take_snapshot() == retained
                and self.rehearsal_metric(79) == fingerprint("Повреждён или изменён MIDI-дубль".encode())
                and corrupt.read_bytes() == damaged,
                "corrupt selection replaced a take, changed a file or hid its failure")
        self.capture("damaged-selection-retained.png")

        foreign = moved_folder / "Different source.mid"
        foreign_bytes = bytearray(original_later)
        prefix = b"\0\xff\x51\x03\x07\xa1\x20\0\xff\x7f\x5a\x7dPNTK01"
        digest_at = foreign_bytes.index(prefix) + len(prefix)
        payload_at = digest_at + 32
        foreign_bytes[payload_at:payload_at + 32] = sha256(fixture_bytes(changed=True)).digest()
        foreign_bytes[digest_at:payload_at] = sha256(foreign_bytes[payload_at:]).digest()
        foreign.write_bytes(foreign_bytes)
        self.choose("refuse-take-from-another-source", foreign, via="uia")
        require(self.take_snapshot() == retained
                and self.rehearsal_metric(79) == fingerprint("Этот дубль записан для другой композиции".encode())
                and foreign.read_bytes() == foreign_bytes,
                "foreign-source selection replaced a take or hid its refusal")

        # The file chooser must not silently stop a comparison on Cancel.
        # Retain the ordinary focus-loss rule; request Stop before choosing.
        self.invoke("rehearsal.take", "explicit take audition through UIA")
        self.wait(lambda: self.rehearsal_metric(69) == 2 and self.rehearsal_metric(76) == 2, "explicit take audition")
        self.data_gate("playing comparison refuses Data", False)
        self.wait(lambda: self.rehearsal_metric(80) >= 22050, "actual nonzero comparison position")
        require(self.sound(80) == 0,
                "the rehearsal position probe aliased the Sound panel or opened it")
        self.evidence["metric_channels"] = dict(rehearsal_message=0x81b0,
            rehearsal_frame=self.rehearsal_metric(80), sound_message=0x8153, sound_open=self.sound(80))
        self.invoke("rehearsal.pause", "pause comparison through UIA")
        self.wait(lambda: self.rehearsal_metric(76) == 3, "comparison paused explicitly")
        cursor, common_duration = self.rehearsal_metric(80), self.rehearsal_metric(81)
        require(cursor > 0 and common_duration > cursor and self.rehearsal_metric(82) == 1,
                "paused comparison has no actual retained cursor")
        self.data_gate("paused comparison refuses Data", False)
        for index, (name, mode) in enumerate((("original", 1), ("take", 2), ("original", 1))):
            self.invoke("rehearsal." + name, f"paused A/B switch {index}")
            self.wait(lambda: self.rehearsal_metric(69) == mode and self.rehearsal_metric(76) == 3,
                      f"paused A/B acknowledgement {index}")
            require(self.rehearsal_metric(80) == cursor and self.rehearsal_metric(81) == common_duration
                    and self.rehearsal_metric(82) == 1 and self.rehearsal_metric(78) == fingerprint(original_first),
                    "A/B restarted, unpaused, changed its timeline or changed the take")
            self.evidence["observations"].append(dict(step=f"paused-ab-{index}",
                mode=mode, frame=self.rehearsal_metric(80), duration=self.rehearsal_metric(81), phase=self.rehearsal_metric(76),
                pause_requested=bool(self.rehearsal_metric(82))))
            self.retained_source(f"paused A/B {index}")
        self.capture("paused-ab-position-retained.png")
        for name, metric in (("pedal", 72), ("dynamics", 71),
                             ("pedal", 72), ("dynamics", 71)):
            previous = self.rehearsal_metric(metric)
            self.call("paused comparison option " + name, "toggle", id="rehearsal." + name)
            self.wait(lambda: self.rehearsal_metric(69) == 1 and self.rehearsal_metric(76) == 3,
                      "paused comparison option retained its source")
            require(self.rehearsal_metric(metric) == 1 - previous and self.rehearsal_metric(80) == cursor
                    and self.rehearsal_metric(81) == common_duration and self.rehearsal_metric(82) == 1
                    and self.rehearsal_metric(78) == fingerprint(original_first),
                    "audition option restarted, unpaused or changed the recorded take")
            self.retained_source("paused comparison option " + name)
        self.capture("paused-options-position-retained.png")
        paused = self.take_snapshot()
        self.key(0x52)
        require(not self.ui.find(self.process, "#32770") and self.take_snapshot() == paused
                and self.rehearsal_metric(79) == fingerprint("Остановите прослушивание перед выбором дубля".encode()),
                "picker stopped or replaced the paused comparison")
        self.capture("paused-comparison-picker-refused.png")
        self.invoke("rehearsal.pause", "explicit A/B resume")
        self.wait(lambda: self.rehearsal_metric(76) == 2 and self.rehearsal_metric(80) > cursor,
                  "comparison resumes only after explicit command")
        before_switch = self.rehearsal_metric(80)
        self.invoke("rehearsal.take", "playing A/B switch")
        self.wait(lambda: self.rehearsal_metric(69) == 2 and self.rehearsal_metric(76) == 2,
                  "playing A/B acknowledgement")
        require(self.rehearsal_metric(80) >= before_switch and self.rehearsal_metric(81) == common_duration
                and self.rehearsal_metric(82) == 0,
                "playing A/B rewound or unexpectedly paused")
        for name, metric in (("dynamics", 71), ("pedal", 72)):
            previous, before_option = self.rehearsal_metric(metric), self.rehearsal_metric(80)
            self.call("playing comparison option " + name, "toggle", id="rehearsal." + name)
            self.wait(lambda: self.rehearsal_metric(69) == 2 and self.rehearsal_metric(76) == 2,
                      "playing comparison option retained the take")
            require(self.rehearsal_metric(metric) == 1 - previous and self.rehearsal_metric(80) >= before_option
                    and self.rehearsal_metric(81) == common_duration and self.rehearsal_metric(82) == 0
                    and self.rehearsal_metric(78) == fingerprint(original_first),
                    "playing audition option reset the cursor, changed the take or paused")
            self.retained_source("playing comparison option " + name)
        self.invoke("rehearsal.stop", "explicit comparison Stop")
        self.wait(lambda: self.rehearsal_metric(69) == 0 and self.rehearsal_metric(76) == -1, "comparison stopped explicitly")
        require(self.rehearsal_metric(80) == self.rehearsal_metric(81) == self.rehearsal_metric(82) == 0,
                "Stop kept a live comparison cursor")
        self.data_gate("stopped saved comparison permits Data", True)
        self.updates_gate("idle saved comparison permits Updates settings", True)
        self.retained_source("after explicit comparison")
        self.selected("select-later-take-again", later, original_later, True)
        require(moved.read_bytes() == original_first and later.read_bytes() == original_later,
                "saved-take selection changed the archived recordings")
        self.key(27)
        self.wait(lambda: self.rehearsal_metric(60) == 1, "leave comparison")
        self.key(27)
        self.wait(lambda: self.rehearsal_metric(60) == 0, "return to ordinary Studio")
        self.retained_source("Studio after saved-take selection")
        self.capture("source-player-retained.png")
        self.close()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, "assist")
    try:
        proof.run()
    except BaseException:
        proof.evidence["failure"] = traceback.format_exc()
        proof.evidence["failure_state"] = proof.failure_state()
        if proof.process is not None and proof.process.poll() is None and proof.hwnd:
            try:
                proof.capture("failure.png")
            except Exception as error:
                proof.evidence["failure_capture_error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            try:
                proof.close()
            except BaseException:
                proof.process.kill()
                proof.process.wait(timeout=10)
        if proof.client is not None:
            proof.client.cleanup()
        (proof.output / "rehearsal-take.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
