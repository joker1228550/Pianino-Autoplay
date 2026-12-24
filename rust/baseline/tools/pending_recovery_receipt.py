"""Independent, bounded readback of three real pending-edit recovery routes.

The native fixture is the existing two-note/two-MIDI-track legacy document.
This reader checks its exact PN01 base, PN09 operation, session/version bytes,
UIA replies and owned-process lifetimes without executing the Windows binary.
"""
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import sys

from accessibility_receipt import parse_json, require, tree
from import_ui_barrier import validate_retry
from accessibility_versions_fixture import decode_version
from browser_receipt import png_pixels
from draft_profile_native_receipt import (FLAGS, checked, fixture, inventory,
                                          sources as profile_sources)
from draft_profile_receipt import inspect_package
from draft_recovery_receipt import session_pin
from legacy_recovery_fixture import sources as legacy_sources

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.pending-recovery.native.v1"
SUBDIR = "pending-recovery"
KINDS = ("note", "batch", "tracks")
METRICS = (0, 30, 31, 33, 37, 38, 39, 40, 41, 42, 43, 60, 61, 63,
           64, 65, 66, 67, 68, 69, 70, 71, 72, 74, 76, 77, 180, 181,
           184, 185, 186, 187, 188, 189, 281, 282, 283, 284, 285,
           315, 880, 885, 886, 887, 890)


def digest(raw):
    return sha256(raw).hexdigest()


def sources():
    extra = ["pending_recovery_window.py", "pending_recovery_receipt.py",
             "draft_recovery_receipt.py", "package_portable.py"]
    return tuple(dict.fromkeys((*profile_sources(),
        *("rust/baseline/tools/" + name for name in extra),
        "rust/fixtures/t08-tail.autoplay", "rust/fixtures/t05-streams.autoplay",
        ".github/workflows/pianino-draft-transfer-focused.yml",
        ".github/workflows/pianino-rust3187-reference.yml")))


def base_project(raw):
    require(92 <= len(raw) <= 8192 and raw[:12] == b"PNPROJ01NOTE"
            and raw[-32:] == sha256(raw[:-32]).digest(), "pending fixture applied base envelope")
    version, name_len, size, edits = struct.unpack_from("<4I", raw, 12)
    original = legacy_sources()["active"]
    require(version == 1 and edits == 0 and 0 < name_len <= 1024
            and len(raw) == 92 + name_len + size and raw[60 + name_len:-32] == original
            and raw[28:60] == sha256(original).digest(), "pending fixture changed applied source")
    name = raw[60:60 + name_len].decode("utf-8")
    require(name not in ("", ".", "..") and not any(c in name for c in "/\\:")
            and all(ord(c) >= 32 for c in name), "pending fixture basename")
    return dict(sha256=digest(raw), original_sha256=digest(original), name=name)


def pending(raw, expected_kind=None):
    require(type(raw) is bytes and 160 <= len(raw) <= 16384
            and raw[:12] == b"PNPROJ09EDIT" and raw[-32:] == sha256(raw[:-32]).digest(),
            "pending envelope/signature/bound")
    schema, base_len, state_len, reserved = struct.unpack_from("<4I", raw, 12)
    require(schema == 1 and reserved == 0 and 92 <= base_len <= 8192
            and 10 <= state_len <= 1024 and len(raw) == 124 + base_len + state_len,
            "pending envelope lengths")
    base, state = raw[92:92 + base_len], raw[92 + base_len:-32]
    decoded = base_project(base)
    require(raw[28:60] == base[28:60] and raw[60:92] == sha256(base).digest(),
            "pending base identity")
    tag, layer, a, b = struct.unpack_from("<4B", state)
    cursor = struct.unpack_from("<HI", state, 4)
    require(tag in (1, 2, 3) and layer == a == b == 0 and cursor in ((0, 0), (0, 1)),
            "pending operation/base layer/cursor identity")
    kind = KINDS[tag - 1]
    require(expected_kind is None or kind == expected_kind, "pending kind differs")
    result = dict(kind=kind, cursor=list(cursor), active_layer=layer,
                  base_sha256=decoded["sha256"], original_sha256=decoded["original_sha256"])
    if tag == 1:
        require(len(state) == 36, "pending note length")
        field, linked = state[10:12]
        grid, strength, velocity, length, offset, transpose, flags = struct.unpack_from("<IBBQqbB", state, 12)
        require(field < 8 and linked in (0, 1) and strength <= 100 and (strength == 0 or grid > 0)
                and 0 <= velocity <= 127 and -36 <= transpose <= 36 and flags <= 3,
                "pending note parameters")
        result.update(field=field, linked=bool(linked), grid=grid, strength=strength,
                      velocity=velocity, length=length, offset=offset, transpose=transpose, flags=flags)
    elif tag == 2:
        require(len(state) >= 49, "pending batch length")
        field, marks, slot, reserved = state[10:14]
        anchor = struct.unpack_from("<HI", state, 14)
        count = struct.unpack_from("<I", state, 20)[0]
        strength, grid, velocity, length, offset, transpose, included, free = struct.unpack_from("<BIhiihBB", state, 24)
        require(1 <= count <= 2 and len(state) == 43 + 6 * count and field < 8
                and marks in (0, 1) and slot < 16 and reserved == 0
                and anchor in ((0, 0), (0, 1)) and strength <= 100 and grid <= 100_000
                and -127 <= velocity <= 127 and -73 <= transpose <= 73
                and included <= 2 and free <= 2, "pending batch parameters")
        selected = [struct.unpack_from("<HI", state, 43 + 6 * i) for i in range(count)]
        require(selected == sorted(set(selected)) and all(i in ((0, 0), (0, 1)) for i in selected),
                "pending batch stable selection")
        result.update(field=field, marks=bool(marks), slot=slot, anchor=list(anchor),
                      selected=[list(i) for i in selected], strength=strength, grid=grid,
                      velocity=velocity, length=length, offset=offset, transpose=transpose,
                      included=included, free=free)
    else:
        require(len(state) >= 18, "pending tracks length")
        target, slot, voice, size = struct.unpack_from("<BBHI", state, 10)
        require(target == 1 and slot < 16 and voice in (0, 1) and size == len(state) - 18,
                "pending tracks target identity")
        mix = state[18:]
        require(len(mix) >= 7, "pending tracks mixer length")
        mask = struct.unpack_from("<H", mix)[0]
        position, mixes = 2, []
        for _ in range(1 + mask.bit_count()):
            require(position + 5 <= len(mix), "pending mixer truncated")
            light, muted_count, octave_count = struct.unpack_from("<BHH", mix, position)
            position += 5
            require(light in (0, 1) and muted_count <= 2 and octave_count <= 2
                    and position + 2 * muted_count + 3 * octave_count <= len(mix), "pending mixer bounds")
            muted = [struct.unpack_from("<H", mix, position + i * 2)[0] for i in range(muted_count)]
            position += 2 * muted_count
            octaves = [struct.unpack_from("<Hb", mix, position + i * 3) for i in range(octave_count)]
            position += 3 * octave_count
            require(muted == sorted(set(muted)) and all(i in (0, 1) for i in muted)
                    and [i for i, _ in octaves] == sorted(set(i for i, _ in octaves))
                    and all(i in (0, 1) and n in (-3, -2, -1, 1, 2, 3) for i, n in octaves),
                    "pending mixer stable voice IDs")
            mixes.append(dict(light=bool(light), muted=muted, octaves=[list(i) for i in octaves]))
        require(position == len(mix), "pending mixer trailing bytes")
        result.update(target_layer=target, slot=slot, voice=voice, mask=mask, mixes=mixes)
    return result, base


def no_pin(raw):
    require(len(raw) == 89 and raw[:8] == b"PNSTUD01"
            and raw[-32:] == sha256(raw[:-32]).digest(), "retired session envelope")
    require(raw[8] == 1 and struct.unpack_from("<Q", raw, 9)[0] != 0,
            "retired session still has pending pin or invalid opened cue")
    return digest(raw)


def retired_music(initial, observed, stage):
    """The Studio transaction lease is persistent but never contains payload.
    An ignored late delivery must not create even that lease. Every real
    checkpoint/cancel transaction must retain its exact empty lease file.
    No library, queue, temporary candidate or unknown member is exempted.
    """
    lease = "studio.pns.lease"
    empty = dict(bytes=0, sha256=digest(b""))
    require("studio.pns" not in initial, "pending initial Music contains a session")
    require(lease not in initial or initial[lease] == empty,
            "pending initial Studio lease is not empty")
    expected = dict(initial)
    if stage != "late-cancel":
        expected[lease] = empty
    actual = {key: value for key, value in observed.items() if key != "studio.pns"}
    require(actual == expected,
            "retirement changed owned Music: missing=" + repr(sorted(set(expected) - set(actual)))
            + "; added=" + repr(sorted(set(actual) - set(expected)))
            + "; changed=" + repr(sorted(key for key in set(actual) & set(expected)
                                         if actual[key] != expected[key])))


def verify(path, exe, worker, commit):
    path = Path(path)
    receipt = path if path.name == "check.json" else path / SUBDIR / "check.json"
    root, report = receipt.parent, parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit) and report.get("passed") is True,
            "pending native proof source/status")
    require(report.get("exe_sha256") == digest(Path(exe).read_bytes())
            and report.get("worker_sha256") == digest(Path(worker).read_bytes()), "pending tested executables differ")
    inputs_raw = (root.parent.parent / "inputs.json").read_bytes()
    inputs = parse_json(inputs_raw)
    require(digest(inputs_raw) == report.get("inputs_sha256") and all(inputs.get(k) == report.get(k)
            for k in ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")),
            "pending native pinned inputs differ")
    require(all(report.get(k) is False for k in FLAGS), "pending unsupported acceptance claim")
    require(report.get("fault_injection") == "CI-only delivery hold after real Store::put; bounded at 20 seconds",
            "pending fault-injection scope missing")
    rows = report.get("source_files", [])
    require([r.get("file") for r in rows] == list(sources()), "pending source closure differs")
    for row in rows:
        require(row.get("sha256") == digest((ROOT / row["file"]).read_bytes()), "pending source changed: " + row["file"])
    expected_inputs = fixture(root, report)
    files = report.get("files", [])
    require(len(files) == len({r.get("file") for r in files}), "duplicate pending retained file")
    data = {r["file"]: checked(root, r) for r in files}
    cases = report.get("cases", [])
    require([r.get("kind") for r in cases] == list(KINDS), "pending mode coverage")
    packages = {row["stage"]: row["files"] for row in report.get("packages", [])}
    retired = report.get("retired_sessions", [])
    retired_stages = {"late-cancel"} | {k + "-cancel" for k in KINDS}
    require(len(retired) == 4 and {r.get("stage") for r in retired} == retired_stages,
            "pending retired-session coverage")
    require(set(packages) == {k + suffix for k in KINDS for suffix in ("-initial", "-final")},
            "pending package snapshot coverage")
    for row in retired:
        stage = row["stage"]
        directory = root / "retired" / stage
        observed = inventory(directory)
        require(observed == row.get("files"), "retired Music bytes differ: " + stage)
        kind = "note" if stage == "late-cancel" else stage.removesuffix("-cancel")
        initial_music = root / "packages" / (kind + "-initial") / "Working/PianinoStudio/NeonPreview/Music"
        retired_music(inventory(initial_music), observed, stage)
        session = directory / "studio.pns"
        require(type(row.get("present")) is bool and row["present"] == session.exists(),
                "retired session presence differs: " + stage)
        if session.exists():
            no_pin(session.read_bytes())
            require(data.get(stage + "-session.pns") == session.read_bytes(), "retired session bytes differ")
        else:
            require(stage + "-session.pns" not in data, "absent session was fabricated")
        require(stage != "late-cancel" or not session.exists(), "late rejected write published a session")
    decoded_cases = []
    for case in cases:
        kind = case["kind"]
        states = []
        for suffix, initial in (("-initial", True), ("-final", False)):
            stage = kind + suffix
            directory = root / "packages" / stage
            require(inventory(directory) == packages[stage], "pending package bytes differ: " + stage)
            states.append(inspect_package(directory, expected_inputs, initial=initial))
        require(states[0]["immutable_sha256"] == states[1]["immutable_sha256"], "pending changed immutable profile reference")
        raw_version = data[kind + "-checkpoint.pnversion"]
        version = decode_version(raw_version)
        parsed, base = pending(version["payload"], kind)
        require(version["reason"] == 1 and case.get("version") == f"pn-{version['serial']:016x}.pnversion",
                "pending idle checkpoint identity")
        pin = session_pin(data[kind + "-crash-session.pns"])
        require(pin["digest"] == version["digest"], "pending crash session points elsewhere")
        require(data[kind + "-restored.pianino"] == data[kind + "-apply-restored.pianino"] == version["payload"],
                "pending explicit restore changed captured operation")
        require(data[kind + "-undone.pianino"] == data[kind + "-cancelled.pianino"] == base,
                "pending Cancel/Undo save changed applied base")
        if kind == "note":
            require(parsed["velocity"] == 91 and parsed["linked"] is False, "pending note value")
        elif kind == "batch":
            require(parsed["velocity"] == 7 and parsed["selected"] == [[0, 0], [0, 1]], "pending batch value/selection")
        else:
            require(parsed["mask"] == 0 and parsed["mixes"] == [dict(light=False, muted=[], octaves=[[0, 1]])],
                    "pending track mix differs")
        final = root / "packages" / (kind + "-final") / "Working/PianinoStudio/NeonPreview"
        require((final / "Recovered.pianino").read_bytes() == base
                and (final / "Cancelled-base.pianino").read_bytes() == base
                and (final / "Versions" / case["version"]).read_bytes() == raw_version,
                "pending final retained working/version files differ")
        decoded_cases.append(dict(kind=kind, operation=parsed, checkpoint_sha256=digest(raw_version),
                                  restored_sha256=version["digest"], base_sha256=digest(base)))
    require(data.get("occupied-target.bin") == b"owned pending-recovery target", "pending conflicting target changed")
    rejected = decode_version(data["late-cancel-version.pnversion"])
    require(pending(rejected["payload"], "note")[0]["velocity"] == 91, "pending held write was not real")
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands", [])
    require(replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and len(replies) == len(commands) + 1 and 1 <= len(commands) <= 256
            and report.get("client_exit") == 0, "pending actual UIA client/transcript")
    observations = report.get("observations", [])
    observation_steps = [row["step"] for row in observations]
    labels = set()
    for i, (command, response) in enumerate(zip(commands, replies[1:]), 1):
        require(command.get("label") not in labels and command.get("ordinal") == i
                and command.get("response_sha256") == digest(lines[i])
                and command.get("response_bytes") == len(lines[i]),
                "pending UIA action receipt")
        labels.add(command["label"])
        if response.get("ok") is not True:
            require(command["request"] == {"op": "snapshot"}, "pending action failed; no replay allowed")
            validate_retry(commands, i, replies, observation_steps, [])
            label = command["label"].rsplit("_snapshot_", 1)[0]
            observation = next(row for row in observations if row["step"] == label)
            require(i < observation["command"] <= len(commands)
                    and commands[observation["command"] - 1]["label"].startswith(label + "_snapshot_")
                    and all(item["request"] == {"op": "snapshot"}
                            for item in commands[i:observation["command"]])
                    and replies[observation["command"]].get("ok") is True,
                    "pending retry lacks a completed actual observation")
    by_step = {row["step"]: row for row in observations}
    require(len(by_step) == len(observations), "duplicate pending observation")
    owners = {row["label"]: row for row in report.get("processes", [])}
    require(len(owners) == 12 and report.get("forced_exits") == 3 and report.get("clean_exits") == 9,
            "pending process lifetime coverage")
    require(set(owners) == {kind + "-" + stage for kind in KINDS
                           for stage in ("parent", "initial", "restored", "apply")},
            "pending owner labels differ")
    for kind in KINDS:
        for stage in ("initial", "restored", "apply"):
            require(owners[kind + "-" + stage].get("parent_pid") == owners[kind + "-parent"]["pid"],
                    "pending child did not belong to the production launcher")
    exits = report.get("process_exits", [])
    require(len(exits) == 12 and {r.get("label") for r in exits} == set(owners),
            "pending process exit coverage")
    for row in exits:
        forced = row["label"].endswith("-initial")
        require(row.get("pid") == owners[row["label"]]["pid"]
                and (row.get("forced") is True and row.get("code") != 0 if forced else row.get("code") == 0),
                "pending process exit identity/outcome")
    drains = report.get("drain_observations", [])
    require(len(drains) == 9 and all(r.get("values") ==
            {"886": 0, "890": 0, "887": int(r.get("expected_crash") is True)} for r in drains),
            "pending parent did not drain the actual child result")
    nodes_by_step = {}
    for row in observations:
        owner = owners.get(row["process"], {})
        require((row["pid"], row["hwnd"]) == (owner.get("pid"), owner.get("hwnd"))
                and row["values"].get("0") == row["values"].get("43") == 0, "pending observation ownership/playback")
        response = replies[row["command"]]
        require(commands[row["command"] - 1]["request"]["op"] == "snapshot", "pending observation lacks UIA snapshot")
        nodes_by_step[row["step"]] = tree(response["result"], row["pid"])
    def values(step, expected):
        require(step in by_step and all(by_step[step]["values"].get(str(k)) == v for k, v in expected.items()),
                "pending metric transition differs: " + step)
    values("late_held", {187: 2, 38: 0, 42: 0})
    values("late_discarded", {187: 0, 189: 1, 38: 0, 42: 0, 30: 1})
    values("occupied_refused", {281: 1, 315: 1})
    values("corrupt_refused", {281: 1, 315: 1})
    require(nodes_by_step["corrupt_refused"]["session.draft"]["enabled"] is False
            and "session.draft-preview" not in nodes_by_step["corrupt_refused"]
            and nodes_by_step["repaired_offer"]["session.draft"]["enabled"] is True,
            "pending damaged snapshot did not refuse the real UI action")
    require(by_step["late_discarded"]["values"]["188"] > by_step["late_held"]["values"]["188"],
            "pending cancellation did not invalidate worker generation")
    for kind in KINDS:
        for stage in ("initial_empty", "reopen_empty", "apply_empty"):
            values(kind + "_" + stage, {315: 1, 0: 0, 43: 0})
        for stage in ("restored", "apply_restored"):
            values(kind + "_" + stage, {38: 0, 42: 0, 76: 0,
                **({64: 1, 67: 1, 77: 1} if kind == "tracks" else {30: 2, 61: int(kind == "batch")})})
            nodes = nodes_by_step[kind + "_" + stage]
            if kind == "note":
                require(nodes["source.field.velocity"]["range"][0] == 91,
                        "pending restored note UIA value differs")
            elif kind == "batch":
                require(nodes["source.field.velocity"]["help"] == "+7",
                        "pending restored batch UIA value differs")
        values(kind + "_applied", {38: 1, 39: 0, 64: 0, 61: 0})
        values(kind + "_undone", {38: 0, 39: 1, 42: 0, 76: 0})
        values(kind + "_cancel_saved", {38: 0, 42: 0, 64: 0, 61: 0, 76: 0})
        for action, control in (("restore", "session.draft"), ("apply_restore", "versions.action.restore"),
                                ("undo", "source.action.undo"), ("save_undone", "source.action.save")):
            label = kind + "_" + action
            require(any(c["label"] == label and c["request"] == dict(op="invoke", id=control, text="", number=0)
                        for c in commands), "pending production action absent: " + label)
    require(report.get("read_only_epoch") == [report["read_only_epoch"][0]] * 3,
            "pending UIA reads changed generation")
    require(report["read_only_epoch"] == [by_step["read_only_" + str(i)]["values"]["188"] for i in range(3)],
            "pending read-only generation claim differs from observed state")
    captures = report.get("captures", [])
    wanted = {k + "-restored.png" for k in KINDS} | {k + "-cancelled.png" for k in KINDS} | {"pending-preview.png"}
    require({r.get("file") for r in captures} == wanted, "pending frame coverage")
    for row in captures:
        raw = (root / row["file"]).read_bytes()
        width, height, pixels = png_pixels(raw, (880, 520))
        require(digest(raw) == row.get("sha256") and (width, height) == (880, 520)
                and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8
                and row.get("step") in by_step, "pending real frame identity")
    require(not report.get("cleanup_errors"), "pending owned cleanup failed")
    return dict(schema=SCHEMA, passed=True, commit=commit,
                **{k: report[k] for k in ("exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")},
                cases=decoded_cases, ui_observations=len(observations), uia_commands=len(commands),
                captures=len(captures), clean_exits=9, forced_exits=3, source_files=len(rows),
                physical_input=False, physical_sound=False, physical_game=False,
                full_user_corpus=False, production_acceptance=False)


def self_test():
    source = legacy_sources()["active"]
    name = b"owned.autoplay"
    base = b"PNPROJ01NOTE" + struct.pack("<4I", 1, len(name), len(source), 0) + sha256(source).digest() + name + source
    base += sha256(base).digest()
    def envelope(state):
        body = (b"PNPROJ09EDIT" + struct.pack("<4I", 1, len(base), len(state), 0)
                + base[28:60] + sha256(base).digest() + base + state)
        return body + sha256(body).digest()
    states = (
        bytes((1, 0, 0, 0)) + struct.pack("<HI", 0, 0) + bytes((2, 0)) + struct.pack("<IBBQqbB", 0, 0, 91, 0, 0, 0, 0),
        bytes((2, 0, 0, 0)) + struct.pack("<HI", 0, 1) + bytes((2, 0, 0, 0))
        + struct.pack("<HII", 0, 0, 2) + struct.pack("<BIhiihBB", 0, 0, 7, 0, 0, 0, 0, 0)
        + struct.pack("<HIHI", 0, 0, 0, 1),
        bytes((3, 0, 0, 0)) + struct.pack("<HI", 0, 0) + struct.pack("<BBHI", 1, 0, 0, 10)
        + struct.pack("<HBHHHb", 0, 0, 0, 1, 0, 1),
    )
    rejected = 0
    for kind, state in zip(KINDS, states):
        raw = envelope(state)
        require(pending(raw, kind)[1] == base, "pending reader positive fixture")
        bads = [raw[:-1], raw + b"x", raw[:-32] + bytes(32), envelope(bytes((99,)) + state[1:]),
                envelope(state[:2] + b"\x01" + state[3:]), envelope(state[:4] + struct.pack("<HI", 9, 99) + state[10:])]
        if kind == "batch":
            bads.append(envelope(state[:25] + struct.pack("<I", 0xffffffff) + state[29:]))
        for bad in bads:
            try:
                pending(bad)
            except ValueError:
                rejected += 1
            else:
                raise ValueError("pending reader accepted corrupt control")
    empty = dict(bytes=0, sha256=digest(b""))
    baseline = {"music.pnlib": dict(bytes=1, sha256=digest(b"m")),
                "music.pnlib.lease": empty}
    retired_music(baseline, dict(baseline), "late-cancel")
    committed = dict(baseline, **{"studio.pns.lease": empty})
    retired_music(baseline, committed, "note-cancel")
    for observed, stage in (
            (committed, "late-cancel"),
            (baseline, "note-cancel"),
            (dict(committed, **{"studio.pns.lease": dict(bytes=1, sha256=digest(b"x"))}), "note-cancel"),
            (dict(committed, **{"studio.pns.writing/candidate.pns": empty}), "note-cancel"),
            (dict(committed, **{"foreign.lease": empty}), "batch-cancel"),
            (dict(committed, **{"music.pnlib": empty}), "tracks-cancel"),
            ({key: value for key, value in committed.items() if key != "music.pnlib.lease"}, "note-cancel")):
        try:
            retired_music(baseline, observed, stage)
        except ValueError:
            rejected += 1
        else:
            raise ValueError("pending reader accepted an invalid retired Music inventory")
    return dict(passed=True, positive=5, negative=rejected, scope="bounded independent decoder controls")


def main():
    if sys.argv[1:] == ["--self-test"]:
        result = self_test()
    else:
        require(len(sys.argv) == 5, "usage: pending_recovery_receipt.py check.json exe worker commit")
        result = verify(*sys.argv[1:])
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
