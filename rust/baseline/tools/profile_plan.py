"""Read-only profile planning comparison; no production app or user profile is opened."""
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import zipfile

SECTION = "Tower_Unite_Instrument_Autoplayer.Properties.Settings"
APP = "Tower Unite Instrument Autoplayer"
PINS = {
    "Properties/Settings.settings": "5ef838ad989e451bfb92d5a08f278444cfb1b3dbc2e5c84010bb5de4bf81a7bb",
    "Properties/UserSettingsMigration.cs": "533c2f2849ebbfaeecfed45de13de4d6fc4312b426fecaf42e0843eef2eda403",
    "Core/WorkspaceStorage.cs": "ce33a1637807c0da3e9b94ce721fcd40b2a53376ad5599a7d4c4cee13d7f0398",
    "Core/WorkspaceMigration3174.cs": "2c12f1ba7beddabeea5dc4129b147138cc8c0ea9764b23ef4f9913d83508ac50",
    "GUI/StudioHotkeyDefaults31710.cs": "132cc66095e52905e825b3e7288497eb86968555b024e181553fb0e732f5156e",
    "Core/PlaylistPlaybackOrder.cs": "78d40e80e65d9823ae20a574ccab247f2ecf93660895d7feb06e255a482eebb6",
    "Core/PlaylistWorkspace.cs": "179f7443cfa72d87bc0c349eb8036e815cb0811ac4d37e62663454e4464e0493",
}
PROBE = """using System;
using System.Globalization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.GUI;
internal static class ProfileKeysProbe {
    public static int Main(string[] args) {
        if (args.Length != 4) return 2;
        Keys start, stop, pause;
        StudioHotkeyDefaults31710.Resolve(args[0], args[2], args[1],
            int.Parse(args[3], CultureInfo.InvariantCulture), out start, out stop, out pause);
        Console.WriteLine("{0},{1},{2}", (int)start, (int)pause, (int)stop);
        return 0;
    }
}
"""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def require(value, message):
    if not value:
        raise ValueError(message)


def source_pins(root):
    results = []
    for number in (3184, 3185, 3186, 3187):
        name = "source-identity.json" if number == 3187 else f"source-identity{number}-predecessor.json"
        record = json.loads((root / "Evidence" / name).read_text(encoding="utf-8-sig"))
        release = f"3.18.{number % 10}.0"
        require(record["candidate_version"] == release, "Unexpected predecessor identity")
        files = record["source_files_sha256"]
        for name, expected in PINS.items():
            require(files[APP + "/" + name] == expected, "Legacy settings code changed: " + name)
        results.append({
            "release": release,
            "tree_sha256": record["candidate_tree_sha256"],
            "playlist_library_sha256": files[APP + "/Core/PlaylistLibrary.cs"],
        })
    for name, expected in PINS.items():
        require(digest((root / "CandidateA" / APP / name).read_bytes()) == expected,
                "Recovered source differs: " + name)
    return results


def settings(release, values):
    return json.dumps({"Format": 1, "Application": SECTION, "Release": release, "Values": values},
                      ensure_ascii=False).encode("utf-8")


def native_shortcuts(keys, extra=0):
    codes = list(keys) + [0] * 50
    codes[6] = extra
    data = b"PNSHORT1" + struct.pack("<53H", *codes)
    return data + hashlib.sha256(data).digest()


def snapshot(path):
    return {str(p.relative_to(path)): [digest(p.read_bytes()), p.stat().st_mtime_ns]
            for p in path.rglob("*") if p.is_file()}


def command(args, code):
    run = subprocess.run([str(a) for a in args], capture_output=True, encoding="utf-8",
                         errors="strict", timeout=30)
    require(run.returncode == code, f"Unexpected code {run.returncode}, expected {code}: {run.stderr[-400:]}")
    return run.stdout


def keys_from(text):
    m = re.search(r"Клавиши: запуск=F(\d+); пауза=F(\d+); стоп=F(\d+);", text)
    require(m is not None, "No resolved transport proposal")
    return [111 + int(n) for n in m.groups()]


def fingerprint(text):
    m = re.search(r"План SHA-256: ([0-9a-f]{64})", text)
    require(m is not None, "No migration plan fingerprint")
    return m.group(1)


def revision_receipt(text, candidate):
    hashes = re.findall(r"^Ревизия SHA-256: ([0-9a-f]{64})$", text, re.MULTILINE)
    require(len(hashes) == 1, "Missing or ambiguous revision receipt")
    require(digest((candidate / "candidate.manifest").read_bytes()) == hashes[0],
            "Reported revision receipt differs")
    return hashes[0]


def native_receipt(text, folder):
    hashes = re.findall(r"^Нативная ревизия SHA-256: ([0-9a-f]{64})$", text, re.MULTILINE)
    require(len(hashes) == 1, "Missing native receipt")
    require(digest((folder / "native.manifest").read_bytes()) == hashes[0], "Native receipt differs")
    return hashes[0]


def verify_native_map(native, candidate, receipt):
    """Independently compare the bound mapping with every original archive ID."""
    archive = candidate / "library.pianino.zip"
    with zipfile.ZipFile(archive) as z:
        doc = json.loads(z.read("library.json"))
    tracks = doc["Songs"]
    groups = doc["Collections"]
    data = (native / "migration-map.v1").read_bytes()
    lines = data.decode("utf-8").splitlines()
    marker = (native / "native.manifest").read_text(encoding="utf-8").splitlines()
    require(marker[0] in ("PIANINO-NATIVE-LIBRARY-2", "PIANINO-NATIVE-LIBRARY-3"), "Missing native mapping format")
    require("map.sha256=" + digest(data) in marker, "Unbound migration map")
    # Rebuild the complete Music file fingerprint independently, including
    # the exact zero-byte durable library lease when it is present.
    music = native / "Music"
    files = {}
    for entry in music.iterdir():
        if entry.is_dir() and not entry.is_symlink() and entry.name.startswith("pn-import-"):
            continue
        require(entry.name in ("music.pnlib", "queue.pnq", "music.pnlib.lease")
                and entry.is_file() and not entry.is_symlink(), "Unexpected Music inventory")
        files[entry.name] = entry.read_bytes()
    require("music.pnlib" in files, "Missing native index")
    require(files.get("music.pnlib.lease", b"") == b"", "Invalid library lease")
    packed = bytearray(b"pianino-revision-files-v1\0")
    for name, raw in sorted(files.items()):
        encoded = name.encode("utf-8")
        packed.extend(struct.pack("<Q", len(encoded)) + encoded)
        packed.extend(struct.pack("<Q", len(raw)) + hashlib.sha256(raw).digest())
    require("index.sha256=" + digest(packed) in marker, "Unbound Music inventory")
    prefix = [
        "PIANINO-MIGRATION-MAP-1",
        "source=" + receipt,
        "archive=" + digest(archive.read_bytes()),
        "scope=indexed-library-and-verified-shortcuts",
        "tracks=" + str(len(tracks)),
        "collections=" + str(len(groups)),
    ]
    require(lines[:6] == prefix, "Map source or counts differ")
    all_hashes = {p.stem for p in (candidate / "songs").iterdir()}
    expected_hashes = [row["FileHash"] for row in tracks]
    outside = sorted(all_hashes - set(expected_hashes))
    require(lines[6] == "deferred=" + str(len(outside)), "Deferred count differs")
    cursor = 7
    ids = {}
    native_ids = set()
    for row in tracks:
        match = re.fullmatch(r"song=([0-9a-fA-F]{32});native=([1-9][0-9]*);sha256=([0-9a-f]{64})", lines[cursor])
        require(match is not None, "Malformed song mapping")
        old_id, native_id, song_hash = match.groups()
        require(old_id == row["Entry"]["Id"] and song_hash == row["FileHash"], "Original ID or hash lost")
        require(old_id not in ids and native_id not in native_ids, "Duplicate mapping")
        ids[old_id] = native_id
        native_ids.add(native_id)
        cursor += 1
    group_ids = set()
    for row in groups:
        match = re.fullmatch(r"collection=([0-9a-fA-F]{32});native=([1-9][0-9]*);members=(.*)", lines[cursor])
        require(match is not None, "Malformed collection mapping")
        old_id, native_id, members = match.groups()
        expected = ",".join(ids[x] for x in row["EntryIds"]) or "-"
        require(old_id == row["Id"] and native_id not in group_ids and members == expected,
                "Collection ID or ordered links changed")
        group_ids.add(native_id)
        cursor += 1
    require(lines[cursor:] == ["deferred_sha256=" + h for h in outside], "Deferred hash set differs")
    return {"map_sha256": digest(data), "mapped_songs": len(tracks),
            "mapped_collections": len(groups), "deferred_hashes": len(outside)}


def verify_settings_review(native, candidate, repeat, shuffle):
    raw = (candidate / "settings-review.v1").read_bytes()
    require(raw == (native / "settings-review.v1").read_bytes(), "Settings ledger changed")
    candidate_marker = (candidate / "candidate.manifest").read_text(encoding="utf-8").splitlines()
    marker = (native / "native.manifest").read_text(encoding="utf-8").splitlines()
    require(candidate_marker[0] == "PIANINO-INACTIVE-REVISION-3" and
            marker[0] == "PIANINO-NATIVE-LIBRARY-3", "Missing settings-aware revisions")
    require(f"settings_review.sha256={digest(raw)}; bytes={len(raw)}" in candidate_marker and
            f"settings.sha256={digest(raw)}" in marker, "Unbound settings ledger")
    lines = raw.decode("utf-8").splitlines()
    require(lines[0] == "PIANINO-SETTINGS-REVIEW-1", "Unknown settings ledger")
    pairs = dict(line.split("=", 1) for line in lines[1:])
    require(len(pairs) == len(lines) - 1 and
            pairs["scope"] == "shortcuts-and-empty-queue-options", "Invalid settings scope")
    require(pairs["playback"] == f"{repeat};shuffle={int(shuffle)}" and
            pairs["active-jobs"] == "excluded" and pairs["remaining-profile-data"] == "deferred",
            "Playback disposition changed")
    require(all("PN_SECRET_SENTINEL" not in line and "PN_CORPUS_SECRET" not in line and
                "PN_PRIVATE" not in line and "PN_UNKNOWN" not in line for line in lines),
            "Private values or unknown names exposed")
    queue = (native / "Music/queue.pnq").read_bytes()
    body = b"PNQUEUE1" + struct.pack("<IQQBB", 0, 0, 0, {"None": 0, "One": 1, "All": 2}[repeat], int(shuffle))
    require(queue == body + hashlib.sha256(body).digest(), "Not an empty queue with exact preferences")
    return {"settings_sha256": digest(raw), "empty_queue_sha256": digest(queue),
            "repeat": repeat, "shuffle": shuffle, "active_jobs_transferred": False}, pairs


def run(root, exe):
    pins = source_pins(root)
    cases = []
    midi = Path(__file__).resolve().parents[2] / "fixtures/t10-chords.mid"
    with tempfile.TemporaryDirectory(prefix="pn-profile-plan-") as work:
        work = Path(work).resolve()
        probe_source = work / "ProfileKeysProbe.cs"
        probe_source.write_text(PROBE, encoding="utf-8")
        resolver = root / "CandidateA" / APP / "GUI/StudioHotkeyDefaults31710.cs"
        probe = work / "ProfileKeysProbe.exe"
        csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        subprocess.run([str(csc), "/nologo", "/target:exe", "/r:System.Windows.Forms.dll",
                        f"/out:{probe}", str(probe_source), str(resolver)],
                       check=True, timeout=30)
        for pin in pins:
            release = pin["release"]
            for i, keys in enumerate((("F2", "F3", "F4"), ("F6", "F4", "F3"))):
                case = work / f"{release}-{i} Музыка"
                app = case / "App"
                source = app / "UserData"
                playlist = source / "playlist"
                local = case / "Local"
                target = case / "Rust"
                playlist.mkdir(parents=True)
                local.mkdir()
                values = dict(zip(("StartHotkey", "PauseHotkey", "StopHotkey"), keys))
                values.update(PauseHotkeyMigrationVersion31710="1",
                              GetSongBpmApiKey="PN_SECRET_SENTINEL",
                              UnknownValue="PN_PRIVATE_SENTINEL")
                (source / "settings.json").write_bytes(settings(release, values))
                (playlist / "Этюд.mid").write_bytes(midi.read_bytes())
                (playlist / "Повтор.midi").write_bytes(midi.read_bytes())
                (playlist / "catalog-download-queue.json").write_text("PN_ACTIVE_JOB", encoding="utf-8")
                before = snapshot(source)
                args = [exe, app, local, "--plan", target]
                old = [int(n) for n in command([probe, *keys, "1"], 0).strip().split(",")]
                text = command(args, 0)
                require(keys_from(text) == old, "Rust and .NET transport differ")
                expected = digest(native_shortcuts(old))
                require(f"Кандидат shortcuts.v1 SHA-256={expected}" in text, "Native wire mismatch")
                require("valid=2; unique=1; duplicates=1; refused=0" in text,
                        "Playlist proposal differs")
                require("Клавиши Rust: New" in text, "Missing target classification")
                require(all(s not in text for s in ("PN_SECRET_SENTINEL", "PN_PRIVATE_SENTINEL", "PN_ACTIVE_JOB")),
                        "Private settings or active queue exposed")
                require(not target.exists(), "Plan created target")
                require(fingerprint(text) == fingerprint(command(args, 0)), "Nonrepeatable plan")
                target.mkdir()
                current = native_shortcuts(old, 256 + 0x4f)
                (target / "shortcuts.v1").write_bytes(current)
                already = command(args, 0)
                require("Клавиши Rust: Already" in already, "Matching keys not recognized")
                other = native_shortcuts([119, 114, 115], 256 + 0x4f)
                (target / "shortcuts.v1").write_bytes(other)
                existing = snapshot(target)
                conflict = command(args, 3)
                require("Клавиши Rust: Conflict" in conflict, "Existing keys not protected")
                require(snapshot(target) == existing and snapshot(source) == before, "Plan wrote files")
                cases.append({"release": release, "variant": i, "legacy_keys": old,
                              "proposal_sha256": expected, "plan_sha256": fingerprint(text),
                              "already": True, "conflict": True, "unchanged": True,
                              "unique_songs": 1, "duplicates": 1})
        # Explicit backup selection and one documented historical upgrade.
        case = work / "backup"
        app = case / "App"
        source = app / "UserData"
        (source / "playlist").mkdir(parents=True)
        local = case / "Local"
        local.mkdir()
        target = case / "Rust"
        (source / "settings.json").write_bytes(b"broken")
        values = dict(StartHotkey="F2", PauseHotkey="F3", StopHotkey="F3",
                      PauseHotkeyMigrationVersion31710="0")
        (source / "settings.json.bak").write_bytes(settings("3.18.7.0", values))
        before = snapshot(source)
        args = [exe, app, local, "--plan", target]
        require("Кандидат shortcuts.v1 SHA-256=" not in command(args, 3),
                "Backup silently selected")
        backup = command([*args, "--use-backup"], 3)
        old = [int(n) for n in command([probe, "F2", "F3", "F3", "0"], 0).strip().split(",")]
        require(keys_from(backup) == old and "legacy_upgrade=true" in backup,
                "Historical pair differs")
        require(snapshot(source) == before and not target.exists(), "Backup preview wrote files")
        require(command([exe, app, local, "--plan", source], 3) is not None,
                "Overlapping root unexpectedly accepted")
        return {"schema": "pianino.profile-plan-proof.v1", "commit": os.environ.get("GITHUB_SHA"),
                "sources": pins, "source_pins": PINS, "resolver": "pinned .NET Framework",
                "probe_sha256": digest(probe.read_bytes()), "profiles": cases,
                "backup_explicit": True, "historical_keys": old, "source_unchanged": True,
                "real_user_profiles": False, "copied": False, "activated": False, "passed": True}


if __name__ == "__main__":
    root, exe, output = (Path(p).resolve() for p in sys.argv[1:])
    proof = run(root, exe)
    with output.open("x", encoding="utf-8") as f:
        json.dump(proof, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print(f"M1_PROFILE_PLAN_PASS {len(proof['profiles'])} profiles, .NET key comparison, conflict and backup controls")
