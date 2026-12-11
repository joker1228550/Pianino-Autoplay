"""Compare two internal Rust preview executables on the same piano bank.

This development check never starts the old .NET application or opens audio devices.
All WAVs are written to a temporary directory. Only the JSON report goes to stdout.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile
import wave

FIXTURES = Path(__file__).resolve().parents[2] / "fixtures"
BANK = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
CASES = {"dettato": (12, 352800), "basic-pitch": (15, 465034), "neon-etude": (83, 843633)}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def invoke(exe, bank, midi, target, *, success=True):
    command = [exe, bank, midi, target]
    p = subprocess.run(command, capture_output=True, text=True, timeout=15, check=False)
    require((p.returncode == 0) == success, p.stderr or "unexpected success")
    if success:
        return dict(pair.split("=", 1) for pair in p.stdout.strip().split())


def check_one(exe, bank, name, target):
    midi = FIXTURES / (name + ".mid")
    fields = invoke(exe, bank, midi, target)
    notes, frames = CASES[name]
    with wave.open(str(target), "rb") as audio:
        require((audio.getframerate(), audio.getnchannels(), audio.getsampwidth(),
                 audio.getnframes()) == (44100, 1, 2, frames), "unexpected PCM header")
    require(target.stat().st_size == frames * 2 + 44, "truncated output")
    require(int(fields["clipped"]) == 0 and 0 < int(fields["peak"]) < 32768, "audio level")
    require(int(fields["notes"]) == notes, "unexpected notes")
    return {"sha256": digest(target), "midi_sha256": digest(midi),
            "notes": notes, "frames": frames, "peak": int(fields["peak"])}


def summarize(series):
    ordered = sorted(series)
    return {"median": statistics.median(series), "p95": ordered[math.ceil(len(series)*.95)-1],
            "p99": ordered[math.ceil(len(series)*.99)-1], "max": max(series), "series": series}


def compare(before, after, bank):
    require(digest(bank) == BANK, "wrong bank")
    versions = {"before": before, "after": after}
    results = {"schema": "pianino.m1.offline.v1", "os": platform.system(),
               "arch": platform.machine(), "block_frames": 512,
               "rate_hz": 44100, "channels": 1, "bank_sha256": BANK,
               "executable_sha256": {k: digest(v) for k, v in versions.items()}}
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        checks = {}
        for name in CASES:
            a = check_one(before, bank, name, root / (name + "-a.wav"))
            b = check_one(after, bank, name, root / (name + "-b.wav"))
            require(a == b, "PCM differs on " + name)
            checks[name] = a
        results["identical_outputs"] = checks
        midi = FIXTURES / "neon-etude.mid"
        protected = root / "neon-etude-a.wav"
        invoke(after, bank, midi, protected, success=False)
        require(digest(protected) == checks["neon-etude"]["sha256"], "overwritten output")
        corrupt = root / "bad.mid"
        corrupt.write_bytes(midi.read_bytes()[:-7])
        fresh = root / "new.wav"
        invoke(after, bank, corrupt, fresh, success=False)
        invoke(after, corrupt, midi, fresh, success=False)
        require(not fresh.exists() and not (root / "new.wav.partial").exists(), "partial output")
        results["negative_tests"] = ["no_overwrite", "truncated_smf", "wrong_bank"]
        series = {"before": [], "after": []}
        # Two warm-ups per version, then alternate AB and BA to reduce order bias.
        for pair in range(32):
            for key in (("before", "after") if pair % 2 == 0 else ("after", "before")):
                fields = invoke(versions[key], bank, midi, fresh)
                require(digest(fresh) == checks["neon-etude"]["sha256"], "unstable output")
                fresh.unlink()
                if pair >= 2:
                    series[key].append(int(fields["mix_us"]))
        results["neon_etude_mix_us"] = {k: summarize(v) for k, v in series.items()}
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for arg in ("before", "after", "bank"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    print(json.dumps(compare(args.before.resolve(), args.after.resolve(), args.bank.resolve()), indent=2))
