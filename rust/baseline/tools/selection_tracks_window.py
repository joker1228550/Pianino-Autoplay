#!/usr/bin/env python3
"""Real bounded UIA route for note membership, bookmarks and track variants.

Only two synthetic documents and owned HWNDs are used. Product operations are
actual UIA patterns; native messages only inspect, resize, capture and close.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import time

from accessibility_receipt import require, tree
from draft_profile_window import Proof as ProfileProof
from legacy_recovery_fixture import sources as legacy_sources
from selection_tracks_receipt import (FRAMES, METRICS, NEGATIVE, SCHEMA, SUBDIR,
    geometry, note_id, project, sources, tiny_midi, verify, wrapper)


class Proof(ProfileProof):
    def __init__(self, *args):
        super().__init__(*args, subdir=SUBDIR, schema=SCHEMA, source_names=sources())
        self.evidence["read_only"] = []

    def key(self, *args):
        raise AssertionError("Q editor proof uses real UIA patterns")

    def click(self, *args):
        raise AssertionError("Q editor proof uses real UIA patterns")

    def observe(self, step, expected=None, check=None):
        if expected:
            self.wait(lambda: all(self.metric(k) == v for k, v in expected.items()), step, 25, expected)
        self.owned()
        for attempt in range(20):
            response = self.call(step + "_snapshot" + ("" if not attempt else "_" + str(attempt)), "snapshot")
            nodes = tree(response["result"], self.process.pid)
            if check is None or check(nodes):
                geometry(nodes, self.size)
                break
            time.sleep(.025)
        else:
            raise ValueError("Q visible panel did not settle: " + step)
        values = {str(k): self.metric(k) for k in METRICS}
        require(values["0"] == values["43"] == 0, "Q editor route started playback")
        self.evidence["observations"].append(dict(step=step, process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), values=values))
        return nodes

    def negative(self, label, op, **args):
        reply = self.call(label, op, allow_error=True, **args)
        require(reply.get("ok") is False and reply.get("error") in NEGATIVE[label],
                "Q unexpected refusal: " + label + " " + str(reply))

    def io_state(self):
        observed = {}
        for name in ("Music", "Versions"):
            directory = self.work / name
            if not directory.exists():
                continue
            for path in sorted(directory.rglob("*")):
                require(not path.is_symlink(), "Q owned history unexpectedly redirects")
                if path.is_file():
                    raw = path.read_bytes()
                    require(len(raw) <= 1024 * 1024 and len(observed) < 64, "Q history scope bound")
                    observed[path.relative_to(self.work).as_posix()] = dict(bytes=len(raw), sha256=sha256(raw).hexdigest())
        return observed

    def read_interval(self, start, end, before):
        after = self.io_state()
        require(before == after, "Q read-only viewport wrote history/session")
        self.evidence["read_only"].append(dict(start=start, end=end, before=before, after=after))

    def shot(self, name):
        require(name in FRAMES and self.size == FRAMES[name], "Q capture size")
        self.repaint()
        self.frame(name)

    def save(self, label, target, output, ready):
        self.invoke(label, "source.action.save")
        self.wait(lambda: target.exists() and ready(target.read_bytes()) and self.metric(37) == 1,
                  label + " actual file", 20)
        self.observe(label + "d", {37: 1}, lambda n:
            "Проект .pianino сохранён" in n.get("screen.status", {}).get("name", ""))
        self.retain(target, output)

    def tiny(self, work):
        work.mkdir()
        original = work / "q-tiny.mid"
        original.write_bytes(tiny_midi())
        target = work / "q-tiny.pianino"
        target.write_bytes(wrapper(tiny_midi(), "q-tiny.mid"))
        self.retain(original, "tiny-original.mid")
        self.retain(target, "tiny-base.pianino")
        self.launch("tiny", work, opened=target)
        self.observe("tiny_studio", {315: 0, 70: 10, 42: 0}, lambda n: "studio.source" in n)
        self.invoke("open_source", "studio.source")
        self.observe("tiny_source", {30: 1, 38: 0, 39: 0}, lambda n: "source.notes" in n)
        self.invoke("open_selection", "source.command.4352")
        nodes = self.observe("selection_initial", {60: 1, 31: 0, 83: 1}, lambda n: "selection.notes" in n)
        self.call("focus_membership", "focus", id=note_id(2) + ".marked")
        self.call("mark_second_target", "toggle", id=note_id(2) + ".marked")
        self.call("choose_current", "select", id=note_id(1))
        nodes = self.observe("selection_marked", {31: 1, 60: 2, 83: 5})
        self.shot("selection.png")
        check = nodes[note_id(2) + ".marked"]["bounds"]
        point = self.call("membership_hit_test", "point", x=check[0] + check[2] / 2, y=check[1] + check[3] / 2)
        require(point["result"]["automation_id"] == note_id(2) + ".marked", "Q checkbox hit differs from paint")
        self.negative("selection_required", "remove-selection", id=note_id(1))
        self.call("keep_current_note", "keep", id=note_id(1), key="current-note")
        self.invoke("mark_all", "selection.action.all")
        self.observe("selection_all", {60: 10, 83: 1023, 187: 0})
        before = self.io_state()
        self.call("selection_bottom_action", "scroll-percent", id="selection.notes", horizontal=-1, vertical=100)
        self.observe("selection_bottom", {31: 1, 60: 10}, lambda n: n[note_id(1)]["offscreen"])
        for i in range(2):
            self.observe("selection_read_" + str(i), {31: 1, 60: 10})
        self.call("selection_reveal_action", "retained-scroll-item", key="current-note")
        self.observe("selection_revealed", {31: 1, 60: 10}, lambda n: not n[note_id(1)]["offscreen"])
        self.read_interval("selection_all", "selection_revealed", before)
        self.resize(960, 600); self.repaint()
        self.observe("selection_wide", {60: 10}, lambda n: n["pianino.studio"]["bounds"][2:] == [960, 600])
        self.shot("selection-wide.png")
        self.resize(); self.repaint()
        self.observe("selection_compact", {60: 10}, lambda n: n["pianino.studio"]["bounds"][2:] == [880, 520])
        self.invoke("clear_group", "selection.action.clear")
        self.wait(lambda: self.metric(60) == 0, "Q cleared group")
        self.invoke("range_from", "selection.action.from")
        self.wait(lambda: self.metric(62) == 1, "Q range anchor")
        self.call("range_current", "select", id=note_id(2))
        self.invoke("range_to", "selection.action.to")
        self.observe("selection_range", {31: 2, 60: 2, 62: 1, 83: 6})
        self.invoke("open_bookmarks", "selection.action.bookmarks")
        self.observe("bookmarks_open", {78: 1, 79: 1, 80: 0}, lambda n: "selection.slot" in n)
        self.invoke("bookmark_store", "selection.action.store")
        self.observe("bookmarks_stored", {80: 1, 81: 2, 82: 0, 37: 0, 38: 1, 42: 0})
        self.call("keep_bookmark_store", "keep", id="selection.action.store", key="bookmark-store")
        self.invoke("bookmark_next_slot", "selection.action.next-slot")
        self.observe("bookmark_other_slot", {79: 2, 81: 0})
        self.negative("stale_bookmark_slot", "retained", key="bookmark-store")
        self.invoke("bookmark_previous_slot", "selection.action.previous-slot")
        self.observe("bookmark_return_slot", {79: 1, 81: 2})
        self.invoke("bookmark_replace_proposal", "selection.action.store")
        self.observe("bookmark_confirmation", {82: 1}, lambda n: "Заменить" in n["selection.action.store"]["name"])
        self.invoke("bookmark_cancel_proposal", "selection.action.selection")
        self.wait(lambda: self.metric(78) == 0 and self.metric(82) == 0, "Q cancelled bookmark proposal")
        self.invoke("bookmark_clear_group", "selection.action.clear")
        self.observe("bookmark_cleared", {60: 0, 83: 0, 80: 1})
        self.invoke("bookmark_reopen", "selection.action.bookmarks")
        self.wait(lambda: self.metric(78) == 1, "Q bookmark controls returned")
        self.invoke("bookmark_load", "selection.action.load")
        self.observe("bookmark_loaded", {60: 2, 83: 6, 82: 0})
        self.shot("bookmarks.png")
        self.invoke("open_batch", "selection.action.edit")
        self.observe("batch_open", {30: 2, 61: 1}, lambda n: "source.field.velocity" in n)
        self.negative("stale_selection", "retained-select", key="current-note")
        self.invoke("batch_velocity", "source.command.4101")
        self.observe("batch_changed", {61: 1}, lambda n: n["source.field.velocity"]["help"] == "+1")
        self.shot("batch.png")
        self.invoke("batch_apply", "source.action.apply")
        self.observe("batch_applied", {61: 0, 37: 0, 38: 1, 42: 2}, lambda n: "source.notes" in n)
        self.save("batch_save", target, "batch-applied.pianino", lambda raw: len(project(raw)["edits"]) == 2)
        self.invoke("batch_undo", "source.action.undo")
        self.observe("batch_undone", {61: 0, 39: 1}, lambda n: "source.notes" in n)
        self.save("batch_undo_save", target, "batch-undone.pianino", lambda raw: not project(raw)["edits"])
        bookmark_base = target.read_bytes()
        require(project(bookmark_base)["bookmarks"] == {"0": [1, 2]}, "Q bookmark did not survive Undo")
        self.invoke("open_tracks", "source.command.4608")
        self.observe("tracks_initial", {64: 1, 65: 5, 66: 0, 67: 0, 69: 0, 187: 0},
                     lambda n: "tracks.voices" in n)
        self.call("keep_current_voice", "keep", id="tracks.voice.0", key="current-voice")
        before = self.io_state()
        self.call("tracks_bottom_action", "scroll-percent", id="tracks.voices", horizontal=-1, vertical=100)
        self.observe("tracks_bottom", {66: 0, 65: 5}, lambda n: n["tracks.voice.0"]["offscreen"])
        for i in range(2):
            self.observe("tracks_read_" + str(i), {66: 0, 65: 5})
        self.call("tracks_reveal_action", "retained-scroll-item", key="current-voice")
        self.observe("tracks_revealed", {66: 0, 65: 5}, lambda n: not n["tracks.voice.0"]["offscreen"])
        self.read_interval("tracks_initial", "tracks_revealed", before)
        self.change_tracks("track")
        self.observe("tracks_changed", {65: 4, 66: 0, 67: 1, 68: 1, 69: 1, 70: 10})
        self.shot("tracks.png")
        self.negative("octave_out_of_range", "range", id="tracks.voice.0.octave", number=4)
        self.negative("track_required", "remove-selection", id="tracks.voice.0")
        self.call("keep_track_store", "keep", id="tracks.action.store", key="track-store")
        self.invoke("track_next_slot", "tracks.action.next-slot")
        self.observe("tracks_other_slot", {73: 2, 69: 1})
        self.negative("stale_track_slot", "retained", key="track-store")
        self.invoke("track_previous_slot", "tracks.action.previous-slot")
        self.wait(lambda: self.metric(73) == 1, "Q track slot returned")
        self.call("track_change_before_load", "toggle", id="tracks.action.light")
        self.invoke("track_load", "tracks.action.load")
        self.observe("tracks_slot_loaded", {73: 1, 68: 1, 67: 1})
        self.invoke("track_cancel", "tracks.action.cancel")
        self.observe("tracks_cancelled", {64: 0, 42: 0, 70: 10}, lambda n: "source.notes" in n)
        self.negative("stale_cancelled_voice", "retained-select", key="current-voice")
        self.save("tracks_cancel_save", target, "tracks-cancelled.pianino", lambda raw: raw == bookmark_base)
        self.invoke("reopen_tracks", "source.command.4608")
        self.observe("tracks_reopened", {64: 1, 65: 5, 67: 0, 68: 0, 69: 0})
        self.call("keep_second_voice", "keep", id="tracks.voice.0", key="second-voice")
        self.change_tracks("rebuild")
        self.observe("tracks_rebuilt", {65: 4, 67: 1, 68: 1, 69: 1})
        self.invoke("track_apply", "tracks.action.apply")
        self.observe("tracks_applied", {64: 0, 70: 8, 71: 60, 74: 1}, lambda n: "source.notes" in n)
        self.save("tracks_save", target, "tracks-applied.pianino", lambda raw: project(raw)["mixer"]["mask"] == 1)
        self.invoke("track_undo", "source.action.undo")
        self.observe("tracks_undone", {64: 0, 70: 10, 71: 48, 74: 0})
        self.save("tracks_undo_save", target, "tracks-undone.pianino", lambda raw: raw == bookmark_base)
        self.close()
        require(original.read_bytes() == tiny_midi(), "Q changed original synthetic MIDI")
        self.retain(original, "tiny-after.mid")

    def change_tracks(self, prefix):
        self.call(prefix + "_disable", "toggle", id="tracks.voice.1.enabled")
        self.call(prefix + "_current", "select", id="tracks.voice.0")
        self.call(prefix + "_octave", "range", id="tracks.voice.0.octave", number=1)
        self.call(prefix + "_light", "toggle", id="tracks.action.light")
        self.invoke(prefix + "_store", "tracks.action.store")

    def legacy(self, work):
        work.mkdir()
        original = work / "q-legacy.autoplay"
        original.write_bytes(legacy_sources()["trash"])
        target = work / "q-legacy.pianino"
        base = wrapper(original.read_bytes(), original.name, b"NOTE")
        target.write_bytes(base)
        self.retain(original, "legacy-before.autoplay")
        self.retain(target, "legacy-base.pianino")
        self.launch("legacy", work, opened=target)
        self.observe("legacy_studio", {315: 0, 42: 0}, lambda n: "studio.source" in n)
        self.negative("stale_closed_voice", "retained-select", key="second-voice")
        self.invoke("legacy_open_source", "studio.source")
        self.observe("legacy_source", {30: 1, 76: 0}, lambda n: "source.notes" in n)
        self.invoke("legacy_open_tracks", "source.command.4608")
        nodes = self.observe("legacy_tracks", {64: 1, 77: 1, 76: 0}, lambda n: "tracks.sources" in n)
        current = nodes["tracks.voices"]["selection"]
        require(len(current) == 1, "Q legacy source lacks its current voice")
        self.call("keep_layer_voice", "keep", id=current[0], key="layer-voice")
        self.call("legacy_keyboard_action", "select", id="tracks.source.0")
        self.observe("legacy_keyboard", {77: 0, 76: 0}, lambda n: n["tracks.voices"]["selection"] == [])
        self.negative("stale_layer_voice", "retained-select", key="layer-voice")
        self.call("legacy_archive_action", "select", id="tracks.source.2")
        self.observe("legacy_archive", {77: 2, 76: 0}, lambda n: "tracks.action.workspace" in n)
        self.call("legacy_workspace_action", "toggle", id="tracks.action.workspace")
        self.observe("legacy_workspace", {84: 1}, lambda n: "tracks.preset" in n and "tracks.cue" in n)
        self.invoke("legacy_next_preset", "tracks.action.next-preset")
        self.observe("legacy_preset", {85: 1}, lambda n: "Октавой ниже" in n["tracks.preset"]["name"])
        self.invoke("legacy_import", "tracks.action.import")
        self.observe("legacy_imported", {67: -1, 77: 2, 76: 0})
        self.shot("tracks-workspace.png")
        self.call("legacy_back_to_slots", "toggle", id="tracks.action.workspace")
        self.observe("legacy_slots", {84: 0}, lambda n: "tracks.slot" in n)
        self.call("legacy_conflict", "select", id="tracks.source.0")
        self.observe("legacy_conflict_refused", {77: 2, 76: 0, 67: -1, 63: 1})
        self.invoke("legacy_cancel", "tracks.action.cancel")
        self.observe("legacy_cancelled", {64: 0, 76: 0, 42: 0, 38: 0}, lambda n: "source.notes" in n)
        self.save("legacy_cancel_save", target, "legacy-cancelled.pianino", lambda raw: raw == base)
        self.close()
        require(original.read_bytes() == legacy_sources()["trash"], "Q changed archived synthetic source")
        self.retain(original, "legacy-after.autoplay")

    def run(self, work):
        self.tiny(work / "tiny")
        self.legacy(work / "legacy")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    temporary = tempfile.TemporaryDirectory(prefix="pianino-selection-tracks-")
    try:
        proof.run(Path(temporary.name).resolve())
        proof.client.finish()
        proof.evidence["passed"] = True
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            step=proof.waiting_for, expected=proof.expected)
        try:
            if proof.process is not None and proof.process.poll() is None and proof.hwnd:
                proof.owned()
                proof.evidence["failure"]["values"] = {str(k): proof.metric(k) for k in METRICS}
        except Exception as observed:
            proof.evidence["failure"]["readback_error"] = f"{type(observed).__name__}: {observed}"
        raise
    finally:
        errors = proof.cleanup()
        try:
            temporary.cleanup()
        except Exception as error:
            errors.append(dict(operation="temporary-directory", error=str(error)))
        proof.evidence["cleanup_errors"] = errors
        if errors:
            proof.evidence["passed"] = False
        proof.evidence["elapsed_seconds"] = round(time.monotonic() - proof.started, 3)
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    result = verify(proof.output / "check.json", proof.exe, proof.worker, args.commit)
    (proof.output / "independent-readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
