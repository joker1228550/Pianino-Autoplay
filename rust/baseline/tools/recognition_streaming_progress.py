"""Validate the actual streamed private-worker trace and unchanged receipt.

Only immutable, repository-owned synthetic media. No player, inference or
external service account. Real HTTP length may be absent; never invent it.
"""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys

from recognition_link_live import cli, receipt


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def events(raw, count):
    lines = raw.decode("utf-8").splitlines()
    require(len(lines) >= 4, "Missing transfer progress")
    parsed = []
    total = None
    done = 0
    for index, line in enumerate(lines[:-2]):
        phase, b, t = line.split(";")
        require(phase == "link-progress=receive" and b.startswith("bytes=")
                and t.startswith("total="), "Unexpected private trace")
        n = int(b[6:])
        size = None if t[6:] == "unknown" else int(t[6:])
        require(0 <= n <= count and (size is None or size == count),
                "False size or progress")
        if index == 0:
            require(n == 0, "Initial count is not zero")
            total = size
        else:
            require(n > done and size == total, "Non-monotone progress")
        done = n
        parsed.append(dict(bytes=n, total=size))
    require(done == count, "Final byte count differs")
    require(lines[-2:] == [f"link-progress=validate;bytes={count}",
                           f"link-progress=publish;bytes={count}"], "Phase order changed")
    return parsed


def main(exe, proof, pin):
    proof.mkdir(parents=True, exist_ok=False)
    queue = proof / "Queue"
    cli(exe, "--recognition-audio-init", queue)
    fixture = Path(__file__).resolve().parents[2] / "fixtures" / "recognition" / "synthetic-aac.mp4"
    raw = fixture.read_bytes()
    url = f"https://raw.githubusercontent.com/joker1228550/Pianino-Autoplay/{pin}/rust/fixtures/recognition/{fixture.name}"
    packet = b"S" + struct.pack("<H", len(url)) + url.encode("ascii")
    target = proof / fixture.name
    with subprocess.Popen(
        [str(exe), "--recognition-link-download-stdin-info", str(queue), str(target)],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    ) as p:
        try:
            p.stdin.write(packet)
            p.stdin.flush()
            p.wait(timeout=240)
            out, err = p.stdout.read(), p.stderr.read()
            require(p.returncode == 0, f"Native transfer failed: {err[-500:]!r}")
        finally:
            if p.poll() is None:
                p.kill()
                p.wait(timeout=10)
    old, info = out.decode("ascii").split("PIANINO-DOWNLOADED-SOURCE-INFO-1\n", 1)
    receipt(old, raw, "mp4")
    fields = dict(line.split("=", 1) for line in info.splitlines())
    require(fields == {"source.bytes": str(len(raw)),
                       "source.sha256": hashlib.sha256(raw).hexdigest(),
                       "source.rate": "44100", "source.channels": "1",
                       "source.frames": "10240", "activation": "none"},
            "Native source geometry receipt differs")
    trace = events(err, len(raw))
    require(target.read_bytes() == raw, "Original bytes differ")
    require(not list((queue / "jobs").iterdir()), "Transfer launched queue")
    require(url.encode() not in out + err, "URL leaked in progress")
    result = dict(schema="pianino.streaming-progress.native.v1",
                  bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest(), events=trace,
                  distinct_phases=True, original_exact=True, source_geometry=fields,
                  automatic_activation=False)
    (proof / "check.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result))


if __name__ == "__main__":
    require(len(sys.argv) == 4, "worker.exe proof-directory commit-sha")
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3])
