"""Independent bounded reader for saved practice detail, never executes PE.

The short route uses nine synthetic MIDI notes, owned-window input and the
real clocked test sink. Reopening a detail must not replay or rank an attempt.
"""
import argparse
import copy
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import struct
import sys
import tempfile
import unicodedata

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import ROOT, checked, digest, origin, sources as appearance_sources
from browser_receipt import png_pixels
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_attempts, snapshot_reply

sys.path.insert(0, str(ROOT / "rust/scripts"))
from check_performance_import import encoded, entry  # noqa: E402

SCHEMA = "pianino.attempt-review.native.v2"
SUBDIR = "attempt-review"
SIZE = (880, 520)
FLAGS = ("physical_input", "physical_sound", "physical_game", "narrator_manual",
         "production_acceptance", "forced_completion", "all_attempts_accepted")
METRICS = (0, 1, 2, 3, 5, 7, 8, 12, 14, 15, 18, 20, 29, 43, 70, 315, 690, 695, 697)
REVIEW_KEYS = tuple(range(20))
HIT_TIMES = (496, 1096, 1696, 2296, 2896, 3496)
RATE = 44100
GRADES = ("Perfect", "Great", "Good", "Miss", "Wrong")
MAX_NOTES = 250_000
MAX_FRAMES = RATE * 60 * 60 * 4
SELF_FIXTURE = "rust/fixtures/attempt-review-short.pnreview"
FRAMES = ("review-live.png", "review-saved.png", "review-completed-return.png", "review-reopened.png",
          "review-exercise-setup.png", "review-exercise-finished.png", "review-exercise-returned.png",
          "review-mismatch.png", "review-delete.png")
STAGES = (
    ("record_ready", "record", 0, "Ready"),
    ("record_finished", "record", 0, "Finished"),
    ("live_review", "record", 0, "Finished"),
    ("record_saved_ready", "record", 0, "Finished"),
    ("record_list", "record", 1, "Finished"),
    ("saved_detail", "record", 2, "Finished"),
    ("completed_exercise_setup", "record", 4, "Ready"),
    ("completed_exercise_returned", "record", 2, "Finished"),
    ("reopen_ready", "reopen", 0, "Ready"),
    ("reopen_list", "reopen", 1, "Ready"),
    ("reopen_detail", "reopen", 2, "Ready"),
    *((f"reopen_event_{index}", "reopen", 2, "Ready") for index in range(1, 8)),
    ("exercise_setup", "reopen", 4, "Ready"),
    ("exercise_returned", "reopen", 2, "Ready"),
    ("exercise_play_setup", "reopen", 4, "Ready"),
    ("exercise_finished", "reopen", 4, "Finished"),
    ("exercise_play_returned", "reopen", 2, "Ready"),
    ("changed_ready", "changed", 0, "Ready"),
    ("changed_list", "changed", 1, "Ready"),
    ("changed_detail", "changed", 2, "Ready"),
    ("changed_repeat_refused", "changed", 2, "Ready"),
    ("delete_confirm", "changed", 3, "Ready"),
    ("delete_cancelled", "changed", 2, "Ready"),
    ("delete_confirm_again", "changed", 3, "Ready"),
    ("deleted_list", "changed", 1, "Ready"),
)


def vlq(value):
    result = [value & 127]
    while value > 127:
        value >>= 7
        result.insert(0, (value & 127) | 128)
    return bytes(result)


def fixture_bytes(changed=False):
    title = b"Attempt review"
    events = [(0, b"\xff\x03" + bytes((len(title),)) + title),
              (0, b"\xff\x51\x03\x07\xa1\x20"), (0, b"\xc0\0"),
              (0, bytes((0x90, 36, 60))), (960, bytes((0x80, 36, 0)))]
    for index in range(8):
        pitch = 62 if changed and index == 0 else 60
        start = 100 + 120 * index
        events.extend(((start, bytes((0x90, pitch, 85))),
                       (start + 20, bytes((0x80, pitch, 0)))))
    previous, track = 0, bytearray()
    for tick, payload in sorted(events, key=lambda row: row[0]):
        track += vlq(tick - previous) + payload
        previous = tick
    track += b"\0\xff\x2f\0"
    return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 100) + b"MTrk" + struct.pack(">I", len(track)) + track


def ranking_bytes():
    row = dict(entry(73), Song="Сохранённый рекорд · контроль подробностей")
    return encoded([row], [row])


def sources():
    return tuple(dict.fromkeys((*appearance_sources(),
        "rust/baseline/tools/attempt_review_window.py",
        "rust/baseline/tools/attempt_review_receipt.py",
        "rust/baseline/tools/midi_output_receipt.py",
        "rust/scripts/check_performance_import.py",
        SELF_FIXTURE,
        ".github/workflows/pianino-attempt-review-focused.yml")))


class Reader:
    def __init__(self, raw):
        self.raw, self.at = raw, 0

    def take(self, count):
        require(type(count) is int and count >= 0 and self.at + count <= len(self.raw),
                "attempt detail is truncated")
        result = self.raw[self.at:self.at + count]
        self.at += count
        return result

    def integer(self, size):
        return int.from_bytes(self.take(size), "little")

    def count(self, maximum, minimum):
        count = self.integer(4)
        require(count <= maximum and count * minimum <= len(self.raw) - self.at,
                "attempt detail count exceeds remaining payload")
        return count

    def boolean(self):
        value = self.integer(1)
        require(value in (0, 1), "attempt detail invalid Boolean")
        return bool(value)

    def floating(self):
        value, = struct.unpack("<d", self.take(8))
        require(math.isfinite(value), "attempt detail non-finite timing")
        return value

    def finish(self):
        require(self.at == len(self.raw), "attempt detail has trailing bytes")


def millis(frame):
    # The musical journal uses binary fractions; retain its exact sub-ms value.
    if frame < 0:
        return -millis(-frame)
    scale = 1 << 20
    return math.floor(frame * (1000.0 * scale) / RATE + .5) / scale


def decode_plan(raw):
    r = Reader(raw)
    require(r.take(8) == b"PNRPLAN1" and r.integer(4) == RATE, "attempt plan format/rate")
    result = dict(source_duration=r.integer(8), start=r.integer(8), end=r.integer(8),
                  speed=r.integer(1), ceiling=r.integer(1), level=r.integer(1), mode=r.integer(1))
    flags = r.integer(1)
    require(flags <= 3, "attempt plan unknown flags")
    result.update(virtual_keys=bool(flags & 1), hints=bool(flags & 2),
                  offset_ms=r.floating(), timing_identity=r.integer(8))
    result["targets"] = [dict(id=r.integer(8), pitch=r.integer(1), start=r.integer(8),
                              end=r.integer(8), human=r.boolean())
                         for _ in range(r.count(MAX_NOTES, 26))]
    result["mapping"] = [r.integer(4) for _ in range(r.count(MAX_NOTES, 4))]
    result["windows"] = [dict(start=r.integer(8), end=r.integer(8), bar=r.integer(4) or None)
                         for _ in range(r.count(65_536, 20))]
    result["phrases"] = [dict(start=r.integer(4), end=r.integer(4), level=r.integer(1))
                         for _ in range(r.count(MAX_NOTES, 9))]
    r.finish()
    return result


def validate_detail(detail):
    require(detail["id"] > 0 and 0 < detail["created_ms"] <= 253_402_300_799_999
            and detail["title"].strip() and not any(unicodedata.category(c) == "Cc" for c in detail["title"])
            and all(value != bytes(32) for value in detail["context"].values()),
            "attempt detail identity/title/context")
    s = detail["snapshot"]
    p = s["plan"]
    targets, mapping = p["targets"], p["mapping"]
    require(0 < len(targets) <= len(mapping) <= MAX_NOTES and p["windows"] and p["phrases"]
            and 0 <= p["start"] < p["end"] <= p["source_duration"] <= MAX_FRAMES
            and p["speed"] in (50, 70, 85, 100) and 0 <= p["level"] <= p["ceiling"] <= 4
            and p["mode"] in (1, 2, 3, 4, 5) and abs(p["offset_ms"]) <= 250
            and (p["mode"] == 3 or (p["start"], p["end"]) == (0, p["source_duration"]))
            and (not p["virtual_keys"] or p["mode"] in (2, 4, 5))
            and (p["mode"] not in (4, 5) or p["virtual_keys"]), "attempt detail musical plan")
    scaled = lambda frame: (frame * 100 + p["speed"] // 2) // p["speed"]
    duration = scaled(p["end"] - p["start"])
    require(duration <= MAX_FRAMES and 0 <= s["reached_frame"] <= duration + 26460,
            "attempt detail reached clock")
    require(set(mapping) == set(range(len(targets))), "attempt detail mapping coverage")
    ids, last = set(), 0
    for index, target in enumerate(targets):
        identity = target["id"]
        require(identity not in ids and identity < len(mapping) and mapping[identity] == index
                and target["pitch"] <= 127 and last <= target["start"] <= target["end"] <= p["source_duration"]
                and (not target["human"] or p["start"] <= target["start"] < p["end"]),
                "attempt detail target identity/assignment")
        ids.add(identity); last = target["start"]
    humans = {target["id"] for target in targets if target["human"]}
    require(humans and (p["mode"] == 3 or len(humans) < len(targets)),
            "attempt detail human/accompaniment assignment")
    windows, edge, bar = p["windows"], p["start"], None
    metered = windows[0]["bar"] is not None
    for window in windows:
        require(window["start"] == edge < window["end"] <= p["end"]
                and (window["bar"] is not None) == metered
                and (bar is None or window["bar"] == bar + 1), "attempt detail review windows")
        edge, bar = window["end"], window["bar"]
    require(edge == p["end"], "attempt detail review window coverage")
    end, hit_windows = 0, [130.0] * len(targets)
    for phrase in p["phrases"]:
        require(phrase["start"] == end < phrase["end"] <= len(targets)
                and phrase["level"] <= p["ceiling"], "attempt detail phrase coverage")
        end, previous = phrase["end"], {}
        for index in range(phrase["start"], end):
            target = targets[index]
            if not target["human"]: continue
            before = previous.get(target["pitch"])
            if before is not None:
                gap = millis(scaled(target["start"] - p["start"])) - millis(scaled(targets[before]["start"] - p["start"]))
                require(gap > 0, "attempt detail duplicate unison")
                hit_windows[index] = min(hit_windows[index], gap * .49)
                hit_windows[before] = min(hit_windows[before], gap * .49)
            previous[target["pitch"]] = index
    require(end == len(targets) and (p["mode"] in (1, 5) or
            len(p["phrases"]) == 1 and p["phrases"][0]["level"] == p["level"]),
            "attempt detail phrase level")
    before = s.get("reached_before_source")
    require(before is None or type(before) is int and 0 < before <= 2_890_094
            and s["reached_frame"] == 0 and s["outcome"] == 2, "invalid signed reached position")
    reached = -before if before is not None else s["reached_frame"]
    signed = before is not None or any(event.get("actual_before_source") is not None for event in s["events"])
    require(not signed or p["mode"] in (2, 4, 5) and p["virtual_keys"]
            and (p["start"], p["end"]) == (0, p["source_duration"]), "signed detail scope")
    resolved, last_actual = set(), None
    score = dict(points=0, combo=0, best_combo=0, results=[0] * 5)
    require(0 < len(s["events"]) <= MAX_NOTES * 2 and s["outcome"] in (1, 2),
            "attempt detail event/outcome bound")
    for index, event in enumerate(s["events"]):
        grade = event["grade"]
        require(event["id"] == index + 1 and grade in range(5), "attempt detail event identity/grade")
        actual = event["actual_frame"]
        before = event.get("actual_before_source")
        require(before is None or type(before) is int and 0 < before <= 2_890_094
                and actual is None, "invalid signed attack position")
        if before is not None:
            actual = -before
        if actual is not None:
            require((last_actual is None or last_actual <= actual) and actual <= reached,
                    "attempt detail non-monotonic input clock")
            last_actual = actual
        if grade == 4:
            require(all(event[key] is None for key in ("attack_id", "expected_frame", "expected_pitch", "error_ms"))
                    and actual is not None and event["actual_pitch"] is not None and event["actual_pitch"] <= 127,
                    "attempt detail wrong-event fields")
        else:
            attack = event["attack_id"]
            require(attack in humans and attack not in resolved, "attempt detail duplicate/foreign attack")
            resolved.add(attack)
            slot = mapping[attack]; target = targets[slot]
            expected = scaled(target["start"] - p["start"])
            require(event["expected_frame"] == expected and event["expected_pitch"] == target["pitch"],
                    "attempt detail expected event differs from target")
            if grade == 3:
                require(actual is None and event["actual_pitch"] is None and event["error_ms"] is None
                        and (s["outcome"] == 1 or millis(reached) - p["offset_ms"] > millis(expected) + hit_windows[slot]),
                        "attempt detail premature or synthetic miss")
            else:
                require(actual is not None and event["actual_pitch"] == target["pitch"] and event["error_ms"] is not None,
                        "attempt detail played event fields")
                delta = millis(actual) - p["offset_ms"] - millis(expected)
                require(event["error_ms"] == delta and abs(delta) <= hit_windows[slot]
                        and grade == (0 if abs(delta) <= 40 else 1 if abs(delta) <= 85 else 2),
                        "attempt detail error/grade outside musical window")
        score["results"][grade] += 1
        score["combo"] = score["combo"] + 1 if grade < 3 else 0
        score["best_combo"] = max(score["best_combo"], score["combo"])
        multiplier = 1 + (score["combo"] >= 10) + (score["combo"] >= 25) + (score["combo"] >= 50)
        score["points"] += (100, 75, 50, 0, 0)[grade] * multiplier
    require(s["score"] == score, "attempt detail recomputed score differs")
    require(s["outcome"] != 1 or resolved == humans and s["reached_frame"] >= max(
            scaled(target["start"] - p["start"]) for target in targets if target["human"]),
            "attempt detail incomplete natural finish")


def decode_detail(raw):
    require(isinstance(raw, bytes) and 41 <= len(raw) <= 64 * 1024 * 1024
            and sha256(raw[:-32]).digest() == raw[-32:], "attempt detail checksum/size")
    r = Reader(raw[:-32])
    magic = r.take(9)
    require(magic in (b"PNREVIEW1", b"PNREVIEW2", b"PNREVIEW3", b"PNREVIEW4"), "attempt detail format")
    signed = magic != b"PNREVIEW1"
    detail = dict(id=r.integer(16), created_ms=r.integer(8))
    length = r.integer(2)
    require(0 < length <= 4096, "attempt detail title bound")
    detail["title"] = r.take(length).decode("utf-8")
    detail["context"] = {key: r.take(32) for key in ("source", "project", "input")}
    plan_raw = r.take(r.integer(4))
    snapshot = dict(plan=decode_plan(plan_raw), outcome=r.integer(1), reached_frame=r.integer(8))
    require((magic == b"PNREVIEW3") == (snapshot["plan"]["mode"] == 4)
            and (magic == b"PNREVIEW4") == (snapshot["plan"]["mode"] == 5),
            "game detail mode/version")
    if signed:
        before = r.integer(8)
        if before:
            snapshot["reached_before_source"] = before
    snapshot["score"] = dict(points=int.from_bytes(r.take(8), "little", signed=True),
        combo=r.integer(8), best_combo=r.integer(8), results=[r.integer(4) for _ in range(5)])
    events = []
    for _ in range(r.count(MAX_NOTES * 2, 10)):
        event = dict(id=r.integer(8), grade=r.integer(1))
        flags = r.integer(1)
        require(flags <= (127 if signed else 63), "attempt detail unknown event flags")
        for bit, key, size in ((0, "attack_id", 8), (1, "expected_frame", 8), (2, "actual_frame", 8),
                               (6, "actual_before_source", 8), (3, "expected_pitch", 1), (4, "actual_pitch", 1)):
            if bit != 6 or flags & 64:
                event[key] = r.integer(size) if flags & (1 << bit) else None
        event["error_ms"] = r.floating() if flags & 32 else None
        events.append(event)
    snapshot["events"] = events
    contains_signed = snapshot.get("reached_before_source") is not None or any(
        event.get("actual_before_source") is not None for event in events)
    require(magic in (b"PNREVIEW3", b"PNREVIEW4") or signed == contains_signed,
            "noncanonical signed detail")
    detail["snapshot"] = snapshot
    detail["plan_sha256"] = digest(plan_raw)
    r.finish()
    validate_detail(detail)
    return detail


def expected_context(source):
    name = b"review"
    project = (b"PNPROJ01MIDI" + struct.pack("<4I", 1, len(name), len(source), 0)
               + sha256(source).digest() + name + source)
    project += sha256(project).digest()
    scan = (30, 31, 32, 33, 34, 36, 37, 38, 39, 40, 51, 52, 16, 17, 18, 19, 20, 21, 22,
            23, 24, 26, 27, 43, 41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13)
    input_bytes = bytearray(b"Pianino.AttemptInput.v1\0\0")
    for pitch in range(128):
        present = 48 <= pitch <= 84
        input_bytes.append(int(present))
        if present: input_bytes += struct.pack("<iii", scan[pitch - 48], 0, pitch - 48)
    input_bytes += struct.pack("<qQB", 0, 0, 0)
    return dict(source=sha256(source).digest(), project=sha256(project).digest(), input=sha256(input_bytes).digest())


def fixture_plan():
    targets = [dict(id=0, pitch=36, start=0, end=211680, human=False)]
    targets += [dict(id=index + 1, pitch=60, start=22050 + index * 26460,
                     end=26460 + index * 26460, human=True) for index in range(8)]
    return dict(source_duration=211680, start=0, end=211680, speed=100, ceiling=1, level=1,
                mode=1, virtual_keys=False, hints=True, offset_ms=0.0, timing_identity=0,
                targets=targets, mapping=list(range(9)), phrases=[dict(start=0, end=9, level=1)],
                windows=[dict(start=0, end=176400, bar=None), dict(start=176400, end=211680, bar=None)])


def fixture_contract(detail, strikes=None):
    snapshot = detail["snapshot"]
    events = snapshot["events"]
    require(detail["context"] == expected_context(fixture_bytes()) and snapshot["plan"] == fixture_plan()
            and snapshot["outcome"] == 1 and len(events) == 8,
            "attempt detail fixture source/context/plan differs")
    require([event["attack_id"] for event in events] == list(range(1, 9))
            and all(event["grade"] < 3 for event in events[:6])
            and all(event["grade"] == 3 for event in events[6:]),
            "attempt detail six owned hits/two misses differ")
    if strikes is not None:
        require(len(strikes) == 6, "attempt detail owned input coverage")
        for event, strike in zip(events, strikes):
            require(strike["before_frame"] <= event["actual_frame"] <= strike["after_frame"],
                    "attempt detail played frame differs from actual owned input")


def event_name(event):
    grade = event["grade"]
    kind = ("Пропуск" if grade == 3 else "Лишняя атака" if grade == 4 else "Точно" if grade == 0
            else "Раньше" if event["error_ms"] < 0 else "Позже")
    pitch = lambda value: "—" if value is None else ("C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B")[value % 12] + str(value // 12 - 1)
    frame = event["expected_frame"] if event["expected_frame"] is not None else event["actual_frame"] or 0
    ms = frame * 1000 // RATE
    clock = f"{ms // 60000:02}:{ms // 1000 % 60:02}.{ms // 100 % 10}"
    delta = "" if event["error_ms"] is None else f" · {event['error_ms']:+.2f} мс"
    return f"{clock} · {kind}{delta} · ожидалось {pitch(event['expected_pitch'])} · сыграно {pitch(event['actual_pitch'])}"


def event_help(event):
    show = lambda value: "none" if value is None else str(value)
    error = "none" if event["error_ms"] is None else f"{struct.unpack('<Q', struct.pack('<d', event['error_ms']))[0]:016x}"
    return (f"event={event['id']};attack={show(event['attack_id'])};expected_frame={show(event['expected_frame'])};"
            f"actual_frame={show(event['actual_frame'])};expected_pitch={show(event['expected_pitch'])};"
            f"actual_pitch={show(event['actual_pitch'])};error_bits={error};grade={GRADES[event['grade']]}")


def summary(raw):
    require(40 <= len(raw) <= 8 * 1024 * 1024 and raw[:8] == b"PNLEARN1"
            and sha256(raw[:-32]).digest() == raw[-32:], "attempt summary checksum/header")
    reader = Reader(raw[8:-32])
    rows = []
    while reader.at < len(reader.raw):
        require(len(rows) < 500, "attempt summary row bound")
        identity = reader.integer(16)
        fields = [reader.take(reader.integer(2)).decode("utf-8") for _ in range(23)]
        rows.append(dict(id=identity, fields=fields))
    return rows


def adaptive_binding(fragment=True):
    """Independent known start settings; no hardware calibration is present."""
    context = expected_context(fixture_bytes())
    scan = (30, 31, 32, 33, 34, 36, 37, 38, 39, 40, 51, 52, 16, 17, 18, 19, 20, 21, 22,
            23, 24, 26, 27, 43, 41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13)
    keys = [(scan[pitch - 48], 0, pitch - 48) if 48 <= pitch <= 84 else None for pitch in range(128)]
    return dict(source=context["source"], project=context["project"], layout=0, keys=keys, skill=None,
                calibration=None, start=176400 if fragment else 0, end=211680 if fragment else 238140,
                fragment=fragment, hints=True, timing=(0.0, 0), speed=100, ceiling=1, level=1,
                assigned=[False] * 7 + [True] * 2 if fragment else [False] + [True] * 8)


def adaptive_plan(binding):
    """v2 identity preimage only; PNLEARN1's 23-field row format is unchanged."""
    input_bytes = bytearray(b"PianinoStudio.AdaptiveInput.v1\0" + bytes((binding["layout"],)))
    for key in binding["keys"]:
        input_bytes.append(int(key is not None))
        if key is not None: input_bytes += struct.pack("<iii", *key)
    skill = binding["skill"]
    input_bytes.append(int(skill is not None))
    if skill is not None: input_bytes += struct.pack("<I", len(skill)) + skill
    plan = bytearray(b"PianinoStudio.AdaptivePractice.v2\0" + binding["source"] + binding["project"]
                     + sha256(input_bytes).digest())
    calibration = binding["calibration"]
    plan.append(int(calibration is not None))
    if calibration is not None: plan += struct.pack("<qQ", *calibration)
    plan += struct.pack("<QQBB", binding["start"], binding["end"], binding["fragment"], binding["hints"])
    timing = binding["timing"]
    plan.append(int(timing is not None))
    if timing is not None:
        offset_ms, identity = timing
        plan += struct.pack("<dB", offset_ms, int(identity != 0))
        if identity: plan += struct.pack("<Q", identity)
    plan += bytes((binding["speed"], binding["ceiling"], binding["level"]))
    plan += struct.pack("<Q", len(binding["assigned"])) + bytes(binding["assigned"])
    return bytes(plan)


def adaptive_mutations():
    """Alter each bound fact, including absence versus measured zero."""
    baseline = adaptive_binding()
    changes = {
        "source": ("source", sha256(b"different source").digest()),
        "project": ("project", sha256(b"different project revision").digest()),
        "layout": ("layout", 1),
        "skill_presence": ("skill", b""),
        "skill_identity": ("skill", b"synthetic skill identity A"),
        "skill_revision": ("skill", b"synthetic skill identity B"),
        "calibration_zero": ("calibration", (0, 7)),
        "calibration_offset": ("calibration", (1, 7)),
        "calibration_identity": ("calibration", (0, 8)),
        "start": ("start", 176401), "end": ("end", 211681),
        "fragment": ("fragment", False), "hints": ("hints", False),
        "no_playback_frame": ("timing", None),
        "applied_fraction": ("timing", (0.0000001, 0)),
        "applied_negative_zero": ("timing", (-0.0, 0)),
        "applied_calibration": ("timing", (0.0, 7)),
        "applied_calibration_revision": ("timing", (0.0, 8)),
        "speed": ("speed", 85), "ceiling": ("ceiling", 2), "level": ("level", 2),
        "assignment": ("assigned", [False] * 6 + [True, False, True]),
        "assignment_length": ("assigned", baseline["assigned"] + [False]),
    }
    variants = {}
    for name, (field, value) in changes.items():
        changed = copy.deepcopy(baseline)
        changed[field] = value
        variants[name] = adaptive_plan(changed)
    for part, name in enumerate(("key_code", "key_modifier", "key_position")):
        changed = copy.deepcopy(baseline)
        key = list(changed["keys"][60]); key[part] += 1
        changed["keys"][60] = tuple(key)
        variants[name] = adaptive_plan(changed)
    changed = copy.deepcopy(baseline); changed["keys"][60] = None
    variants["missing_key"] = adaptive_plan(changed)
    variants["legacy_domain"] = (b"PianinoStudio.AdaptivePractice.v1" + baseline["source"]
        + struct.pack("<QQq", baseline["start"], baseline["end"], 0)
        + bytes((100, 1, 1)) + bytes(baseline["assigned"]))
    return variants


def exercise_history(before, after):
    """The new local clip appends one real result without rewriting history."""
    original, current = summary(before), summary(after)
    require(len(original) == 1 and len(current) == 2 and current[0] == original[0]
            and current[1]["id"] > original[0]["id"],
            "saved exercise replaced or duplicated the original summary")
    fields = current[1]["fields"]
    plan = adaptive_plan(adaptive_binding())
    require(fields[1:7] == [original[0]["fields"][1], "Отрезок", "Завершено", "100", "Лёгкий", "Лёгкий"]
            and fields[7] == digest(plan)
            and fields[8:23] == ["176400", "211680", "0", "1", "2", "0", "0", "0", "2", "0", "0", "0", "0.00", "D", ""],
            "saved exercise summary does not describe the selected two-note local clip")
    require(fields[0].isdecimal() and str(int(fields[0])) == fields[0]
            and int(fields[0]) == current[1]["id"] // 1_000_000,
            "saved exercise summary timestamp/identity differs")
    return current[1]


def geometry(nodes):
    rx, ry, width, height = nodes["pianino.studio"]["bounds"]
    require((width, height) == SIZE, "attempt-review client size")
    for key, row in nodes.items():
        if key == "pianino.studio" or row["offscreen"]:
            continue
        x, y, w, h = row["bounds"]
        require(w > 0 and h > 0 and rx <= x and ry <= y
                and x+w <= rx+width+1 and y+h <= ry+height+1,
                "attempt-review control outside client: " + key)
    # Buttons and checkboxes have distinct pointer targets even when disabled.
    # Containment alone missed the long saved-exercise Return covering HUD.
    controls = [(key, row["bounds"]) for key, row in nodes.items()
                if not row["offscreen"] and row.get("control_type") in (50000, 50002)]
    for index, (key, (x, y, w, h)) in enumerate(controls):
        for other, (left, top, width, height) in controls[index + 1:]:
            require(x+w <= left or left+width <= x or y+h <= top or top+height <= y,
                    f"attempt-review visible controls overlap: {key} / {other}")


def verify_transcript(root, report):
    commands = report.get("commands", [])
    replies_raw = checked(root, report.get("transcript", {})).splitlines(keepends=True)
    replies = [parse_json(raw) for raw in replies_raw]
    require(1 <= len(commands) <= len(STAGES) * SNAPSHOT_ATTEMPTS + len(expected_actions()) + 4
            and len(replies) == len(commands)+1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "attempt-review actual UIA transcript")
    processes = report.get("processes", [])
    require([row.get("label") for row in processes] == ["record", "reopen", "changed"],
            "attempt-review process route")
    require(all(row.get("ci") is True and type(row.get("pid")) is int and row["pid"] > 0
                and type(row.get("hwnd")) is int and row["hwnd"] > 0 for row in processes)
            and len({row["pid"] for row in processes}) == 3, "attempt-review isolated process identities")
    bound, index, owners, snapshots, actions, labels = None, 0, {}, {}, [], set()
    for ordinal, row in enumerate(commands, 1):
        response = replies[ordinal]
        require(row.get("ordinal") == ordinal and row.get("label") not in labels
                and row.get("response_bytes") == len(replies_raw[ordinal])
                and row.get("response_sha256") == digest(replies_raw[ordinal]),
                "attempt-review command/reply binding")
        labels.add(row["label"])
        request, op = row.get("request", {}), row.get("request", {}).get("op")
        require(op in ("bind", "snapshot", "invoke", "select", "quit"), "attempt-review unexpected UIA operation")
        if row["label"] == "changed_repeat_denied":
            require(op == "invoke" and request.get("id") == "review.repeat"
                    and response.get("ok") is False and response.get("error") ==
                    "System.Windows.Automation.ElementNotEnabledException",
                    "attempt-review changed context refusal differs")
        else:
            require(op == "snapshot" or response.get("ok") is True, "attempt-review action failed")
        if op == "bind":
            require(index < len(processes), "attempt-review extra process bind")
            bound = processes[index]; index += 1
            require(request.get("pid") == bound["pid"] and request.get("hwnd") == bound["hwnd"],
                    "attempt-review process ownership")
        elif op == "snapshot":
            require(bound is not None, "attempt-review unbound snapshot")
            if snapshot_reply(response):
                snapshots[ordinal] = tree(response["result"], bound["pid"])
        elif op != "quit":
            actions.append((row["label"], op, request.get("id")))
        owners[ordinal] = bound
    require(index == len(processes) and commands[-1]["request"]["op"] == "quit",
            "attempt-review completed client route")
    require(report.get("clean_exits") == 3 and report.get("process_exits") == [
        dict(label=p["label"], pid=p["pid"], code=0) for p in processes],
        "attempt-review clean process exits")
    snapshot_attempts(commands, replies[1:])
    return commands, owners, snapshots, actions


def saved_action_ready(nodes, before):
    """Read the completed save generation; an accepted Invoke only enqueues."""
    node, status = nodes.get("review.saved", {}), nodes.get("screen.status", {})
    old_identity = before.get("review.saved", {}).get("runtime_id")
    return (node.get("automation_id") == "review.saved" and node.get("control_type") == 50000
            and node.get("enabled") is True and node.get("offscreen") is False
            and 10000 in node.get("patterns", []) and bool(node.get("runtime_id"))
            and bool(old_identity) and node["runtime_id"] != old_identity
            and status.get("name") == "Разбор сохранён. Он доступен после повторного открытия"
            and status.get("control_type") == 50020 and status.get("offscreen") is False)


def save_readiness(commands, snapshots, live, ready):
    """Bind the final fresh read to one Save and the immediately following Open."""
    save = [row["ordinal"] for row in commands if row.get("label") == "save_details"]
    opened = [row["ordinal"] for row in commands if row.get("label") == "record_saved"]
    require(len(save) == len(opened) == 1 and type(live) is int and type(ready) is int
            and live in snapshots and ready in snapshots
            and 0 < live < save[0] < ready < opened[0] <= len(commands)
            and ready + 1 == opened[0], "attempt-review save readiness action order")
    require(commands[live-1]["label"].startswith("live_review_snapshot_")
            and all(row.get("request") == {"op": "snapshot"}
                    and row.get("label", "").startswith("record_saved_ready_snapshot_")
                    for row in commands[save[0]:ready]),
            "attempt-review save readiness must use fresh read-only snapshots")
    require(saved_action_ready(snapshots[ready], snapshots[live]),
            "attempt-review saved action lacks a visible completed-save generation")


def expected_actions():
    return [(label, "invoke", identity) for label, identity in (
        ("record_play", "studio.play"), ("record_lesson", "studio.lesson"),
        ("save_details", "review.save"), ("record_saved", "review.saved"),
        ("record_open", "review.open"), ("completed_exercise_prepare", "review.repeat"),
        ("completed_exercise_return", "review.return"), ("reopen_lesson", "studio.lesson"),
        ("reopen_saved", "review.saved"), ("reopen_open", "review.open"),
        *((f"reopen_next_{index}", "review.event-next") for index in range(1, 8)),
        ("exercise_prepare", "review.repeat"), ("exercise_back_without_start", "review.return"),
        ("exercise_prepare_again", "review.repeat"), ("exercise_explicit_start", "lesson.command.13"),
        ("exercise_back_after_finish", "review.return"),
        ("changed_lesson", "studio.lesson"), ("changed_saved", "review.saved"),
        ("changed_open", "review.open"), ("changed_repeat_denied", "review.repeat"),
        ("delete_proposal", "review.delete"),
        ("delete_cancel", "review.cancel-delete"), ("delete_again", "review.delete"),
        ("delete_confirm_action", "review.confirm-delete"))]


def verify(path, exe, bank, commit, *, require_main_window=False):
    path = Path(path)
    if path.name != "check.json": path /= "check.json"
    root, report = path.parent, parse_json(path.read_bytes())
    require(report.get("schema") == SCHEMA and re.fullmatch(r"[0-9a-f]{40}", commit),
            "attempt-review schema/source")
    require(report.get("passed") is True and report.get("cleanup_errors") == []
            and report.get("fixture_clocked_output") is True
            and all(report.get(key) is False for key in FLAGS), "attempt-review unsupported success claim")
    main_bound = origin(root, report, exe, bank, commit)
    require(not require_main_window or main_bound, "attempt-review Portable requires main-window binding")
    require([row.get("file") for row in report.get("source_files", [])] == list(sources()),
            "attempt-review source closure")
    for row in report["source_files"]:
        raw = (ROOT / row["file"]).read_bytes()
        require(row.get("bytes") == len(raw) and row.get("sha256") == digest(raw),
                "attempt-review source bytes: " + row["file"])
    files = report.get("files", [])
    require(len(files) == 34 and len({row.get("file") for row in files}) == len(files),
            "attempt-review retained file coverage")
    retained = {row["file"]: checked(root, row) for row in files}
    require(retained.get("original.mid") == fixture_bytes() and retained.get("changed.mid") == fixture_bytes(True),
            "attempt-review original/changed source fixture")
    raw = retained.get("saved-detail.pnreview")
    require(isinstance(raw, bytes) and all(retained.get(name) == raw for name in
        ("reopened-detail.pnreview", "exercise-detail.pnreview", "mismatch-detail.pnreview", "cancelled-detail.pnreview")),
        "attempt-review saved detail changed on reopen/cancel")
    detail = decode_detail(raw)
    fixture_contract(detail)
    # A small, allowed clocked-input delay can make a hit Great/Good. That
    # contributes the earlier window as a second problem, while the two-miss
    # final window remains the worst selected range in either case.
    problem_count = 1 + int(any(event["grade"] in (1, 2) for event in detail["snapshot"]["events"][:6]))
    require(report.get("detail_name") == f"{detail['id']:032x}.pnreview", "attempt-review file identity")
    preserved = report.get("preservation", [])
    require([row.get("step") for row in preserved] == ["finished", "saved", "completed_return", "reopened", "prepared_return",
            "exercise_finished", "exercise_returned", "mismatch", "deleted"],
            "attempt-review preservation coverage")
    before, after_exercise = {}, None
    for row in preserved:
        require(set(row.get("files", {})) == {"summary", "record", "record_backup"},
                "attempt-review missing preserved store")
        current = {}
        for key, item in row["files"].items():
            require(item.get("file") == row["step"] + "-" + key + ".bin"
                    and item in files, "attempt-review preservation file binding")
            current[key] = retained[item["file"]]
        if not before: before = current
        require(current["record"] == current["record_backup"] == ranking_bytes(),
                "attempt-review pre-existing fixed record changed")
        if row["step"] in ("finished", "saved", "completed_return", "reopened", "prepared_return"):
            require(current == before, "attempt-review wrote history before explicit exercise Start")
        else:
            exercise_history(before["summary"], current["summary"])
            if after_exercise is None: after_exercise = current["summary"]
            require(current["summary"] == after_exercise,
                    "attempt-review changed the completed local exercise after return/delete")
    rows = summary(before["summary"])
    require(len(rows) == 1, "attempt-review expected one real local summary")
    fields = rows[0]["fields"]
    require(fields[2:5] == ["Пьеса", "Завершено", "100"] and fields[12] == "8"
            and fields[7] == digest(adaptive_plan(adaptive_binding(False)))
            and fields[8:12] == ["0", "238140", "0", "1"]
            and sum(map(int, fields[13:16])) == 6 and fields[16:18] == ["2", "0"],
            "attempt-review completed summary differs")
    score = detail["snapshot"]["score"]
    require(fields[1] == detail["title"] and list(map(int, fields[13:18])) == score["results"]
            and int(fields[18]) == score["points"] and int(fields[19]) == score["best_combo"],
            "attempt-review detail differs from independently retained summary")
    commands, owners, snapshots, actions = verify_transcript(root, report)
    require(actions == expected_actions(), "attempt-review visible action route differs")
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == [row[0] for row in STAGES],
            "attempt-review observed state coverage")
    require([row.get("command") for row in observations] == sorted({row.get("command") for row in observations}),
            "attempt-review observation order")
    by_step, displayed, project_revisions = {}, set(), {}
    full_digest = digest(raw)
    for row, (step, label, page, phase) in zip(observations, STAGES):
        ordinal = row.get("command")
        require(type(ordinal) is int and ordinal in snapshots and owners[ordinal]["label"] == label
                and row.get("process") == label and row.get("pid") == owners[ordinal]["pid"]
                and row.get("hwnd") == owners[ordinal]["hwnd"]
                and commands[ordinal-1]["label"].startswith(step + "_snapshot_"),
                "attempt-review observation owner/reply")
        nodes = snapshots[ordinal]
        geometry(nodes)
        values, review = row.get("values", {}), row.get("review", {})
        require(set(values) == {str(key) for key in METRICS}
                and all(type(value) is int for value in values.values())
                and values["43"] == 0 and values["70"] == 9 and values["29"] == 0
                and values["315"] == 0
                and values["690"] == 0 and values["695"] == 3 and values["697"] == 1,
                "attempt-review document/transport values")
        require(row.get("phase") == phase and set(review) == {str(key) for key in REVIEW_KEYS}
                and all(type(value) is int for value in review.values())
                and review["0"] == page and review["1"] == 0,
                "attempt-review loaded view state")
        require(review["14"] == int(page == 4), "attempt-review borrowed exercise ownership")
        require(review["17"] == review["18"] == 0 and review["19"] >= 0,
                "attempt-review changed the source or left a completed exercise active")
        project_revisions.setdefault(label, review["19"])
        require(review["19"] == project_revisions[label],
                "attempt-review changed the opened project revision")
        require((review["15"] > 0) if page == 4 else review["15"] == 0,
                "attempt-review missing or leaked exercise visit identity")
        if page == 4:
            completed = step == "exercise_finished"
            require(values["0"] == (35280 if completed else 0)
                    and values["1"] == values["2"] == values["3"] == 0
                    and values["7"] == values["20"] == (2 if completed else 0)
                    and values["8"] == 2 and values["5"] == values["18"] == 100
                    and values["14"] == 176400 and values["15"] == 211680
                    and values["12"] == (3 if completed else 2),
                    "attempt-review selected exercise score/range/transport differs")
            require(nodes.get("review.return", {}).get("enabled") is True,
                    "attempt-review idle exercise cannot return to its retained detail")
            if not completed:
                require(nodes.get("lesson.command.13", {}).get("enabled") is True,
                        "attempt-review prepared exercise lacks explicit Start")
            require(all(not nodes.get(name, {}).get("enabled", False) for name in
                        ("review.save", "review.delete", "lesson.command.1793", "lesson.command.1795")),
                    "attempt-review borrowed exercise exposed historical mutation")
        elif label == "record" and step != "record_ready":
            require(values["1"] == 6 and values["2"] == 0 and values["7"] == 2
                    and values["8"] == values["20"] == 8 and values["3"] == int(fields[18]),
                    "attempt-review changed completed session")
        else:
            require(all(values[key] == 0 for key in ("0", "1", "2", "3", "7", "20")),
                    "attempt-review replayed or resumed old session")
        if page in (2, 3, 4):
            observed_digest = b"".join((review[str(key)] & ((1 << 64) - 1)).to_bytes(8, "little")
                                       for key in range(6, 10)).hex()
            identity = (review["10"] & ((1 << 64) - 1)) | ((review["11"] & ((1 << 64) - 1)) << 64)
            require(observed_digest == full_digest and identity == detail["id"]
                    and review["2"] == len(detail["snapshot"]["events"])
                    and review["3"] == int(label != "changed")
                    and review["12"] == 0 and review["13"] == problem_count,
                    "attempt-review displayed detail/context differs")
            if page != 4:
                require(nodes["review.context"]["name"] == (
                    "Другая версия партии или профиль ввода · только просмотр, без применения к текущей партии"
                    if label == "changed" else
                    "Версия партии и профиль ввода совпадают · сохранённая попытка только для просмотра")
                    and nodes["review.summary"]["name"] ==
                    "Завершено · 100% · попадания 6 из 8 · пропуски 2 · лишние 0 · событий 8",
                        "attempt-review visible historical context/summary differs")
            if page == 2:
                cursor = (int(step.removeprefix("reopen_event_")) if step.startswith("reopen_event_")
                          else 7 if step in ("exercise_returned", "exercise_play_returned") else 0)
                require(review["5"] == cursor and nodes.get("review.current", {}).get("enabled") is True,
                        "attempt-review visible historical cursor/current action")
                start = min(max(cursor - 1, 0), 5)
                indexes = list(range(start, start + 3))
                require({key for key in nodes if key.startswith("review.event.")} ==
                        {f"review.event.{index}" for index in indexes}, "attempt-review visible event coverage")
                for index in indexes:
                    event = detail["snapshot"]["events"][index]
                    node = nodes[f"review.event.{index}"]
                    require(node["name"] == event_name(event) and node.get("help") == event_help(event)
                            and node["control_type"] == 50020 and not node["offscreen"]
                            and node["patterns"] == [], "attempt-review displayed exact event differs")
                    if label == "reopen": displayed.add(index)
                require(nodes["review.event-previous"]["enabled"] == (cursor > 0)
                        and nodes["review.event-next"]["enabled"] == (cursor < 7),
                        "attempt-review visible event navigation boundary")
                require(nodes.get("review.repeat", {}).get("enabled") == (label != "changed")
                        and not nodes.get("review.problem.previous", {}).get("enabled", False)
                        and nodes.get("review.problem.next", {}).get("enabled", False) == (problem_count > 1),
                        "attempt-review selected problem repeat/context boundary")
                problem = nodes.get("review.problem.0", {})
                require(problem.get("help") == "problem=0;start_frame=176400;end_frame=211680;bar=none"
                        and problem.get("control_type") == 50020 and not problem.get("offscreen", True)
                        and problem.get("patterns") == [],
                        "attempt-review visible problem does not describe the selected original range")
            elif page == 3:
                require(nodes.get("review.confirm-delete", {}).get("enabled") is True
                        and nodes.get("review.cancel-delete", {}).get("enabled") is True
                        and nodes["review.delete-confirmation"]["name"] ==
                        "Удалить события только этой попытки? Сводка и фиксированные рекорды останутся",
                        "attempt-review explicit selected deletion confirmation")
        if page == 1:
            require(review["4"] == int(step != "deleted_list")
                    and nodes["review.open"]["enabled"] == (step != "deleted_list"),
                    "attempt-review saved list ownership/count")
            if step != "deleted_list":
                item = nodes["review.item.0"]
                require(re.fullmatch(r"[0-9]{2}\.[0-9]{2}\.[0-9]{4}   [0-9]{2}:[0-9]{2}:[0-9]{2} · "
                                     + re.escape(detail["title"]), item["name"])
                        and item["help"] == "Завершено · 8 музыкальных событий · 6 попаданий",
                        "attempt-review selected saved title/date/result")
        if step == "deleted_list":
            require(review["4"] == 0 and "review.item.0" not in nodes
                    and report.get("remaining_details") == [], "attempt-review selected detail remains after deletion")
        by_step[step] = (row, nodes)
    save_readiness(commands, snapshots, by_step["live_review"][0]["command"],
                   by_step["record_saved_ready"][0]["command"])
    require(displayed == set(range(8)), "attempt-review reopened UI did not expose every saved event")
    require(by_step["completed_exercise_returned"][0]["values"] == by_step["saved_detail"][0]["values"]
            and by_step["completed_exercise_returned"][0]["review"] == by_step["saved_detail"][0]["review"],
            "saved exercise did not restore the exact completed Player/Session/detail state")
    for step in ("exercise_returned", "exercise_play_returned"):
        require(by_step[step][0]["values"] == by_step["reopen_event_7"][0]["values"]
                and by_step[step][0]["review"] == by_step["reopen_event_7"][0]["review"],
                "saved exercise did not restore the exact ready Player/Session/detail state: " + step)
    require(by_step["exercise_play_setup"][0]["review"]["15"] ==
            by_step["exercise_finished"][0]["review"]["15"]
            and by_step["exercise_setup"][0]["review"]["15"] !=
            by_step["exercise_play_setup"][0]["review"]["15"],
            "attempt-review exercise owner changed while playing or reused a closed visit")
    record_owner = report["processes"][0]
    strikes = report.get("strikes", [])
    require(len(strikes) == len(HIT_TIMES), "attempt-review short owned input count")
    for item, milliseconds in zip(strikes, HIT_TIMES):
        require(item.get("pid") == record_owner["pid"] and item.get("hwnd") == record_owner["hwnd"]
                and item.get("key") == 0x51 and item.get("planned_ms") == milliseconds
                and item.get("scan") == 16 and item.get("keydown_lparam") == 1 | (16 << 16)
                and item.get("keyup_lparam") == 1 | (16 << 16) | (1 << 30) | (1 << 31)
                and item.get("physical") is False and item.get("message") == "WM_KEYDOWN/WM_KEYUP"
                and type(item.get("before_frame")) is int and type(item.get("after_frame")) is int
                and milliseconds*441//10 <= item["before_frame"] <= item["after_frame"]
                and item["after_frame"] <= (milliseconds+100)*441//10,
                "attempt-review real-clock input binding")
    fixture_contract(detail, strikes)
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(FRAMES), "attempt-review native frames")
    frame_steps = ("live_review", "saved_detail", "completed_exercise_returned", "reopen_event_7", "exercise_setup",
                   "exercise_finished", "exercise_play_returned", "changed_detail", "delete_confirm")
    for item, step in zip(captures, frame_steps):
        observed, _ = by_step[step]
        require(item.get("step") == step and item.get("command") == observed["command"]
                and item.get("pid") == observed["pid"] and item.get("hwnd") == observed["hwnd"]
                and (item.get("width"), item.get("height")) == SIZE and item.get("dpi") == 96
                and item.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "attempt-review frame owner/state")
        _, _, rgb = png_pixels(checked(root, item), SIZE)
        colors = len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3])))
        require(colors >= 8 and colors == item.get("colors"), "attempt-review blank/stale frame")
    return dict(schema=SCHEMA, passed=True, commit=commit, exe_sha256=report["exe_sha256"],
                bank_sha256=report["bank_sha256"], main_window_bound=main_bound, origin=report["origin"],
                observations=len(observations), commands=len(commands), frames=len(captures), clean_exits=3,
                event_count=len(detail["snapshot"]["events"]), detail_sha256=full_digest,
                summary_sha256=digest(before["summary"]), ranking_sha256=digest(before["record"]),
                exercise_summary_sha256=digest(after_exercise), local_exercise_records=1,
                exercise_prepared_without_autoplay=True, original_event_cursor_restored=True,
                saved_action_ready_observed=True, receipt_sha256=digest(path.read_bytes()))


def encode_test_detail(detail):
    """Mutation helper for reader tests only; never used to save product data."""
    p, s = detail["snapshot"]["plan"], detail["snapshot"]
    plan = bytearray(b"PNRPLAN1" + struct.pack("<IQQQ5BdQ", RATE, p["source_duration"], p["start"], p["end"],
        p["speed"], p["ceiling"], p["level"], p["mode"], int(p["virtual_keys"]) | int(p["hints"]) << 1,
        p["offset_ms"], p["timing_identity"]))
    plan += struct.pack("<I", len(p["targets"]))
    for target in p["targets"]:
        plan += struct.pack("<QBQQB", target["id"], target["pitch"], target["start"], target["end"], target["human"])
    plan += struct.pack("<I", len(p["mapping"]))
    for index in p["mapping"]: plan += struct.pack("<I", index)
    plan += struct.pack("<I", len(p["windows"]))
    for window in p["windows"]: plan += struct.pack("<QQI", window["start"], window["end"], window["bar"] or 0)
    plan += struct.pack("<I", len(p["phrases"]))
    for phrase in p["phrases"]: plan += struct.pack("<IIB", phrase["start"], phrase["end"], phrase["level"])
    title = detail["title"].encode("utf-8")
    signed = p["mode"] in (4, 5) or s.get("reached_before_source") is not None or any(
        event.get("actual_before_source") is not None for event in s["events"])
    magic = (b"PNREVIEW4" if p["mode"] == 5 else b"PNREVIEW3" if p["mode"] == 4
             else b"PNREVIEW2" if signed else b"PNREVIEW1")
    data = bytearray(magic + detail["id"].to_bytes(16, "little")
        + struct.pack("<QH", detail["created_ms"], len(title)) + title)
    data += b"".join(detail["context"][key] for key in ("source", "project", "input"))
    data += struct.pack("<I", len(plan)) + plan
    score = s["score"]
    data += struct.pack("<BQ", s["outcome"], s["reached_frame"])
    if signed:
        data += struct.pack("<Q", s.get("reached_before_source") or 0)
    data += struct.pack("<qQQ5II", score["points"], score["combo"],
                        score["best_combo"], *score["results"], len(s["events"]))
    fields = ("attack_id", "expected_frame", "actual_frame", "expected_pitch", "actual_pitch", "error_ms")
    for event in s["events"]:
        flags = sum(1 << bit for bit, key in enumerate(fields) if event[key] is not None)
        if event.get("actual_before_source") is not None:
            flags |= 64
        data += struct.pack("<QBB", event["id"], event["grade"], flags)
        for key, fmt in zip((*fields[:3], "actual_before_source", *fields[3:]), ("Q", "Q", "Q", "Q", "B", "B", "d")):
            if event.get(key) is not None: data += struct.pack("<" + fmt, event[key])
    return bytes(data) + sha256(data).digest()


def encode_test_summary(rows):
    """Independent test payloads only; product history is never written here."""
    data = bytearray(b"PNLEARN1")
    for row in rows:
        require(len(row["fields"]) == 23, "summary test fixture field count")
        data += row["id"].to_bytes(16, "little")
        for value in row["fields"]:
            raw = value.encode("utf-8")
            data += struct.pack("<H", len(raw)) + raw
    return bytes(data) + sha256(data).digest()


def negative_controls(path, exe, bank, commit):
    """Try rehashed mutations of a verified receipt in separate temporary copies."""
    path = Path(path)
    if path.name != "check.json": path /= "check.json"
    verify(path, exe, bank, commit)
    original = parse_json(path.read_bytes())
    origin_row = original["parent_proof"] if original["main_window_bound"] else original["focused_inputs"]
    rows = [origin_row, original["transcript"], *original["files"], *original["captures"]]
    files = {row["file"]: checked(path.parent, row) for row in rows}
    adaptive_cases = {"adaptive_" + name: raw for name, raw in adaptive_mutations().items()}
    cases = ("physical_claim", "foreign_owner", "loaded_digest", "changed_context_as_exact",
             "replayed_live_session", "changed_saved_context", "changed_summary", "changed_ranking",
             "wrong_visible_event", "skipped_delete_confirmation", "wrong_capture", "missing_source", "wrong_origin",
             "exercise_autoplay", "exercise_wrong_range", "exercise_return_score", "exercise_return_cursor",
             "exercise_wrong_owner", "exercise_source_dirty", "exercise_source_revision", "exercise_changed_history",
             "overlapping_return_hud", "missing_save_readiness", "disabled_saved_action", "offscreen_saved_action",
             "stale_save_readiness", "unfinished_save_status", "saved_action_without_invoke", *adaptive_cases)
    result = []
    with tempfile.TemporaryDirectory(prefix="pianino-attempt-review-negative-") as directory:
        for case in cases:
            root = Path(directory) / case; root.mkdir()
            for name, raw in files.items(): (root / name).write_bytes(raw)
            report = copy.deepcopy(original)
            observations = {row["step"]: row for row in report["observations"]}

            def replace(row, raw):
                (root / row["file"]).write_bytes(raw)
                row.update(bytes=len(raw), sha256=digest(raw))

            def replace_retained(name, raw):
                for row in report["files"]:
                    if row["file"] == name: replace(row, raw)
                for saved in report["preservation"]:
                    for row in saved["files"].values():
                        if row["file"] == name: row.update(bytes=len(raw), sha256=digest(raw))

            if case == "physical_claim": report["physical_input"] = True
            elif case == "foreign_owner": observations["reopen_detail"]["hwnd"] += 1
            elif case == "loaded_digest": observations["reopen_detail"]["review"]["6"] ^= 1
            elif case == "changed_context_as_exact": observations["changed_detail"]["review"]["3"] = 1
            elif case == "replayed_live_session": observations["reopen_detail"]["values"]["1"] = 6
            elif case == "changed_saved_context":
                detail = decode_detail(files["saved-detail.pnreview"])
                detail["context"]["source"] = sha256(fixture_bytes(True)).digest()
                replacement = encode_test_detail(detail)
                for name in ("saved-detail.pnreview", "reopened-detail.pnreview", "exercise-detail.pnreview",
                             "mismatch-detail.pnreview", "cancelled-detail.pnreview"):
                    replace_retained(name, replacement)
            elif case == "changed_summary":
                raw = bytearray(files["deleted-summary.bin"][:-32]); raw[26] ^= 1
                replace_retained("deleted-summary.bin", bytes(raw) + sha256(raw).digest())
            elif case == "changed_ranking":
                altered = dict(entry(73), Song="Другой сохранённый рекорд")
                replacement = encoded([altered], [altered])
                replace_retained("deleted-record.bin", replacement)
                replace_retained("deleted-record_backup.bin", replacement)
            elif case in adaptive_cases:
                altered = summary(files["exercise_finished-summary.bin"])
                altered[1]["fields"][7] = digest(adaptive_cases[case])
                replacement = encode_test_summary(altered)
                for stage in ("exercise_finished", "exercise_returned", "mismatch", "deleted"):
                    replace_retained(stage + "-summary.bin", replacement)
            elif case == "wrong_visible_event":
                ordinal = observations["reopen_event_7"]["command"]
                lines = files[report["transcript"]["file"]].splitlines(keepends=True)
                response = parse_json(lines[ordinal])
                node = next(row for row in response["result"]["nodes"] if row["automation_id"] == "review.event.7")
                node["help"] += ";changed=true"
                lines[ordinal] = (json.dumps(response, ensure_ascii=False) + "\n").encode("utf-8")
                report["commands"][ordinal - 1].update(response_bytes=len(lines[ordinal]), response_sha256=digest(lines[ordinal]))
                replace(report["transcript"], b"".join(lines))
            elif case == "skipped_delete_confirmation":
                next(row for row in report["commands"] if row["label"] == "delete_confirm_action")["request"]["id"] = "review.delete"
            elif case == "wrong_capture": report["captures"][2]["command"] += 1
            elif case == "missing_source": report["source_files"].pop()
            elif case == "wrong_origin": report["main_window_bound"] = not report["main_window_bound"]
            elif case == "exercise_autoplay": observations["exercise_setup"]["values"]["0"] = 1
            elif case == "exercise_wrong_range": observations["exercise_setup"]["values"]["14"] += 1
            elif case == "exercise_return_score": observations["completed_exercise_returned"]["values"]["3"] += 1
            elif case == "exercise_return_cursor": observations["exercise_play_returned"]["review"]["5"] = 0
            elif case == "exercise_wrong_owner": observations["exercise_finished"]["review"]["15"] += 1
            elif case == "exercise_source_dirty": observations["exercise_setup"]["review"]["18"] = 1
            elif case == "exercise_source_revision": observations["exercise_setup"]["review"]["19"] += 1
            elif case == "exercise_changed_history":
                altered = summary(files["exercise_finished-summary.bin"])
                altered[1]["fields"][8] = "176401"
                replacement = encode_test_summary(altered)
                for stage in ("exercise_finished", "exercise_returned", "mismatch", "deleted"):
                    replace_retained(stage + "-summary.bin", replacement)
            elif case == "overlapping_return_hud":
                ordinal = observations["exercise_finished"]["command"]
                lines = files[report["transcript"]["file"]].splitlines(keepends=True)
                response = parse_json(lines[ordinal])
                nodes = {row["automation_id"]: row for row in response["result"]["nodes"]}
                x, y, _, _ = nodes["review.return"]["bounds"]
                nodes["studio.hud"]["bounds"] = [x, y, 68, 36]
                lines[ordinal] = (json.dumps(response, ensure_ascii=False) + "\n").encode("utf-8")
                report["commands"][ordinal - 1].update(response_bytes=len(lines[ordinal]), response_sha256=digest(lines[ordinal]))
                replace(report["transcript"], b"".join(lines))
            elif case == "missing_save_readiness":
                report["observations"].remove(observations["record_saved_ready"])
            elif case in ("disabled_saved_action", "offscreen_saved_action", "stale_save_readiness",
                          "unfinished_save_status", "saved_action_without_invoke"):
                ordinal = observations["record_saved_ready"]["command"]
                lines = files[report["transcript"]["file"]].splitlines(keepends=True)
                response = parse_json(lines[ordinal])
                nodes = {row["automation_id"]: row for row in response["result"]["nodes"]}
                if case == "disabled_saved_action": nodes["review.saved"]["enabled"] = False
                elif case == "offscreen_saved_action": nodes["review.saved"]["offscreen"] = True
                elif case == "unfinished_save_status": nodes["screen.status"]["name"] = "Сохраняем выбранный разбор…"
                elif case == "saved_action_without_invoke": nodes["review.saved"]["patterns"] = []
                else:
                    earlier = parse_json(lines[observations["live_review"]["command"]])
                    old = next(row for row in earlier["result"]["nodes"] if row["automation_id"] == "review.saved")
                    nodes["review.saved"]["runtime_id"] = old["runtime_id"]
                lines[ordinal] = (json.dumps(response, ensure_ascii=False) + "\n").encode("utf-8")
                report["commands"][ordinal - 1].update(response_bytes=len(lines[ordinal]), response_sha256=digest(lines[ordinal]))
                replace(report["transcript"], b"".join(lines))
            (root / "check.json").write_text(json.dumps(report, ensure_ascii=False) + "\n", encoding="utf-8")
            try: verify(root, exe, bank, commit)
            except ValueError as error: result.append(dict(case=case, refused=True, reason=str(error)))
            else: raise ValueError("attempt-review reader accepted negative control: " + case)
    return result


def self_test():
    # The golden payload was emitted by the Rust Session and Detail::encode,
    # not by this Python helper. Its identities/time are explicitly synthetic.
    raw = (ROOT / SELF_FIXTURE).read_bytes()
    require(digest(raw) == "635688bbe0997df1b7aed6dac8e45129f070524053ec626a85a74526272874f1",
            "attempt-review synthetic Rust golden fixture changed")
    detail = decode_detail(raw)
    fixture_contract(detail)
    require(detail["id"] == 1 and detail["created_ms"] == 1709164800000
            and detail["title"] == "Attempt review" and encode_test_detail(detail) == raw,
            "attempt-review Rust/Python fixture interoperability")
    require([event["actual_frame"] for event in detail["snapshot"]["events"][:6]] ==
            [ms * RATE // 1000 for ms in HIT_TIMES], "attempt-review golden musical clock")
    rejected = []

    def refuse(name, payload, fixture=False):
        try:
            value = decode_detail(payload)
            if fixture: fixture_contract(value)
        except ValueError: rejected.append(name)
        else: raise ValueError("attempt-review self-test accepted: " + name)

    for count in (0, 1, 8, 9, 32, 41, 128, len(raw) - 33, len(raw) - 1):
        refuse("truncated_" + str(count), raw[:count])
    damaged = bytearray(raw); damaged[-1] ^= 1
    refuse("checksum", bytes(damaged))
    extra = raw[:-32] + b"\0"
    refuse("trailing_payload", extra + sha256(extra).digest())
    cases = ("zero_id", "control_title", "empty_context", "unknown_outcome", "unknown_mode", "unknown_grade",
             "out_of_range", "unknown_speed", "invalid_mapping", "duplicate_target", "window_gap", "phrase_gap",
             "unassigned_hit", "duplicate_event", "duplicate_attack", "wrong_expected_pitch", "wrong_expected_frame",
             "future_actual_frame", "nonfinite_error", "wrong_error", "wrong_grade", "miss_with_input", "wrong_score",
             "incomplete_finish", "changed_fixture_source", "changed_fixture_input")
    for case in cases:
        value = copy.deepcopy(detail)
        p, s = value["snapshot"]["plan"], value["snapshot"]
        e = s["events"]
        if case == "zero_id": value["id"] = 0
        elif case == "control_title": value["title"] += "\0"
        elif case == "empty_context": value["context"]["project"] = bytes(32)
        elif case == "unknown_outcome": s["outcome"] = 0
        elif case == "unknown_mode": p["mode"] = 0
        elif case == "unknown_grade": e[0]["grade"] = 5
        elif case == "out_of_range": p["end"] += 1
        elif case == "unknown_speed": p["speed"] = 99
        elif case == "invalid_mapping": p["mapping"][1] = 250_000
        elif case == "duplicate_target": p["targets"][2]["id"] = 1
        elif case == "window_gap": p["windows"][1]["start"] += 1
        elif case == "phrase_gap": p["phrases"][0]["start"] = 1
        elif case == "unassigned_hit": p["targets"][1]["human"] = False
        elif case == "duplicate_event": e[1]["id"] = 1
        elif case == "duplicate_attack": e[1]["attack_id"] = 1
        elif case == "wrong_expected_pitch": e[0]["expected_pitch"] += 1
        elif case == "wrong_expected_frame": e[0]["expected_frame"] += 1
        elif case == "future_actual_frame": e[0]["actual_frame"] = s["reached_frame"] + 1
        elif case == "nonfinite_error": e[0]["error_ms"] = float("nan")
        elif case == "wrong_error": e[0]["error_ms"] += 1
        elif case == "wrong_grade": e[0]["grade"] = 1
        elif case == "miss_with_input": e[7]["actual_frame"] = e[7]["expected_frame"]
        elif case == "wrong_score": s["score"]["points"] += 1
        elif case == "incomplete_finish": s["events"].pop(); s["score"]["results"][3] -= 1
        elif case == "changed_fixture_source": value["context"]["source"] = sha256(fixture_bytes(True)).digest()
        elif case == "changed_fixture_input": value["context"]["input"] = sha256(b"other input").digest()
        refuse(case, encode_test_detail(value), fixture=case.startswith("changed_fixture_"))
    require(event_name(detail["snapshot"]["events"][-1]) == "00:04.7 · Пропуск · ожидалось C4 · сыграно —"
            and "actual_frame=none" in event_help(detail["snapshot"]["events"][-1]),
            "attempt-review accessible miss fields")
    # The historical v1 row remains intact while the new v2 local clip binds
    # its project, exact input, absent calibration, hints and final assignment.
    old = dict(id=1709164800000000000, fields=["1709164800000", "Attempt review", "Пьеса", "Завершено",
        "100", "Лёгкий", "Лёгкий", "c572c54b57c09519e86625c9e0fbd3d0a941cf054d70bc9a5dc8d3e8a772da34", "0", "238140", "0", "1", "8", "6", "0", "0",
        "2", "0", "600", "6", "75.00", "C", "original summary"])
    new = dict(id=1709164801000000000, fields=["1709164801000", "Attempt review", "Отрезок", "Завершено",
        "100", "Лёгкий", "Лёгкий", "ce7bfa2b8ae648b70d8908c53e9228463c6ba7bb4c6f4df8af941f85bd958075",
        "176400", "211680", "0", "1", "2", "0", "0", "0", "2", "0", "0", "0", "0.00", "D", ""])
    before, after = encode_test_summary([old]), encode_test_summary([old, new])
    require(summary(before) == [old] and after[:len(before)-32] == before[:-32],
            "v2 append changed the legacy PNLEARN1 row bytes")
    require(digest(adaptive_plan(adaptive_binding(False))) ==
            "068385c050d12760b51ea34f78f8c43fe8bb5b6732a6c61e7fb0751fc4729b8b",
            "whole-song v2 identity fixture differs")
    # Encoding vectors only: these identities do not certify any equipment.
    timing_vectors = (
        ((0, 7), (0.0, 7), "462c18f7317664dcc08a863584d8c572318a74fc6e4d0105f83a00e90cb7774d"),
        ((0, 8), (0.0, 7), "a1ca1c5f3faad773051cf3cb4adb40afd40e37c30b83dad809accd045d1836c8"),
        ((1, 7), (0.0, 7), "a2b3d973bb4e2ab19f9a82306c9eb619e7281ede850775c112b27a19bea44c4d"),
        ((0, 7), (0.0, 8), "e42f0d84013c6bc4e815d55f8ddc3e85bd936bb86d08a1d9bc6175f344bcfc95"),
        ((125, 7), (-12.3456789, 7), "14301f5bb8dac1946b953cfedf6af345a28f80a84a1184c206f0c0b4b61f00ee"),
        ((125, 7), (0.0, 0), "b544908eafceb4a5e77bebf3ca426fbc7a40124ed0e810f466c93ff45c80be00"),
    )
    for selected, applied, expected in timing_vectors:
        binding = adaptive_binding()
        binding.update(calibration=selected, timing=applied)
        require(digest(adaptive_plan(binding)) == expected, "exact selected/applied timing identity vector differs")
    require(exercise_history(before, after) == new, "exercise summary independent positive fixture")
    adaptive_cases = adaptive_mutations()
    for name, raw_plan in adaptive_cases.items():
        altered = copy.deepcopy([old, new])
        altered[1]["fields"][7] = digest(raw_plan)
        try: exercise_history(before, encode_test_summary(altered))
        except ValueError: rejected.append("adaptive_" + name)
        else: raise ValueError("exercise history accepted changed binding: " + name)
    history_cases = ("lost_original", "rewritten_original", "duplicate_id", "extra_record", "wrong_plan",
                     "wrong_start", "wrong_end", "wrong_speed", "wrong_hits", "wrong_misses", "wrong_points",
                     "wrong_rank", "wrong_timestamp", "noncanonical_timestamp", "different_title", "wrong_message")
    for case in history_cases:
        altered = copy.deepcopy([old, new])
        fields = altered[1]["fields"]
        if case == "lost_original": altered.pop(0)
        elif case == "rewritten_original": altered[0]["fields"][18] = "601"
        elif case == "duplicate_id": altered[1]["id"] = old["id"]
        elif case == "extra_record": altered.append(copy.deepcopy(new))
        else:
            index, value = {"wrong_plan": (7, "0" * 64), "wrong_start": (8, "176401"),
                "wrong_end": (9, "211681"), "wrong_speed": (4, "85"), "wrong_hits": (13, "1"),
                "wrong_misses": (16, "1"), "wrong_points": (18, "100"), "wrong_rank": (21, "C"),
                "wrong_timestamp": (0, "1709164801001"), "noncanonical_timestamp": (0, "01709164801000"),
                "different_title": (1, "Other composition"), "wrong_message": (22, "Other failure")}[case]
            fields[index] = value
        try: exercise_history(before, encode_test_summary(altered))
        except ValueError: rejected.append("exercise_" + case)
        else: raise ValueError("exercise history accepted: " + case)
    # Literal retained native geometry: 880x520 client at screen (28, 51).
    # The visible long Return must not cover any part of the adjacent HUD.
    nodes = {
        "pianino.studio": dict(bounds=[28, 51, 880, 520], offscreen=False, control_type=50033),
        "review.return": dict(bounds=[628, 140, 244, 35], offscreen=False, control_type=50000, enabled=True),
        "studio.hud": dict(bounds=[547, 139, 68, 36], offscreen=False, control_type=50002, enabled=True),
    }
    geometry(nodes)
    for enabled in (True, False):
        altered = copy.deepcopy(nodes)
        altered["studio.hud"].update(bounds=[597, 139, 68, 36], enabled=enabled)
        try: geometry(altered)
        except ValueError: rejected.append("overlapping_return_hud_" + str(enabled).lower())
        else: raise ValueError("attempt-review accepted the retained Return/HUD overlap")
    # The old controller could see busy=0 before the queued Save began and a
    # file after the worker wrote it. A separate live read must show the new,
    # completed save generation before exactly one Saved action is invoked.
    before = {"review.saved": dict(automation_id="review.saved", control_type=50000,
        enabled=True, offscreen=False, patterns=[10000], runtime_id=[42, 123, 4, 42])}
    ready = copy.deepcopy(before)
    ready["review.saved"]["runtime_id"] = [42, 123, 4, 58]
    ready["screen.status"] = dict(name="Разбор сохранён. Он доступен после повторного открытия",
        control_type=50020, offscreen=False)
    route = [dict(ordinal=1, label="live_review_snapshot_0", request=dict(op="snapshot")),
        dict(ordinal=2, label="save_details", request=dict(op="invoke", id="review.save")),
        dict(ordinal=3, label="record_saved_ready_snapshot_0", request=dict(op="snapshot")),
        dict(ordinal=4, label="record_saved", request=dict(op="invoke", id="review.saved"))]
    save_readiness(route, {1: before, 3: ready}, 1, 3)
    readiness_cases = ("missing_button", "disabled", "offscreen", "wrong_role", "missing_invoke",
                       "unfinished_status", "old_generation", "before_save", "after_open", "action_after_read")
    for case in readiness_cases:
        commands, observed, ordinal = copy.deepcopy(route), {1: before, 3: copy.deepcopy(ready)}, 3
        node = observed[3]["review.saved"]
        if case == "missing_button": observed[3].pop("review.saved")
        elif case == "disabled": node["enabled"] = False
        elif case == "offscreen": node["offscreen"] = True
        elif case == "wrong_role": node["control_type"] = 50020
        elif case == "missing_invoke": node["patterns"] = []
        elif case == "unfinished_status": observed[3]["screen.status"]["name"] = "Сохраняем выбранный разбор…"
        elif case == "old_generation": node["runtime_id"] = before["review.saved"]["runtime_id"]
        elif case == "before_save": ordinal = 1
        elif case == "after_open": ordinal = 4; observed[4] = observed[3]
        elif case == "action_after_read":
            commands[-1]["ordinal"] = 5
            commands.insert(3, dict(ordinal=4, label="another_action", request=dict(op="invoke", id="review.save")))
        try: save_readiness(commands, observed, 1, ordinal)
        except ValueError: rejected.append("save_readiness_" + case)
        else: raise ValueError("attempt-review accepted premature saved action: " + case)
    return dict(schema=SCHEMA, self_test=True, passed=True, native_window=False,
                fixture_bytes=len(raw), fixture_sha256=digest(raw), event_count=8,
                exercise_history_negatives=len(history_cases), geometry_negatives=2,
                adaptive_binding_negatives=len(adaptive_cases), legacy_summary_preserved=True,
                adaptive_timing_vectors=len(timing_vectors),
                save_readiness_negatives=len(readiness_cases),
                rejected=len(rejected), negative_controls=rejected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="*")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--require-main-window", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        require(not args.paths, "attempt-review self-test does not execute a PE")
        result = self_test()
    else:
        require(len(args.paths) == 4, "usage: attempt_review_receipt.py ROOTDIR EXE BANK COMMIT")
        result = verify(*args.paths, require_main_window=args.require_main_window)
        if args.negative_controls: result["negative_controls"] = negative_controls(*args.paths)
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
