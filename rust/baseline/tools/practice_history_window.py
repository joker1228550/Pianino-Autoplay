#!/usr/bin/env python3
"""P05 native history from Home, restart, exact records and Learning handoff.

Usage: python -B practice_history_window.py EXE BANK MIDI OUTPUT COMMIT
Only existing original MIDI/PNREVIEW fixtures are used. The cloned review
fixtures change metadata; their musical plan and measured events stay exact.
No Start, keyboard performance, external music, or physical audio claim.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
from pathlib import Path
import struct
import time
import traceback

from accessibility_receipt import require, node_bounds
from accessibility_window import Client
from assist_owner_window import AssistPanel, window_owner
from attempt_review_receipt import decode_detail, encoded, fixture_bytes
from recognition_window import get_client, get_dpi, is_enabled
from studio_owner_workflow_window import Proof as OwnerProof

PANEL_CLASS = "Pianino.Neon.Practice.History"
ROOT = Path(__file__).resolve().parents[3]
BUTTONS = {1001, 1002, 1003, 1008, 1009, 1010, 1011, 1012, 1013, 1014}
CONTROLS = BUTTONS | {1004, 1005, 1006, 1007, 201, 202, 203, 205}


def native_tree(snapshot, pid):
    require(isinstance(snapshot, dict) and snapshot.get("process_id") == pid,
            "P05 snapshot owner")
    rows = snapshot.get("nodes")
    require(isinstance(rows, list) and len(rows) == len(CONTROLS), "P05 native child count")
    nodes, handles, runtimes = {}, set(), set()
    for row in rows:
        ident = row.get("automation_id")
        require(ident in {str(value) for value in CONTROLS} and ident not in nodes
                and row.get("process_id") == pid and row.get("framework") == "Win32"
                and row.get("parent") == "", "P05 native child identity")
        handle, runtime = row.get("native_window_handle"), row.get("runtime_id")
        require(type(handle) is int and handle > 0 and handle not in handles
                and isinstance(runtime, list) and 2 <= len(runtime) <= 16
                and all(type(value) is int for value in runtime) and tuple(runtime) not in runtimes,
                "P05 native HWND/runtime identity")
        ident_number = int(ident)
        klass = "button" if ident_number in BUTTONS else "listbox" if ident_number in (1004, 1007) else "edit" if ident_number in (1005, 1006) else "static"
        require(row.get("class_name", "").casefold() == klass, "P05 native class")
        role = row.get("control_type")
        require(role == 50000 if klass == "button" else role == 50008 if klass == "listbox"
                else role in (50004, 50030) if klass == "edit" else role == 50020,
                "P05 native accessibility role")
        require(isinstance(row.get("name"), str), "P05 native name")
        for key in ("enabled", "focusable", "focused", "offscreen", "control", "content"):
            require(type(row.get(key)) is bool, "P05 native boolean: " + key)
        node_bounds(row)
        patterns = row.get("patterns")
        require(isinstance(patterns, list) and len(patterns) == len(set(patterns)), "P05 native patterns")
        if klass == "button":
            require(10000 in patterns, "P05 button has no Invoke")
        if klass == "listbox":
            require(10001 in patterns and row.get("multiple_selection") is False,
                    "P05 list selection semantics")
        if klass == "edit":
            require(row.get("document_complete") is True and row.get("document_readonly") is True
                    and isinstance(row.get("document_text"), str), "P05 read-only document")
        nodes[ident] = row
        handles.add(handle); runtimes.add(tuple(runtime))
    require(set(nodes) == {str(value) for value in CONTROLS}, "P05 controls missing")
    return nodes


def review_copy(raw, ident, title, *, changed_profile=False):
    original = decode_detail(raw)
    require(raw.startswith(b"PNREVIEW1"), "expected original unsigned fixture")
    old_length = int.from_bytes(raw[33:35], "little")
    name = title.encode("utf-8")
    tail = bytearray(raw[35 + old_length:-32])
    if changed_profile:
        tail[64] ^= 1
    out = bytearray(b"PNREVIEW1")
    out.extend(ident.to_bytes(16, "little"))
    out.extend(struct.pack("<QH", original["created_ms"] + ident * 1000, len(name)))
    out.extend(name); out.extend(tail)
    value = bytes(out) + sha256(out).digest()
    copied = decode_detail(value)
    require(copied["snapshot"] == original["snapshot"], "metadata fixture changed musical evidence")
    return value


def summary_bytes():
    raw = bytearray(b"PNLEARN1")
    for ident in range(1, 31):
        fields = [str(1709164800000 + ident * 1000), f"Сводка {ident}", "Пьеса", "Завершено", "100",
                  "Лёгкий", "Лёгкий", "c572c54b57c09519e86625c9e0fbd3d0a941cf054d70bc9a5dc8d3e8a772da34",
                  "0", "238140", "0", "1", "8", "6", "0", "0", "2", "0", "600", "6", "75.00", "C", ""]
        raw.extend(ident.to_bytes(16, "little"))
        for value in fields:
            data = value.encode("utf-8")
            raw.extend(struct.pack("<H", len(data))); raw.extend(data)
    return bytes(raw) + sha256(raw).digest()


def fixed_bytes():
    def row(ident, chart, points):
        return dict(Id=f"{ident:032x}", Chart=chart * 64, Song="Фиксированный этюд",
                    CompletedUtc=f"2024-02-29T00:00:{ident:02}.0000000Z", Level=1, Score=points,
                    BestCombo=6, Perfect=6, Great=0, Good=0, Miss=2, Wrong=0,
                    UserNotes=8, ProgramNotes=1, ExpectedAttacks=8)
    old, other, best = row(1, "a", 500), row(2, "b", 400), row(3, "a", 600)
    return encoded([best, other, old], [best, other])


class HistoryPanel(AssistPanel):
    def geometry(self):
        rect = W.RECT()
        require(get_client(self.hwnd, C.byref(rect)) and 0 < rect.right <= 1280
                and 0 < rect.bottom <= 720 and get_dpi(self.hwnd) == 96, "P05 native geometry")
        require(window_owner(self.hwnd, 4) == self.owner and not is_enabled(self.owner),
                "P05 does not own/disable its actual parent")
        return dict(client=[rect.right, rect.bottom], dpi=96)


class Proof(OwnerProof):
    def read(self, step):
        if not getattr(self, "history_native", False):
            return super().read(step)
        for attempt in range(3):
            response = self.call(step, "snapshot", allow_error=True)
            if response.get("ok") is True:
                return native_tree(response["result"], self.process.pid)
            require(response.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                    f"P05 UIA {step}: {response}")
            if attempt < 2: time.sleep(.15)
        raise AssertionError("P05 UIA remained unavailable")

    def history_metric(self, key):
        return self.ui.message(self.history_hwnd, 0x81e9, key)

    def source_snapshot(self):
        return tuple(self.metric(key) for key in (0, 316, 741, 740, 981, 315))

    def preserved(self, step):
        require(self.source_snapshot() == self.expected_source and self.metric(43) == 0
                and self.sound(141) in (-1, 0), "history changed current transport/source: " + step)
        require(self.manifest() == self.expected_files, "history wrote stored data: " + step)
        self.evidence["observations"].append(dict(step=step, source=list(self.source_snapshot()),
            unchanged_files=True, history=[self.history_metric(key) for key in range(10)]))

    def manifest(self):
        return {str(path.relative_to(self.practice)): sha256(path.read_bytes()).hexdigest()
                for path in self.practice.rglob("*") if path.is_file()}

    def open_history(self, step):
        self.invoke("navigation.learning", step + " Learning")
        self.until(step + " entry", lambda n: n.get("learning.step.4", {}).get("enabled") is True)
        self.invoke("learning.step.4", step + " history")
        self.wait(lambda: len(self.ui.find(self.process, PANEL_CLASS)) == 1, step + " actual window", 20)
        self.history_hwnd = self.ui.find(self.process, PANEL_CLASS)[0]
        self.panel = HistoryPanel(self.process, self.history_hwnd, self.hwnd)
        self.panel.geometry()
        self.call(step + " bind", "bind-native-settings", pid=self.process.pid, hwnd=int(self.history_hwnd))
        self.history_native = True
        self.until(step + " summaries loaded", lambda n: self.history_metric(0) == 0
                   and self.history_metric(1) == 0 and self.history_metric(2) == 30
                   and "Сводка 30" in n["1005"]["document_text"])
        self.preserved(step)

    def section(self, control, expected, count, step):
        self.invoke(str(control), step)
        nodes = self.until(step + " loaded", lambda n: self.history_metric(0) == 0
                           and self.history_metric(1) == expected and self.history_metric(2) == count)
        self.preserved(step)
        return nodes

    def shot(self, name):
        self.evidence["captures"].append(self.panel.capture(self.output / name))

    def leave_history(self, step, control=1014):
        self.invoke(str(control), step)
        self.wait(lambda: not self.ui.find(self.process, PANEL_CLASS) and is_enabled(self.hwnd), step + " owner restored", 20)
        self.history_native = False
        self.call(step + " bind Studio", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def return_home(self, step):
        rows = self.until(step, lambda n: "home.music" in n or "learning.step.6" in n)
        if "learning.step.6" in rows:
            self.invoke("learning.step.6", step + " close Learning")
            self.until(step + " Home", lambda n: "home.music" in n)

    def run(self):
        self.evidence.update(schema="pianino.practice-history.native.v1", physical_input=False,
                             physical_sound=False, full_acceptance=False, playback_started=False)
        work = self.output / "work"
        music = work / "Music"
        music.mkdir(parents=True)
        self.practice = work / "Practice"
        details = self.practice / "AttemptReviews"
        records = self.practice / "Records"
        details.mkdir(parents=True); records.mkdir()
        self.midi = music / "Original nine-note exercise.mid"
        source = fixture_bytes()
        self.midi.write_bytes(source)
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 44, 1, 0))
        index.extend(struct.pack("<QB", 43, 0) + sha256(source).digest())
        for value in ("Original nine-note exercise", str(self.midi)):
            data = value.encode("utf-8"); index.extend(struct.pack("<I", len(data)) + data)
        (music / "music.pnlib").write_bytes(index + sha256(index).digest())
        fixture = (ROOT / "rust/fixtures/attempt-review-short.pnreview").read_bytes()
        for ident, title, changed in ((101, "Прежнее название", False),
                                      (102, "Другая раскладка", True),
                                      (103, "Сохранённый разбор · точная партия", False)):
            (details / f"{ident:032x}.pnreview").write_bytes(review_copy(fixture, ident, title, changed_profile=changed))
        for name in ("practice.pnh", "practice.bak"):
            (self.practice / name).write_bytes(summary_bytes())
        for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak"):
            (records / name).write_bytes(fixed_bytes())
        self.expected_files = self.manifest()
        self.evidence["fixture_files"] = self.expected_files
        self.extra_environment = {"PIANINO_PRACTICE_DIR": str(self.practice)}
        self.launch(work, work / "desktop-settings.v1", song=False)
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call("bind Home", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.until("empty source Home", lambda n: "home.music" in n)
        self.expected_source = self.source_snapshot()
        self.open_history("Home history")
        rows = self.read("summary provenance")
        require("без версии" in rows["1006"]["document_text"] and not rows["1013"]["enabled"],
                "legacy summary invented proof or Home enabled Learning")
        self.shot("history-summaries.png")
        self.invoke("1009", "next summary page")
        self.until("second summary page", lambda n: self.history_metric(7) == 24
                   and "Сводка 6" in n["1005"]["document_text"] and "25–30" in n["203"]["name"])
        self.preserved("summary pagination")
        rows = self.section(1002, 1, 3, "saved details")
        require(self.history_metric(4) == 8 and self.history_metric(5) == 1
                and "Полностью совпадают" in rows["1006"]["document_text"]
                and "2024-02-29 00:01:41" in rows["1006"]["document_text"]
                and not rows["1013"]["enabled"], "exact prior detail/provenance differed")
        self.shot("history-details.png")
        rows = self.section(1003, 2, 3, "fixed records")
        require("очки +100" in rows["1006"]["document_text"]
                and "Лучший сохранённый результат" in rows["1005"]["document_text"],
                "fixed comparison crossed chart or mixed summary")
        self.shot("history-records.png")
        self.leave_history("close read-only history")
        require(self.source_snapshot() == self.expected_source, "Home history replaced source")
        self.close()

        (self.practice / "practice.pnh").write_bytes(b"damaged original kept for explicit recovery")
        self.expected_files = self.manifest()
        self.launch(work, work / "desktop-settings.v1", song=False)
        self.call("bind restarted Home", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.until("restart Home", lambda n: "home.music" in n)
        self.expected_source = self.source_snapshot()
        self.open_history("restarted backup")
        rows = self.read("verified backup notice")
        require(self.history_metric(9) == 1 and "проверенный резерв" in rows["202"]["name"],
                "history silently substituted backup")
        self.shot("history-backup.png")
        self.leave_history("close restarted history")
        self.return_home("return from history")
        self.invoke("home.music", "open source library")
        self.until("fixture library row", lambda n: "library.song.43" in n)
        self.invoke("library.song.43", "open matching original source")
        rows = self.until("ordinary source", lambda n: "studio.mapping" in n and self.metric(981) == 0)
        if "Virtual Piano" in rows["studio.mapping"]["name"]:
            self.invoke("studio.mapping", "choose saved Studio layout")
            self.until("Studio layout", lambda n: "Virtual Piano" not in n["studio.mapping"]["name"])
        self.call("nonzero original cue", "range", id="studio.seek", number=0.125)
        self.wait(lambda: self.metric(0) > 0, "original cue")
        self.expected_source = self.source_snapshot()
        self.open_history("matching source history")
        rows = self.section(1002, 1, 3, "matching saved detail")
        require(rows["1013"]["enabled"], "matching source lost explicit Learning route")
        self.leave_history("explicit selected Learning transition", control=1013)
        self.until("same saved detail in established Learning", lambda n: "review.repeat" in n
                   and self.ui.message(self.hwnd, 0x816a, 0) == 2)
        require(self.metric(0) == 0 and self.metric(741) == 0 and self.metric(43) == 0,
                "Learning transition started transport")
        self.invoke("review.repeat", "prepare original saved repeat")
        self.until("existing repeat setup", lambda n: "review.return" in n
                   and self.ui.message(self.hwnd, 0x816a, 0) == 4)
        self.invoke("review.return", "return to exact saved detail")
        self.until("saved detail returned", lambda n: "review.current" in n
                   and self.ui.message(self.hwnd, 0x816a, 0) == 2)
        self.invoke("review.current", "close selected review")
        self.until("outer idle Learning", lambda n: "review.back" in n)
        self.invoke("review.back", "restore original source")
        self.until("original source restored", lambda n: "studio.mode.automatic" in n and self.metric(981) == 0)
        require(self.source_snapshot() == self.expected_source, "history/learning did not restore exact original Player")
        require(self.manifest() == self.expected_files and self.midi.read_bytes() == source,
                "history or prepared repeat mutated the fixture stores/source")
        self.capture("history-source-return.png")
        self.close()
        self.client.finish(); self.client = None
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, "assist")
    try:
        proof.run()
    except BaseException:
        proof.evidence["failure"] = traceback.format_exc()
        proof.evidence["failure_state"] = proof.failure_state()
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            proof.process.kill(); proof.process.wait(timeout=10)
        if proof.client is not None:
            proof.client.cleanup()
        (proof.output / "practice-history.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
