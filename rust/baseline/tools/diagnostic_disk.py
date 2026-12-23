"""Independent validation of actual desktop diagnostic journals and redacted ZIP."""
import hashlib
import json
import re
import struct
import sys
import zipfile
from pathlib import Path

from profile_plan import command, digest, require, snapshot


def records(data):
    payload = {b"PNDIAG01": 38, b"PNDIAG02": 64}.get(data[:8])
    require(payload is not None and len(data) >= 73 and
            data[28:31] == bytes((3, 18, 7)) and data[31] <= 3 and data[32] <= 2 and
            hashlib.sha256(data[:41]).digest() == data[41:73], "Bad typed journal header")
    width = payload + 32
    events, body = [], data[73:]
    previous, elapsed, routes, manual = 0, 0, 0, False
    for i in range(len(body) // width):
        frame = body[i * width:(i + 1) * width]
        require(hashlib.sha256(frame[:payload]).digest() == frame[payload:] and
                int.from_bytes(frame[:8], "little") == i + 1, "Bad event hash or sequence")
        kind, phase, mode = frame[16:19]
        dpi = struct.unpack_from("<H", frame, 19)[0]
        buffer_frames = struct.unpack_from("<I", frame, 22)[0]
        items, flags = struct.unpack_from("<HH", frame, 29)
        lost = struct.unpack_from("<I", frame, 34)[0]
        require(1 <= kind <= 9 and phase <= 9 and mode <= 4 and
                (dpi == 0 or 48 <= dpi <= 768) and frame[21] <= 2 and
                buffer_frames <= 1000000 and frame[26] <= 100 and frame[27] <= 4 and
                (frame[28] <= 9 or frame[28] == 255) and
                (items <= 10000 or items == 65535) and flags & ~511 == 0 and
                (frame[33] == 0 or 25 <= frame[33] <= 200) and
                (kind == 6) == (lost != 0) and previous not in (3, 4, 5) and
                ((i == 0 and kind in (1, 4)) or (i != 0 and kind != 1)),
                "Invalid event state")
        if payload == 64:
            clock = struct.unpack_from("<Q", frame, 38)[0]
            selected = int.from_bytes(frame[46:62], "little")
            finding, comment = frame[62:64]
            require(clock >= elapsed and selected >> 89 == 0 and
                    selected.bit_count() <= 12 and finding <= 4 and comment <= 1,
                    "Invalid event detail")
            require((kind == 7 and finding != 0 and (selected or finding == 1) and
                     (selected or not comment)) or (kind != 7 and not finding and not comment),
                    "Invalid manual finding")
            require((kind == 8 and selected != 0) or (kind != 8 and selected == routes),
                    "Invalid manual routes")
            elapsed = clock
        else:
            selected = 0
        if kind == 8:
            require(not manual, "Nested manual session")
            manual, routes = True, selected
        elif kind == 9:
            require(manual, "Manual stop without start")
            manual, routes = False, 0
        previous = kind
        events.append((kind, phase, dpi))
    return events, len(body) % width


def run(exe, profile, migrated, attempt, output):
    logs = profile / "Diagnostics/runtime"
    actual = sorted(logs.glob("*.pndiag"))
    require(len(actual) == 2, "Expected independent transport and startup failure journals")
    transport = None
    for file in actual:
        events, tail = records(file.read_bytes())
        require(not tail and events and events[-1][0] in (3, 4), "Journal not fully closed")
        if events[-1][0] == 3:
            transport = file
            require({2, 3, 4}.issubset({e[1] for e in events}) and
                    any(e[2] >= 96 for e in events), "Missing real transport or DPI")
    require(transport is not None and any(records(p.read_bytes())[0][-1][0] == 4 for p in actual),
            "Transport or startup failure journal absent")
    migrated_files = list((migrated / "Diagnostics/runtime").glob("*.pndiag"))
    require(len(migrated_files) == 3 and all(records(p.read_bytes())[0][-1][0] == 3
                                           for p in migrated_files), "Migrated startup/close journal missing")
    source = transport.read_bytes()
    event_count = sum(len(records(p.read_bytes())[0]) for p in actual)
    duplicate = logs / ("session-" + "f" * 32 + "-00000000-00.pndiag")
    partial = logs / ("session-" + "f" * 32 + "-00000000-01.pndiag")
    invalid = logs / ("session-" + "f" * 32 + "-00000000-02.pndiag")
    duplicate.write_bytes(source)
    partial.write_bytes(source[:-1])
    corrupted = bytearray(source)
    corrupted[73 + 21] ^= 1
    invalid.write_bytes(corrupted)
    unknown = logs / "PN_PRIVATE_UNKNOWN.log"
    unknown.write_bytes(b"cookie=PN_PRIVATE_COOKIE")
    private = profile / "logs"
    private.mkdir()
    (private / "old.log").write_text("PN_PRIVATE_COOKIE token=PN_PRIVATE_TOKEN https://private.invalid", encoding="utf-8")
    (profile / "private-song.mid").write_bytes(b"PN_PRIVATE_SONG")
    (profile / "capture.wav").write_bytes(b"PN_PRIVATE_AUDIO")
    before, prior = snapshot(profile), snapshot(attempt)
    selection = "system,queue,runtime,storage,attempts"

    def plan():
        result = command([exe, "--plan-diagnostics", profile, selection, attempt], 0)
        match = re.findall(r"^plan.sha256=([0-9a-f]{64})$", result, re.MULTILINE)
        require(len(match) == 1 and "include=runtime.txt;" in result and
                "PN_PRIVATE" not in result, "Unsafe or incomplete plan")
        return match[0]

    expected = plan()
    require(plan() == expected and not output.exists(), "Plan is not repeatable or wrote output")
    export = [exe, "--export-diagnostics", profile, selection, attempt]
    command([*export, "0" * 64, output], 3)
    command([exe, "--plan-diagnostics", profile, "system,../logs", "-"], 3)
    command([*export, expected, profile / "nested"], 3)
    require(not output.exists() and not (profile / "nested").exists(), "Refused request wrote output")
    unknown.write_bytes(b"extra bytes")
    command([*export, expected, output], 3)
    require(not output.exists(), "Stale storage receipt accepted")
    unknown.write_bytes(b"cookie=PN_PRIVATE_COOKIE")
    expected = plan()
    result = command([*export, expected, output], 0)
    marker = (output / "diagnostics.manifest").read_bytes()
    receipt = digest(marker)
    require(receipt in result, "Receipt not returned")
    command([exe, "--check-diagnostics", output, receipt], 0)
    archive = output / "diagnostics.zip"
    with zipfile.ZipFile(archive) as z:
        require(z.testzip() is None and set(z.namelist()) ==
                {"report.txt", "system.txt", "queue.txt", "runtime.txt", "storage.txt", "attempts.txt"},
                "Diagnostic ZIP inventory differs")
        files = {name: z.read(name) for name in z.namelist()}
        for name, data in files.items():
            require(b"PN_PRIVATE" not in data and b"private.invalid" not in data and
                    str(profile).encode("utf-8") not in data, "Private data escaped")
            if name != "report.txt":
                require(f"file={name};{len(data)};{digest(data)}\n".encode() in files["report.txt"],
                        "Report member checksum differs")
        text = files["runtime.txt"].decode()
        require("journals=3\n" in text and "duplicate=1\n" in text and "incomplete=1\n" in text
                and "unavailable=1\n" in text and "unknown-excluded=1\n" in text
                and "kind=startup-failed" in text and "kind=closed" in text
                and f"records={event_count + len(records(source[:-1])[0])}\n" in text,
                "Wrong full-journal, deduplication or partial status")
        require(b"status=unconfirmed" in files["attempts.txt"] and
                b"private-attachments=excluded" in files["report.txt"], "Wrong provenance or privacy")
    saved = snapshot(output)
    command([*export, expected, output], 3)
    require(snapshot(output) == saved, "Existing diagnostic export changed")
    raw = archive.read_bytes()
    archive.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
    command([exe, "--check-diagnostics", output, receipt], 3)
    archive.write_bytes(raw)
    command([exe, "--check-diagnostics", output, receipt], 0)
    subset = output.with_name("DiagnosticSubset")
    result = command([exe, "--plan-diagnostics", profile, "queue", "-"], 0)
    sha = re.search(r"^plan.sha256=([0-9a-f]{64})$", result, re.MULTILINE)[1]
    command([exe, "--export-diagnostics", profile, "queue", "-", sha, subset], 0)
    with zipfile.ZipFile(subset / "diagnostics.zip") as z:
        require(set(z.namelist()) == {"report.txt", "queue.txt"}, "Unselected section exported")
    profile.rename(profile.with_name("UnavailableDiagnosticProfile"))
    try:
        command([exe, "--check-diagnostics", output, receipt], 0)
    finally:
        profile.with_name("UnavailableDiagnosticProfile").rename(profile)
    require(snapshot(attempt) == prior, "Diagnostic modified immutable attempt")
    after = snapshot(profile)
    require({k: v[0] for k, v in after.items()} == {k: v[0] for k, v in before.items()},
            "Diagnostic changed original data")
    return {"passed": True, "actual_journals": 2, "migrated_journals": 3,
            "deduplicated": 1, "partial": 1, "damaged_refused": 1,
            "records": event_count, "archive_sha256": digest(raw),
            "privacy": True, "detached_readback": True}


if __name__ == "__main__":
    exe, profile, migrated, attempt, output, proof = map(Path, sys.argv[1:])
    with proof.open("x", encoding="utf-8") as file:
        json.dump(run(exe, profile, migrated, attempt, output), file, indent=2)
        file.write("\n")
