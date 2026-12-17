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
    ("P09 exact decoded PCM frames", 131, 4410, False),
    ("P09 analysis worker joined", 140, 0, False),
    ("P09 attachment remains disabled", 132, 0, False),
    ("P09 attached track control available", 148, 1, False),
    ("P09 attachment enabled explicitly", 132, 1, False),
    ("P09 exact one millisecond offset", 133, 1, False),
    ("P09 track draft dirty", 138, 1, False),
    ("P09 track saved", 138, 0, False),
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
    ("P09 live page", 129, 2, False),
    ("P09 CI explicitly rejects live start", 142, 1, False),
    ("P09 no live worker in CI", 141, 0, False),
    ("P09 compact live page", 129, 2, False),
    ("P09 compact live still blocked", 141, 0, False),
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
    ("P09 recovery back to settings", 129, 0, False),
    ("P09 recovery settings closed", 129, -1, False),
    ("P09 recovery preparation closed", 100, 0, False),
)
FRAMES = {
    "p09-settings.png": (880, 520),
    "p09-calibration.png": (880, 520),
    "p09-calibration-compact.png": (864, 515),
    "p09-live-blocked.png": (880, 520),
    "p09-recovery-blocked.png": (880, 520),
    "p09-vocal-library.png": (880, 520),
    "p09-settings-compact.png": (864, 515),
    "p09-live-compact.png": (864, 515),
    "p09-vocal-library-compact.png": (864, 515),
}
PNG = b"\x89PNG\r\n\x1a\n"


def digest(data):
    return sha256(data).hexdigest()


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


def verify_native_receipt(proof, frame_root):
    """Refuse missing, mismatched or overclaimed native evidence."""
    p09 = proof.get("p09", {})
    midi, vocal = fixture_hashes()
    if (proof.get("schema") != "pianino.m1.window.v1"
            or proof.get("passed") is not True
            or proof.get("closed_cleanly") is not True
            or p09.get("passed") is not True
            or p09.get("physical_game") is not False
            or p09.get("physical_audio") is not False
            or p09.get("midi_sha256") != midi
            or p09.get("source_sha256") != vocal):
        raise ValueError("missing exact P09 native fixture or receipt")
    checks = p09.get("checks", [])
    if len(checks) != len(EXPECTED):
        raise ValueError("incomplete P09 native checks")
    for row, (step, metric, value, library) in zip(checks, EXPECTED):
        if (row.get("step") != step or type(row.get("metric")) is not int
                or row["metric"] != metric or type(row.get("value")) is not int
                or row["value"] != value or row.get("library") is not library):
            raise ValueError(f"P09 native check differs: {step}")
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
                "checks": [
                    dict(step=s, metric=m, value=v, library=b)
                    for s, m, v, b in EXPECTED
                ],
            },
            "captures": [],
        }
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
            lambda p: p["p09"]["checks"].pop(),
            lambda p: p["p09"]["checks"][1].update(value=999),
            lambda p: p["p09"]["checks"][0].update(library=False),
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
