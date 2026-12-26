"""Verify P09 native evidence for the exact internal Portable candidate.

This checks owned-window CI observations, not actual game input, sound,
acoustic latency or authorization to publish. A P09-only smoke receipt
cannot replace the complete M1 receipt.
"""
from hashlib import sha256
from pathlib import Path
import struct
import tempfile

EXPECTED = (
    ("P09 library opened", 190, 1, True),
    ("P09 one imported score", 191, 1, True),
    ("P09 library idle", 198, 0, True),
    ("P09 library closed after open", 190, 0, True),
    ("P09 six notes from library", 70, 6, True),
    ("P09 no automatic playback", 43, 0, True),
    ("P09 preparation opened", 100, 1, False),
    ("P09 preparation ready", 101, 1, False),
    ("P09 settings page", 129, 0, False),
    ("P09 fresh marker ready", 144, 0, False),
    ("P09 no initial attachment", 130, 0, False),
    ("P09 empty track control disabled", 148, 0, False),
    ("P09 Tab skips unavailable track controls", 147, 2378, False),
    ("P09 disabled click preserves focus", 147, 2378, False),
    ("P09 cancelled attachment remains empty", 130, 0, False),
    ("P09 cancelled attachment has no worker", 140, 0, False),
    ("P09 cancelled attachment stays clean", 138, 0, False),
    ("P09 exact decoded PCM frames", 131, 4410, False),
    ("P09 analysis worker joined", 140, 0, False),
    ("P09 attachment remains disabled", 132, 0, False),
    ("P09 attached track control available", 148, 1, False),
    ("P09 attachment enabled explicitly", 132, 1, False),
    ("P09 exact one millisecond offset", 133, 1, False),
    ("P09 track draft dirty", 138, 1, False),
    ("P09 track saved", 138, 0, False),
    ("P09 default voice Alt", 152, 56, False),
    ("P09 default interaction", 143, 18, False),
    ("P09 interaction changed to R", 143, 19, False),
    ("P09 waveform cue at end", 146, 4410, False),
    ("P09 relative seek clamps to start", 146, 0, False),
    ("P09 relative seek clamps to end", 146, 4410, False),
    ("P09 waveform cue at start", 146, 0, False),
    ("P09 cue does not open a worker", 140, 0, False),
    ("P09 cue does not dirty attachment", 138, 0, False),
    ("P09 compact settings page", 129, 0, False),
    ("P09 compact settings offset retained", 133, 1, False),
    ("P09 calibration page", 129, 1, False),
    ("P09 correction step ten", 134, 10, False),
    ("P09 correction step one", 134, 11, False),
    ("P09 seating changed", 135, 300, False),
    ("P09 lateness tolerance changed", 136, 21, False),
    ("P09 F5 skips conflicting commands", 137, 63, False),
    ("P09 profile draft dirty", 139, 1, False),
    ("P09 profile saved", 139, 0, False),
    ("P09 physical cable test refused in CI", 142, 1, False),
    ("P09 no cable test worker in CI", 140, 0, False),
    ("P09 compact calibration page", 129, 1, False),
    ("P09 compact correction retained", 134, 11, False),
    ("P09 calibration back", 129, 0, False),
    ("P09 voice changed to F1", 152, 59, False),
    ("P09 voice change preserves F5 start", 137, 63, False),
    ("P09 voice change dirties profile", 139, 1, False),
    ("P09 voice profile saved", 139, 0, False),
    ("P09 live page", 129, 2, False),
    ("P09 missing report keeps target focus", 147, 2359, False),
    ("P09 missing report opens no worker", 140, 0, False),
    ("P09 CI explicitly rejects live start", 142, 1, False),
    ("P09 no live worker in CI", 141, 0, False),
    ("P09 manual preparation back", 129, 0, False),
    ("P09 manual preparation live", 129, 2, False),
    ("P09 manual preparation fresh focus", 147, 2359, False),
    ("P09 manual preparation clears old error", 142, 0, False),
    ("P09 manual button receives focus", 147, 2388, False),
    ("P09 CI explicitly rejects manual start", 142, 1, False),
    ("P09 manual button opens no live worker in CI", 141, 0, False),
    ("P09 manual button opens no audio worker in CI", 140, 0, False),
    ("P09 compact live page", 129, 2, False),
    ("P09 compact live still blocked", 141, 0, False),
    ("P09 compact manual preparation back", 129, 0, False),
    ("P09 compact manual preparation live", 129, 2, False),
    ("P09 compact manual preparation fresh focus", 147, 2359, False),
    ("P09 compact manual preparation clears old error", 142, 0, False),
    ("P09 compact manual button receives focus", 147, 2388, False),
    ("P09 compact manual start stays blocked in CI", 142, 1, False),
    ("P09 compact manual opens no live worker in CI", 141, 0, False),
    ("P09 compact manual opens no audio worker in CI", 140, 0, False),
    ("P09 live back", 129, 0, False),
    ("P09 settings closed", 129, -1, False),
    ("P09 settings reopened", 129, 0, False),
    ("P09 persisted attachment", 130, 1, False),
    ("P09 persisted enable", 132, 1, False),
    ("P09 persisted offset", 133, 1, False),
    ("P09 persisted correction", 134, 11, False),
    ("P09 persisted seating", 135, 300, False),
    ("P09 persisted tolerance", 136, 21, False),
    ("P09 persisted command", 137, 63, False),
    ("P09 persisted interaction", 143, 19, False),
    ("P09 persisted voice F1", 152, 59, False),
    ("P09 no implicit live worker after reopen", 141, 0, False),
    ("P09 settings closed after reload", 129, -1, False),
    ("P09 returned to ordinary player", 100, 0, False),
    ("P09 visible Majestic entry", 100, 1, False),
    ("P09 mouse preparation ready", 101, 1, False),
    ("P09 mouse preparation closed", 100, 0, False),
    ("P09 restart library opened", 190, 1, True),
    ("P09 restart same indexed score", 191, 1, True),
    ("P09 restart library closed", 190, 0, True),
    ("P09 restart original notes", 70, 6, True),
    ("P09 restart preparation ready", 101, 1, False),
    ("P09 restart settings", 129, 0, False),
    ("P09 restart detects interrupted marker", 144, 1, False),
    ("P09 restart saved attachment", 130, 1, False),
    ("P09 restart saved enable", 132, 1, False),
    ("P09 restart saved offset", 133, 1, False),
    ("P09 restart saved correction", 134, 11, False),
    ("P09 restart saved seating", 135, 300, False),
    ("P09 restart saved tolerance", 136, 21, False),
    ("P09 restart saved command", 137, 63, False),
    ("P09 restart saved interaction", 143, 19, False),
    ("P09 restart saved voice F1", 152, 59, False),
    ("P09 cancelled relocation keeps attachment", 130, 1, False),
    ("P09 cancelled relocation has no worker", 140, 0, False),
    ("P09 cancelled relocation stays clean", 138, 0, False),
    ("P09 relocated exact decoded frames", 131, 4410, False),
    ("P09 relocated worker joined", 140, 0, False),
    ("P09 relocated settings retained", 133, 1, False),
    ("P09 relocated path dirty", 138, 1, False),
    ("P09 relocated path saved", 138, 0, False),
    ("P09 vocal catalog page", 129, 3, False),
    ("P09 catalog worker joined", 140, 0, False),
    ("P09 one unique saved vocal", 145, 1, False),
    ("P09 single track navigation disabled", 149, 0, False),
    ("P09 compact library page", 129, 3, False),
    ("P09 compact library count retained", 145, 1, False),
    ("P09 reuse returns to settings", 129, 0, False),
    ("P09 reuse decode completed", 140, 0, False),
    ("P09 reuse exact PCM length", 131, 4410, False),
    ("P09 reuse keeps current offset", 133, 1, False),
    ("P09 reuse keeps enable state", 132, 1, False),
    ("P09 reuse identical binding not dirty", 138, 0, False),
    ("P09 recovery live page", 129, 2, False),
    ("P09 CI recovery acknowledgement refused", 142, 1, False),
    ("P09 recovery marker remains interrupted", 144, 1, False),
    ("P09 recovery no live worker", 141, 0, False),
    ("P09 report button receives focus", 147, 2383, False),
    ("P09 typed report exported", 142, 0, False),
    ("P09 report opens no worker", 140, 0, False),
    ("P09 report opens no live worker", 141, 0, False),
    ("P09 existing report destination refused", 142, 1, False),
    ("P09 report retry after destination removal", 142, 0, False),
    ("P09 report retry opens no worker", 140, 0, False),
    ("P09 corrupt report button receives focus", 147, 2383, False),
    ("P09 corrupt report source refused", 142, 1, False),
    ("P09 corrupt report opens no live worker", 141, 0, False),
    ("P09 recovery back to settings", 129, 0, False),
    ("P09 recovery settings closed", 129, -1, False),
    ("P09 recovery preparation closed", 100, 0, False),
    ("P09 shortcut editor opened", 120, 1, True),
    ("P09 all shortcut actions present", 127, 73, True),
    ("P09 full shortcut group reachable", 134, 10, True),
    ("P09 compact shortcut group reachable", 134, 10, True),
)
SHORTCUT_CASES = (("settings", 66, 120), ("calibration", 67, 121), ("performance", 68, 122))
SHORTCUT_INDICES = {}
for label, index, key in SHORTCUT_CASES:
    EXPECTED += (
        (f"P09 {label} extended binding", 122, 256 + key, True),
        (f"P09 {label} shortcut search", 132, 1, True),
        (f"P09 {label} shortcut group", 134, 10, True),
        (f"P09 {label} shortcut capture", 124, index, True),
        (f"P09 {label} shortcut assigned", 126, key, True),
    )
    for suffix in ("extended binding", "shortcut assigned", "shortcut restored"):
        SHORTCUT_INDICES[f"P09 {label} {suffix}"] = index
EXPECTED += (
    ("P09 custom shortcuts keep extended count", 123, 69, True),
    ("P09 shortcut profile saved", 120, 0, True),
    ("P09 saved shortcut profile accepted", 129, 0, True),
    ("P09 saved shortcut count restored", 121, 69, True),
    ("P09 settings shortcut restored", 122, 120, True),
    ("P09 calibration shortcut restored", 122, 121, True),
    ("P09 performance shortcut restored", 122, 122, True),
    ("P09 shortcut restart library opened", 190, 1, True),
    ("P09 shortcut restart same score", 191, 1, True),
    ("P09 shortcut restart library closed", 190, 0, True),
    ("P09 shortcut preparation ready", 101, 1, False),
    ("P09 assigned key opens settings", 129, 0, False),
    ("P09 assigned key opens calibration", 129, 1, False),
    ("P09 assigned key opens performance", 129, 2, False),
    ("P09 page shortcuts open no worker", 140, 0, False),
    ("P09 page shortcuts open no live worker", 141, 0, False),
    ("P09 shortcut performance back", 129, 0, False),
    ("P09 native MP3 decoded frames", 131, 7536, False),
    ("P09 native MP3 worker joined", 140, 0, False),
    ("P09 native MP3 draft dirty", 138, 1, False),
    ("P09 native MP3 saved", 138, 0, False),
    ("P09 native MP3 panel closed", 129, -1, False),
    ("P09 native MP3 panel reopened", 129, 0, False),
    ("P09 native MP3 attachment retained", 130, 1, False),
    ("P09 native MP3 offset retained", 133, 1, False),
    ("P09 native MP3 voice retained", 152, 59, False),
    ("P09 native MP3 start retained", 137, 63, False),
    ("P09 native MP3 reopened decoded frames", 131, 7536, False),
    ("P09 native MP3 reopened worker joined", 140, 0, False),
    ("P09 native MP3 still no live worker", 141, 0, False),
    ("P09 shortcut settings closed", 129, -1, False),
    ("P09 shortcut preparation closed", 100, 0, False),
)
FRAMES = {
    "p09-settings.png": (880, 520),
    "p09-calibration.png": (880, 520),
    "p09-calibration-compact.png": (864, 515),
    "p09-live-blocked.png": (880, 520),
    "p09-manual-blocked.png": (880, 520),
    "p09-manual-compact.png": (864, 515),
    "p09-recovery-blocked.png": (880, 520),
    "p09-vocal-library.png": (880, 520),
    "p09-settings-compact.png": (864, 515),
    "p09-live-compact.png": (864, 515),
    "p09-vocal-library-compact.png": (864, 515),
    "p09-report-exported.png": (880, 520),
    "p09-report-refused.png": (880, 520),
    "p09-shortcuts-search.png": (864, 515),
    "p09-shortcuts-compact.png": (864, 515),
    "p09-shortcuts-route.png": (880, 520),
    "p09-native-mp3.png": (880, 520),
}
PNG = b"\x89PNG\r\n\x1a\n"
REPORT_FILE = "p09-report.txt"
SHORTCUT_FILE = "p09-shortcuts.bin"
CORRUPT_REPORT = b"P09-RECEIPT-2\nbroken\n"


def digest(data):
    return sha256(data).hexdigest()


def report_fixture():
    """Canonical synthetic v2 receipt; these are not physical observations."""
    body = (
        b"P09-RECEIPT-2\nbuild=unidentified\nrevision=7\nfinalization=Confirmed\n"
        b"mode=Continuous\nmonitor=false\noffset_ms=-7\ncorrection_ms=11\n"
        b"reason=WorkerUnresponsive\nframe=2205\nduration=4410\naudio=Stopped\n"
        b"audio_faults=0\naudio_fault_codes=none\n"
        b"audio_cleanup=true\ninput_cleanup=true\ncleanup_confirmed=true\ncleanup_failures=1\n"
        b"voice_ms=0\ninteraction_down_ms=1000\ninteraction_up_ms=1050\n"
        b"manual_ready_ms=1350\ntransport_ms=1400\nfirst_midi_ms=1401\n"
        b"vocal_observed_ms=1410\ncleaned_ms=1500\nvoice_lead_ms=1000\n"
        b"midi_total=6\nmidi_processed=6\nmidi_delivered=6\nmidi_skipped=0\n"
        b"midi_restored=0\nmax_due_lag_frames=2\ndeadline_failed=false\n"
        b"physical_audio_verified=false\nphysical_game_verified=false\n"
    )
    return body + b"sha256=" + digest(body).encode("ascii") + b"\n"


def report_evidence():
    return {
        "schema": "pianino.p09.report-export.v1", "synthetic_fixture": True,
        "file": REPORT_FILE, "source_sha256": digest(report_fixture()),
        "exported_sha256": digest(report_fixture()), "source_preserved": True,
        "existing_destination_preserved": True,
        "corrupt_source_sha256": digest(CORRUPT_REPORT),
        "corrupt_source_preserved": True, "corrupt_destination_absent": True,
        "physical_audio": False, "physical_game": False,
    }


def shortcut_fixture():
    # Existing extended keys remain exact; only the three appended actions
    # were reassigned through the window to F9/F10/F11 in this private profile.
    keys = (
        113, 114, 115, 77, 45, 36, 335, 69, 120, 119, 118, 117, 8, 65, 66, 84,
        76, 83, 82, 82, 83, 73, 85, 90, 89, 82, 71, 81, 86, 76, 68, 79, 88,
        70, 116, 68, 80, 82, 83, 72, 87, 66, 33, 34, 78, 76, 84, 48, 49, 50,
        51, 83, 82, 340, 116, 339, 269, 326, 346, 345, 344, 323, 342, 321,
        334, 123, 120, 121, 122,
    )
    assert len(keys) == 69
    body = b"PNSHORT5" + struct.pack("<69H", *keys)
    return body + sha256(body).digest()


def shortcut_evidence():
    return {
        "format": "PNSHORT5", "file": SHORTCUT_FILE,
        "sha256": digest(shortcut_fixture()), "saved_and_restarted": True,
        "custom_keys": [120, 121, 122], "physical_audio": False, "physical_game": False,
    }


def fixture_hashes():
    midi = Path(__file__).resolve().parents[2] / "fixtures" / "t10-chords.mid"
    count = 4410
    pcm = struct.pack("<" + "h" * count, *(
        (i % 101) * 20 - 1000 for i in range(count)
    ))
    wav = (b"RIFF" + struct.pack("<I", 36 + len(pcm)) + b"WAVEfmt "
           + struct.pack("<IHHIIHH", 16, 1, 1, 44100, 88200, 2, 16)
           + b"data" + struct.pack("<I", len(pcm)) + pcm)
    return digest(midi.read_bytes()), digest(wav)


def mp3_fixture_hash():
    path = Path(__file__).resolve().parents[2] / "fixtures" / "p09" / "synthetic.mp3"
    return digest(path.read_bytes())


def native_dialog_evidence():
    return [
        dict(system_dialog=True, owner_verified=True, folder=False,
             command=2 if cancel else 1, cancelled=cancel,
             file_count=0 if cancel else 1, names_verified=not cancel)
        for cancel in (True, False, True, False, False)
    ]


def verify_native_receipt(proof, frame_root, *, allow_scoped=False):
    """Refuse missing, mismatched or overclaimed native evidence."""
    p09 = proof.get("p09", {})
    midi, vocal = fixture_hashes()
    if (proof.get("schema") != ("pianino.p09.window.v1" if allow_scoped else "pianino.m1.window.v1")
            or proof.get("passed") is not True
            or proof.get("closed_cleanly") is not True
            or p09.get("passed") is not True
            or p09.get("physical_game") is not False
            or p09.get("physical_audio") is not False
            or p09.get("midi_sha256") != midi
            or p09.get("source_sha256") != vocal
            or p09.get("mp3_sha256") != mp3_fixture_hash()):
        raise ValueError("missing exact P09 native fixture or receipt")
    dialogs = p09.get("native_dialogs", [])
    expected_dialogs = native_dialog_evidence()
    if len(dialogs) != len(expected_dialogs):
        raise ValueError("missing native P09 dialog evidence")
    for actual, expected in zip(dialogs, expected_dialogs):
        if (set(actual) != set(expected) | {"elapsed_ms"}
                or any(type(actual[k]) is not type(v) or actual[k] != v
                       for k, v in expected.items())
                or type(actual["elapsed_ms"]) is not int or not 0 <= actual["elapsed_ms"] <= 21000):
            raise ValueError("P09 owned chooser observation differs")
    checks = p09.get("checks", [])
    if len(checks) != len(EXPECTED):
        raise ValueError("incomplete P09 native checks")
    for row, (step, metric, value, library) in zip(checks, EXPECTED):
        if (row.get("step") != step or type(row.get("metric")) is not int
                or row["metric"] != metric or type(row.get("value")) is not int
                or row["value"] != value or row.get("library") is not library
                or type(row.get("index", 0)) is not int
                or row.get("index", 0) != SHORTCUT_INDICES.get(step, 0)):
            raise ValueError(f"P09 native check differs: {step}")
    report = p09.get("report", {})
    expected_report = report_evidence()
    if (set(report) != set(expected_report)
            or any(type(report[key]) is not type(value) or report[key] != value
                   for key, value in expected_report.items())
            or (frame_root / REPORT_FILE).read_bytes() != report_fixture()):
        raise ValueError("P09 typed report export or preservation evidence differs")
    shortcuts = p09.get("shortcuts", {})
    expected_shortcuts = shortcut_evidence()
    if (set(shortcuts) != set(expected_shortcuts)
            or any(type(shortcuts[key]) is not type(value) or shortcuts[key] != value
                   for key, value in expected_shortcuts.items())
            or any(type(key) is not int for key in shortcuts["custom_keys"])
            or (frame_root / SHORTCUT_FILE).read_bytes() != shortcut_fixture()):
        raise ValueError("P09 shortcut assignment or restart evidence differs")
    captures = proof.get("captures", [])
    for name, dimensions in FRAMES.items():
        entries = [row for row in captures if row.get("file") == name]
        if len(entries) != 1:
            raise ValueError(f"missing or duplicate P09 frame: {name}")
        row = entries[0]
        data = (frame_root / name).read_bytes()
        if (row.get("state") != "Ready"
                or (row.get("width"), row.get("height")) != dimensions
                or row.get("dpi") != 96 or row.get("colors", 0) < 8
                or row.get("nonblack", 0) < 100 or row.get("bright", 0) < 10
                or len(data) < 24 or not data.startswith(PNG)
                or struct.unpack_from(">II", data, 16) != dimensions
                or digest(data) != row.get("sha256")):
            raise ValueError(f"P09 frame differs: {name}")
    return {
        "native_ui_verified": True,
        "native_checks": len(EXPECTED),
        "typed_report_export_verified": True,
        "focused_shortcuts_verified": True,
        "native_vocal_chooser_verified": True,
        "scoped": allow_scoped,
        "physical_audio_verified": False,
        "physical_game_verified": False,
        "t43_accepted": False,
    }


def self_test():
    import copy

    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        midi, vocal = fixture_hashes()
        proof = {
            "schema": "pianino.m1.window.v1",
            "passed": True,
            "closed_cleanly": True,
            "p09": {
                "passed": True, "physical_audio": False, "physical_game": False,
                "midi_sha256": midi, "source_sha256": vocal,
                "mp3_sha256": mp3_fixture_hash(),
                "native_dialogs": [dict(d, elapsed_ms=400) for d in native_dialog_evidence()],
                "report": report_evidence(),
                "shortcuts": shortcut_evidence(),
                "checks": [
                    dict(step=s, metric=m, index=SHORTCUT_INDICES.get(s, 0), value=v, library=b)
                    for s, m, v, b in EXPECTED
                ],
            },
            "captures": [],
        }
        (root / REPORT_FILE).write_bytes(report_fixture())
        (root / SHORTCUT_FILE).write_bytes(shortcut_fixture())
        for name, (w, h) in FRAMES.items():
            # Header-only synthetic fixture for the evidence validator;
            # not a real rendered frame or a native acceptance receipt.
            data = PNG + b"\0\0\0\rIHDR" + struct.pack(">II", w, h)
            (root / name).write_bytes(data)
            proof["captures"].append(dict(
                file=name, state="Ready", width=w, height=h, dpi=96,
                colors=9, nonblack=101, bright=11, sha256=digest(data),
            ))
        assert verify_native_receipt(proof, root)["t43_accepted"] is False
        mutations = (
            lambda p: p.update(schema="pianino.p09.window.v1"),
            lambda p: p["p09"].update(physical_game=True),
            lambda p: p["p09"].update(source_sha256="0" * 64),
            lambda p: p["p09"].update(mp3_sha256="0" * 64),
            lambda p: p["p09"]["native_dialogs"].pop(),
            lambda p: p["p09"]["native_dialogs"][1].update(names_verified=False),
            lambda p: p["p09"]["native_dialogs"][0].update(command=1),
            lambda p: p["p09"]["checks"].pop(),
            lambda p: p["p09"]["checks"][1].update(value=999),
            lambda p: p["p09"]["checks"][0].update(library=False),
            lambda p: next(c for c in p["p09"]["checks"]
                           if c["step"] == "P09 manual button receives focus").update(value=2384),
            lambda p: p["captures"].__setitem__(slice(None), [
                c for c in p["captures"] if c["file"] != "p09-manual-compact.png"]),
            lambda p: p["p09"]["report"].update(synthetic_fixture=False),
            lambda p: p["p09"]["report"].update(source_preserved=1),
            lambda p: p["p09"]["report"].update(exported_sha256="0" * 64),
            lambda p: p["p09"]["report"].update(physical_game=True),
            lambda p: p["p09"]["report"].update(extra="untrusted text"),
            lambda p: p["p09"]["checks"][-1].update(index=66),
            lambda p: p["p09"]["shortcuts"].update(saved_and_restarted=False),
            lambda p: p["p09"]["shortcuts"].update(custom_keys=[120, 121, 123]),
            lambda p: p["p09"]["shortcuts"].update(sha256="0" * 64),
            lambda p: p["p09"]["shortcuts"].update(physical_audio=True),
            lambda p: p["captures"].append(p["captures"][0]),
            lambda p: p["captures"][0].update(width=123),
            lambda p: p["captures"][0].update(sha256="0" * 64),
        )
        for mutate in mutations:
            wrong = copy.deepcopy(proof)
            mutate(wrong)
            try:
                verify_native_receipt(wrong, root)
            except ValueError:
                pass
            else:
                raise AssertionError("accepted altered P09 proof")
        (root / REPORT_FILE).write_bytes(CORRUPT_REPORT)
        try:
            verify_native_receipt(proof, root)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted altered P09 report export")
        (root / REPORT_FILE).write_bytes(report_fixture())
        (root / SHORTCUT_FILE).write_bytes(b"PNSHORT4" + shortcut_fixture()[8:])
        try:
            verify_native_receipt(proof, root)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted altered P09 shortcut profile")
        (root / SHORTCUT_FILE).write_bytes(shortcut_fixture())
        (root / "p09-settings.png").write_bytes(b"broken")
        try:
            verify_native_receipt(proof, root)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted altered P09 frame")
    print("P09_RECEIPT_SELF_TEST_PASS")


if __name__ == "__main__":
    self_test()
