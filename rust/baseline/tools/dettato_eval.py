#!/usr/bin/env python3
"""Explicit original-weight Dettato CPU diagnostic gate, not release approval.

The production Rust host never downloads. This isolated test tool acquires
the exact eight published files, verifies them and compares two independent
processes. No weights, source trees or environments enter evidence artifacts.
"""
import argparse
from bisect import bisect_left, bisect_right
from collections import Counter, defaultdict, deque
from hashlib import sha1, sha256
import json
import math
import os
from pathlib import Path
import platform
import re
import struct
import subprocess
import sys
import time
import urllib.request
import wave

import dettato_context_parity

LOCK = "c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605"
SOURCE = "097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a"
PINS = (
    ("dettato", "a0d1e354d282c4ed458b83b287065587979b053e",
     (915, "d56621d0485d9372c96a5a49279217bed7848b3a6c0290af44caf9f63facb0ff"),
     (61227952, "696d22c5341c6e3df1bdb5670cb7945b65aa36f06811dfa5dfe73dc06cd53be5")),
    ("dettato-evidence", "5633f28ee330a48bc31bdd3f9f98bb1a71206141",
     (251, "5052292c6442556ffc86a849842b227f8a78a31580caa69b63057b2462c769cd"),
     (19731388, "25f06767a6ad72a9d409701b11ae500bd54622b3d7ddde8dd51152a148a3833a")),
    ("dettato-grouper", "5a94cea2329f53228d7bcf1fd6a9f8d9778cc75b",
     (2229, "025e37426753b3b6b648d905d004bad94d4bce49f81511d7125fc37dd468e667"),
     (11603972, "4d46f18dc59201d4392b5ee31a3e0640ea89268cf1fa7b8b087dcd910193e07c")),
    ("dettato-drums", "97801f2328e32e4c87b12586aa81121f62cacacb",
     (1539, "99e1e546a015c9527cde1e58d52e0a6f00ba41f375c685604abd54dd4a0b61e2"),
     (20195244, "fbdf6243f721dc2e445270671a9361104028d331b6b9d4641ce24102cdef9613")),
)
NAMES = ("config.json", "model.safetensors")
ONSET = .05


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as f:
        return sha256_file(f)


def sha256_file(stream):
    h = sha256()
    for block in iter(lambda: stream.read(1024 * 1024), b""):
        h.update(block)
    return h.hexdigest()


def write_json(path, value):
    with path.open("x", encoding="utf-8") as f:
        json.dump(value, f, indent=2, ensure_ascii=False, allow_nan=False)
        f.write("\n")


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def pinned_files():
    for name, revision, *specs in PINS:
        for filename, (size, checksum) in zip(NAMES, specs):
            yield name, revision, filename, size, checksum


def verify_file(path, size, checksum):
    require(not path.is_symlink() and path.is_file(), "Missing regular pinned file: " + path.name)
    require(path.stat().st_size == size and digest(path) == checksum,
            "Pinned model size or SHA-256 differs: " + path.parent.name + "/" + path.name)


def fetch_file(url, path, size, checksum):
    # Bounded transfer, immutable revision, no credentials or main fallback.
    tmp = path.with_suffix(path.suffix + ".partial")
    require(not path.exists() and not tmp.exists(), "Refusing to overwrite model data")
    request = urllib.request.Request(url, headers={"User-Agent": "Pianino-Dettato-Evaluation/1"})
    with urllib.request.urlopen(request, timeout=90) as response, tmp.open("xb") as out:
        require(response.geturl().startswith("https://"), "Non-HTTPS redirect")
        h = sha256()
        count = 0
        while True:
            block = response.read(min(1024 * 1024, size - count + 1))
            if not block:
                break
            count += len(block)
            require(count <= size, "Model download exceeds pinned size")
            h.update(block)
            out.write(block)
        require(count == size and h.hexdigest() == checksum, "Downloaded model differs from pin")
        out.flush()
        os.fsync(out.fileno())
    os.link(tmp, path)
    tmp.unlink()
    verify_file(path, size, checksum)


def verify_models(models):
    rows = []
    for name, revision, filename, size, checksum in pinned_files():
        path = models / name / filename
        verify_file(path, size, checksum)
        rows.append(dict(model=name, revision=revision, file=filename, bytes=size, sha256=checksum))
    require(sum(r["bytes"] for r in rows) == 112763490, "Incomplete model inventory")
    return rows


def note(on, off, pitch, program=0, drum=False, velocity=80):
    return dict(on=on, off=off, pitch=pitch, program=program, drum=drum, velocity=velocity)


def fixture(path, rate, seconds, notes, dynamics=False):
    samples = [0.] * round(seconds * rate)
    for index, n in enumerate(notes):
        start, end = round(n["on"] * rate), round(n["off"] * rate)
        pitch = n["pitch"]
        hz = 440 * 2 ** ((pitch - 69) / 12)
        # Original deterministic test signals, not a real piano or drum recording.
        seed = 17 + index
        gain = .14 * n["velocity"]/80 if dynamics and not n["drum"] else .14
        for j in range(end - start):
            t = j / rate
            envelope = min(1., t / .006) * min(1., (end - start - j) / (.025 * rate))
            if n["drum"]:
                seed = (1664525 * seed + 1013904223) & 0xffffffff
                value = ((seed / 0x100000000) * 2 - 1) * math.exp(-30 * t)
                value += math.sin(2 * math.pi * 95 * t) * math.exp(-45 * t)
            else:
                value = sum(math.sin(2 * math.pi * hz * k * t) / k ** 1.6 for k in range(1, 7))
                value *= math.exp(-2.8 * t)
            samples[start+j] += gain * envelope * value
    with path.open("xb") as stream, wave.open(stream, "wb") as out:
        out.setparams((1, 2, rate, 0, "NONE", "not compressed"))
        out.writeframes(b"".join(struct.pack("<h", round(max(-1., min(1., v)) * 32767))
                                 for v in samples))


def instrument_fixture(path, rate, seconds, notes):
    """Distinct synthetic timbres, not samples of the named GM instruments."""
    samples = [0.] * round(seconds*rate)
    for n in notes:
        start,end = round(n["on"]*rate),round(n["off"]*rate)
        hz = 440*2**((n["pitch"]-69)/12)
        for k in range(end-start):
            t = k/rate
            if n["program"] == 0:
                value = sum(math.sin(2*math.pi*hz*h*t)/h**1.6 for h in range(1,7))
                value *= math.exp(-2.8*t)
            else:
                value = sum(math.sin(2*math.pi*hz*h*t)/h for h in (1,3,5))
                value *= .8+.2*math.sin(2*math.pi*5*t)
            envelope = min(1.,t/.012)*min(1.,(end-start-k)/(.025*rate))
            samples[start+k] += .10*envelope*value
    with path.open("xb") as stream, wave.open(stream,"wb") as out:
        out.setparams((1,2,rate,0,"NONE","not compressed"))
        out.writeframes(b"".join(struct.pack("<h",round(max(-1.,min(1.,v))*32767))
                                 for v in samples))


def percussion_fixture(path, rate, seconds, notes):
    """Deterministic, distinct *synthetic* timbre proxies for GM kit notes.
    Unlike the original generic-noise fixture, each class has a different
    envelope/spectrum. Not a recording, not evidence of real drum accuracy.
    """
    samples = [0.] * round(seconds*rate)
    for i,n in enumerate(notes):
        start, end = round(n["on"]*rate), round(n["off"]*rate)
        seed = 71+i*109
        prev = 0.
        hz = 440*2**((n["pitch"]-69)/12)
        for k in range(end-start):
            t = k/rate
            seed = (1664525*seed+1013904223)&0xffffffff
            noise = 2*(seed/0x100000000)-1
            high = noise-prev
            prev = noise
            if not n["drum"]:
                v = sum(math.sin(2*math.pi*hz*h*t)/h**1.6 for h in range(1,7))*math.exp(-2.8*t)
                v *= min(1.,t/.006)*min(1.,(end-start-k)/(.025*rate))
                gain = .10
            elif n["pitch"] == 36:
                phase = 2*math.pi*(48*t+45*.023*(1-math.exp(-t/.023)))
                v = math.sin(phase)*math.exp(-19*t)+.13*noise*math.exp(-100*t)
                gain = .25
            elif n["pitch"] == 38:
                v = .7*noise*math.exp(-24*t)+.3*math.sin(2*math.pi*184*t)*math.exp(-43*t)
                gain = .19
            elif n["pitch"] == 42:
                v = .5*high*math.exp(-65*t)
                gain = .13
            elif n["pitch"] == 45:
                phase = 2*math.pi*(104*t+38*.028*(1-math.exp(-t/.028)))
                v = math.sin(phase)*math.exp(-13*t)+.12*noise*math.exp(-45*t)
                gain = .20
            else:
                raise ValueError("Unknown synthetic percussion proxy")
            samples[start+k] += gain*n["velocity"]/80*v
    with path.open("xb") as stream, wave.open(stream,"wb") as out:
        out.setparams((1,2,rate,0,"NONE","not compressed"))
        out.writeframes(b"".join(struct.pack("<h",round(max(-1.,min(1.,v))*32767))
                                 for v in samples))


# Existing repository-owned sampled piano evidence from the Basic Pitch
# acceptance; not a live recording or a new externally downloaded track.
# Bind each byte stream to the already reviewed Git blob, then carry
# SHA-256 into the new independent benchmark manifest.
SAMPLED = (
    ("progress/M1-pitch/dusk.wav", 967598, "ee0f972fd91f2502b1407bc6e5640df11f6b34fb"),
    ("fixtures/p06-dusk.mid", 514, "871e0a6f21b695df7226cfe7594a8330e1ae6299"),
    ("progress/M1-pitch/quality.json", 18739, "4730c1e6a47f764c64bba85fafe584a117b22eda"),
)


def sampled_bytes():
    root = Path(__file__).resolve().parents[2]
    files = []
    for name, size, expected in SAMPLED:
        path = root / name
        require(path.is_file() and not path.is_symlink(), "Missing regular sampled corpus source")
        data = path.read_bytes()
        require(len(data) == size and sha1(f"blob {size}\0".encode("ascii") + data).hexdigest() == expected,
                "Previously verified sampled fixture differs: " + name)
        files.append(data)
    return files


def sampled_case(folder):
    import io
    audio, midi, quality = sampled_bytes()
    with wave.open(io.BytesIO(audio), "rb") as w:
        frames, rate = w.getnframes(), w.getframerate()
        require((w.getnchannels(), w.getsampwidth(), rate, w.getcomptype()) == (1, 2, 44100, "NONE")
                and frames == 483777 and len(w.readframes(frames)) == 2*frames,
                "Unexpected sampled WAV geometry")
    seconds = frames/rate
    previous = json.loads(quality)["notes"]["p06-dusk"]
    require(len(previous) == 30, "Unexpected original annotation count")
    truth = [note(r["start_us"]/1e6, r["end_us"]/1e6, r["pitch"], velocity=r["velocity"])
             for r in previous]
    require(all(0 <= r["on"] < r["off"] <= seconds for r in truth), "Annotation outside sampled input")
    with (folder / "sampled-dusk.wav").open("xb") as out:
        out.write(audio)
    with (folder / "sampled-dusk.mid").open("xb") as out:
        out.write(midi)
    return dict(id="sampled-dusk", file="sampled-dusk.wav", source_sha256=sha256(audio).hexdigest(),
                rate=rate, seconds=seconds, kind="sampled-render", truth=truth,
                provenance="Repository P06-dusk original MIDI rendered with the verified CC0 upright piano bank",
                annotation="Existing M1-pitch Rust MIDI parse, independently checked against pinned MIDI in this gate",
                truth_midi_file="sampled-dusk.mid", truth_midi_sha256=sha256(midi).hexdigest(),
                pinned_source_blobs=[dict(file=n, git_blob=sha, bytes=size) for n,size,sha in SAMPLED])


def verify_sampled_midi(case, corpus):
    # This independent parser is only used with the pinned sampled-render
    # case; do not silently use a transcription as ground truth.
    from fractions import Fraction
    import mido
    path = corpus / case["truth_midi_file"]
    require(digest(path) == case["truth_midi_sha256"], "Sampled source MIDI changed")
    mf = mido.MidiFile(path, clip=False)
    require(mf.type in (0, 1) and mf.ticks_per_beat > 0, "Invalid reference MIDI clock")
    elapsed = Fraction(0)
    tempo = 500000
    active = defaultdict(deque)
    actual = []
    for message in mido.merge_tracks(mf.tracks):
        elapsed += Fraction(message.time * tempo, mf.ticks_per_beat)
        if message.type == "set_tempo":
            tempo = message.tempo
        elif message.type in ("note_on", "note_off"):
            key = (message.channel, message.note)
            if message.type == "note_on" and message.velocity:
                active[key].append((round(elapsed), message.velocity))
            else:
                require(active[key], "Unpaired reference note-off")
                start, vel = active[key].popleft()
                actual.append((key[1], start, round(elapsed), vel))
    require(not any(active.values()), "Unpaired reference note-on")
    expected = [(r["pitch"], round(r["on"]*1e6), round(r["off"]*1e6), r["velocity"])
                for r in case["truth"]]
    require(sorted(actual) == sorted(expected), "Independent MIDI truth differs from pinned M1 annotation")
    return dict(verified=True, notes=len(actual), sha256=case["truth_midi_sha256"])


def decay_fixture(path, rate, seconds, notes, damping):
    """A second held-out synthetic family. Key-off is a change in decay
    constant, not the instant of silence. No matching against model output
    or fitted correction parameters when generating the audio.
    """
    samples = [0.] * round(seconds*rate)
    for n in notes:
        start, end = round(n["on"]*rate), round(n["off"]*rate)
        hz = 440 * 2 ** ((n["pitch"] - 69)/12)
        tail = min(len(samples), end + round(.25*rate))
        for i in range(start, tail):
            t = (i-start)/rate
            release = max(0., (i-end)/rate)
            env = min(1., t/.008) * math.exp(-1.6*t - damping*release)
            value = sum(math.sin(2*math.pi*hz*k*t + .17*k)/k**1.7 for k in range(1,5))
            samples[i] += .13 * n["velocity"]/80 * env * value
    with path.open("xb") as stream, wave.open(stream, "wb") as out:
        out.setparams((1,2,rate,0,"NONE","not compressed"))
        out.writeframes(b"".join(struct.pack("<h", round(max(-1.,min(1.,x))*32767)) for x in samples))


def create_corpus(work, suite):
    cases = [
        ("pitched-smoke", 16000, 1.5, [note(.2, .63, 60), note(.8, 1.28, 67)]),
    ]
    if suite in ("sampled", "acoustic", "study", "release", "drums"):
        cases = []
    if suite in ("long", "instruments", "partition-probe", "global-probe", "instrument-scope"):
        # Distinct synthetic attacks in all three ownership intervals,
        # two held notes across the boundaries, and a silent final tail.
        # A complete multi-segment test, not an annotated live recording.
        cases = [("three-segments-22k", 22050, 33.5,
                  [note(.25,.8,60), note(7.5,8.05,64), note(15.25,16.14,67),
                   note(16.36,16.85,72), note(23.4,24.0,60),
                   note(31.25,32.14,65), note(32.4,32.96,69)])]
    if suite in ("instruments", "partition-probe", "global-probe", "instrument-scope"):
        # Separate sources with no common overlap anchors, and two
        # concurrent timbres with distinct pitch ranges near the seam.
        cases += [
            ("disjoint-timbres-22k", 22050, 21.,
             [note(.4,1.1,60),note(4.,4.7,64),note(8.,8.6,67),
              note(17.,17.7,48,program=71),note(18.,18.7,52,program=71),
              note(19.,19.7,55,program=71)]),
            ("dual-timbres-22k", 22050, 21.,
             [note(on,on+.55,pitch,program=program)
              for on,pitch,program in ((.5,60,0),(1.,48,71),(13.,64,0),(13.5,50,71),
                  (14.,67,0),(14.5,52,71),(15.7,69,0),(15.8,55,71),
                  (16.7,72,0),(17.,57,71),(18.,67,0),(18.5,52,71))]),
        ]
    if suite in ("attention", "lane", "full", "candidate"):
        cases += [
            ("polyphony-22k", 22050, 2.4,
             [note(.15, .8, 60), note(.15, .8, 64), note(.15, .8, 67),
              note(.9, 1.3, 60), note(1.32, 2.1, 60), note(1.45, 2.05, 72)]),
            ("overlap-44k", 44100, 4.2,
             [note(.14,.94,48), note(.14,.67,60), note(.36,1.18,64),
              note(.58,1.39,67), note(.98,1.77,55), note(1.10,1.91,72),
              note(1.48,2.14,60), note(1.92,2.83,50), note(2.13,3.10,62),
              note(2.31,3.31,65), note(2.66,3.66,69), note(3.14,3.88,74)]),
        ]
    if suite in ("release", "full", "candidate", "drums"):
        cases += [
            ("silence-48k", 48000, 1.0, []),
            ("mixed-44k", 44100, 2.4,
             [note(.15, .7, 60), note(.85, 1.6, 67), note(.18, .29, 36, drum=True),
              note(.83, .94, 38, drum=True), note(1.5, 1.62, 36, drum=True)]),
        ]
    if suite == "full":
        cases += [
            ("melody-16k", 16000, 4.1,
             [note(.12 + .37*i, .43 + .37*i, pitch)
              for i, pitch in enumerate((64, 64, 65, 67, 67, 65, 64, 62, 60, 60))]),
        ]
    if suite in ("acoustic", "full", "study", "release", "candidate"):
        # The old fixtures retain their exact PCM identity. This additional
        # signal varies amplitude independently of pitch and timing; the
        # note velocity is the known generator parameter, not a recording.
        cases.append(("dynamics-16k", 16000, 4.1,
                      [note(.15 + .76*i, .55 + .76*i, 69, velocity=v)
                       for i, v in enumerate((80, 40, 120, 60, 100))]))
    if suite in ("study", "full", "release", "candidate"):
        cases += [
            ("damped-22k", 22050, 3.4,
             [note(.14,.64,64,velocity=56), note(.94,1.41,72,velocity=92),
              note(1.70,2.15,60,velocity=76), note(2.45,2.94,67,velocity=108)]),
            ("long-decay-16k", 16000, 3.4,
             [note(.12,.57,60,velocity=72), note(.9,1.42,67,velocity=84),
              note(1.74,2.19,76,velocity=96), note(2.5,2.96,64,velocity=60)]),
        ]
    if suite in ("release", "full", "note", "candidate"):
        cases += [
            ("slow-hinge-44k", 44100, 3.3,
             [note(.18,.83,57,velocity=66), note(1.13,1.70,71,velocity=102),
              note(2.03,2.75,65,velocity=84)]),
            ("gentle-hinge-16k", 16000, 3.4,
             [note(.15,.78,62,velocity=89), note(1.11,1.85,74,velocity=70),
              note(2.14,2.87,69,velocity=96)]),
        ]
    if suite in ("note", "full", "candidate"):
        cases.append(("gentle-holdout-22k", 22050, 4.4,
                      [note(.22,.94,55,velocity=64), note(1.41,2.16,70,velocity=98),
                       note(2.83,3.58,77,velocity=83)]))
    if suite in ("drums", "full"):
        cases += [
            ("kit-proxy-44k", 44100, 3.1,
             [note(on,on+.13,pitch,drum=True,velocity=v)
              for on,pitch,v in ((.16,36,92),(.4,42,64),(.64,38,85),(.88,42,73),
                  (1.12,36,104),(1.12,42,78),(1.6,38,90),(1.84,42,61),
                  (2.08,45,88),(2.32,36,80),(2.56,42,70))]),
            ("kit-mixed-48k", 48000, 2.9,
             [note(.12,.81,60),note(.38,1.15,67),note(1.35,2.15,64)]
             + [note(on,on+.13,pitch,drum=True,velocity=v)
                for on,pitch,v in ((.2,36,92),(.46,42,75),(.72,38,94),
                     (.98,42,64),(1.24,36,101),(1.76,38,81),(2.02,45,80),(2.28,42,71))]),
        ]
    folder = work / "corpus"
    folder.mkdir()
    manifest = []
    for name, rate, duration, notes in cases:
        path = folder / (name + ".wav")
        dynamics = name == "dynamics-16k"
        decay = {"damped-22k":18., "long-decay-16k":4.,
                 "slow-hinge-44k":6.5, "gentle-hinge-16k":2.5,
                 "gentle-holdout-22k":2.8}.get(name)
        if name in ("disjoint-timbres-22k", "dual-timbres-22k"):
            instrument_fixture(path,rate,duration,notes)
        elif name in ("kit-proxy-44k", "kit-mixed-48k"):
            percussion_fixture(path,rate,duration,notes)
        elif decay is None:
            fixture(path, rate, duration, notes, dynamics=dynamics)
        else:
            decay_fixture(path, rate, duration, notes, decay)
        manifest.append(dict(id=name, file=path.name, source_sha256=digest(path), rate=rate,
                             seconds=duration, kind="synthetic", truth=notes,
                             velocity_truth="linear-synthetic-amplitude" if dynamics or decay is not None else "annotation"))
    if suite in ("sampled", "full", "acoustic", "study", "release", "attention", "lane", "note", "candidate", "drums", "taps", "stem", "lane-plan", "grid-release", "profile-stream", "cluster", "repair-parallel"):
        manifest.append(sampled_case(folder))
    write_json(work / "evidence" / "corpus.json", manifest)


def prepare(work, suite):
    work.mkdir()
    evidence = work / "evidence"
    evidence.mkdir()
    create_corpus(work, suite)
    models = work / "models"
    models.mkdir()
    for name, _, _, _ in PINS:
        (models / name).mkdir()
    for name, revision, filename, size, checksum in pinned_files():
        url = f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}"
        print(f"Fetch {name}/{filename}: {size} bytes", flush=True)
        fetch_file(url, models / name / filename, size, checksum)
    rows = verify_models(models)
    write_json(evidence / "weights.json", dict(verified=True, lock_sha256=LOCK, files=rows,
                                                total_bytes=sum(r["bytes"] for r in rows)))
    print("M1_DETTATO_PINNED_WEIGHTS_PASS eight files, 112763490 bytes", flush=True)


def measured(argv, evidence, name, timeout, env=None):
    # Linux GNU time reports the isolated process high-water RSS, not a
    # sampled value or the sum of raw tensor sizes. Keep startup in wall time.
    require(sys.platform.startswith("linux"), "This measurement gate requires Linux GNU time")
    stdout = evidence / (name + ".stdout.txt")
    stderr = evidence / (name + ".stderr.txt")
    stats = evidence / (name + ".time.txt")
    start = time.monotonic()
    code = None
    timed_out = False
    with stdout.open("xb") as out, stderr.open("xb") as err:
        try:
            p = subprocess.Popen(["/usr/bin/time", "-f", "%M", "-o", str(stats), *map(str, argv)],
                                 stdout=out, stderr=err, env=env, start_new_session=True)
            try:
                code = p.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                import signal
                os.killpg(p.pid, signal.SIGKILL)
                p.wait()
                timed_out = True
        finally:
            elapsed = time.monotonic() - start
    rss = None
    if stats.is_file():
        raw = stats.read_text(encoding="ascii", errors="replace").splitlines()
        if raw and raw[-1].isdigit():
            rss = int(raw[-1])
    receipt = dict(exit_code=code, timeout=timed_out, wall_seconds=elapsed, peak_rss_kib=rss)
    write_json(evidence / (name + ".measurement.json"), receipt)
    print(name, json.dumps(receipt), flush=True)
    return receipt, stdout.read_text(encoding="utf-8", errors="replace")


def graph(work, host):
    evidence = work / "evidence"
    verify_models(work / "models")
    result = {}
    for flag, name, marker in [
        ("--dettato-check-models", "containers", "status=verified-dettato-containers;inference=none;writes=none"),
        ("--dettato-check-graph", "graphs", "status=verified-dettato-four-graphs;inference=none;writes=none"),
    ]:
        receipt, stdout = measured([host, flag, work / "models"], evidence, name, 180)
        rows = stdout.splitlines()
        require(receipt["exit_code"] == 0 and receipt["peak_rss_kib"] is not None,
                "Native model check failed: " + name)
        require(len(rows) == 5 and rows[-1] == marker, "Incomplete native model receipt")
        names = []
        for line in rows[:-1]:
            found = re.fullmatch(r"model=([a-z-]+);tensors=([0-9]+);data\.bytes=([0-9]+)", line)
            require(found and int(found[2]) > 0 and int(found[3]) > 0, "Invalid tensor receipt")
            names.append(found[1])
        require(names == [p[0] for p in PINS], "Wrong native models")
        result[name] = dict(receipt, tensor_receipts=rows[:-1])
    write_json(evidence / "graph-verification.json", dict(passed=True, inference=False, checks=result))
    print("M1_DETTATO_ORIGINAL_GRAPHS_PASS", flush=True)


def inspect_native_smf(data, seconds, *, allow_repeated_programs=False):
    """Independently validate the exact native writer's bounded SMF1 subset.

    Unlike a generic MIDI reader, require a fixed source clock, one
    conductor, unique port/channel and GM tracks, explicit status bytes,
    canonical ordering and exact End-of-Track including trailing silence.
    This small reader has no runtime dependency and is also used on Windows.
    """
    require(isinstance(data, bytes) and 14 <= len(data) <= 16*1024*1024
            and math.isfinite(seconds) and 0 < seconds <= 1800, "Invalid native MIDI envelope")
    require(data[:8] == b"MThd\0\0\0\x06", "Invalid native SMF header")
    fmt, count, ppq = struct.unpack_from(">HHH", data, 8)
    require(type(allow_repeated_programs) is bool, "Invalid native routing mode")
    maximum_tracks = 137 if allow_repeated_programs else 130
    require(fmt == 1 and 2 <= count <= maximum_tracks and ppq == 4800, "Invalid native SMF geometry")
    end_tick = round(seconds * 9600)
    cursor = 14
    tracks, notes = [], []
    routes, instruments = set(), set()
    for track_index in range(count):
        require(cursor + 8 <= len(data) and data[cursor:cursor+4] == b"MTrk",
                "Missing native track")
        length = struct.unpack_from(">I", data, cursor+4)[0]
        cursor += 8
        limit = cursor + length
        require(length > 0 and limit <= len(data), "Truncated native track")

        def take(n):
            nonlocal cursor
            require(0 <= n <= limit-cursor, "Truncated native event")
            value = data[cursor:cursor+n]
            cursor += n
            return value

        def vlq():
            value = 0
            for i in range(4):
                b = take(1)[0]
                require(i != 0 or b != 128, "Noncanonical native VLQ")
                value = (value << 7) | (b & 127)
                if b < 128:
                    return value
            raise ValueError("Oversized native VLQ")

        if track_index == 0:
            require(take(7) == b"\0\xff\x51\x03\x07\xa1\x20", "Wrong conductor tempo")
            require(vlq() == end_tick and take(3) == b"\xff\x2f\0"
                    and cursor == limit, "Wrong conductor end tick")
            tracks.append(dict(kind="conductor", end_tick=end_tick, notes=0))
            continue
        require(take(3) == b"\0\xff\x03", "Missing native track name")
        name_len = vlq()
        require(name_len <= 240, "Oversized native track name")
        take(name_len)
        require(take(4) == b"\0\xff\x21\x01", "Missing native port")
        port = take(1)[0]
        require(port <= 8, "Invalid native MIDI port")
        # The writer emits a program change on pitched tracks only.
        channel = None
        program = 0
        if cursor+3 <= limit and data[cursor] == 0 and data[cursor+1] >> 4 == 12:
            _, status, program = take(3)
            channel = status & 15
            require(channel != 9 and program < 128, "Invalid native program change")
        else:
            channel = 9
            require(port == 0, "Invalid native drum port")
        drum = channel == 9
        route, instrument = (port, channel), (drum, program)
        require(route not in routes and (instrument not in instruments
                or allow_repeated_programs and not drum), "Duplicate native track routing")
        routes.add(route)
        instruments.add(instrument)
        active = defaultdict(deque)
        tick = 0
        previous = None
        first_note = len(notes)
        ended = False
        while cursor < limit:
            tick += vlq()
            require(tick <= end_tick, "Native event outside source clock")
            status = take(1)[0]
            if status == 255:
                require(take(2) == b"\x2f\0" and tick == end_tick and cursor == limit,
                        "Wrong native End-of-Track")
                ended = True
                break
            require(status in (0x80|channel, 0x90|channel), "Unexpected native channel event")
            pitch, velocity = take(2)
            require(pitch < 128 and velocity < 128, "Invalid native note data")
            event = (tick, status, pitch, velocity)
            require(previous is None or previous <= event, "Noncanonical native note order")
            previous = event
            if status >> 4 == 9:
                require(velocity > 0, "Zero native attack velocity")
                active[pitch].append((tick, velocity))
            else:
                require(velocity == 0 and active[pitch], "Unpaired native note-off")
                start, vel = active[pitch].popleft()
                require(start < tick and len(notes) < 200000, "Invalid native note length/count")
                notes.append(note(start/9600, tick/9600, pitch, program, drum, vel))
        require(ended and not any(active.values()) and len(notes) > first_note,
                "Missing native track end or unpaired/empty notes")
        tracks.append(dict(kind="drum" if drum else "pitched", port=port, channel=channel,
                           program=program, end_tick=end_tick, notes=len(notes)-first_note))
    require(cursor == len(data) and notes, "Trailing native MIDI data or empty result")
    return dict(format=fmt, ppq=ppq, tempo_us=500000, end_tick=end_tick,
                tracks=tracks, notes=notes)


def midi_events(path, seconds, *, allow_repeated_programs=False):
    import mido
    mf = mido.MidiFile(path, clip=False)
    require(mf.type == 1 and mf.ticks_per_beat == 4800, "Expected native SMF1 clock")
    rows = []
    for track in mf.tracks:
        tick = 0
        port = 0
        programs = {}
        active = defaultdict(deque)
        for message in track:
            tick += message.time
            if message.type == "set_tempo":
                require(message.tempo == 500000, "Unexpected native tempo")
            elif message.type == "midi_port":
                port = message.port
            elif message.type == "program_change":
                programs[port, message.channel] = message.program
            elif message.type in ("note_on", "note_off"):
                key = (port, message.channel, message.note)
                if message.type == "note_on" and message.velocity:
                    active[key].append((tick, message.velocity, programs.get(key[:2], 0)))
                else:
                    require(active[key], "Unpaired note-off")
                    start, velocity, program = active[key].popleft()
                    drum = message.channel == 9
                    require(start < tick and tick <= round(seconds * 9600) + 1, "MIDI note outside source")
                    rows.append(note(start / 9600, tick / 9600, message.note,
                                     0 if drum else program, drum, velocity))
        require(not any(active.values()), "Unpaired note-on")
    canonical = inspect_native_smf(path.read_bytes(), seconds,
                                   allow_repeated_programs=allow_repeated_programs)
    require(rows == canonical["notes"], "Independent native SMF readers disagree")
    return rows


def match_notes(reference, predicted, program=False):
    # Identical ordered one-to-one onset matching per key, now retaining
    # the original row indices. Stable ties and repeated equal-pitch notes
    # are not collapsed. Offset/velocity metrics use these same pairs.
    def groups(rows):
        out = defaultdict(list)
        for index, row in enumerate(rows):
            require(0 <= row["pitch"] <= 127 and math.isfinite(row["on"])
                    and math.isfinite(row["off"]) and row["off"] > row["on"], "Invalid event")
            key = (row["drum"], row["pitch"], row["program"] if program else 0)
            out[key].append(index)
        return {key: sorted(items, key=lambda i: (rows[i]["on"], rows[i]["off"]))
                for key, items in out.items()}
    ref, pred = groups(reference), groups(predicted)
    pairs = []
    for key in sorted(ref.keys() | pred.keys()):
        a, b = ref.get(key, []), pred.get(key, [])
        i = j = 0
        while i < len(a) and j < len(b):
            delta = predicted[b[j]]["on"] - reference[a[i]]["on"]
            if delta < -ONSET:
                j += 1
            elif delta > ONSET:
                i += 1
            else:
                pairs.append((a[i], b[j]))
                i += 1
                j += 1
    return pairs


def offset_ok(a, b):
    return abs(a["off"] - b["off"]) <= max(.05, .2 * (a["off"] - a["on"]))


def compare(reference, predicted, program=False):
    pairs = [(reference[i], predicted[j]) for i, j in match_notes(reference, predicted, program)]
    tp = len(pairs)
    precision = tp / len(predicted) if predicted else float(not reference)
    recall = tp / len(reference) if reference else float(not predicted)
    good_offsets = sum(offset_ok(a, b) for a, b in pairs)
    return dict(reference=len(reference), predicted=len(predicted), matched=tp,
                false_positive=len(predicted)-tp, missed=len(reference)-tp,
                precision=precision, recall=recall,
                onset_f1=2*precision*recall/(precision+recall) if precision+recall else 0.,
                offset_f1=2*good_offsets/(len(reference)+len(predicted))
                if reference or predicted else 1.,
                onset_mae_ms=1000*sum(abs(a["on"]-b["on"]) for a,b in pairs)/tp if tp else None,
                offset_mae_ms=1000*sum(abs(a["off"]-b["off"]) for a,b in pairs)/tp if tp else None,
                velocity_mae=sum(abs(a["velocity"]-b["velocity"]) for a,b in pairs)/tp if tp else None)


def annotation_comparison(case, predicted, program=False):
    result = compare(case["truth"],predicted,program)
    if case.get("velocity_truth")=="not-annotated":
        result["velocity_mae"] = None
    return result


def unique_program_attribution(truth, native, upstream):
    """Compare GM labels only on mutually unique pitch/onset candidates.

    A dense repeat or unison is ambiguous, not a proven wrong instrument.
    Use the same inclusive subtraction predicate as match_notes. Results
    supplement the existing ordered and strict metrics; no change to gates.
    """
    truth, native, upstream = ([n for n in rows if not n["drum"]]
                               for rows in (truth, native, upstream))
    states = ("absent", "ambiguous", "correct", "wrong")

    def index(rows):
        by_pitch = defaultdict(list)
        for i, row in enumerate(rows):
            require(type(row["pitch"]) is int and 0<=row["pitch"]<=127
                    and type(row["program"]) is int and 0<=row["program"]<=127
                    and math.isfinite(row["on"]), "Invalid attribution event")
            by_pitch[row["pitch"]].append((row["on"], i))
        return {k:sorted(v) for k,v in by_pitch.items()}

    def near(rows, on):
        # Search the monotone subtraction itself, not on +/- tolerance:
        # adding the tolerance can round across the strict evaluator edge.
        delta = lambda pair: pair[0]-on
        return (bisect_left(rows, -ONSET, key=delta),
                bisect_right(rows, ONSET, key=delta))

    t, n, u = map(index, (truth, native, upstream))

    def classify(row, rows, ix):
        candidates = ix.get(row["pitch"], [])
        first, end = near(candidates, row["on"])
        if first == end:
            return "absent", None
        if end-first != 1:
            return "ambiguous", None
        predicted = rows[candidates[first][1]]
        ref_candidates = t[row["pitch"]]
        a,b = near(ref_candidates, predicted["on"])
        if b-a != 1:
            return "ambiguous", None
        program = predicted["program"]
        return ("correct" if program==row["program"] else "wrong"), program

    matrix = Counter()
    by_program = defaultdict(Counter)
    confusions = {"native":Counter(), "upstream":Counter()}
    same_wrong = different_wrong = 0
    for row in truth:
        ns, np = classify(row, native, n)
        us, up = classify(row, upstream, u)
        matrix[(us,ns)] += 1
        by_program[row["program"]][(us,ns)] += 1
        for label, program in (("native",np),("upstream",up)):
            if program is not None:
                confusions[label][(row["program"],program)] += 1
        if ns==us=="wrong":
            same_wrong += int(np==up)
            different_wrong += int(np!=up)

    def cells(counter):
        return [dict(upstream=a,native=b,count=counter[a,b]) for a in states for b in states]

    def unmatched(rows):
        total = 0
        for row in rows:
            a,b = near(t.get(row["pitch"],[]), row["on"])
            total += int(a==b)
        return total

    return dict(schema="pianino-dettato-unique-gm-attribution-v1",
                truth_pitched_notes=len(truth), states=list(states), joint=cells(matrix),
                by_truth_program=[dict(program=k,truth_notes=sum(c.values()),joint=cells(c))
                                  for k,c in sorted(by_program.items())],
                mutually_unique_confusion={
                    label:[dict(truth=a,predicted=b,count=c) for (a,b),c in sorted(rows.items())]
                    for label,rows in confusions.items()},
                both_wrong_same_label=same_wrong,both_wrong_different_label=different_wrong,
                predictions_without_onset_candidate=dict(native=unmatched(native),upstream=unmatched(upstream)),
                shared_error_cause_verified=False, physical_source_identity_verified=False)


def source_instrument_quality(case, native, upstream):
    """Independent GM accuracy and partition coverage, not upstream parity.

    Same-program physical sources cannot be distinguished by this metric.
    Ordered onset matching is reported separately from strict unique pairs.
    """
    truth = case["truth"]
    pitched_truth = [n for n in truth if not n["drum"]]
    def report(notes):
        pitched = [n for n in notes if not n["drum"]]
        programs = sorted({n["program"] for n in pitched_truth+pitched})
        per_program = []
        for program in programs:
            group = [n for n in pitched_truth if n["program"]==program]
            found = [n for n in pitched if n["program"]==program]
            metrics = annotation_comparison(dict(case,truth=group),found,True)
            per_program.append(dict(program=program,**metrics))
        confusion = Counter((pitched_truth[i]["program"],pitched[j]["program"])
                            for i,j in match_notes(pitched_truth,pitched))
        partition = program_partition_metrics(pitched_truth,pitched,pitched)
        return dict(program_metrics=annotation_comparison(case,notes,True),
                    pitched_by_program=per_program,
                    ordered_onset_confusion=[dict(truth=a,predicted=b,count=n)
                                             for (a,b),n in sorted(confusion.items())],
                    unique_partition=partition,
                    unique_truth_coverage=partition["unique_matches"]/len(pitched_truth)
                        if pitched_truth else None)
    dataset = case.get("dataset","urmp" if case.get("id","").startswith("urmp-") else "unspecified")
    # The trained vocabulary is not the full 128-program GM set.
    # Preserve the strict score and expose unsupported truth separately,
    # rather than treating a canonical-program mismatch as silent success.
    vocabulary_path = Path(__file__).resolve().parents[2]/"crates/recognition/src/dettato/instruments.rs"
    programs = {int(p) for p in re.findall(r'\("[^"]+",\s*(\d+),\s*\d+\)',vocabulary_path.read_text(encoding="utf-8"))}
    require(len(programs)==73, "Unexpected native instrument vocabulary")
    unsupported = Counter(n["program"] for n in pitched_truth if n["program"] not in programs)
    return dict(velocity_truth=case.get("velocity_truth","annotation"),
                unsupported_truth_programs=[dict(program=k,notes=v) for k,v in sorted(unsupported.items())],
                supported_truth_note_fraction=(len(pitched_truth)-sum(unsupported.values()))/len(pitched_truth)
                    if pitched_truth else None,
                dataset=dataset,training_exposure="known-dataset-overlap" if dataset=="urmp" else "unverified",
                heldout_confirmed=False,
                native=report(native),upstream=report(upstream),
                unique_program_attribution=unique_program_attribution(truth,native,upstream),
                physical_same_program_identity_verified=False,real_recordings_accepted=False)


def truth_attribution(truth, upstream, native):
    """Distinguish shared model errors from native-only differences.

    Attribution is based on the existing onset assignment against the
    independent truth. It is evidence, not proof of an internal cause.
    This does not change the parity thresholds or train any model.
    """
    ref_map = dict(match_notes(truth, upstream))
    native_map = dict(match_notes(truth, native))

    def state(a, b):
        if a and b:
            return "both"
        if a:
            return "upstream_only"
        if b:
            return "native_only"
        return "neither"

    def matched(source, rows, index):
        if index is None:
            return None
        row = rows[index]
        return dict(index=index, event=row,
                    onset_error_ms=1000*(row["on"]-source["on"]),
                    offset_error_ms=1000*(row["off"]-source["off"]),
                    offset_within_tolerance=offset_ok(source, row),
                    program_equal=source["program"] == row["program"],
                    velocity_error=row["velocity"]-source["velocity"])

    classes = ("both", "upstream_only", "native_only", "neither")
    summary = {}
    records = []
    for family in ("pitched", "drums"):
        summary[family] = dict(
            truth_notes=0, onset=dict.fromkeys(classes, 0),
            offset=dict.fromkeys(classes, 0), program=dict.fromkeys(classes, 0),
            unmatched_upstream=0, unmatched_native=0)
    for i, event in enumerate(truth):
        ref = matched(event, upstream, ref_map.get(i))
        rust = matched(event, native, native_map.get(i))
        family = "drums" if event["drum"] else "pitched"
        onset = state(ref is not None, rust is not None)
        offset = state(ref is not None and ref["offset_within_tolerance"],
                       rust is not None and rust["offset_within_tolerance"])
        program = state(ref is not None and ref["program_equal"],
                        rust is not None and rust["program_equal"])
        counter = summary[family]
        counter["truth_notes"] += 1
        counter["onset"][onset] += 1
        counter["offset"][offset] += 1
        counter["program"][program] += 1
        records.append(dict(truth_index=i, truth=event, upstream=ref, native=rust,
                            onset=onset, offset=offset, program=program))
    extras = {}
    for label, rows, assigned in (("upstream", upstream, ref_map), ("native", native, native_map)):
        used = set(assigned.values())
        extras[label] = [dict(index=i, event=row) for i, row in enumerate(rows) if i not in used]
        for extra in extras[label]:
            family = "drums" if extra["event"]["drum"] else "pitched"
            summary[family]["unmatched_" + label] += 1
    for family, drum in (("pitched", False), ("drums", True)):
        expected = [x for x in truth if x["drum"] == drum]
        summary[family]["upstream_truth"] = compare(expected, [x for x in upstream if x["drum"] == drum])
        summary[family]["native_truth"] = compare(expected, [x for x in native if x["drum"] == drum])
    return dict(schema="pianino-dettato-truth-attribution-v1",
                summary=summary, truth=records, extras=extras)


def reference_child(work, case_id, source, contexts=False, context_grouper=False):
    require(re.fullmatch(r"[a-z0-9-]+", case_id), "Invalid case ID")
    revision = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
    require(revision == SOURCE, "Unexpected original source")
    require(not subprocess.check_output(["git", "-C", str(source), "status", "--porcelain",
                                        "--untracked-files=no"], text=True).strip(), "Modified reference source")
    verify_models(work / "models")
    os.environ["DETTATO_WEIGHTS"] = str(work / "models")
    os.environ["HF_HUB_OFFLINE"] = "1"
    sys.path.insert(0, str(source / "src"))
    import importlib.metadata
    import dettato
    import torch
    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    require(dettato.__version__ == "2.0.1" and Path(dettato.__file__).is_relative_to(source),
            "Wrong reference module")
    case = next(c for c in read_json(work / "evidence" / "corpus.json") if c["id"] == case_id)
    path = work / "corpus" / case["file"]
    require(digest(path) == case["source_sha256"], "Input changed")
    model = dettato.Dettato.from_pretrained("cpu")
    if contexts:
        # Independent bounded input slices, identical integer ownership
        # geometry, one upstream model load. This process is NOT included
        # in the whole-song reference wall/RSS measurement.
        import numpy as np
        import soundfile as sf
        records = []
        with sf.SoundFile(str(path)) as audio:
            frames, rate = len(audio), audio.samplerate
            require(rate == case["rate"] and frames/rate == case["seconds"],
                    "Reference context source clock differs")
            for item in source_geometry(frames,rate):
                left,right = item["context"]
                start,end = (x/rate for x in item["core"])
                audio.seek(left)
                samples = audio.read(right-left,dtype="float32",always_2d=True)
                require(len(samples)==right-left, "Truncated reference context")
                mono = samples.mean(1).astype(np.float32)
                observation = None
                if context_grouper:
                    out, observation = dettato_context_parity.observed_reference(model, mono, rate, item)
                else:
                    out = model.transcribe(mono,rate=rate)
                require(abs(out.seconds-(right-left)/rate)<=1/rate, "Wrong context duration")
                owned = []
                for track in out.tracks:
                    for on,off,pitch,vel in track.notes:
                        on = max(0.,left/rate+float(on))
                        off = min(right/rate,left/rate+float(off))
                        if start<=on<end and round(off*9600)>round(on*9600):
                            owned.append(note(on,off,int(pitch),0 if track.is_drum else int(track.program),
                                              bool(track.is_drum),max(1,min(127,round(float(vel))))))
                record = dict(**item,owned_attacks=owned,drums=out.info.get("drums"))
                if observation is not None:
                    record["grouper"] = observation
                records.append(record)
        require(digest(path)==case["source_sha256"], "Reference context source changed")
        reference = dict(source_commit=SOURCE,input_sha256=case["source_sha256"],
                         rate=rate,frames=frames,contexts=records,
                         scope="owned-attacks-only-no-reference-stitching")
        if context_grouper:
            reference.update(grouper_observer=dettato_context_parity.SCHEMA,
                             grouper_observer_sha256=dettato_context_parity.observer_source_identity())
        write_json(work/"evidence"/(case_id+".reference-contexts.json"), reference)
        print("M1_DETTATO_REFERENCE_CONTEXTS",case_id,len(records),flush=True)
        return
    out = model.transcribe(str(path))
    require(abs(out.seconds - case["seconds"]) <= 1 / case["rate"], "Wrong reference duration")
    rows = []
    for track in out.tracks:
        for on, off, pitch, vel in track.notes:
            # Native single-context output owns attacks in the source and
            # clips durations at the source end. Apply that same boundary.
            on, off = max(0., float(on)), min(out.seconds, float(off))
            if on < off:
                rows.append(note(on, off, int(pitch), 0 if track.is_drum else int(track.program),
                                 bool(track.is_drum), max(1, min(127, round(float(vel))))))
    deps = {n: importlib.metadata.version(n) for n in
            ("torch", "numpy", "scipy", "soundfile", "soxr", "pretty_midi", "safetensors", "mido")}
    write_json(work / "evidence" / (case_id + ".reference.json"),
               dict(engine="upstream-2.0.1", source_commit=SOURCE, device="cpu", threads=2,
                    dependencies=deps, input_sha256=case["source_sha256"],
                    seconds=out.seconds, notes=rows,
                    drums=out.info.get("drums")))
    print("M1_DETTATO_REFERENCE_CASE", case_id, len(rows), flush=True)


def native_diagnostics(path):
    """Read only validated stage timestamps/counters; stderr stays as evidence."""
    stages, segments = [], []
    stitch = None
    layers = {}
    previous = -1
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        if not line.startswith("{"):
            continue
        row = json.loads(line)
        if "stage" in row:
            elapsed = row.get("elapsed_ms")
            if elapsed is None:
                continue  # older host, never invent a measurement
            require(type(elapsed) is int and elapsed >= previous, "Invalid stage clock")
            previous = elapsed
            stages.append(row)
        elif "layer_profile" in row:
            name, elapsed, ok = row["layer_profile"], row.get("elapsed_us"), row.get("ok")
            require(isinstance(name, str) and len(name) <= 64 and name.replace("_", "").isalnum()
                    and type(elapsed) is int and elapsed >= 0 and type(ok) is bool,
                    "Invalid layer profiling receipt")
            entry = layers.setdefault(name, dict(calls=0, elapsed_us=0, failed=0))
            entry["calls"] += 1
            entry["elapsed_us"] += elapsed
            entry["failed"] += not ok
        elif "segment_info" in row:
            require(row["segment_info"] == len(segments)+1, "Noncontiguous diagnostic receipts")
            segments.append(row)
        elif "stitch_info" in row:
            require(stitch is None and row["stitch_info"] == "source-samples-v1"
                    and set(row) == {"stitch_info", "frames", "rate", "segments",
                                     "duplicates", "continuations", "notes"}
                    and all(type(v) is int and v >= 0 for k,v in row.items() if k != "stitch_info"),
                    "Invalid or duplicate stitch receipt")
            stitch = row
    intervals = []
    for a, b in zip(stages, stages[1:]):
        intervals.append(dict(stage=a["stage"], segment=a.get("segment"),
                              elapsed_ms=b["elapsed_ms"]-a["elapsed_ms"]))
    ready = next((r for r in stages if r["stage"] == "models_ready"), {})
    kernel = ready.get("dense_kernel")
    mode = ready.get("kernel_mode")
    wide, split = ready.get("wide_median_ns"), ready.get("split_median_ns")
    if kernel is not None:
        require(kernel in ("wide", "split", "pair") and mode in ("calibrated", "forced", "debug")
                and (kernel != "pair" or mode == "forced"),
                "Invalid native CPU kernel receipt")
        if mode == "calibrated":
            require(type(wide) is int and wide > 0 and type(split) is int and split > 0
                    and kernel == ("split" if split*100 <= wide*97 else "wide"),
                    "CPU selection differs from measured decision")
        else:
            require(wide is None and split is None, "Unexpected forced/debug calibration")
    batch = ready.get("gru_batch")
    require(batch is None or type(batch) is int and batch in (1, 4), "Invalid GRU panel receipt")
    conv_panel = ready.get("conv_panel")
    require(conv_panel is None or type(conv_panel) is bool, "Invalid convolution panel receipt")
    attention_panel = ready.get("attention_panel")
    require(attention_panel is None or type(attention_panel) is bool, "Invalid attention panel receipt")
    lane_fused = ready.get("lane_fused")
    require(lane_fused is None or type(lane_fused) is bool, "Invalid fused lane receipt")
    lane_plan = ready.get("lane_plan")
    lane_panel = ready.get("lane_panel")
    require(lane_plan is None or type(lane_plan) is bool, "Invalid lane-plan receipt")
    require(lane_panel is None or type(lane_panel) is int and lane_panel in (32,64,128),
            "Invalid lane-panel width")
    require(lane_fused is not False or lane_plan in (None,False) and lane_panel in (None,64),
            "Inactive fused lane emitted an active candidate")
    note_panel = ready.get("note_panel")
    require(note_panel is None or type(note_panel) is bool, "Invalid note-token panel receipt")
    tap_fused = ready.get("tap_fused")
    require(tap_fused is None or type(tap_fused) is bool, "Invalid fused tap receipt")
    repair_parallel = ready.get("repair_parallel")
    require(repair_parallel is None or type(repair_parallel) is bool,
            "Invalid repair parallel receipt")
    cluster_parallel = ready.get("cluster_parallel")
    require(cluster_parallel is None or type(cluster_parallel) is bool,
            "Invalid cluster parallel receipt")
    profile_stream = ready.get("profile_stream")
    require(profile_stream is None or type(profile_stream) is bool, "Invalid profile-stream receipt")
    grid_release = ready.get("grid_release")
    require(grid_release is None or type(grid_release) is bool, "Invalid grid-release receipt")
    stem_stream = ready.get("stem_stream")
    require(stem_stream is None or type(stem_stream) is bool, "Invalid stem-stream receipt")
    return dict(stages=stages, intervals=intervals, segment_receipts=segments, stitch_receipt=stitch,
                layer_profiles=layers, worker_cap=ready.get("worker_cap"), gru_batch=batch, conv_panel=conv_panel,
                attention_panel=attention_panel, lane_fused=lane_fused, lane_plan=lane_plan,
                lane_panel=lane_panel, note_panel=note_panel,
                tap_fused=tap_fused, stem_stream=stem_stream, grid_release=grid_release,
                profile_stream=profile_stream, cluster_parallel=cluster_parallel,
                repair_parallel=repair_parallel,
                dense_kernel=kernel, kernel_mode=mode,
                wide_median_ns=wide, split_median_ns=split)


def source_geometry(frames, rate):
    require(type(rate) is int and 8000 <= rate <= 192000
            and type(frames) is int and 0 < frames <= 1800*rate, "Invalid source sample geometry")
    return [dict(segment_info=i+1, core=[start, min(start+16*rate, frames)],
                 context=[max(0, start-4*rate), min(start+20*rate, frames)])
            for i, start in enumerate(range(0, frames, 16*rate))]


def validate_source_geometry(diagnostics, frames, rate, notes):
    expected = source_geometry(frames, rate)
    rows = diagnostics["segment_receipts"]
    require(len(rows) == len(expected), "Incomplete source segment geometry")
    for actual, wanted in zip(rows, expected):
        require(all(actual.get(k) == v for k,v in wanted.items()), "Wrong source ownership/context")
    stitch = diagnostics["stitch_receipt"]
    require(stitch is not None and stitch["frames"] == frames and stitch["rate"] == rate
            and stitch["segments"] == len(expected) and stitch["notes"] == notes,
            "Stitched result differs from source clock/count")
    stages = diagnostics["stages"]
    computed = [s.get("segment") for s in stages if s["stage"] == "chunk_complete"]
    require(computed == list(range(1,len(expected)+1))
            and not any(s["stage"] == "chunk_restored" for s in stages),
            "Fresh inference did not complete every owned segment exactly once")
    require(all(s.get("total") == len(expected) for s in stages if "segment" in s),
            "Inconsistent segment progress total")
    if rate < 40000:
        require(all(r["drum_model"] is None and r["router"] is None and r["drum_hits"] == 0 for r in rows),
                "Low-rate source ran drum inference")
    return dict(segments=expected, source_frames=frames, source_rate=rate,
                stitch=stitch, computed_segments=computed, source_clock_verified=True)


def seam_report(truth, predicted, seconds):
    """One global onset matching; never rematch a crossing note at each seam.
    Report musical errors, do not label all unmatched nearby attacks as duplicates.
    """
    pairs = dict(match_notes(truth, predicted))
    used = set(pairs.values())
    unmatched = [(j,n) for j,n in enumerate(predicted) if j not in used]
    boundaries = []
    for seam in range(16, math.ceil(seconds), 16):
        if seam >= seconds:
            break
        crossing = []
        near = []
        for i, n in enumerate(truth):
            m = predicted[pairs[i]] if i in pairs else None
            if n["on"] < seam < n["off"]:
                crossing.append(dict(truth_index=i, pitch=n["pitch"], drum=n["drum"],
                    predicted_index=pairs.get(i), continuous=m is not None and m["on"] < seam < m["off"],
                    offset_within_tolerance=m is not None and offset_ok(n,m),
                    offset_error_ms=None if m is None else 1000*(m["off"]-n["off"])))
            if abs(n["on"]-seam) <= .5:
                near.append(i)
        extra = [dict(predicted_index=j, pitch=n["pitch"], on=n["on"], off=n["off"], drum=n["drum"])
                 for j,n in unmatched if abs(n["on"]-seam) <= .5]
        boundaries.append(dict(seam_seconds=seam, crossing=crossing, near_attack_truth=near,
            missing_near_attacks=[i for i in near if i not in pairs], unmatched_near_attacks=extra,
            crossing_continuous=sum(r["continuous"] for r in crossing)))
    return dict(boundaries=boundaries, expected_crossings=sum(len(b["crossing"]) for b in boundaries),
                continuous_crossings=sum(b["crossing_continuous"] for b in boundaries),
                missing_near_attacks=sum(len(b["missing_near_attacks"]) for b in boundaries),
                unmatched_near_attacks=sum(len(b["unmatched_near_attacks"]) for b in boundaries),
                all_observed_seams_clean=all(b["crossing_continuous"] == len(b["crossing"])
                    and not b["missing_near_attacks"] and not b["unmatched_near_attacks"] for b in boundaries),
                onset_match_tolerance_ms=50, near_window_seconds=.5)


TRACE_PHASES = ("transcriber", "evidence", "grouper_input")


def parse_note_trace(lines, segment):
    """Validate complete stage batches and source lineage, not just counts."""
    batches = {}
    expected = {"transcriber": segment["transcribed"], "evidence": segment["repaired"],
                "grouper_input": segment["repaired"]}
    active = None
    for line in lines:
        if not line.startswith("{"):
            continue
        row = json.loads(line)
        if "note_trace" in row:
            phase = row["note_trace"]
            require(len(batches) < len(TRACE_PHASES) and phase == TRACE_PHASES[len(batches)]
                    and type(row.get("count")) is int and 0 <= row["count"] <= 4096
                    and row["count"] == expected[phase] and row.get("clock") == "source-seconds"
                    and (active is None or len(batches[active]) == expected[active]),
                    "Invalid note trace header")
            batches[phase] = []
            active = phase
        elif "note_trace_row" in row:
            require(active is not None and row["note_trace_row"] == active
                    and type(row.get("index")) is int and row["index"] == len(batches[active])
                    and row["index"] < expected[active], "Invalid note trace row order")
            require(set(row) == {"note_trace_row", "index", "source", "on", "off", "pitch",
                                 "confidence", "slot", "velocity_proxy"}, "Unexpected note trace fields")
            require(all(type(row[k]) in (int, float) and math.isfinite(row[k])
                        for k in ("on", "off", "confidence"))
                    and -1 <= row["on"] < row["off"] <= 1801
                    and 0 <= row["confidence"] <= 1
                    and type(row["pitch"]) is int and 0 <= row["pitch"] <= 127,
                    "Invalid note trace values")
            source, slot, velocity = row["source"], row["slot"], row["velocity_proxy"]
            if active == "transcriber":
                require(source is None and type(slot) is int and slot in (1, 2)
                        and velocity is None, "Invalid candidate lineage")
            elif active == "evidence":
                require((source is None or type(source) is int and 0 <= source < expected["transcriber"])
                        and slot is None and velocity is None, "Invalid evidence lineage")
                if source is not None:
                    require(row["pitch"] == batches["transcriber"][source]["pitch"],
                            "Evidence changed linked pitch")
            else:
                require(type(source) is int and 0 <= source < expected["evidence"]
                        and type(slot) is int and slot in (1, 2)
                        and type(velocity) is int and 1 <= velocity <= 127,
                        "Invalid grouper lineage")
                require(row["pitch"] == batches["evidence"][source]["pitch"], "Grouper changed linked pitch")
            batches[active].append(row)
    require(tuple(batches) == TRACE_PHASES and all(len(batches[k]) == expected[k] for k in TRACE_PHASES),
            "Incomplete note trace")
    require(sorted(row["source"] for row in batches["grouper_input"]) == list(range(expected["evidence"])),
            "Grouper lineage does not cover repaired notes exactly once")
    require(sum(row["source"] is None for row in batches["evidence"]) == segment["inserted"],
            "Evidence insertion count differs")
    return batches


def stage_quality(truth, batches, final, seconds):
    """Compare stages without guessing a velocity for a confidence-only row.

    All matching uses the existing deterministic onset assignment. Raw
    negative/beyond-end times remain in the trace; source-clock comparison
    clips them just as the final native stitching does.
    """
    expected = [x for x in truth if not x["drum"]]
    stages = {}
    for phase in TRACE_PHASES + ("final_midi",):
        raw = batches[phase] if phase in batches else [x for x in final if not x["drum"]]
        velocity_known = phase in ("grouper_input", "final_midi")
        rows, raw_indices = [], []
        for index, x in enumerate(raw):
            on, off = max(0., x["on"]), min(seconds, x["off"])
            if on >= off:
                continue
            velocity = x.get("velocity_proxy", x.get("velocity")) if velocity_known else 1
            rows.append(note(on, off, x["pitch"], velocity=velocity))
            raw_indices.append(index)
        metrics = compare(expected, rows)
        if not velocity_known:
            metrics["velocity_mae"] = None
        pairs = match_notes(expected, rows)
        errors = []
        for i, j in pairs:
            a, b = expected[i], rows[j]
            errors.append(dict(truth_index=i, row_index=raw_indices[j],
                onset_error_ms=1000*(b["on"]-a["on"]),
                offset_error_ms=1000*(b["off"]-a["off"]),
                duration_error_ms=1000*((b["off"]-b["on"])-(a["off"]-a["on"])),
                offset_within_tolerance=offset_ok(a, b),
                velocity_error=b["velocity"]-a["velocity"] if velocity_known else None))
        delta = [x["offset_error_ms"] for x in errors]
        velocity_errors = [x["velocity_error"] for x in errors] if velocity_known else []
        metrics.update(raw_notes=len(raw), clipped_or_discarded_notes=len(raw)-len(rows),
            offset_mean_signed_ms=sum(delta)/len(delta) if delta else None,
            offsets_early=sum(x < 0 for x in delta), offsets_late=sum(x > 0 for x in delta),
            velocity_mean_signed_error=sum(velocity_errors)/len(velocity_errors) if velocity_errors else None,
            velocity_kind="confidence_proxy" if velocity_known else "not_estimated")
        stages[phase] = dict(metrics=metrics, matches=errors)
    lineage = []
    for phase, parent in (("evidence", "transcriber"), ("grouper_input", "evidence")):
        for row in batches[phase]:
            if row["source"] is None:
                lineage.append(dict(stage=phase, index=row["index"], source=None))
            else:
                original = batches[parent][row["source"]]
                lineage.append(dict(stage=phase, index=row["index"], source=row["source"],
                    onset_change_ms=1000*(row["on"]-original["on"]),
                    offset_change_ms=1000*(row["off"]-original["off"])))
    return dict(schema="pianino-dettato-stage-notes-v1", clock="source-seconds",
                raw_stages=batches, stages=stages, lineage=lineage,
                velocity_is_acoustic_estimate=False)


def release_attribution(truth, stage_report, final):
    """Explain duration errors using independent annotated truth and linked stages.

    This is diagnostic only: ground truth is never available to inference.
    A feasible shortening is a mathematical bound, not an acoustic proposal.
    Final MIDI has no source IDs, so final-stage matching is observational.
    """
    reference = [x for x in truth if not x["drum"]]
    final_notes = [x for x in final if not x["drum"]]
    phases = TRACE_PHASES + ("final_midi",)
    matched = {phase: {m["truth_index"]: m for m in stage_report["stages"][phase]["matches"]}
               for phase in phases}
    buckets = Counter()
    changes = {phase: Counter() for phase in TRACE_PHASES[1:]}
    rows = []
    for i, truth_note in enumerate(reference):
        observations = {phase: matched[phase].get(i) for phase in phases}
        transitions = {}
        for phase, parent in zip(TRACE_PHASES[1:], TRACE_PHASES):
            a, b = observations[parent], observations[phase]
            if b is None:
                state = "unmatched"
            else:
                source = stage_report["raw_stages"][phase][b["row_index"]]["source"]
                if source is None:
                    state = "inserted"
                elif a is None or source != a["row_index"]:
                    state = "unlinked_truth_match"
                elif a["offset_within_tolerance"] and not b["offset_within_tolerance"]:
                    state = "introduced_outside_tolerance"
                elif not a["offset_within_tolerance"] and b["offset_within_tolerance"]:
                    state = "resolved_into_tolerance"
                elif abs(b["offset_error_ms"]) > abs(a["offset_error_ms"]) + 1e-6:
                    state = "worsened"
                elif abs(b["offset_error_ms"]) < abs(a["offset_error_ms"]) - 1e-6:
                    state = "improved"
                else:
                    state = "unchanged"
            transitions[phase] = state
            changes[phase][state] += 1
        tolerance = 1000*max(.05, .2*(truth_note["off"]-truth_note["on"]))
        m = observations["final_midi"]
        bound = None
        if m is None:
            bucket = "missing_onset"
        elif m["offset_within_tolerance"]:
            bucket = "within_tolerance"
        elif m["offset_error_ms"] < 0:
            bucket = "early_not_shortenable"
        else:
            predicted = final_notes[m["row_index"]]
            cap = min(200., 250.*(predicted["off"]-predicted["on"]))
            needed = max(0., m["offset_error_ms"]-tolerance)
            bound = dict(max_shortening_ms=cap, needed_for_tolerance_ms=needed,
                         exact_correction_within_bound=m["offset_error_ms"] <= cap+1e-6,
                         half_fft_uncertainty_ms=64.)
            bucket = ("late_within_shortening_bound" if needed <= cap+1e-6
                      else "late_exceeds_shortening_bound")
        buckets[bucket] += 1
        rows.append(dict(truth_index=i, pitch=truth_note["pitch"], tolerance_ms=tolerance,
                         stages=observations, linked_transitions=transitions,
                         final_category=bucket, shortening_bound=bound))
    return dict(schema="pianino-dettato-release-attribution-v1",
                diagnostic_only=True, final_lineage="independent_onset_match",
                summary=dict(buckets), linked_transitions={k: dict(v) for k, v in changes.items()},
                unmatched_final_predictions=len(final_notes)-len(matched["final_midi"]), notes=rows)


def router_comparison(reference, diagnostics, rate):
    segments = diagnostics["segment_receipts"]
    require(len(segments) == 1, "Expected one native segment receipt")
    native = segments[0]
    drums = reference.get("drums")
    if rate < 40000:
        require(isinstance(drums, str) and native["router"] is None
                and native["drum_model"] is None and native["drum_hits"] == 0,
                "Below-40kHz drum skip differs")
        return dict(eligible=False, reference=None, native=None, same_model=True,
                    router_abs_error=None, passed=True)
    require(isinstance(drums, dict), "Missing upstream drums receipt")
    model = {"drum-kit": "kit", "orchestral": "orchestral", None: None}.get(drums["model"], "unknown")
    require(model != "unknown", "Unknown reference drum model")
    original, observed = drums["router"], native["router"]
    if original is None or observed is None:
        error = None
        compatible = original is None and observed is None
    else:
        require(all(isinstance(x, (int, float)) and math.isfinite(x) and 0 <= x <= 1
                    for x in (original, observed)), "Invalid router probability")
        error = abs(original - observed)
        compatible = error <= .05
    same = model == native["drum_model"]
    return dict(eligible=True, reference=original, native=observed,
                reference_model=model, native_model=native["drum_model"],
                same_model=same, router_abs_error=error, passed=same and compatible,
                reference_hits=drums["hits"], native_hits=native["drum_hits"])


def parse_drum_branch_receipts(lines, selected):
    rows = []
    for line in lines:
        if line.startswith("{"):
            row = json.loads(line)
            if "drum_branch" in row:
                rows.append(row)
    if selected is None:
        require(not rows, "Unexpected skipped-drum branch receipt")
        return {}
    require(selected in ("kit","orchestral") and len(rows) == 2, "Incomplete drum branch study")
    branches = {}
    for row,name in zip(rows,("kit","orchestral")):
        require(set(row) == {"drum_branch","selected","notes","midi_hex"}
                and row["drum_branch"] == name and type(row["selected"]) is bool
                and row["selected"] == (selected == name)
                and type(row["notes"]) is int and 0 <= row["notes"] <= 4096,
                "Invalid drum branch receipt")
        encoded = row["midi_hex"]
        require(isinstance(encoded,str) and len(encoded) <= 1024*1024
                and len(encoded)%2 == 0 and re.fullmatch(r"[0-9a-f]*",encoded)
                and bool(encoded) == bool(row["notes"]), "Invalid drum branch MIDI transport")
        branches[name] = (row["notes"], bytes.fromhex(encoded))
    return branches


def percussion_metrics(truth, predicted):
    require(all(n["drum"] for n in truth+predicted), "Non-percussion event in percussion metric")
    # Match timing alone independently of the GM label, then report label
    # confusion. Ordered timing-only assignment is descriptive, especially
    # when multiple simultaneous drum hits make the assignment ambiguous.
    timing_pairs = match_notes([dict(n,pitch=0) for n in truth],
                              [dict(n,pitch=0) for n in predicted])
    counts = Counter((truth[i]["pitch"],predicted[j]["pitch"]) for i,j in timing_pairs)
    total = len(truth)+len(predicted)
    return dict(pitch_and_timing=compare(truth,predicted),
                timing_only=dict(matched=len(timing_pairs),
                    missed=len(truth)-len(timing_pairs), extra=len(predicted)-len(timing_pairs),
                    onset_f1=2*len(timing_pairs)/total if total else 1.,
                    timing_mae_ms=(1000*sum(abs(truth[i]["on"]-predicted[j]["on"])
                        for i,j in timing_pairs)/len(timing_pairs) if timing_pairs else None)),
                ordered_timing_only_label_pairs=[
                    dict(truth_pitch=a,predicted_pitch=b,count=n) for (a,b),n in sorted(counts.items())],
                label_pairs_not_unique_on_simultaneous_hits=True)


def compare_drum_confidence(work, case, published, expected, lines, selected):
    receipts = []
    for line in lines:
        if line.startswith("{"):
            row = json.loads(line)
            if "drum_confidence" in row:
                receipts.append(row)
    if selected is None:
        require(not receipts, "Skipped drums emitted confidence sweep")
        return {}
    require(len(receipts) == 3, "Incomplete drum confidence sweep")
    def key(n):
        return (n["pitch"],round(n["on"]*9600),round(n["off"]*9600),n["velocity"])
    original = Counter(map(key,published))
    prior = original
    pairs = match_notes(expected,published)
    matched = Counter(key(published[j]) for _,j in pairs)
    baseline = percussion_metrics(expected,published)
    variants = {}
    for margin,row in zip((5,10,15),receipts):
        require(set(row)=={"drum_confidence","margin_percent","notes","midi_hex"}
            and row["drum_confidence"]=="selected-margin-v1" and row["margin_percent"]==margin
            and type(row["notes"]) is int and 0<=row["notes"]<=4096,
            "Invalid drum confidence receipt")
        encoded = row["midi_hex"]
        require(isinstance(encoded,str) and len(encoded)<=1024*1024
            and len(encoded)%2==0 and re.fullmatch(r"[0-9a-f]*",encoded)
            and bool(encoded)==bool(row["notes"]), "Invalid filtered drum MIDI")
        notes = []
        data = bytes.fromhex(encoded)
        if data:
            path = work/"evidence"/(case["id"]+".drum-margin-"+str(margin)+".mid")
            with path.open("xb") as out:
                out.write(data)
            notes = midi_events(path,case["seconds"])
        require(len(notes)==row["notes"] and all(n["drum"] and n["program"]==0 for n in notes),
            "Invalid filtered drum notes")
        retained = Counter(map(key,notes))
        require(not (retained-prior), "Drum filter added, moved or changed an accepted hit")
        prior = retained
        metrics = percussion_metrics(expected,notes)
        no_matched_loss = not (matched-retained)
        a,b = baseline["pitch_and_timing"],metrics["pitch_and_timing"]
        t,u = baseline["timing_only"],metrics["timing_only"]
        # A wrong drum label is not proof that no musical hit occurred.
        # Do not delete a timing-correct event merely to raise precision.
        timing_retained = u["matched"] >= t["matched"] and u["onset_f1"] >= t["onset_f1"]-1e-9
        variants[str(margin)] = dict(notes=len(notes), removed=len(published)-len(notes),
            matched_baseline_hits_retained=no_matched_loss, timing_matches_retained=timing_retained,
            metrics=metrics, midi_sha256=sha256(data).hexdigest() if data else None,
            candidate=no_matched_loss and timing_retained and b["onset_f1"]>a["onset_f1"]+1e-9
                and b["offset_f1"]>=a["offset_f1"]-1e-9)
    return dict(variants=variants, selected_branch=selected, nested_subsets_exact=True,
        promoted=False, real_recordings_accepted=False)


def compare_drum_branches(work, case, baseline, trace_lines, segment):
    selected = segment["drum_model"]
    branches = parse_drum_branch_receipts(trace_lines, selected)
    expected = [n for n in case["truth"] if n["drum"]]
    published = [n for n in baseline if n["drum"]]
    if not branches:
        require(not published and segment["drum_hits"] == 0, "Skipped drum branch produced notes")
        compare_drum_confidence(work,case,published,expected,trace_lines,None)
        return dict(available=False, selected=None, published=percussion_metrics(expected,published),
                    promoted=False)
    def identity(rows):
        return Counter((round(n["on"]*9600),round(n["off"]*9600),n["pitch"],n["velocity"],n["program"])
                       for n in rows)
    result = dict(available=True, selected=selected, router=segment["router"],
                  shared_inference=True, promoted=False, branches={})
    evidence = work/"evidence"
    for name,(count,data) in branches.items():
        rows = []
        if data:
            path = evidence/(case["id"]+".drum-"+name+".mid")
            with path.open("xb") as out:
                out.write(data)
            rows = midi_events(path,case["seconds"])
        require(len(rows)==count and all(n["drum"] and n["program"]==0 for n in rows),
                "Drum branch MIDI identity differs")
        if name == selected:
            require(identity(rows)==identity(published) and count <= segment["drum_hits"],
                    "Diagnostic selected drum branch differs from published MIDI")
        result["branches"][name] = dict(notes=count, midi_sha256=sha256(data).hexdigest() if data else None,
                                         metrics=percussion_metrics(expected,rows))
        write_json(evidence/(case["id"]+".drum-"+name+"-events.json"),rows)
    result["selected_events_exact"] = True
    result["confidence_sweep"] = compare_drum_confidence(
        work,case,published,expected,trace_lines,selected)
    a = result["branches"][selected]["metrics"]["pitch_and_timing"]
    other = "kit" if selected=="orchestral" else "orchestral"
    b = result["branches"][other]["metrics"]["pitch_and_timing"]
    result["alternative_better_on_this_fixture"] = (b["onset_f1"]>a["onset_f1"]+1e-9
        and b["offset_f1"]>=a["offset_f1"]-1e-9)
    result["source_sha256"] = case["source_sha256"]
    write_json(evidence/(case["id"]+".drum-branches.json"),result)
    return result


def drum_corpus_summary(results):
    # A global filter must survive every requested case, not just the
    # two convenient kit fixtures. Skips on low-rate input remain
    # explicit, and do not count as evidence that the filter is good.
    studies = [r for r in results if r.get("drum_branch_study")]
    available = [r for r in studies if r["drum_branch_study"]["available"]]
    complete = bool(results) and len(studies)==len(results) and all(r.get("measured") for r in results)
    names = {r["case"] for r in available}
    controls = {"silence-48k","mixed-44k","kit-proxy-44k","kit-mixed-48k","sampled-dusk"}
    covered = controls <= names
    variants = {}
    for margin in ("5","10","15"):
        failed, improved = [], []
        for r in available:
            study = r["drum_branch_study"]
            v = study["confidence_sweep"]["variants"][margin]
            a = study["branches"][study["selected"]]["metrics"]["pitch_and_timing"]
            b = v["metrics"]["pitch_and_timing"]
            ok = (v["matched_baseline_hits_retained"] and v["timing_matches_retained"]
                  and b["onset_f1"] >= a["onset_f1"]-1e-9
                  and b["offset_f1"] >= a["offset_f1"]-1e-9
                  and study["selected_events_exact"] and study["confidence_sweep"]["nested_subsets_exact"])
            if not ok:
                failed.append(r["case"])
            elif v["candidate"]:
                improved.append(r["case"])
        variants[margin] = dict(regressed_cases=failed, improved_cases=improved,
            candidate_for_further_validation=complete and covered and not failed and bool(improved),
            promoted=False)
    return dict(complete=complete, required_controls_present=covered, available_cases=sorted(names),
                variants=variants, real_recordings_accepted=False)


def performance_summary(results):
    # Scope only measured independent processes. No cross-run speedups,
    # no sums of nested layer timings, no extrapolation to 30-minute songs.
    rows = [r for r in results if r.get("measured")]
    def totals(key):
        wall = sum(r[key]["wall_seconds"] for r in rows)
        source = sum(r["source_seconds"] for r in rows)
        return dict(total_wall_seconds=wall,source_seconds=source,
                    source_weighted_rtf=wall/source if source else None,
                    max_peak_rss_kib=max((r[key]["peak_rss_kib"] for r in rows),default=None))
    return dict(measured_cases=len(rows), requested_cases=len(results), complete=len(rows)==len(results),
                native=totals("native"),reference=totals("reference"),
                includes_model_load_and_diagnostics=True, nested_layer_timings_summed=False,
                cases=[dict(case=r["case"],source_seconds=r["source_seconds"],
                    native=r["native"],reference=r["reference"]) for r in rows])


def acoustic_identity(row):
    return (row["drum"], row["program"], row["pitch"], round(row["on"] * 9600))


def validate_acoustic_result(baseline, alternate, receipt):
    """Compare actual exported SMF notes. Never use an approximate onset
    matching tolerance for identity or drum preservation."""
    require(Counter(map(acoustic_identity, baseline)) == Counter(map(acoustic_identity, alternate)),
            "Acoustic variant changed attacks, pitch, instrument or note count")
    old, new = defaultdict(list), defaultdict(list)
    for rows, groups in ((baseline, old), (alternate, new)):
        for row in rows:
            groups[acoustic_identity(row)].append((round(row["off"]*9600), row["velocity"]))
    velocity_changed = offset_changed = 0
    for key, a in old.items():
        b = new[key]
        if key[0] or len(a) != 1:
            require(sorted(a) == sorted(b), "Acoustic variant changed drums or ambiguous duplicates")
            continue
        (off, vel), (end, changed_vel) = a[0], b[0]
        require(key[3] < end <= off and off-end <= 1921
                and off-end <= (off-key[3])*.25 + 1.5
                and 1 <= changed_vel <= 127, "Acoustic variant exceeded bounded release change")
        velocity_changed += vel != changed_vel
        offset_changed += off != end
    require(set(receipt) == {"acoustic_receipt", "examined", "eligible_attacks", "velocity_changed",
                            "offset_changed", "elapsed_ms", "absolute_velocity"}
            and receipt["acoustic_receipt"] == "relative-envelope-v1"
            and receipt["absolute_velocity"] is False
            and all(type(receipt[k]) is int and receipt[k] >= 0
                    for k in ("examined", "eligible_attacks", "velocity_changed",
                              "offset_changed", "elapsed_ms"))
            and receipt["examined"] == len(baseline)
            and receipt["eligible_attacks"] <= sum(not n["drum"] for n in baseline)
            and receipt["velocity_changed"] == velocity_changed <= receipt["eligible_attacks"]
            and offset_changed <= receipt["offset_changed"] <= receipt["eligible_attacks"],
            "Acoustic receipt does not describe exported notes")
    return dict(identity_exact=True, drum_events_exact=True, velocity_changed=velocity_changed,
                offset_changed=offset_changed, note_count=len(baseline))


STUDY_VARIANTS = ("v1", "velocity_only", "release_v2", "combined_v2",
                  "release_v3", "combined_v3", "release_v4", "combined_v4")
STUDY_CASES = ("dynamics-16k", "sampled-dusk", "damped-22k", "long-decay-16k",
               "silence-48k", "mixed-44k", "slow-hinge-44k", "gentle-hinge-16k",
               "polyphony-22k", "overlap-44k", "gentle-holdout-22k")

# Proven exact baseline and v1 identities from two independent M1.120
# original-weight Linux runs. This is a regression guard for these exact
# inputs, not an expected score for newly provided recordings.
ACOUSTIC_REGRESSIONS = {
    "9d0886ede4e7b6be7a81635eae757526b2987612154ae2f031a0825e4345cc36": (
        "843f4fb34f0400a099039fa486443b59707ab17a6fa85b184d770f7e330bc9b3",
        "f1322813a47c21f68564a27d5f5d544f55f4672cbe6f626f1121f75afeecb478"),
    "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f": (
        "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
        "a0b4152d25015e1df6c6311507ea27351bbf9aeec326dcc0af308e89721e313d"),
}


# The two independent M1.128–129 original-weight runs produced
# identical baseline and release-only v3 MIDI for each exact input.
# These pins preserve measured results; they do not approve a release
# or imply that untested recordings will have the same quality.
RELEASE_V3_REGRESSIONS = {
    "9d0886ede4e7b6be7a81635eae757526b2987612154ae2f031a0825e4345cc36": (
        "843f4fb34f0400a099039fa486443b59707ab17a6fa85b184d770f7e330bc9b3",
        "843f4fb34f0400a099039fa486443b59707ab17a6fa85b184d770f7e330bc9b3"),
    "17105287588cd7e8873e3deac9a03d2ead9037cf4d4b857d69c4dd73da0e384b": (
        "83bb15a2941b4aad02ad4ed4854f7b10133f052df0b4e0f215bad8748377b462",
        "83bb15a2941b4aad02ad4ed4854f7b10133f052df0b4e0f215bad8748377b462"),
    "adbb2baf6d4ba4106140760d02a10d9de29eaa1475ada38115d671366534036c": (
        "f78d3f20699d235ba943f299c479bc1dd81f74fd368e51547839f8d230170da1",
        "57f7a2a65113d9073d4fc3ad8bcafba7ee15760ccb82e30570afca4dea71e830"),
    "243e2f58dad44105cbb1d5c15faf382fec37d4f02833fb0a06f0f930a3e46ffb": (
        "1e6bce67863a34d8dab6ff6401114bb73aceb72f73a8f14f1312d3038396efca",
        "e6bb4a3f386a2cb4c9436e33a776b1ea392d952cf9024998cae5458cd3889515"),
    "be8eeeb207463a16b3e42506c3cf36936af5c8f1df066efe444d211180c8672b": (
        "17b83cbfe9716d7d4763c20462c3d918b284477cc2a88a41d01177b1fbbc15fc",
        "17b83cbfe9716d7d4763c20462c3d918b284477cc2a88a41d01177b1fbbc15fc"),
    "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f": (
        "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
        "35d0fadc7a6e014d279e062fb31241b4943cd891fac54685c2d170963fcf77f2"),
}


def verify_release_v3_regression(source, baseline, variant):
    pinned = RELEASE_V3_REGRESSIONS.get(source)
    if pinned is None:
        return False
    require((baseline, variant) == pinned, "M1.129 known baseline/release-v3 exact MIDI regression")
    return True


# Exact baseline, release-only V4 and combined V4 hashes reproduced in
# M1.135 runs 49397701723 and 49397997000. These are input-specific
# regressions, not evidence of generalization or real-recording acceptance.
RELEASE_V4_REGRESSIONS = {
    "243e2f58dad44105cbb1d5c15faf382fec37d4f02833fb0a06f0f930a3e46ffb": (
        "1e6bce67863a34d8dab6ff6401114bb73aceb72f73a8f14f1312d3038396efca",
        "e6bb4a3f386a2cb4c9436e33a776b1ea392d952cf9024998cae5458cd3889515",
        "e6bb4a3f386a2cb4c9436e33a776b1ea392d952cf9024998cae5458cd3889515"),
    "be8eeeb207463a16b3e42506c3cf36936af5c8f1df066efe444d211180c8672b": (
        "17b83cbfe9716d7d4763c20462c3d918b284477cc2a88a41d01177b1fbbc15fc",
        "6dd42a07dc94e2f22ea717be19cf141fa47a1953629bebf10c0331b7f2b5cf03",
        "6dd42a07dc94e2f22ea717be19cf141fa47a1953629bebf10c0331b7f2b5cf03"),
    "06e49935f97e23a075f13dc7da5965206529e6b962a9dce848cf9b54c3839a41": (
        "fdcca314d18d9c8237fcdb77ad915312413eb6396bfdb6932ab67495f7f58fac",
        "115ae8d8321b6b8071619fd3f0e3666440099cafbebf6d82580bb9f15b69f0fe",
        "9b73cb7880acf72fcb697173ee77056d4e16c49527faa1efb56e039649fdbe7c"),
    "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f": (
        "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
        "34025d4138b72f74c3c140ef9887a0fbe289a97ff955c706ee750471e2283d6a",
        "a0941728820f11b771d8b24a3ed8952944b199d689e6aa666414a27bb90c495d"),
}


def verify_release_v4_regression(source, baseline, release, combined):
    pinned = RELEASE_V4_REGRESSIONS.get(source)
    if pinned is None:
        return False
    require((baseline, release, combined) == pinned, "M1.135 known V4 MIDI regression")
    return True


def study_receipts(lines):
    result = {}
    for line in lines:
        if not line.startswith("{"):
            continue
        row = json.loads(line)
        if "acoustic_study" not in row:
            continue
        name = row.pop("acoustic_study")
        require(len(result) < len(STUDY_VARIANTS) and name == STUDY_VARIANTS[len(result)],
                "Missing, duplicate or out-of-order acoustic study variant")
        encoded = row.pop("midi_hex", None)
        require(isinstance(encoded, str) and len(encoded) <= 1024*1024
                and len(encoded)%2 == 0 and re.fullmatch(r"[0-9a-f]*", encoded),
                "Invalid bounded native MIDI transport")
        result[name] = (row, bytes.fromhex(encoded))
    require(tuple(result) == STUDY_VARIANTS, "Incomplete acoustic study")
    return result


ACOUSTIC_DECISION_KEYS = {
    "drum", "unsupported_pitch", "attack_conflict", "attack_unreliable",
    "release_conflict", "wider_conflict", "v1", "v2", "v3", "v4", "no_edge",
}


def release_decisions(lines, receipts):
    rows = []
    for line in lines:
        if line.startswith("{"):
            row = json.loads(line)
            if "acoustic_decisions" in row:
                rows.append(row)
    require(len(rows) == 1 and set(rows[0]) == {"acoustic_decisions", "counts"}
            and rows[0]["acoustic_decisions"] == "release-v4", "Missing or invalid release decisions")
    counts = rows[0]["counts"]
    require(isinstance(counts, dict) and set(counts) == ACOUSTIC_DECISION_KEYS
            and all(type(v) is int and v >= 0 for v in counts.values()),
            "Invalid release decision counts")
    examined = sum(counts.values())
    eligible = examined - sum(counts[k] for k in
                              ("drum", "unsupported_pitch", "attack_conflict", "attack_unreliable"))
    changed = 0
    for key, names in (("v1", ("v1",)), ("v2", ("release_v2", "combined_v2")),
                       ("v3", ("release_v3", "combined_v3")), ("v4", ("release_v4", "combined_v4"))):
        changed += counts[key]
        for name in names:
            receipt = receipts[name][0]
            require(receipt["examined"] == examined and receipt["eligible_attacks"] == eligible
                    and receipt["offset_changed"] == changed, "Release decisions disagree with proposals")
    receipt = receipts["velocity_only"][0]
    require(receipt["examined"] == examined and receipt["eligible_attacks"] == eligible
            and receipt["offset_changed"] == 0, "Velocity-only decisions disagree")
    return counts


def dynamics_order(truth, predicted):
    # Pairwise relative velocity order with ties counted separately.
    # Bounded deterministic scoring, no inferred absolute key force.
    pairs = [(truth[i]["velocity"], predicted[j]["velocity"])
             for i,j in match_notes(truth, predicted)]
    correct = reversed_count = ties = 0
    for i, (a, b) in enumerate(pairs):
        for c,d in pairs[:i]:
            if a == c:
                continue
            if b == d:
                ties += 1
            elif (a > c) == (b > d):
                correct += 1
            else:
                reversed_count += 1
    total = correct + reversed_count + ties
    return dict(comparable_pairs=total, correct=correct, reversed=reversed_count,
                predicted_ties=ties, concordance=(correct+.5*ties)/total if total else None)


def acoustic_quality(before, after):
    """Separate structure, binary tolerance and continuous quality.

    Equal offset F1 can hide a large release-time regression. A velocity
    improvement does not compensate for one; likewise a better mean
    velocity error cannot compensate for worse relative ordering.
    """
    def no_worse(key, higher=False):
        a, b = before[key], after[key]
        if a is None or b is None:
            return a is None and b is None
        return b >= a - 1e-9 if higher else b <= a + 1e-9

    old_order = before["relative_dynamics"]["concordance"]
    new_order = after["relative_dynamics"]["concordance"]
    order_ok = ((old_order is None and new_order is None) or
                (old_order is not None and new_order is not None and new_order >= old_order-1e-9))
    release_ok = no_worse("offset_f1", higher=True) and no_worse("offset_mae_ms")
    dynamics_ok = no_worse("velocity_mae") and order_ok
    onset_ok = after["onset_f1"] == before["onset_f1"] and no_worse("onset_mae_ms")
    release_improves = (after["offset_f1"] > before["offset_f1"] or
                        before["offset_mae_ms"] is not None and after["offset_mae_ms"] is not None
                        and after["offset_mae_ms"] < before["offset_mae_ms"] - 1e-9)
    dynamics_improves = (before["velocity_mae"] is not None and after["velocity_mae"] is not None
                         and after["velocity_mae"] < before["velocity_mae"] - 1e-9) or (
                            old_order is not None and new_order is not None and new_order > old_order+1e-9)
    passed = onset_ok and release_ok and dynamics_ok
    return dict(quality_nonregression=passed,
                quality_improves=passed and (release_improves or dynamics_improves),
                onset_nonregression=onset_ok, release_nonregression=release_ok,
                dynamics_nonregression=dynamics_ok,
                release_improves=release_ok and release_improves,
                dynamics_improves=dynamics_ok and dynamics_improves)


def changed_release_quality(truth, baseline, alternate):
    # Attribute only actual changed releases, using the exact exported
    # attack identity already checked by validate_acoustic_result.
    # A mean improvement must not conceal another note's regression.
    identities = Counter(map(acoustic_identity, baseline))
    original = {acoustic_identity(n): n for n in baseline
                if identities[acoustic_identity(n)] == 1}
    changed = {acoustic_identity(n): n for n in alternate if acoustic_identity(n) in original
               and round(n["off"]*9600) != round(original[acoustic_identity(n)]["off"]*9600)}
    # The usual ordered pitch-only matching remains a comparable aggregate
    # metric. A changed release needs stronger proof: exactly one plausible
    # truth attack and exactly one plausible baseline attack for that truth.
    # Match by pitch/type, not by predicted instrument (which can be wrong).
    # Sorted onset indices avoid a quadratic scan on dense music.
    def onset_index(rows):
        out = defaultdict(list)
        for row in rows:
            out[row["drum"], row["pitch"]].append(row["on"])
        return {key: sorted(times) for key,times in out.items()}

    truth_onsets = onset_index(truth)
    baseline_onsets = onset_index(baseline)

    def nearby(index, row):
        values = index.get((row["drum"], row["pitch"]), [])
        return (bisect_right(values, row["on"]+ONSET+1e-12)
                - bisect_left(values, row["on"]-ONSET-1e-12))

    labels = {acoustic_identity(baseline[j]): truth[i] for i,j in match_notes(truth, baseline)}
    rows = []
    counts = Counter()
    for key, n in changed.items():
        old = original[key]
        label = labels.get(key)
        if label is None:
            state = "ambiguous" if nearby(truth_onsets, old) else "unmatched"
            before = after = None
        elif nearby(truth_onsets, old) != 1 or nearby(baseline_onsets, label) != 1:
            state = "ambiguous"
            before = after = None
        else:
            before = abs(old["off"]-label["off"])*1000
            after = abs(n["off"]-label["off"])*1000
            state = ("worsened" if after > before+1e-6 else
                     "improved" if after < before-1e-6 else "unchanged")
        counts[state] += 1
        rows.append(dict(pitch=n["pitch"], on=n["on"], before_off=old["off"],
                         after_off=n["off"], before_abs_ms=before, after_abs_ms=after, state=state))
    return dict(changed=len(rows), summary=dict(counts), notes=rows,
                attribution="unique_mutual_pitch_onset_within_50ms",
                all_changed_notes_nonregression=not any(counts[k] for k in
                    ("worsened", "unmatched", "ambiguous")),
                has_improvement=counts["improved"] > 0)


def compare_acoustic_study(work, case, baseline, baseline_midi, trace_lines):
    """One original inference, one harmonic analysis, eight actual Rust
    MIDI encodings. This isolates postprocessing from graph timing noise.
    """
    evidence = work / "evidence"
    name = case["id"]
    truth = [row for row in case["truth"] if not row["drum"]]
    pitched = [row for row in baseline if not row["drum"]]
    before = compare(truth, pitched)
    before["relative_dynamics"] = dynamics_order(truth, pitched)
    result = dict(schema="pianino-dettato-acoustic-study-v4", source_sha256=case["source_sha256"],
                  shared_native_inference=True, baseline_truth=before, variants={},
                  absolute_velocity_recovered=False, release_accepted=False)
    receipts = study_receipts(trace_lines)
    result["release_decisions"] = release_decisions(trace_lines, receipts)
    variant_rows = {}
    for variant, (receipt, data) in receipts.items():
        midi = evidence / (name+"."+variant+".mid")
        if data:
            require(data.startswith(b"MThd") and baseline, "Invalid variant MIDI")
            with midi.open("xb") as out:
                out.write(data)
            alternate = midi_events(midi, case["seconds"])
        else:
            require(not baseline, "Nonempty baseline lost its MIDI")
            alternate = []
        structural = validate_acoustic_result(baseline, alternate, receipt)
        if variant == "velocity_only":
            require(structural["offset_changed"] == 0, "Velocity-only variant changed offsets")
        if variant in ("release_v2", "release_v3", "release_v4"):
            require(structural["velocity_changed"] == 0, "Release-only variant changed velocity")
        after_rows = [row for row in alternate if not row["drum"]]
        after = compare(truth, after_rows)
        after["relative_dynamics"] = dynamics_order(truth, after_rows)
        quality = acoustic_quality(before, after)
        per_note = changed_release_quality(truth, pitched, after_rows)
        candidate = (quality["release_nonregression"] and quality["release_improves"]
                     and per_note["all_changed_notes_nonregression"] and per_note["has_improvement"])
        incremental = None
        if variant in ("release_v4", "combined_v4"):
            prior = variant.replace("v4", "v3")
            previous = result["variants"][prior]
            prior_rows = variant_rows[prior]
            # Do not nominate v4 just for inheriting v3's proven edits.
            # Its extra edits must improve on v3 without a single regression.
            delta = changed_release_quality(truth, prior_rows, after_rows)
            q = acoustic_quality(previous["truth"], after)
            incremental = dict(**q, release_note_quality=delta)
            candidate = (candidate and q["release_nonregression"] and q["release_improves"]
                         and delta["all_changed_notes_nonregression"] and delta["has_improvement"])
        variant_rows[variant] = after_rows
        result["variants"][variant] = dict(receipt=receipt, structural=structural,
            truth=after, **quality, release_note_quality=per_note, incremental_v3=incremental,
            release_candidate=candidate, midi_sha256=digest(midi) if data else None)
        write_json(evidence / (name+"."+variant+"-events.json"), alternate)
    pinned = ACOUSTIC_REGRESSIONS.get(case["source_sha256"])
    if pinned is not None:
        require(digest(baseline_midi) == pinned[0]
                and result["variants"]["v1"]["midi_sha256"] == pinned[1],
                "M1.120 known baseline/v1 exact MIDI regression")
    result["prior_exact_regression_verified"] = pinned is not None
    baseline_sha = digest(baseline_midi) if baseline else None
    result["release_v3_exact_regression_verified"] = verify_release_v3_regression(
        case["source_sha256"], baseline_sha, result["variants"]["release_v3"]["midi_sha256"])
    result["release_v4_exact_regression_verified"] = verify_release_v4_regression(
        case["source_sha256"], baseline_sha, result["variants"]["release_v4"]["midi_sha256"],
        result["variants"]["combined_v4"]["midi_sha256"])
    write_json(evidence / (name+".acoustic-study.json"), result)
    print("M1_DETTATO_ACOUSTIC_STUDY", json.dumps(result, allow_nan=False), flush=True)
    return result


def release_study_summary(results):
    requested = [r for r in results if r.get("acoustic_study_requested", bool(r.get("acoustic_study")))]
    if not requested:
        return None
    studies = [r for r in requested if r.get("acoustic_study")]
    complete = all(r.get("measured") and r.get("acoustic_study") for r in requested)
    summary = {}
    for name in ("release_v2", "release_v3", "release_v4"):
        variants = [r["acoustic_study"]["variants"][name] for r in studies]
        no_regressions = bool(variants) and all(v["release_nonregression"]
            and v["release_note_quality"]["all_changed_notes_nonregression"]
            and (v.get("incremental_v3") is None or (
                v["incremental_v3"]["release_nonregression"]
                and v["incremental_v3"]["release_note_quality"]["all_changed_notes_nonregression"]))
            for v in variants)
        improvements = [r["case"] for r, v in zip(studies, variants) if v["release_candidate"]]
        summary[name] = dict(no_regressions=no_regressions, improved_cases=improvements,
            candidate_for_further_validation=complete and no_regressions and bool(improvements)
                and all(r["measured"] for r in results),
            accepted=False)
    return dict(cases=[r["case"] for r in studies], variants=summary,
                requested_cases=[r["case"] for r in requested], coverage_complete=complete,
                corpus_release_accepted=False, real_recordings_accepted=False)


def gru_profile(diagnostics):
    rows = [v for k, v in diagnostics["layer_profiles"].items()
            if re.fullmatch(r"layer_[0-9]+_gru", k)]
    require(rows and all(v["failed"] == 0 and v["calls"] > 0 for v in rows),
            "Missing or failed original-weight recurrent-layer timings")
    return dict(calls=sum(v["calls"] for v in rows), elapsed_us=sum(v["elapsed_us"] for v in rows))


def trace_identity(lines, segment):
    # Validate the complete lineage, then compare exact serialized notes.
    # Equal MIDI alone can hide sub-tick changes in attack or release.
    parse_note_trace(lines, segment)
    return tuple(line for line in lines if line.startswith("{")
                 and any(k in json.loads(line) for k in ("note_trace", "note_trace_row", "drum_branch")))


EXACT_SWITCHES = {
    "PIANINO_DETTATO_DENSE_KERNEL": ("dense_kernel", str),
    "PIANINO_DETTATO_CPU_LIMIT": ("worker_cap", int),
    "PIANINO_DETTATO_GRU_BATCH": ("gru_batch", int),
    "PIANINO_DETTATO_CONV_PANEL": ("conv_panel", lambda v: v == "1"),
    "PIANINO_DETTATO_ATTENTION_PANEL": ("attention_panel", lambda v: v == "1"),
    "PIANINO_DETTATO_LANE_FUSED": ("lane_fused", lambda v: v == "1"),
    "PIANINO_DETTATO_LANE_PLAN": ("lane_plan", lambda v: v == "1"),
    "PIANINO_DETTATO_LANE_PANEL": ("lane_panel", int),
    "PIANINO_DETTATO_NOTE_PANEL": ("note_panel", lambda v: v == "1"),
    "PIANINO_DETTATO_TAP_FUSED": ("tap_fused", lambda v: v == "1"),
    "PIANINO_DETTATO_STEM_STREAM": ("stem_stream", lambda v: v == "1"),
    "PIANINO_DETTATO_GRID_RELEASE": ("grid_release", lambda v: v == "1"),
    "PIANINO_DETTATO_PROFILE_STREAM": ("profile_stream", lambda v: v == "1"),
    "PIANINO_DETTATO_CLUSTER_PARALLEL": ("cluster_parallel", lambda v: v == "1"),
    "PIANINO_DETTATO_REPAIR_PARALLEL": ("repair_parallel", lambda v: v == "1"),
}


def exact_config_matches(baseline, observed, overrides):
    require(set(overrides) <= set(EXACT_SWITCHES), "Unknown exact-comparison override")
    expected = {field: baseline.get(field) for field,_ in EXACT_SWITCHES.values()}
    require(all(v is not None for v in expected.values()), "Missing baseline CPU configuration")
    for key, value in overrides.items():
        field, convert = EXACT_SWITCHES[key]
        expected[field] = convert(value)
    return observed.get("kernel_mode") == "forced" and all(
        type(observed.get(k)) is type(v) and observed.get(k) == v for k,v in expected.items())


def exact_variant(work, host, case, env, midi, nr, stdout, diagnostics, label, overrides):
    evidence = work / "evidence"
    name = case["id"]
    other_midi = evidence / (name + "." + label + ".mid")
    require(diagnostics["dense_kernel"] in ("wide", "split"), "Missing dense kernel receipt")
    other_env = dict(env, PIANINO_DETTATO_DENSE_KERNEL=diagnostics["dense_kernel"])
    other_env.update(overrides)
    sr, other_stdout = measured(
        [host, "--dettato-native-trace", work / "models", work / "corpus" / case["file"], other_midi],
        evidence, name + "." + label, 900, other_env)
    other = native_diagnostics(evidence / (name + "." + label + ".stderr.txt"))
    equal = (nr["exit_code"] in (0, 3) and sr["exit_code"] == nr["exit_code"]
             and not sr["timeout"] and sr["peak_rss_kib"] is not None
             and other_stdout.strip() == stdout.strip()
             and (digest(midi) == digest(other_midi) if midi.is_file() and other_midi.is_file()
                  else not midi.exists() and not other_midi.exists())
             and exact_config_matches(diagnostics, other, overrides)
             and other["segment_receipts"] == diagnostics["segment_receipts"]
             and diagnostics["stitch_receipt"] is not None
             and other["stitch_receipt"] == diagnostics["stitch_receipt"])
    if equal:
        stitch = diagnostics["stitch_receipt"]
        validate_source_geometry(other, stitch["frames"], stitch["rate"], stitch["notes"])
    if equal:
        segments = diagnostics["segment_receipts"]
        require(len(segments) == 1, "Exact comparison requires one complete segment")
        read_trace = lambda suffix: trace_identity(
            (evidence / (name + "." + suffix + ".stderr.txt")).read_text(
                encoding="utf-8").splitlines(), segments[0])
        equal = read_trace("native") == read_trace(label)
    return sr, other, equal


def attention_profile(diagnostics):
    rows = [v for k, v in diagnostics["layer_profiles"].items()
            if re.fullmatch(r"layer_[0-9]+_attention", k)]
    require(rows and all(v["failed"] == 0 and v["calls"] > 0 and v["elapsed_us"] > 0 for v in rows),
            "Missing or failed attention timings")
    return dict(calls=sum(v["calls"] for v in rows), elapsed_us=sum(v["elapsed_us"] for v in rows))


def tap_workload(diagnostics):
    layers = diagnostics["layer_profiles"]
    hidden = layers["tap_accumulate"]
    stem = layers.get("tap_stem")
    require(hidden["calls"]>0 and hidden["elapsed_us"]>0 and hidden["failed"]==0,
            "Invalid tap accumulation receipt")
    if diagnostics["stem_stream"]:
        require(stem is not None and stem["calls"]==hidden["calls"] and stem["failed"]==0,
                "Missing separate stem tap receipt")
    else:
        require(stem is None, "Legacy tap path emitted separate stem receipt")
    return dict(calls=hidden["calls"], elapsed_us=hidden["elapsed_us"]+(stem["elapsed_us"] if stem else 0),
                failed=0)


def compare_stem_stream(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["stem_stream"] is True, "Missing streamed-stem baseline")
    streamed, current, first = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"stem-stream",{})
    legacy, previous, second = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"stem-retained",
        dict(PIANINO_DETTATO_STEM_STREAM="0"))
    require(current["stem_stream"] is True and previous["stem_stream"] is False,
            "Stem-stream override was not exercised")
    a,b = tap_workload(current),tap_workload(previous)
    require(a["calls"]==b["calls"] and streamed["peak_rss_kib"] is not None
            and legacy["peak_rss_kib"] is not None, "Different stem workloads or missing RSS")
    expected = {
        "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
            "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
        "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f":
            "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
    }.get(case["source_sha256"])
    if expected:
        require(midi.is_file() and digest(midi)==expected, "Known MIDI changed")
    return dict(streamed=streamed,retained=legacy,exact=first and second,
                streamed_diagnostics=current,retained_diagnostics=previous,
                streamed_taps=a,retained_taps=b,
                rss_saved_kib=legacy["peak_rss_kib"]-streamed["peak_rss_kib"],
                wall_speedup=legacy["wall_seconds"]/streamed["wall_seconds"])


def stem_performance_summary(results):
    # Each row is a forced-kernel pair on the same runner. Do not combine
    # raw timings across runners or sum nested stage/layer profiles.
    expected = {"pitched-smoke", "sampled-dusk"}
    rows = []
    for row in results:
        pair = row.get("same_runner_stem")
        if not pair:
            continue
        a, b = pair["streamed"], pair["retained"]
        require(a["peak_rss_kib"] > 0 and b["peak_rss_kib"] > 0
                and a["wall_seconds"] > 0 and b["wall_seconds"] > 0,
                "Missing positive stem process measurements")
        layers = pair["streamed_diagnostics"]["layer_profiles"]
        ranked = sorted(layers.items(), key=lambda item: (-item[1]["elapsed_us"], item[0]))
        rows.append(dict(case=row["case"], source_sha256=row["source_sha256"],
                         midi_sha256=row.get("midi_sha256"),
                         exact=pair["exact"] and row.get("measured") is True,
                         streamed_peak_rss_kib=a["peak_rss_kib"],
                         retained_peak_rss_kib=b["peak_rss_kib"],
                         rss_saved_kib=b["peak_rss_kib"]-a["peak_rss_kib"],
                         rss_saved_percent=100*(b["peak_rss_kib"]-a["peak_rss_kib"])/b["peak_rss_kib"],
                         streamed_wall_seconds=a["wall_seconds"],
                         retained_wall_seconds=b["wall_seconds"],
                         wall_speedup=b["wall_seconds"]/a["wall_seconds"],
                         top_inclusive_layers=[dict(name=k, **v) for k,v in ranked[:10]]))
    complete = len(rows)==len(expected) and {r["case"] for r in rows}==expected
    exact = complete and all(r["exact"] for r in rows)
    return dict(complete=complete, exact=exact,
                all_pairs_lower_peak_rss=exact and all(r["rss_saved_kib"]>0 for r in rows),
                replication_required=True, peak_rss_gain_confirmed=False,
                scope="same-runner forced-kernel independent processes; includes startup",
                inclusive_layer_times_not_additive=True, rows=rows)


def compare_grid_release(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["grid_release"] is True, "Missing early-release baseline")
    early, current, first = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"grid-release",{})
    retained, previous, second = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"grid-retained",
        dict(PIANINO_DETTATO_GRID_RELEASE="0"))
    require(current["grid_release"] is True and previous["grid_release"] is False,
            "Grid lifetime switch not exercised")
    a,b = (d["layer_profiles"]["stem"] for d in (current,previous))
    require(a["calls"]==b["calls"]>0 and a["failed"]==b["failed"]==0
            and a["elapsed_us"]>0 and b["elapsed_us"]>0
            and early["peak_rss_kib"]>0 and retained["peak_rss_kib"]>0,
            "Incomplete grid lifetime workload")
    expected = {
        "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
            "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
        "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f":
            "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
    }.get(case["source_sha256"])
    if expected:
        require(midi.is_file() and digest(midi)==expected, "Known MIDI changed")
    return dict(exact=first and second,released=early,retained=retained,
                released_diagnostics=current,retained_diagnostics=previous,
                released_stem=a,retained_stem=b,
                rss_saved_kib=retained["peak_rss_kib"]-early["peak_rss_kib"],
                wall_speedup=retained["wall_seconds"]/early["wall_seconds"],
                stem_speedup=b["elapsed_us"]/a["elapsed_us"],replication_required=True)


def compare_profile_stream(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["profile_stream"] is True, "Missing streamed-profile baseline")
    streamed, current, first = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"profile-stream",{})
    retained, previous, second = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"profile-retained",
        dict(PIANINO_DETTATO_PROFILE_STREAM="0"))
    require(current["profile_stream"] is True and previous["profile_stream"] is False,
            "Profile stream switch not exercised")
    a,b = (d["layer_profiles"]["grouper_profile_cache"] for d in (current,previous))
    require(a["calls"]==b["calls"]>0 and a["failed"]==b["failed"]==0
            and a["elapsed_us"]>0 and b["elapsed_us"]>0
            and streamed["peak_rss_kib"]>0 and retained["peak_rss_kib"]>0,
            "Incomplete profile stream workload")
    expected = {
        "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
            "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
        "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f":
            "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
    }.get(case["source_sha256"])
    if expected:
        require(midi.is_file() and digest(midi)==expected, "Known MIDI changed")
    return dict(exact=first and second,streamed=streamed,retained=retained,
                streamed_diagnostics=current,retained_diagnostics=previous,
                streamed_cache=a,retained_cache=b,
                rss_saved_kib=retained["peak_rss_kib"]-streamed["peak_rss_kib"],
                wall_speedup=retained["wall_seconds"]/streamed["wall_seconds"],
                cache_speedup=b["elapsed_us"]/a["elapsed_us"],replication_required=True)


def compare_cluster_distance(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["cluster_parallel"] is True, "Missing bounded cluster default")
    parallel, other, first = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"cluster-parallel",{})
    serial, current, second = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"cluster-serial",
        dict(PIANINO_DETTATO_CLUSTER_PARALLEL="0"))
    require(current["cluster_parallel"] is False and other["cluster_parallel"] is True,
            "Cluster switch not exercised")
    a,b = (d["layer_profiles"]["grouper_distance_fill"] for d in (current,other))
    require(a["calls"]==b["calls"]>0 and a["failed"]==b["failed"]==0
            and serial["peak_rss_kib"]>0 and parallel["peak_rss_kib"]>0,
            "Incomplete distance matrix workload")
    expected = {
        "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
            "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
        "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f":
            "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
    }.get(case["source_sha256"])
    if expected:
        require(midi.is_file() and digest(midi)==expected, "Known MIDI changed")
    # Sparse short musical inputs need not cross the worker threshold.
    # The large matrix benchmark is the independent parallel dispatch proof.
    return dict(exact=first and second,serial=serial,parallel=parallel,
                serial_diagnostics=current,parallel_diagnostics=other,
                serial_fill=a,parallel_fill=b,short_inputs_not_parallel_speed_proof=True,
                parallel_min_rows=512,production_default_changed=True,
                promotion_scope="matrix-preparation-only",replication_required=True)


def repair_workload(diag):
    result = {}
    for phase in ("attention","feedforward"):
        values = [(int(k[-1]),v) for k,v in diag["layer_profiles"].items()
                  if re.fullmatch("repair_"+phase+r"_w[1-4]",k)]
        require(values and all(v["calls"]>0 and v["failed"]==0 for _,v in values),
                "Missing or failed repair row workload")
        result[phase] = dict(calls=sum(v["calls"] for _,v in values),
                             elapsed_us=sum(v["elapsed_us"] for _,v in values),
                             worker_counts=sorted(w for w,_ in values))
    return result


def compare_repair_rows(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["repair_parallel"] is True, "Missing bounded repair default")
    parallel, other, first = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"repair-parallel",{})
    serial, current, second = exact_variant(
        work,host,case,env,midi,nr,stdout,diagnostics,"repair-serial",
        dict(PIANINO_DETTATO_REPAIR_PARALLEL="0"))
    require(current["repair_parallel"] is False and other["repair_parallel"] is True,
            "Repair row switch not exercised")
    a,b = repair_workload(current),repair_workload(other)
    require(all(a[k]["calls"]==b[k]["calls"] and a[k]["worker_counts"]==[1] for k in a),
            "Different repairer workload")
    require(serial["peak_rss_kib"]>0 and parallel["peak_rss_kib"]>0,
            "Missing process memory evidence")
    expected = {
        "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
            "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
        "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f":
            "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
    }.get(case["source_sha256"])
    if expected:
        require(midi.is_file() and digest(midi)==expected, "Known repair MIDI changed")
    return dict(exact=first and second,serial=serial,parallel=parallel,
                serial_diagnostics=current,parallel_diagnostics=other,
                serial_workload=a,parallel_workload=b,
                parallel_dispatch_observed=any(max(v["worker_counts"])>1 for v in b.values()),
                wall_speedup=serial["wall_seconds"]/parallel["wall_seconds"],
                rss_saved_kib=serial["peak_rss_kib"]-parallel["peak_rss_kib"],
                parallel_min_rows=128,production_default_changed=True,
                promotion_scope="independent-repair-rows-only",replication_required=True)


def compare_lane_plan(work, host, case, env, midi, nr, stdout, diagnostics):
    # One forced-kernel baseline. Isolate each variable.
    require(diagnostics["lane_fused"] is True and diagnostics["lane_plan"] is False
            and diagnostics["lane_panel"]==64, "Unexpected lane-plan baseline")
    variants = {}
    for label, overrides in (
        ("lane-plan-base", {}),
        ("lane-plan-routes", dict(PIANINO_DETTATO_LANE_PLAN="1")),
        ("lane-plan-32", dict(PIANINO_DETTATO_LANE_PANEL="32")),
        ("lane-plan-128", dict(PIANINO_DETTATO_LANE_PANEL="128")),
    ):
        receipt, observed, exact = exact_variant(
            work,host,case,env,midi,nr,stdout,diagnostics,label,overrides)
        layer = observed["layer_profiles"]["lane_post_depthwise"]
        require(layer["calls"]>0 and layer["elapsed_us"]>0 and layer["failed"]==0
                and receipt["peak_rss_kib"] is not None and receipt["wall_seconds"]>0,
                "Incomplete lane-plan process")
        variants[label] = dict(process=receipt,diagnostics=observed,exact=exact,layer=layer)
    base = variants["lane-plan-base"]
    for row in variants.values():
        require(row["layer"]["calls"]==base["layer"]["calls"], "Different lane workloads")
        row.update(wall_speedup=base["process"]["wall_seconds"]/row["process"]["wall_seconds"],
                   layer_speedup=base["layer"]["elapsed_us"]/row["layer"]["elapsed_us"],
                   rss_saved_kib=base["process"]["peak_rss_kib"]-row["process"]["peak_rss_kib"])
    return dict(exact=all(v["exact"] for v in variants.values()),variants=variants,
                same_runner=True,production_default_changed=False,replication_required=True)


def compare_tap_accumulation(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["tap_fused"] is True, "Missing fused tap baseline")
    fused, current, fused_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "tap-fused", {})
    scalar, previous, scalar_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "tap-scalar",
        dict(PIANINO_DETTATO_TAP_FUSED="0"))
    a = tap_workload(current)
    b = tap_workload(previous)
    require(a["calls"] == b["calls"] > 0 and a["failed"] == b["failed"] == 0
            and a["elapsed_us"] > 0 and b["elapsed_us"] > 0,
            "Different or failed tap accumulation workload")
    finish_a = current["layer_profiles"]["tap_finish"]
    finish_b = previous["layer_profiles"]["tap_finish"]
    require(finish_a["calls"] == finish_b["calls"] > 0
            and finish_a["failed"] == finish_b["failed"] == 0,
            "Different or failed tap finish workload")
    if case["source_sha256"] == "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
        require(digest(midi) == "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
                "Known smoke MIDI changed")
    if case["source_sha256"] == "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f":
        require(digest(midi) == "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd",
                "Known sampled MIDI changed")
    return dict(fused=fused, scalar=scalar, fused_diagnostics=current, scalar_diagnostics=previous,
                exact=fused_equal and scalar_equal, fused_layers=a, scalar_layers=b,
                fused_finish=finish_a, scalar_finish=finish_b,
                layer_speedup=b["elapsed_us"]/a["elapsed_us"],
                wall_speedup=scalar["wall_seconds"]/fused["wall_seconds"])


def compare_note_panels(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["note_panel"] is True, "Missing note-token panel baseline")
    panel, current, panel_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "note-panel", {})
    scalar, previous, scalar_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "note-scalar",
        dict(PIANINO_DETTATO_NOTE_PANEL="0"))
    for key in ("gru_batch", "conv_panel", "attention_panel", "lane_fused"):
        require(current[key] == previous[key] == diagnostics[key], "Different note-token workload")
    require(current["note_panel"] is True and previous["note_panel"] is False,
            "Note-token panel switch was not exercised")
    a = current["layer_profiles"]["grouper_note_block"]
    b = previous["layer_profiles"]["grouper_note_block"]
    require(a["calls"] == b["calls"] > 0 and a["failed"] == b["failed"] == 0
            and a["elapsed_us"] > 0 and b["elapsed_us"] > 0
            and panel["peak_rss_kib"] is not None and scalar["peak_rss_kib"] is not None,
            "Different note-token workloads or missing memory receipt")
    return dict(panel=panel, scalar=scalar, panel_diagnostics=current, scalar_diagnostics=previous,
                exact=panel_equal and scalar_equal, panel_layers=a, scalar_layers=b,
                layer_speedup=b["elapsed_us"]/a["elapsed_us"],
                wall_speedup=scalar["wall_seconds"]/panel["wall_seconds"])


def compare_fused_lanes(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["lane_fused"] is True, "Missing fused lane baseline")
    fused, current, fused_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "lane-fused", {})
    full, previous, full_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "lane-full",
        dict(PIANINO_DETTATO_LANE_FUSED="0"))
    for key in ("gru_batch", "conv_panel", "attention_panel", "note_panel"):
        require(current[key] == previous[key] == diagnostics[key], "Different fused lane workload")
    require(current["lane_fused"] is True and previous["lane_fused"] is False,
            "Fused lane switch was not exercised")
    a = current["layer_profiles"]["lane_post_depthwise"]
    b = previous["layer_profiles"]["lane_post_depthwise"]
    require(a["calls"] == b["calls"] > 0 and a["failed"] == b["failed"] == 0
            and a["elapsed_us"] > 0 and b["elapsed_us"] > 0
            and fused["peak_rss_kib"] is not None and full["peak_rss_kib"] is not None,
            "Different fused lane workload or missing RSS")
    if case["source_sha256"] == "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
        require(midi.is_file() and digest(midi) ==
                "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
                "Known smoke MIDI changed")
    return dict(fused=fused, full=full, fused_diagnostics=current, full_diagnostics=previous,
                exact=fused_equal and full_equal, fused_layers=a, full_layers=b,
                layer_speedup=b["elapsed_us"]/a["elapsed_us"],
                wall_speedup=full["wall_seconds"]/fused["wall_seconds"],
                rss_saved_kib=full["peak_rss_kib"]-fused["peak_rss_kib"])


def compare_attention_panels(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["attention_panel"] is True, "Missing bounded attention baseline")
    # Both variants forced to the same dense kernel; exclude calibration
    # from their wall-clock and memory comparison.
    panel, current, panel_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "attention-panel", {})
    full, previous, full_equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "attention-full",
        dict(PIANINO_DETTATO_ATTENTION_PANEL="0"))
    for key in ("gru_batch", "conv_panel", "lane_fused", "note_panel"):
        require(current[key] == previous[key] == diagnostics[key], "Different attention workload")
    require(current["attention_panel"] is True and previous["attention_panel"] is False,
            "Attention panel switch was not exercised")
    a, b = attention_profile(current), attention_profile(previous)
    require(a["calls"] == b["calls"] and panel["peak_rss_kib"] is not None
            and full["peak_rss_kib"] is not None, "Different attention workload or missing RSS")
    return dict(panel=panel, full=full, panel_diagnostics=current, full_diagnostics=previous,
                exact=panel_equal and full_equal, panel_layers=a, full_layers=b,
                layer_speedup=b["elapsed_us"]/a["elapsed_us"],
                wall_speedup=full["wall_seconds"]/panel["wall_seconds"])


def compare_gru_panels(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["gru_batch"] == 1, "Missing memory-conscious single-lane baseline")
    br, batched, equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "gru-four",
        dict(PIANINO_DETTATO_GRU_BATCH="4"))
    equal = (equal and batched["gru_batch"] == 4
             and batched["conv_panel"] == diagnostics["conv_panel"]
             and batched["attention_panel"] == diagnostics["attention_panel"]
             and batched["lane_fused"] == diagnostics["lane_fused"]
             and batched["note_panel"] == diagnostics["note_panel"])
    a, b = gru_profile(batched), gru_profile(diagnostics)
    require(a["calls"] == b["calls"] and a["elapsed_us"] > 0 and b["elapsed_us"] > 0,
            "GRU comparison evaluated different layer workloads")
    return dict(batched=br, batched_diagnostics=batched, single=nr, exact=equal,
                batched_layers=a, single_layers=b,
                layer_speedup=b["elapsed_us"]/a["elapsed_us"],
                wall_speedup=nr["wall_seconds"]/br["wall_seconds"])


def compare_conv_panels(work, host, case, env, midi, nr, stdout, diagnostics):
    require(diagnostics["conv_panel"] is True and diagnostics["gru_batch"] == 1,
            "Missing convolution-panel baseline")
    sr, old, equal = exact_variant(
        work, host, case, env, midi, nr, stdout, diagnostics, "conv-rows",
        dict(PIANINO_DETTATO_CONV_PANEL="0"))
    equal = (equal and old["conv_panel"] is False and old["gru_batch"] == diagnostics["gru_batch"]
             and old["attention_panel"] == diagnostics["attention_panel"]
             and old["lane_fused"] == diagnostics["lane_fused"]
             and old["note_panel"] == diagnostics["note_panel"])
    a, b = diagnostics["layer_profiles"]["stem"], old["layer_profiles"]["stem"]
    require(a["calls"] == b["calls"] and a["calls"] > 0 and a["failed"] == b["failed"] == 0
            and a["elapsed_us"] > 0 and b["elapsed_us"] > 0, "Different or failed stem workloads")
    if case["source_sha256"] == "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
        require(midi.is_file() and digest(midi) ==
                "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
                "Known smoke MIDI changed")
    return dict(rows=sr, rows_diagnostics=old, exact=equal, panel_stem=a, rows_stem=b,
                stem_speedup=b["elapsed_us"]/a["elapsed_us"],
                wall_speedup=sr["wall_seconds"]/nr["wall_seconds"])


def projection_decision(variants, automatic):
    require(set(variants) == {"wide", "split", "pair"} and automatic in ("wide", "split"),
            "Missing exact three-kernel matrix")
    require(all(v["exact"] for v in variants.values()), "Kernel trace or MIDI differs")
    base = variants[automatic]
    calls = base["layers"]["calls"]
    for v in variants.values():
        require(v["layers"]["calls"] == calls > 0 and v["layers"]["failed"] == 0
                and v["layers"]["elapsed_us"] > 0 and v["process"]["wall_seconds"] > 0
                and v["process"]["peak_rss_kib"] is not None, "Different or failed projection workload")
    # One matrix can nominate a candidate, never promote it. Require both
    # local and total time gains beyond 3% noise; do not trade speed for
    # more than 1% peak memory. Every result remains in evidence.
    candidates = [k for k, v in variants.items() if k != automatic
                  and v["layers"]["elapsed_us"]*100 <= base["layers"]["elapsed_us"]*97
                  and v["process"]["wall_seconds"] <= base["process"]["wall_seconds"]*.97
                  and v["process"]["peak_rss_kib"]*100 <= base["process"]["peak_rss_kib"]*101]
    winner = min(candidates, key=lambda k: (variants[k]["process"]["wall_seconds"], k)) if candidates else automatic
    return dict(automatic=automatic, candidate=winner,
                fastest_wall=min(variants, key=lambda k: (variants[k]["process"]["wall_seconds"], k)),
                fastest_projection=min(variants, key=lambda k: (variants[k]["layers"]["elapsed_us"], k)),
                minimum_time_gain=.03, maximum_rss_growth=.01, promoted=False)


def compare_projection_pair(work, host, case, env, midi, nr, stdout, diagnostics):
    # All three processes have identical tracing and forced kernel mode.
    # Exclude one-off calibration from the wall-time comparison.
    variants = {}
    for kernel in ("wide", "split", "pair"):
        process, diag, equal = exact_variant(
            work, host, case, env, midi, nr, stdout, diagnostics, "projection-" + kernel,
            dict(PIANINO_DETTATO_DENSE_KERNEL=kernel))
        for key in ("gru_batch", "conv_panel", "attention_panel", "lane_fused", "note_panel"):
            require(diag[key] == diagnostics[key], "Different projection workload")
        label = "lane_post_depthwise" if diag["lane_fused"] else "lane_projection_pair"
        variants[kernel] = dict(process=process, diagnostics=diag, exact=equal,
                                layer_label=label, layers=diag["layer_profiles"][label])
    if case["source_sha256"] == "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30":
        require(midi.is_file() and digest(midi) ==
                "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a",
                "Known smoke MIDI changed")
    automatic = diagnostics["dense_kernel"]
    base, paired = variants[automatic], variants["pair"]
    # Retain the earlier receipt fields so previous runs remain comparable.
    return dict(variants=variants, decision=projection_decision(variants, automatic),
                portable=base["process"], portable_diagnostics=base["diagnostics"],
                paired=paired["process"], paired_diagnostics=paired["diagnostics"],
                exact=all(v["exact"] for v in variants.values()),
                paired_layers=paired["layers"], portable_layers=base["layers"],
                projection_speedup=base["layers"]["elapsed_us"]/paired["layers"]["elapsed_us"],
                wall_speedup=base["process"]["wall_seconds"]/paired["process"]["wall_seconds"])


def evaluate(work, host, source, compare_workers=False, compare_kernel=False, compare_acoustic=False,
             compare_gru=False, compare_conv=False, compare_projection=False, compare_attention=False,
             compare_lane=False, compare_note=False, compare_taps=False, compare_stem=False,
             compare_lane_routes=False, compare_grid=False, compare_profiles=False,
             compare_cluster=False, compare_repair=False):
    evidence = work / "evidence"
    require(read_json(evidence / "graph-verification.json")["passed"] is True,
            "Original graph gate not passed")
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1", HF_HUB_OFFLINE="1",
               OMP_NUM_THREADS="2", MKL_NUM_THREADS="2", OPENBLAS_NUM_THREADS="2",
               PIANINO_DETTATO_LAYER_PROFILE="1")
    # No inherited operator override may silently alter a benchmark.
    env.pop("PIANINO_DETTATO_DENSE_KERNEL", None)
    env.pop("PIANINO_DETTATO_CPU_LIMIT", None)
    env.pop("PIANINO_DETTATO_GRU_BATCH", None)
    env.pop("PIANINO_DETTATO_CONV_PANEL", None)
    env.pop("PIANINO_DETTATO_ATTENTION_PANEL", None)
    env.pop("PIANINO_DETTATO_LANE_FUSED", None)
    env.pop("PIANINO_DETTATO_LANE_PLAN", None)
    env.pop("PIANINO_DETTATO_LANE_PANEL", None)
    env.pop("PIANINO_DETTATO_NOTE_PANEL", None)
    env.pop("PIANINO_DETTATO_TAP_FUSED", None)
    env.pop("PIANINO_DETTATO_STEM_STREAM", None)
    env.pop("PIANINO_DETTATO_GRID_RELEASE", None)
    env.pop("PIANINO_DETTATO_PROFILE_STREAM", None)
    env.pop("PIANINO_DETTATO_CLUSTER_PARALLEL", None)
    env.pop("PIANINO_DETTATO_REPAIR_PARALLEL", None)
    env.pop("PIANINO_DETTATO_PARTITION_PROBE", None)
    env.pop("PIANINO_DETTATO_GLOBAL_PROBE", None)
    env.pop("PIANINO_DETTATO_PARTITION_REPLAY", None)
    env.pop("PIANINO_DETTATO_LANE_BREAKDOWN", None)
    results = []
    corpus = read_json(evidence / "corpus.json")
    require(isinstance(corpus, list) and corpus and len({r["id"] for r in corpus}) == len(corpus),
            "Empty or duplicate evaluation corpus")
    for case in corpus:
        name = case["id"]
        wav = work / "corpus" / case["file"]
        require(case["seconds"] <= 16 and digest(wav) == case["source_sha256"],
                "Single-context input differs")
        truth_receipt = verify_sampled_midi(case, work / "corpus") if "truth_midi_file" in case else None
        # Run separately to avoid measuring processes competing for RAM/CPU.
        rr, _ = measured([sys.executable, Path(__file__).resolve(), "reference-child",
                          "--work", work, "--source", source, "--case", name],
                         evidence, name + ".reference", 300, env)
        midi = evidence / (name + ".native.mid")
        # A requested quality study must cover every input, including
        # negative controls and previously unknown case names.
        study = compare_acoustic
        native_flag = "--dettato-native-acoustic-study" if study else "--dettato-native-trace"
        nr, stdout = measured([host, native_flag, work / "models", wav, midi],
                              evidence, name + ".native", 900, env)
        row = dict(case=name, source_sha256=case["source_sha256"], kind=case["kind"],
                   source_seconds=case["seconds"], reference=rr, native=nr,
                   acoustic_study_requested=study)
        if truth_receipt is not None:
            row["sampled_truth_receipt"] = truth_receipt
        row["native_diagnostics"] = native_diagnostics(evidence / (name + ".native.stderr.txt"))
        try:
            if compare_workers:
                require(nr["exit_code"] in (0, 3), "Worker baseline failed")
                diag = row["native_diagnostics"]
                sr, serial_diag, equal = exact_variant(
                    work, host, case, env, midi, nr, stdout, diag, "serial",
                    dict(PIANINO_DETTATO_CPU_LIMIT="1"))
                row["same_runner_threads"] = dict(serial=sr, diagnostics=serial_diag,
                    equal=equal, speedup=sr["wall_seconds"]/nr["wall_seconds"],
                    parallel_worker_cap=diag["worker_cap"],
                    timing_scope="automatic_baseline_includes_calibration")
            if compare_kernel and not compare_projection and name == "pitched-smoke":
                require(nr["exit_code"] in (0, 3), "Kernel baseline failed")
                diag = row["native_diagnostics"]
                auto = diag["dense_kernel"]
                require(auto in ("wide", "split") and diag["kernel_mode"] == "calibrated",
                        "Missing calibrated native kernel")
                other = "split" if auto == "wide" else "wide"
                alt, alt_diag, equal = exact_variant(
                    work, host, case, env, midi, nr, stdout, diag, other,
                    dict(PIANINO_DETTATO_DENSE_KERNEL=other))
                row["same_runner_kernel"] = dict(auto_kernel=auto, other_kernel=other,
                    other=alt, diagnostics=alt_diag, exact=equal,
                    speedup=alt["wall_seconds"]/nr["wall_seconds"],
                    timing_scope="automatic_baseline_includes_calibration")
            if compare_repair and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0,3), "Repair baseline failed")
                row["same_runner_repair"] = compare_repair_rows(
                    work,host,case,env,midi,nr,stdout,row["native_diagnostics"])
                require(row["same_runner_repair"]["exact"], "Repair row candidate output differs")
            if compare_cluster and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0,3), "Cluster baseline failed")
                row["same_runner_cluster"] = compare_cluster_distance(
                    work,host,case,env,midi,nr,stdout,row["native_diagnostics"])
                require(row["same_runner_cluster"]["exact"], "Cluster candidate output differs")
            if compare_profiles and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0,3), "Profile stream baseline failed")
                row["same_runner_profile_stream"] = compare_profile_stream(
                    work,host,case,env,midi,nr,stdout,row["native_diagnostics"])
                require(row["same_runner_profile_stream"]["exact"], "Profile stream output differs")
            if compare_grid and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0,3), "Grid lifetime baseline failed")
                row["same_runner_grid_release"] = compare_grid_release(
                    work,host,case,env,midi,nr,stdout,row["native_diagnostics"])
                require(row["same_runner_grid_release"]["exact"], "Grid lifetime output differs")
            if compare_lane_routes and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0,3), "Lane plan baseline failed")
                row["same_runner_lane_plan"] = compare_lane_plan(
                    work,host,case,env,midi,nr,stdout,row["native_diagnostics"])
                require(row["same_runner_lane_plan"]["exact"], "Lane candidate output differs")
            if compare_stem and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0,3), "Stem baseline failed")
                row["same_runner_stem"] = compare_stem_stream(
                    work,host,case,env,midi,nr,stdout,row["native_diagnostics"])
                require(row["same_runner_stem"]["exact"], "Streamed stem output differs")
            if compare_taps and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0, 3), "Tap baseline failed")
                row["same_runner_taps"] = compare_tap_accumulation(
                    work, host, case, env, midi, nr, stdout, row["native_diagnostics"])
                require(row["same_runner_taps"]["exact"], "Fused tap output differs")
            if compare_note and name in ("pitched-smoke", "sampled-dusk"):
                require(nr["exit_code"] in (0, 3), "Note-token baseline failed")
                row["same_runner_note"] = compare_note_panels(
                    work, host, case, env, midi, nr, stdout, row["native_diagnostics"])
                require(row["same_runner_note"]["exact"], "Note-token panel output differs")
            if compare_lane and name in ("pitched-smoke", "overlap-44k"):
                require(nr["exit_code"] in (0, 3), "Fused lane baseline failed")
                row["same_runner_lane"] = compare_fused_lanes(
                    work, host, case, env, midi, nr, stdout, row["native_diagnostics"])
                require(row["same_runner_lane"]["exact"], "Fused lane output differs")
            if compare_attention and name in ("pitched-smoke", "overlap-44k"):
                require(nr["exit_code"] in (0, 3), "Attention baseline failed")
                row["same_runner_attention"] = compare_attention_panels(
                    work, host, case, env, midi, nr, stdout, row["native_diagnostics"])
                require(row["same_runner_attention"]["exact"], "Bounded attention output differs")
            if compare_projection and name == "pitched-smoke":
                require(nr["exit_code"] in (0, 3), "Projection baseline failed")
                row["same_runner_projection"] = compare_projection_pair(
                    work, host, case, env, midi, nr, stdout, row["native_diagnostics"])
                require(row["same_runner_projection"]["exact"], "Paired projection output differs")
                if compare_kernel:
                    matrix = row["same_runner_projection"]["variants"]
                    auto = row["native_diagnostics"]["dense_kernel"]
                    other = "split" if auto == "wide" else "wide"
                    row["same_runner_kernel"] = dict(auto_kernel=auto, other_kernel=other,
                        other=matrix[other]["process"], diagnostics=matrix[other]["diagnostics"],
                        exact=matrix[auto]["exact"] and matrix[other]["exact"],
                        speedup=matrix[other]["process"]["wall_seconds"]/matrix[auto]["process"]["wall_seconds"],
                        reused_forced_matrix=True)
            if compare_conv and name == "pitched-smoke":
                require(nr["exit_code"] in (0, 3), "Convolution panel model failed")
                row["same_runner_conv"] = compare_conv_panels(
                    work, host, case, env, midi, nr, stdout, row["native_diagnostics"])
                require(row["same_runner_conv"]["exact"], "Row/panel convolution output differs")
            if compare_gru and name == "pitched-smoke":
                require(nr["exit_code"] in (0, 3), "Batched recurrent model failed")
                row["same_runner_gru"] = compare_gru_panels(
                    work, host, case, env, midi, nr, stdout, row["native_diagnostics"])
                require(row["same_runner_gru"]["exact"], "Single/batched GRU result differs")
            if compare_kernel and name == "pitched-smoke":
                require(row.get("same_runner_kernel", {}).get("exact") is True,
                        "Exact wide/split kernel comparison failed")
            if compare_workers:
                require(row.get("same_runner_threads", {}).get("equal") is True,
                        "Serial and parallel original-weight outputs differ or did not complete")
            require(rr["exit_code"] == 0 and rr["peak_rss_kib"] is not None, "Reference failed")
            require(nr["exit_code"] in (0, 3) and nr["peak_rss_kib"] is not None, "Native failed")
            status = json.loads(stdout.strip())
            require(status["engine"] == "dettato-native", "Unexpected engine")
            if nr["exit_code"] == 3:
                require(status["status"] == "no_notes" and not midi.exists(), "Unexpected empty result")
                predicted = []
            else:
                require(status["status"] == "completed" and status["source_rate"] == case["rate"]
                        and status["segments"] == 1 and midi.is_file(), "Wrong completed receipt")
                predicted = midi_events(midi, case["seconds"])
                require(len(predicted) == status["notes"], "MIDI note count differs")
            with wave.open(str(wav), "rb") as source_wav:
                frames = source_wav.getnframes()
                require(source_wav.getframerate() == case["rate"]
                        and frames/case["rate"] == case["seconds"], "Source manifest clock differs")
            row["source_geometry"] = validate_source_geometry(
                row["native_diagnostics"], frames, case["rate"], len(predicted))
            segments = row["native_diagnostics"]["segment_receipts"]
            require(len(segments) == 1, "Missing native segment receipt for note trace")
            trace_lines = (evidence / (name + ".native.stderr.txt")).read_text(encoding="utf-8").splitlines()
            batches = parse_note_trace(trace_lines, segments[0])
            stage_report = stage_quality(case["truth"], batches, predicted, case["seconds"])
            stage_report["source_sha256"] = case["source_sha256"]
            stage_report["case"] = name
            stage_path = evidence / (name + ".stage-notes.json")
            write_json(stage_path, stage_report)
            row["stage_notes_sha256"] = digest(stage_path)
            row["stage_note_metrics"] = {k: v["metrics"] for k, v in stage_report["stages"].items()}
            release = release_attribution(case["truth"], stage_report, predicted)
            release.update(case=name, source_sha256=case["source_sha256"])
            release_path = evidence / (name + ".release-attribution.json")
            write_json(release_path, release)
            row["release_attribution_sha256"] = digest(release_path)
            row["release_attribution_summary"] = {k: release[k] for k in
                ("summary", "linked_transitions", "unmatched_final_predictions")}
            reference = read_json(evidence / (name + ".reference.json"))
            require(reference["input_sha256"] == case["source_sha256"], "Reference input mismatch")
            row["drum_branch_study"] = compare_drum_branches(
                work,case,predicted,trace_lines,segments[0])
            write_json(evidence / (name + ".native-events.json"), predicted)
            if study:
                row["acoustic_study"] = compare_acoustic_study(
                    work, case, predicted, midi, trace_lines)
            attribution = truth_attribution(case["truth"], reference["notes"], predicted)
            attribution["source_sha256"] = case["source_sha256"]
            attribution["case"] = name
            attribution_path = evidence / (name + ".attribution.json")
            write_json(attribution_path, attribution)
            row.update(
                truth_attribution_sha256=digest(attribution_path),
                truth_attribution_summary=attribution["summary"],
                parity_pitch=compare(reference["notes"], predicted),
                parity_program=compare(reference["notes"], predicted, True),
                native_truth=compare(case["truth"], predicted),
                reference_truth=compare(case["truth"], reference["notes"]),
                drum_router=router_comparison(reference, row["native_diagnostics"], case["rate"]),
                native_rtf=nr["wall_seconds"]/case["seconds"],
                reference_rtf=rr["wall_seconds"]/case["seconds"],
                midi_sha256=digest(midi) if midi.exists() else None,
                measured=True,
            )
        except (ValueError, KeyError, OSError) as exc:
            row.update(measured=False, failure=str(exc))
        results.append(row)
        write_json(evidence / (name + ".comparison.json"), row)
        print("M1_DETTATO_CASE", json.dumps(row, allow_nan=False), flush=True)
    verify_models(work / "models")
    measured_all = all(row["measured"] for row in results)
    # These are diagnostic tolerances, not approval to change the default.
    parity = measured_all and all(row["parity_pitch"]["onset_f1"] >= .95
                                  and row["parity_pitch"]["offset_f1"] >= .90
                                  and row["parity_program"]["onset_f1"] >= .90
                                  and row["drum_router"]["passed"] for row in results)
    write_json(evidence / "evaluation.json", dict(
        schema="pianino-dettato-cpu-evaluation-v1", model_lock_sha256=LOCK,
        original_source_commit=SOURCE, native_sha256=digest(host),
        platform=platform.platform(), cpu_count=os.cpu_count(),
        onset_tolerance_ms=50, offset_tolerance="max(50ms,20% reference length)",
        diagnostic_thresholds=dict(pitch_onset_f1=.95, pitch_offset_f1=.90,
                                   program_onset_f1=.90, router_abs_error=.05),
        measured_all=measured_all, diagnostic_parity_pass=parity,
        release_study_summary=release_study_summary(results),
        drum_candidate_summary=drum_corpus_summary(results),
        stem_performance_summary=stem_performance_summary(results) if compare_stem else None,
        repair_cases=[r["case"] for r in results if r.get("same_runner_repair",{}).get("exact")]
                     if compare_repair else None,
        cluster_cases=[r["case"] for r in results if r.get("same_runner_cluster",{}).get("exact")]
                      if compare_cluster else None,
        profile_stream_cases=[r["case"] for r in results if r.get("same_runner_profile_stream",{}).get("exact")]
                             if compare_profiles else None,
        grid_release_cases=[r["case"] for r in results if r.get("same_runner_grid_release",{}).get("exact")]
                           if compare_grid else None,
        lane_plan_cases=[r["case"] for r in results if r.get("same_runner_lane_plan",{}).get("exact")]
                        if compare_lane_routes else None,
        performance=performance_summary(results),
        real_recordings_accepted=False, release_accepted=False, results=results,
    ))
    require(not compare_repair or
            {r["case"] for r in results if r.get("same_runner_repair",{}).get("exact")}
            =={"pitched-smoke","sampled-dusk"}, "Incomplete repair row comparison")
    require(not compare_cluster or
            {r["case"] for r in results if r.get("same_runner_cluster",{}).get("exact")}
            =={"pitched-smoke","sampled-dusk"}, "Incomplete cluster configuration matrix")
    require(not compare_profiles or
            {r["case"] for r in results if r.get("same_runner_profile_stream",{}).get("exact")}
            =={"pitched-smoke","sampled-dusk"}, "Incomplete profile stream matrix")
    require(not compare_grid or
            {r["case"] for r in results if r.get("same_runner_grid_release",{}).get("exact")}
            =={"pitched-smoke","sampled-dusk"}, "Incomplete grid lifetime matrix")
    require(not compare_lane_routes or
            {r["case"] for r in results if r.get("same_runner_lane_plan",{}).get("exact")}
            =={"pitched-smoke","sampled-dusk"}, "Incomplete lane-plan matrix")
    require(measured_all and parity, "Original-weight diagnostic gate did not pass")
    print("M1_DETTATO_CPU_DIAGNOSTIC_PASS (synthetic or sampled-render inputs; not release acceptance)")


def program_scope_report(native, full, contexts, frames, rate):
    # Compare instrument identity of the same pitch/onset rather than
    # interpreting a program mismatch as a missing/new musical attack.
    # The context reference owns attacks only; no release-stitch parity
    # claim follows from this diagnostic.
    expected = source_geometry(frames,rate)
    owned = []
    if contexts is not None:
        require(len(contexts)==len(expected), "Incomplete upstream context reference")
        for row,geometry in zip(contexts,expected):
            require(all(row.get(k)==v for k,v in geometry.items()), "Upstream context geometry differs")
            start,end = (x/rate for x in geometry["core"])
            notes = row["owned_attacks"]
            require(isinstance(notes,list) and all(start<=n["on"]<end for n in notes),
                    "Upstream context owns an out-of-core attack")
            owned.extend(notes)
    a = [n for n in native if not n["drum"]]
    b = [n for n in full if not n["drum"]]
    c = [n for n in owned if not n["drum"]]
    full_matches = dict(match_notes(a,b))
    context_matches = dict(match_notes(a,c))
    rows, counts = [], Counter()
    for i,n in enumerate(a):
        f = b[full_matches[i]] if i in full_matches else None
        local = c[context_matches[i]] if i in context_matches else None
        same_full = f is not None and f["program"]==n["program"]
        same_context = local is not None and local["program"]==n["program"]
        if f is None:
            state = "unmatched_full_attack"
        elif contexts is None:
            state = "full_program_equal" if same_full else "full_program_differs"
        elif local is None:
            state = "unmatched_context_attack"
        elif same_full and same_context:
            state = "matches_both"
        elif same_context:
            state = "matches_context_only"
        elif same_full:
            state = "matches_full_only"
        else:
            state = "matches_neither"
        counts[state]+=1
        rows.append(dict(on=n["on"],pitch=n["pitch"],segment=min(len(expected),int(n["on"]//16)+1),
                         native_program=n["program"],full_program=None if f is None else f["program"],
                         context_program=None if local is None else local["program"],state=state))
    return dict(context_reference_available=contexts is not None, states=dict(counts), notes=rows,
                native_program_counts=dict(sorted(Counter(n["program"] for n in a).items())),
                full_program_counts=dict(sorted(Counter(n["program"] for n in b).items())),
                context_program_counts=dict(sorted(Counter(n["program"] for n in c).items())) if contexts is not None else None,
                full_program_parity=compare(b,a,True),
                context_program_parity=compare(c,a,True) if contexts is not None else None,
                context_scope="owned-attacks-only", context_release_stitch_verified=False,
                automatic_program_relabeling=False)


def program_partition_metrics(truth, baseline, candidate):
    """Compare grouping of mutually unique pitched attacks, independent
    of exact program numbers. This is a GM-program partition, not proof
    of physical instruments; synthetic timbre IDs are grouping labels.
    Counts use a contingency table, not an O(n^2) pair enumeration.
    """
    truth = [n for n in truth if not n["drum"]]
    before = [n for n in baseline if not n["drum"]]
    after = [n for n in candidate if not n["drum"]]
    def key(n):
        return (n["pitch"],round(n["on"]*9600),round(n["off"]*9600),n["velocity"])
    def onset_index(rows):
        out = defaultdict(list)
        for n in rows:
            out[n["pitch"]].append(n["on"])
        return {k:sorted(v) for k,v in out.items()}
    def near(index,n):
        times = index.get(n["pitch"],[])
        return bisect_right(times,n["on"]+ONSET+1e-12)-bisect_left(times,n["on"]-ONSET-1e-12)
    t,b = onset_index(truth),onset_index(before)
    counts = Counter(map(key,before))
    target = defaultdict(list)
    for n in after:
        target[key(n)].append(n["program"])
    triples = []
    for i,j in match_notes(truth,before):
        ref,n = truth[i],before[j]
        k = key(n)
        if counts[k]==1 and len(target[k])==1 and near(t,n)==near(b,ref)==1:
            triples.append((ref["program"],n["program"],target[k][0]))
    def partition(column):
        truth_counts = Counter(x[0] for x in triples)
        pred_counts = Counter(x[column] for x in triples)
        cross = Counter((x[0],x[column]) for x in triples)
        def pairs(counter):
            return sum(n*(n-1)//2 for n in counter.values())
        same = pairs(cross)
        return dict(groups=len(pred_counts), merged_pairs=pairs(pred_counts)-same,
                    split_pairs=pairs(truth_counts)-same)
    a,c = partition(1),partition(2)
    complete = len(triples)==len(truth)==len(before)==len(after)
    return dict(complete=complete, unique_matches=len(triples), truth_notes=len(truth),
                baseline_notes=len(before), truth_groups=len({x[0] for x in triples}),
                before=a,after=c, nonregression=complete and
                    c["merged_pairs"]<=a["merged_pairs"] and c["split_pairs"]<=a["split_pairs"])


def instrument_candidate_metrics(baseline, candidate, reference, velocity_known=True):
    # Verify the actual native SMF (not merely a count) before measuring
    # the program-only hypothesis. Preserve drums and every musical event.
    def key(n):
        return (n["drum"],n["pitch"],round(n["on"]*9600),round(n["off"]*9600),n["velocity"])
    require(Counter(map(key,baseline))==Counter(map(key,candidate)),
        "Instrument candidate changed attacks, releases, pitch, velocity or count")
    def full(n):
        return key(n)+(n["program"],)
    require(Counter(full(n) for n in baseline if n["drum"])
        ==Counter(full(n) for n in candidate if n["drum"]), "Instrument candidate changed drums")
    changed = sum((Counter(map(full,baseline))-Counter(map(full,candidate))).values())
    a = compare(reference,baseline,True)
    b = compare(reference,candidate,True)
    if not velocity_known:
        a["velocity_mae"] = b["velocity_mae"] = None
    # Fixed unambiguous reference-to-native onset correspondences.
    # Do not let another pairing hide an individually worsened program.
    old = defaultdict(list)
    new = defaultdict(list)
    old_notes = {}
    for n in baseline:
        k = key(n)
        old[k].append(n["program"])
        old_notes[k] = n
    for n in candidate:
        new[key(n)].append(n["program"])
    ref_index = defaultdict(list)
    base_index = defaultdict(list)
    for n in reference:
        ref_index[n["drum"],n["pitch"]].append(n)
    for n in baseline:
        base_index[n["drum"],n["pitch"]].append(n)
    # Build time indices once; retain the original absolute tolerance
    # predicate at the floating-point boundaries.
    ref_index = {k:sorted(v,key=lambda n:n["on"]) for k,v in ref_index.items()}
    ref_times = {k:[n["on"] for n in v] for k,v in ref_index.items()}
    base_times = {k:sorted(n["on"] for n in v) for k,v in base_index.items()}
    def near(times, on):
        lo = bisect_left(times,on-ONSET-1e-12)
        hi = bisect_right(times,on+ONSET+1e-12)
        return [i for i in range(lo,hi) if abs(times[i]-on)<=ONSET]
    improved = worsened = ambiguous = other = 0
    for k,programs in old.items():
        if sorted(programs)==sorted(new[k]):
            continue
        if len(programs)!=1 or len(new[k])!=1:
            ambiguous += len(programs)
            continue
        n = old_notes[k]  # unique by the multiplicity gate above
        group = k[:2]
        refs = [ref_index[group][i] for i in near(ref_times.get(group,[]),n["on"])]
        if len(refs)!=1 or len(near(base_times[group],refs[0]["on"]))!=1:
            ambiguous += 1
        elif programs[0]==refs[0]["program"]:
            worsened += 1
        elif new[k][0]==refs[0]["program"]:
            improved += 1
        else:
            other += 1
    return dict(identity_exact=True,drum_events_exact=True,changed_notes=changed,
        before_program_parity=a,after_program_parity=b,
        improved=improved,worsened=worsened,ambiguous=ambiguous,other=other,
        candidate_for_further_validation=changed>0 and improved>0
            and worsened==ambiguous==other==0 and b["onset_f1"]>a["onset_f1"]+1e-9
            and b["offset_f1"]>=a["offset_f1"]-1e-9,
        promoted=False,real_recordings_accepted=False)


# Replicated v1/v2 baseline and candidate bytes, not expected GM truth.
INSTRUMENT_REGRESSIONS = {
    "c8c5bb677b9518a5e64d667e99e24532dc565227e92e33ebb58fbf1ed5f20733": (
        "e934b653a8730af4098439bd2b8342e0fd81a325487cfefde8c09bdd299e77d5",
        "5e4046df21f7dd566ba55af67495e51752835395f6b2b78954e5ba38153ec044"),
    "ff3fdb2985280f355f38e9621dd2a616a6a9a3672d7971e2d0069bee15783bb2": (
        "4175969a5978fd42865bd3790d8a75724bd5ceb83c0cd0ee791f15c592adca35",
        "4175969a5978fd42865bd3790d8a75724bd5ceb83c0cd0ee791f15c592adca35"),
    "e09fd7c5ce2df647ac14c302ee557af74081dfc3129bebdd4f8a2d95899baba7": (
        "58cbb663f8efdde122f484dd731c4237e4caa949dd72723b4512e904e2773467",
        "58cbb663f8efdde122f484dd731c4237e4caa949dd72723b4512e904e2773467"),
}


def verify_instrument_regression(source, baseline, candidate):
    pinned = INSTRUMENT_REGRESSIONS.get(source)
    if pinned is None:
        return False
    require((baseline,candidate)==pinned, "Known instrument baseline or candidate changed")
    return True


def instrument_partitions(lines, diagnostic, probe=False, global_probe=False):
    partitions = []
    for line in lines:
        if line.startswith("{"):
            row = json.loads(line)
            if "instrument_partition" in row:
                fields = ("rows","chain","global","refine","absorb","named","tracks")
                require(set(row)=={"instrument_partition","probe","global_probe","min_notes",*fields}
                        and row["instrument_partition"]=="stage-counts-v3"
                        and row["probe"] is probe and row["global_probe"] is global_probe
                        and (not global_probe or probe and row["chain"]==row["global"])
                        and type(row["min_notes"]) is int and 1<=row["min_notes"]<=200000
                        and (not probe or row["min_notes"]==1)
                        and all(type(row[k]) is int and 1<=row[k]<=4096 for k in fields[:-1])
                        and type(row["tracks"]) is int and 0<=row["tracks"]<=row["named"]
                        and row["rows"]>=row["chain"]>=row["global"]>=row["refine"]
                            >=row["absorb"]>=row["named"],
                        "Invalid instrument partition receipt")
                partitions.append(row)
    require([r["rows"] for r in partitions]==
            [r["repaired"] for r in diagnostic["segment_receipts"] if r["repaired"]>0],
            "Incomplete or mismatched instrument partition stage receipts")
    return partitions


def instrument_naming(lines,partitions):
    receipts = [json.loads(line) for line in lines if line.startswith("{")
                and '"instrument_naming"' in line]
    require(len(receipts)==len(partitions),"Missing pre-merge naming receipts")
    result = []
    for row,part in zip(receipts,partitions):
        require(set(row)=={"instrument_naming","rows","merge","groups"}
                and row["instrument_naming"]=="pre-merge-v1"
                and row["rows"]==part["rows"] and type(row["merge"]) is bool
                and isinstance(row["groups"],list) and len(row["groups"])==part["absorb"],
                "Invalid naming receipt")
        groups = row["groups"]
        require(all(isinstance(g,dict) and set(g)=={"notes","chosen","argmax","expected_credit"}
                    and type(g["notes"]) is int and 1<=g["notes"]<=4096
                    and all(type(g[k]) is int and 0<=g[k]<=127
                            for k in ("chosen","argmax","expected_credit")) for g in groups),
                "Invalid pre-merge group")
        require(sum(g["notes"] for g in groups)==part["rows"]
                and (len({g["chosen"] for g in groups}) if row["merge"] else len(groups))==part["named"],
                "Naming groups do not account for decoded partition")
        result.append(dict(**row,argmax_groups=len({g["argmax"] for g in groups}),
                           expected_credit_groups=len({g["expected_credit"] for g in groups}),
                           differing_labels=sum(g["argmax"]!=g["expected_credit"] for g in groups)))
    return result


def instrument_components(lines,naming):
    receipts = [json.loads(line) for line in lines if line.startswith("{")
                and '"instrument_components"' in line]
    require(len(receipts)==len(naming),"Missing classifier component receipts")
    result = []
    for row,labels in zip(receipts,naming):
        require(set(row)=={"instrument_components","rows","alpha","groups"}
                and row["instrument_components"]=="posterior-top2-v1"
                and row["rows"]==labels["rows"] and type(row["alpha"]) in (int,float)
                and 0<=row["alpha"]<=1 and isinstance(row["groups"],list)
                and len(row["groups"])==len(labels["groups"]),"Invalid component receipt")
        for group,label in zip(row["groups"],labels["groups"]):
            require(set(group)=={"notes","note","head","blended"}
                    and group["notes"]==label["notes"],"Component group mismatch")
            for key in ("note","head","blended"):
                top = group[key]
                require(isinstance(top,list) and len(top)==2
                        and all(isinstance(x,list) and len(x)==2 and type(x[0]) is int
                                and 0<=x[0]<=127 and type(x[1]) in (int,float)
                                and 0<=x[1]<=1 for x in top)
                        and top[0][0]!=top[1][0] and top[0][1]>=top[1][1]
                        and top[0][1]+top[1][1]<=1+1e-12,"Invalid posterior top two")
            require(group["blended"][0][0]==label["argmax"],"Blended posterior changed raw label")
        groups = row["groups"]
        result.append(dict(**row,distinct_top={k:len({g[k][0][0] for g in groups})
                                               for k in ("note","head","blended")},
                           head_disagreements=sum(g["note"][0][0]!=g["head"][0][0] for g in groups),
                           calibrated_confidence=False))
    return result


def compare_instrument_study(work,case,baseline,reference,lines,diagnostic):
    partitions = instrument_partitions(lines,diagnostic)
    naming = instrument_naming(lines,partitions)
    components = instrument_components(lines,naming)
    receipts = []
    for line in lines:
        if line.startswith("{"):
            row = json.loads(line)
            if "instrument_study" in row:
                receipts.append(row)
    require(len(receipts)==1, "Missing instrument hypothesis")
    row = receipts[0]
    fields = ("linked_edges","linked_components","relabeled_components","changed_notes",
              "abstained_components","notes")
    require(set(row)=={"instrument_study","collision_rejected","local_partition_rejected","midi_hex",*fields}
        and row["instrument_study"]=="linked-local-posterior-v2"
        and all(type(row[k]) is int and 0<=row[k]<=32768 for k in fields)
        and type(row["collision_rejected"]) is bool and type(row["local_partition_rejected"]) is bool
        and row["notes"]==len(baseline),
        "Invalid instrument hypothesis receipt")
    encoded = row["midi_hex"]
    require(isinstance(encoded,str) and len(encoded)<=1024*1024 and len(encoded)%2==0
        and re.fullmatch(r"[0-9a-f]*",encoded) and bool(encoded)==bool(baseline),
        "Invalid instrument candidate MIDI")
    data = bytes.fromhex(encoded)
    candidate = []
    if data:
        path = work/"evidence"/(case["id"]+".instrument-candidate.mid")
        with path.open("xb") as out:
            out.write(data)
        candidate = midi_events(path,case["seconds"])
    metrics = instrument_candidate_metrics(baseline,candidate,reference)
    require(metrics["changed_notes"]==row["changed_notes"]
        and (not (row["collision_rejected"] or row["local_partition_rejected"]) or row["changed_notes"]==0),
        "Instrument hypothesis count differs from actual MIDI")
    result = dict(receipt={k:v for k,v in row.items() if k!="midi_hex"},
        metrics=metrics,midi_sha256=sha256(data).hexdigest() if data else None,
        annotation_program_partition=program_partition_metrics(case["truth"],baseline,candidate),
        upstream_program_partition=program_partition_metrics(reference,baseline,candidate),
        source_sha256=case["source_sha256"],shared_native_inference=True,
        original_full_program_gate_unchanged=True, partition_stage_counts=partitions,
        pre_merge_naming=naming,posterior_components=components,
        stage_counts_not_source_identity=True)
    baseline_path = work/"evidence"/(case["id"]+".long.mid")
    result["exact_regression_verified"] = verify_instrument_regression(
        case["source_sha256"],digest(baseline_path) if baseline else None,result["midi_sha256"])
    write_json(work/"evidence"/(case["id"]+".instrument-candidate.json"),result)
    return result


def partition_probe_quality(baseline, candidate, truth, upstream, velocity_known=True):
    # Source annotation and upstream GM parity are independent gates.
    # Even if the candidate splits groups better, reject musical event
    # changes (including same-pitch dedup) or a regression in either gate.
    try:
        annotation = instrument_candidate_metrics(baseline,candidate,truth,velocity_known)
        parity = instrument_candidate_metrics(baseline,candidate,upstream)
    except ValueError as exc:
        return dict(identity_exact=False, accepted=False, reason=str(exc), promoted=False)
    partition = program_partition_metrics(truth,baseline,candidate)
    def no_loss(m):
        return (m["worsened"]==m["ambiguous"]==m["other"]==0
                and m["after_program_parity"]["onset_f1"]>=m["before_program_parity"]["onset_f1"]-1e-9
                and m["after_program_parity"]["offset_f1"]>=m["before_program_parity"]["offset_f1"]-1e-9)
    exact = (partition["complete"] and partition["nonregression"]
             and partition["truth_groups"]==partition["after"]["groups"]
             and partition["after"]["merged_pairs"]==partition["after"]["split_pairs"]==0)
    # For diagnostics, report source-only success separately; it is not
    # permission to weaken the original full upstream program gate.
    return dict(identity_exact=True, annotation=annotation, upstream=parity,
                annotation_partition=partition, exact_annotation_partition=exact,
                annotation_nonregression=no_loss(annotation),
                upstream_nonregression=no_loss(parity),
                accepted=exact and no_loss(annotation) and no_loss(parity)
                    and parity["after_program_parity"]["onset_f1"]>=.90,
                promoted=False,real_recordings_accepted=False)


def compare_partition_probe(work,host,case,env,baseline,upstream,diagnostic,baseline_partitions,timeout,
                            skip_global=False):
    evidence = work/"evidence"
    name = case["id"]
    label = "global-probe" if skip_global else "partition-probe"
    midi = evidence/(name+"."+label+".mid")
    require(diagnostic["dense_kernel"] in ("wide","split"), "Missing baseline kernel")
    probe_env = dict(env,PIANINO_DETTATO_DENSE_KERNEL=diagnostic["dense_kernel"],
                     PIANINO_DETTATO_PARTITION_PROBE="1",
                     PIANINO_DETTATO_GLOBAL_PROBE="1" if skip_global else "0")
    nr,stdout = measured([host,"--dettato-native-instrument-study",work/"models",
                          work/"corpus"/case["file"],midi],evidence,name+"."+label,
                         timeout,probe_env)
    require(nr["exit_code"] in (0,3) and nr["timeout"] is False
            and nr["peak_rss_kib"] is not None, "Partition probe process failed")
    status = json.loads(stdout.strip())
    require(status["engine"]=="dettato-native", "Unexpected probe engine")
    if nr["exit_code"]==3:
        require(status["status"]=="no_notes" and status["notes"]==0
                and not midi.exists(), "Unexpected empty probe")
        notes = []
    else:
        require(status["status"]=="completed" and status["source_rate"]==case["rate"]
                and status["segments"]==len(diagnostic["segment_receipts"]) and midi.is_file(),
                "Invalid partition probe receipt")
        notes = midi_events(midi,case["seconds"])
        require(len(notes)==status["notes"], "Partition probe note count mismatch")
    observed = native_diagnostics(evidence/(name+"."+label+".stderr.txt"))
    require(exact_config_matches(diagnostic,observed,{}), "Probe CPU configuration differs")
    validate_source_geometry(observed,round(case["seconds"]*case["rate"]),case["rate"],len(notes))
    # The grouping hypothesis must not change the transcriber, repair,
    # input ownership or drum router. MIDI checks cover published notes.
    invariant = ("core","context","tuning_cents","transcribed","repaired","inserted",
                 "dropped","drum_hits","drum_model","router")
    require(len(observed["segment_receipts"])==len(diagnostic["segment_receipts"])
            and all(all(a[k]==b[k] for k in invariant)
                    for a,b in zip(observed["segment_receipts"],diagnostic["segment_receipts"])),
            "Probe changed an upstream or drum stage")
    lines = (evidence/(name+"."+label+".stderr.txt")).read_text(encoding="utf-8").splitlines()
    partitions = instrument_partitions(lines,observed,True,skip_global)
    require(len(partitions)==len(baseline_partitions)
            and all((a["rows"],a["chain"])==(b["rows"],b["chain"])
                    and (a["global"]==a["chain"] if skip_global else a["global"]==b["global"])
                    for a,b in zip(partitions,baseline_partitions)),
            "Probe changed an upstream clustering stage")
    quality = partition_probe_quality(baseline,notes,case["truth"],upstream,
                                      case.get("velocity_truth")!="not-annotated")
    naming = instrument_naming(lines,partitions)
    result = dict(process=nr,baseline_partitions=baseline_partitions,
                  probe_partitions=partitions,pre_merge_naming=naming,
                  posterior_components=instrument_components(lines,naming),quality=quality,
                  midi_sha256=digest(midi) if notes else None,
                  isolated_min_notes=1,global_merge_skipped=skip_global,production_default_changed=False)
    write_json(evidence/(name+"."+label+".json"),result)
    return result


LANE_BREAKDOWN_NAMES = ("lane_worker_mix_norm", "lane_worker_pw1",
                        "lane_worker_gelu", "lane_worker_pw2", "lane_worker_residual")


def lane_breakdown_summary(diagnostics):
    profiles = diagnostics["layer_profiles"]
    overall = profiles.get("lane_post_depthwise",{})
    require(type(overall.get("calls")) is int and overall["calls"]>0
            and overall["failed"]==0, "Missing successful lane workload")
    rows = {}
    for name in LANE_BREAKDOWN_NAMES:
        row = profiles.get(name,{})
        require(row.get("calls")==overall["calls"] and row.get("failed")==0
                and type(row.get("elapsed_us")) is int and row["elapsed_us"]>=0,
                "Incomplete lane worker breakdown")
        rows[name] = row["elapsed_us"]
    total = sum(rows.values())
    require(total>0,"Empty lane timing")
    return dict(scope="sum-of-worker-elapsed-time-not-wall-or-exclusive-cpu",
                calls=overall["calls"], worker_elapsed_us=rows,
                worker_elapsed_sum_us=total,
                worker_elapsed_fractions={k:v/total for k,v in rows.items()},
                lane_post_depthwise_inclusive_wall_us=overall["elapsed_us"],
                production_speedup_verified=False)


REPLAY_MIN_NOTES = (1, 8, 16, 24, 30)


def partition_replay_payloads(lines):
    """Strictly parse the separate, bounded MIDI receipts, not main output."""
    out = []
    for line in lines:
        if not line.startswith("{"):
            continue
        row = json.loads(line)
        if "partition_replay" not in row:
            continue
        require(set(row)=={"partition_replay","min_notes","policy","notes","midi_hex"}
                and row["partition_replay"]=="shared-predictions-v2"
                and row["policy"]==("distinct-evidence-v1" if row["min_notes"]==30 else "fixed-minimum")
                and type(row["min_notes"]) is int
                and type(row["notes"]) is int and 0<=row["notes"]<=65536
                and isinstance(row["midi_hex"],str) and len(row["midi_hex"])<=1024*1024
                and len(row["midi_hex"])%2==0
                and re.fullmatch(r"[0-9a-f]*",row["midi_hex"])
                and bool(row["midi_hex"])==bool(row["notes"]),
                "Invalid shared-prediction replay receipt")
        require(len(out)<len(REPLAY_MIN_NOTES)
                and row["min_notes"]==REPLAY_MIN_NOTES[len(out)],"Unexpected replay policy/order")
        out.append((row["min_notes"],row["notes"],bytes.fromhex(row["midi_hex"])))
    require(tuple(x[0] for x in out)==REPLAY_MIN_NOTES,"Incomplete shared-prediction replay")
    return out


def compare_partition_replay(work, case, baseline, upstream, lines, partitions):
    require(all(row["min_notes"]==30 and not row["probe"] and not row["global_probe"]
                for row in partitions),"Replay baseline is not the ordinary decoder")
    variants = []
    for minimum, count, data in partition_replay_payloads(lines):
        notes = []
        if data:
            path = work/"evidence"/(case["id"]+f".replay-min-{minimum}.mid")
            with path.open("xb") as out:
                out.write(data)
            notes = midi_events(path,case["seconds"])
        require(len(notes)==count,"Replay MIDI count differs from receipt")
        quality = partition_probe_quality(baseline,notes,case["truth"],upstream,
                                          case.get("velocity_truth")!="not-annotated")
        variants.append(dict(min_notes=minimum, policy="distinct-evidence-v1" if minimum==30 else "fixed-minimum",
                             notes=count,
                             midi_sha256=sha256(data).hexdigest() if data else None,
                             source_pitch=annotation_comparison(case,notes),
                             source_program=annotation_comparison(case,notes,True),
                             upstream_program=compare(upstream,notes,True),
                             source_instrument_quality=source_instrument_quality(case,notes,upstream),
                             quality=quality, shared_neural_predictions=True,
                             production_default_changed=False))
    return dict(schema="pianino-dettato-partition-replay-v2", complete=True,
                variants=variants, native_neural_passes_per_context=1,
                minimum_notes_only=False, independent_process_equivalence_verified=False,
                threshold_selected=False, promoted=False, release_accepted=False)


def partition_probe_summary(results, key="partition_probe"):
    rows = [r for r in results if r.get(key)]
    controls = {"disjoint-timbres-22k","dual-timbres-22k"}
    complete = bool(results) and len(rows)==len(results) and all(r.get("measured") for r in results)
    verified = controls <= {r["case"] for r in rows}
    accepted = complete and verified and all(r[key]["quality"]["accepted"] for r in rows)
    return dict(complete=complete,controls_measured=verified,
                accepted_for_further_study=accepted,promoted=False,real_recordings_accepted=False,
                rejected_cases=[r["case"] for r in rows if not r[key]["quality"]["accepted"]])


def instrument_corpus_summary(results):
    """Separate candidate evidence from the unchanged baseline parity gate."""
    rows = [r for r in results if r.get("instrument_study")]
    complete = bool(results) and len(rows)==len(results) and all(r.get("measured") for r in results)
    nonregression = complete and all(
        r["instrument_study"]["metrics"]["worsened"]==0
        and r["instrument_study"]["metrics"]["ambiguous"]==0
        and r["instrument_study"]["metrics"]["other"]==0
        and r["instrument_study"]["metrics"]["after_program_parity"]["onset_f1"]
            >= r["instrument_study"]["metrics"]["before_program_parity"]["onset_f1"]-1e-9
        and r["instrument_study"]["metrics"]["after_program_parity"]["offset_f1"]
            >= r["instrument_study"]["metrics"]["before_program_parity"]["offset_f1"]-1e-9
        for r in rows)
    controls = [r for r in rows if r["case"]=="disjoint-timbres-22k"]
    disjoint_unchanged = bool(controls) and all(
        r["instrument_study"]["metrics"]["changed_notes"]==0 for r in controls)
    improved = [r["case"] for r in rows if r["instrument_study"]["metrics"]["candidate_for_further_validation"]]
    partition_controls = [r for r in rows if r["case"] in
                          ("disjoint-timbres-22k","dual-timbres-22k")]
    def exact_partition(p):
        return (p["complete"] and p["nonregression"] and p["truth_groups"]>=2
                and p["after"]["groups"]==p["truth_groups"]
                and p["after"]["merged_pairs"]==p["after"]["split_pairs"]==0)
    annotation_nonregression = complete and all(
        r["instrument_study"]["annotation_program_partition"]["nonregression"] for r in rows)
    partition_verified = (len(partition_controls)==2
        and {r["case"] for r in partition_controls}=={"disjoint-timbres-22k","dual-timbres-22k"}
        and all(exact_partition(r["instrument_study"]["annotation_program_partition"])
                for r in partition_controls))
    collapsed = [r["case"] for r in partition_controls
        if r["instrument_study"]["annotation_program_partition"]["complete"]
        and r["instrument_study"]["upstream_program_partition"]["complete"]
        and r["instrument_study"]["annotation_program_partition"]["before"]["groups"]<2
        and r["instrument_study"]["upstream_program_partition"]["truth_groups"]<2]
    return dict(complete=complete, nonregression=nonregression,
        baseline_and_upstream_collapsed_controls=collapsed,
        program_partition_controls_verified=partition_verified,
        annotation_partition_nonregression=annotation_nonregression,
        disjoint_control_unchanged=disjoint_unchanged, improved_cases=improved,
        dual_control_measured=any(r["case"]=="dual-timbres-22k" for r in rows),
        candidate_for_further_validation=nonregression and disjoint_unchanged
            and annotation_nonregression and partition_verified and bool(improved),
        promoted=False, real_recordings_accepted=False)


def evaluate_long(work, host, source, timeout, compare_contexts=False, compare_instruments=False,
                  compare_probe=False, compare_global=False, compare_replay=False, profile_lane=False):
    """Explicit full-composition diagnostic, no per-context acoustic edit.
    Locally supplied recordings and derived MIDI/evidence remain local.
    The ordinary short-context study remains independent and unchanged.
    """
    evidence = work / "evidence"
    require(type(timeout) is int and 60 <= timeout <= 24*3600, "Invalid full-composition timeout")
    require(not compare_probe or compare_instruments, "Partition probe requires instrument study")
    require(not compare_global or compare_probe, "Global probe requires matched min-notes comparison")
    require(not compare_replay or compare_instruments and not compare_probe,
            "Replay requires explicit instrument study, without independent partition probe")
    require(read_json(evidence / "graph-verification.json")["passed"] is True,
            "Original graph gate not passed")
    corpus = read_json(evidence / "corpus.json")
    require(isinstance(corpus, list) and 1 <= len(corpus) <= 64
            and len({c["id"] for c in corpus}) == len(corpus), "Invalid full-composition corpus")
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1", HF_HUB_OFFLINE="1",
               OMP_NUM_THREADS="2", MKL_NUM_THREADS="2", OPENBLAS_NUM_THREADS="2",
               PIANINO_DETTATO_LAYER_PROFILE="1")
    for key in ("DENSE_KERNEL", "CPU_LIMIT", "GRU_BATCH", "CONV_PANEL", "ATTENTION_PANEL",
                "LANE_FUSED", "LANE_PLAN", "LANE_PANEL", "NOTE_PANEL", "TAP_FUSED", "STEM_STREAM", "GRID_RELEASE", "PROFILE_STREAM", "CLUSTER_PARALLEL", "REPAIR_PARALLEL", "PARTITION_PROBE", "GLOBAL_PROBE", "PARTITION_REPLAY", "LANE_BREAKDOWN", "CONTEXT_TRACE"):
        env.pop("PIANINO_DETTATO_"+key, None)
    results = []
    for case in corpus:
        name = case["id"]
        require(re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}", name)
                and case["file"] == name+".wav", "Invalid local composition path")
        wav = work / "corpus" / case["file"]
        require(wav.is_file() and not wav.is_symlink() and digest(wav) == case["source_sha256"],
                "Full-composition source differs")
        with wave.open(str(wav), "rb") as f:
            frames, rate = f.getnframes(), f.getframerate()
            require(f.getnchannels() in (1,2) and f.getsampwidth() == 2 and f.getcomptype() == "NONE"
                    and rate == case["rate"] and frames/rate == case["seconds"]
                    and 16 < case["seconds"] <= 1800, "Use an independently annotated multi-segment PCM16 WAV")
        geometry = source_geometry(frames, rate)
        result = dict(case=name, kind=case["kind"], source_sha256=case["source_sha256"],
                      source_seconds=case["seconds"], expected_segments=len(geometry))
        midi = evidence / (name+".long.mid")
        try:
            rr, _ = measured([sys.executable, Path(__file__).resolve(), "reference-child",
                              "--work", work, "--source", source, "--case", name],
                             evidence, name+".reference", timeout, env)
            flag = "--dettato-native-instrument-study" if compare_instruments else "--dettato-native"
            require(not compare_instruments or case["seconds"]<=128,
                    "Instrument study accepts compositions up to 128 seconds")
            native_env = dict(env)
            if compare_replay:
                native_env["PIANINO_DETTATO_PARTITION_REPLAY"] = "1"
            if profile_lane:
                native_env["PIANINO_DETTATO_LANE_BREAKDOWN"] = "1"
            if compare_contexts and compare_instruments:
                native_env["PIANINO_DETTATO_CONTEXT_TRACE"] = "1"
            nr, stdout = measured([host, flag, work/"models", wav, midi],
                                  evidence, name+".long", timeout, native_env)
            result.update(reference=rr, native=nr)
            require(rr["exit_code"] == 0 and nr["exit_code"] in (0,3)
                    and rr["peak_rss_kib"] is not None and nr["peak_rss_kib"] is not None,
                    "Full-composition process failed or timed out")
            status = json.loads(stdout.strip())
            require(status["engine"] == "dettato-native", "Unexpected native engine")
            if nr["exit_code"] == 3:
                require(status["status"] == "no_notes" and status["notes"] == 0
                        and not midi.exists(), "Unexpected empty composition")
                notes = []
            else:
                require(status["status"] == "completed" and status["source_rate"] == rate
                        and status["segments"] == len(geometry) and midi.is_file(),
                        "Invalid full-composition result receipt")
                notes = midi_events(midi, case["seconds"])
                require(len(notes) == status["notes"], "Composition note count mismatch")
            diagnostic = native_diagnostics(evidence / (name+".long.stderr.txt"))
            if profile_lane:
                result["lane_breakdown"] = lane_breakdown_summary(diagnostic)
            result["source_geometry"] = validate_source_geometry(diagnostic, frames, rate, len(notes))
            reference = read_json(evidence / (name+".reference.json"))
            require(reference["input_sha256"] == case["source_sha256"], "Wrong reference composition")
            original = reference["notes"]
            if compare_instruments:
                lines = (evidence/(name+".long.stderr.txt")).read_text(encoding="utf-8").splitlines()
                result["instrument_study"] = compare_instrument_study(work,case,notes,original,lines,diagnostic)
                if compare_replay:
                    result["partition_replay"] = compare_partition_replay(
                        work,case,notes,original,lines,result["instrument_study"]["partition_stage_counts"])
                if compare_probe:
                    result["partition_probe"] = compare_partition_probe(
                        work,host,case,env,notes,original,diagnostic,
                        result["instrument_study"]["partition_stage_counts"],timeout)
                    if compare_global:
                        result["global_probe"] = compare_partition_probe(
                            work,host,case,env,notes,original,diagnostic,
                            result["instrument_study"]["partition_stage_counts"],timeout,True)
                        # Both processes use min_notes=1; the extra experiment
                        # changes only global merge, with identical CPU config.
                        before = result["partition_probe"]["probe_partitions"]
                        after = result["global_probe"]["probe_partitions"]
                        require(len(before)==len(after)
                                and all((a["rows"],a["chain"],a["min_notes"])==
                                        (b["rows"],b["chain"],b["min_notes"])
                                        for a,b in zip(before,after)),
                                "Global probe did not isolate global merge")
            # Keep full source parity as the acceptance condition. The
            # optional same-scope upstream reference locates discrepancies
            # caused by context selection versus the native implementation.
            contexts = None
            if compare_contexts:
                observer = ["--observe-context-grouper"] if compare_instruments else []
                cr,_ = measured([sys.executable,Path(__file__).resolve(),"reference-context-child",
                                 "--work",work,"--source",source,"--case",name,*observer],
                                evidence,name+".reference-contexts",timeout,env)
                result["reference_context_process"] = cr
                require(cr["exit_code"]==0 and cr["peak_rss_kib"] is not None, "Context reference failed")
                context = read_json(evidence/(name+".reference-contexts.json"))
                require(context["source_commit"]==SOURCE and context["input_sha256"]==case["source_sha256"]
                        and context["rate"]==rate and context["frames"]==frames,
                        "Wrong context reference source")
                contexts = context["contexts"]
                require(len(contexts)==len(geometry) and all(
                    all(row.get(k)==v for k,v in item.items()) for row,item in zip(contexts,geometry)),
                    "Context reference geometry mismatch")
                result["context_router_comparisons"] = [router_comparison(
                    dict(drums=c["drums"]),dict(segment_receipts=[n]),rate)
                    for c,n in zip(contexts,diagnostic["segment_receipts"])]
            scope = program_scope_report(notes,original,contexts,frames,rate)
            write_json(evidence/(name+".program-scope.json"),scope)
            result["program_scope"] = scope
            if compare_contexts and compare_instruments:
                paired = dettato_context_parity.compare_context_reference(lines, diagnostic,
                    result["instrument_study"], context, case["source_sha256"], frames, rate, SOURCE, digest(host),
                    read_json(work/"models"/"dettato-grouper"/"config.json")["decode"])
                paired.update(model_lock_sha256=LOCK, full_song_program_parity=scope["full_program_parity"],
                              same_context_owned_program_parity=scope["context_program_parity"],
                              owned_program_scope_states=scope["states"],
                              full_disagreements_reproduced_by_upstream_context=scope["states"].get("matches_context_only",0))
                write_json(evidence/(name+".context-parity.json"),paired)
                result["context_pre_writer"] = paired
            result.update(native_diagnostics=diagnostic,
                          midi_sha256=digest(midi) if notes else None,
                          parity_pitch=compare(original,notes), parity_program=compare(original,notes,True),
                          native_truth=annotation_comparison(case,notes),
                          reference_truth=annotation_comparison(case,original),
                          source_instrument_quality=source_instrument_quality(case,notes,original),
                          native_seams=seam_report(case["truth"],notes,case["seconds"]),
                          reference_seams=seam_report(case["truth"],original,case["seconds"]),
                          native_rtf=nr["wall_seconds"]/case["seconds"],
                          reference_rtf=rr["wall_seconds"]/case["seconds"], measured=True)
            result["diagnostic_parity_pass"] = (result["parity_pitch"]["onset_f1"] >= .95
                and result["parity_pitch"]["offset_f1"] >= .90
                and result["parity_program"]["onset_f1"] >= .90)
            # Full-song source parity is not per-segment router parity.
            # The explicit same-scope comparison can verify those receipts;
            # it never substitutes for full-song program parity.
            result["per_segment_router_parity_verified"] = (compare_contexts and
                all(x["passed"] for x in result["context_router_comparisons"]))
            if compare_contexts:
                result["diagnostic_parity_pass"] = (result["diagnostic_parity_pass"]
                    and result["per_segment_router_parity_verified"])
            if case["kind"] == "synthetic":
                result["synthetic_seam_pass"] = ( (result["native_seams"]["expected_crossings"] > 0 or name=="disjoint-timbres-22k")
                    and result["native_seams"]["all_observed_seams_clean"]
                    and result["native_truth"]["missed"] == 0 and result["native_truth"]["false_positive"] == 0)
            write_json(evidence / (name+".long-events.json"), notes)
            require(digest(wav) == case["source_sha256"], "Source changed during evaluation")
        except (ValueError, KeyError, OSError) as exc:
            result.update(measured=False, failure=str(exc))
        results.append(result)
        write_json(evidence / (name+".long-comparison.json"), result)
        print("M1_DETTATO_LONG_CASE", json.dumps(result, allow_nan=False), flush=True)
    verify_models(work / "models")
    passed = all(r["measured"] and r["diagnostic_parity_pass"]
                 and r.get("synthetic_seam_pass",True) for r in results)
    write_json(evidence / "long-evaluation.json", dict(
        schema="pianino-dettato-long-evaluation-v1", model_lock_sha256=LOCK,
        original_source_commit=SOURCE, native_sha256=digest(host), diagnostic_pass=passed,
        per_segment_router_parity_verified=compare_contexts and all(
            r.get("per_segment_router_parity_verified") for r in results),
        acoustic_corrections=False,performance=performance_summary(results),
        instrument_candidate_summary=instrument_corpus_summary(results) if compare_instruments else None,
        partition_probe_summary=partition_probe_summary(results) if compare_probe else None,
        global_probe_summary=partition_probe_summary(results,"global_probe") if compare_global else None,
        lane_breakdown_requested=profile_lane,
        partition_replay_requested=compare_replay,
        context_pre_writer_requested=compare_contexts and compare_instruments,
        context_pre_writer_observed=compare_contexts and compare_instruments and all(
            r.get("context_pre_writer",{}).get("same_source_pcm_every_context") is True for r in results),
        partition_replay_complete=compare_replay and all(r["measured"] and
            r.get("partition_replay",{}).get("complete") is True for r in results),
        real_recordings_accepted=False, release_accepted=False, results=results))
    require(passed, "Full-composition diagnostic gate did not pass")
    print("M1_DETTATO_LONG_DIAGNOSTIC_PASS (not release acceptance)")


def self_test():
    # Distinct instrument labels may be numerically wrong yet preserve
    # the annotated partition; merging or splitting changes grouping.
    truth = [note(.1,.3,60),note(.5,.7,62),note(.9,1.1,48,program=71),
             note(1.3,1.5,50,program=71)]
    baseline = [dict(n,program=30 if n["program"]==0 else 42) for n in truth]
    merged = [dict(n,program=30) for n in baseline]
    score = program_partition_metrics(truth,baseline,merged)
    assert score["complete"] and score["before"]["merged_pairs"]==0
    assert score["after"]["merged_pairs"]==4 and not score["nonregression"]
    source_quality = source_instrument_quality(
        dict(truth=truth,velocity_truth="not-annotated"),merged,truth)
    assert source_quality["native"]["program_metrics"]["velocity_mae"] is None
    assert source_quality["native"]["unique_partition"]["after"]["merged_pairs"]==4
    assert source_quality["native"]["unique_truth_coverage"]==1.
    assert source_quality["upstream"]["program_metrics"]["onset_f1"]==1.
    assert source_quality["native"]["program_metrics"]["onset_f1"]==0.
    assert not source_quality["real_recordings_accepted"]
    assert not source_quality["heldout_confirmed"]
    # Only mutually unique attacks may be attributed to a wrong GM label.
    # Equal-pitch unisons and dense repeats are explicitly ambiguous.
    gt = [note(.1,.3,60,program=40), note(.1,.4,60,program=42),
          note(.5,.7,62,program=40), note(.9,1.1,64,program=42),
          note(1.3,1.5,65,program=40), note(1.7,1.9,67,program=42),
          note(2.1,2.3,69,program=40)]
    nt = [gt[0],gt[2],dict(gt[3],program=0),dict(gt[4],program=0),
          gt[6],note(2.5,2.7,71)]
    ut = [gt[1],dict(gt[2],program=0),dict(gt[3],program=0),
          dict(gt[4],program=71),gt[5],gt[6]]
    attribution = unique_program_attribution(gt,nt,ut)
    cells = {(r["upstream"],r["native"]):r["count"] for r in attribution["joint"]}
    assert cells["ambiguous","ambiguous"]==2 and cells["wrong","correct"]==1
    assert cells["wrong","wrong"]==2 and cells["correct","absent"]==1
    assert cells["correct","correct"]==1 and sum(cells.values())==len(gt)
    assert attribution["both_wrong_same_label"]==attribution["both_wrong_different_label"]==1
    assert attribution["predictions_without_onset_candidate"]==dict(native=1,upstream=0)
    assert not attribution["shared_error_cause_verified"]
    assert attribution==unique_program_attribution(list(reversed(gt)),list(reversed(nt)),list(reversed(ut)))
    # Compare the indexed candidate predicate to a direct scan near
    # rounded float boundaries, including exact ties and absent attacks.
    import random
    rng = random.Random(193)
    for _ in range(200):
        def fixture_rows():
            return [note(on,on+.2,rng.choice((60,61,62)),program=rng.choice((0,40,42)))
                    for on in (rng.choice((0.,.05,.1,.15,.2,1.,1.05,1.1,8.))
                               for _ in range(rng.randrange(25)))]
        a,b,c = fixture_rows(),fixture_rows(),fixture_rows()
        def brute(row, predicted):
            hits = [n for n in predicted if n["pitch"]==row["pitch"]
                    and abs(n["on"]-row["on"])<=ONSET]
            if not hits:
                return "absent"
            if len(hits)!=1 or sum(n["pitch"]==hits[0]["pitch"]
                                  and abs(n["on"]-hits[0]["on"])<=ONSET for n in a)!=1:
                return "ambiguous"
            return "correct" if hits[0]["program"]==row["program"] else "wrong"
        expected = Counter((brute(row,c),brute(row,b)) for row in a)
        observed = unique_program_attribution(a,b,c)
        assert all(r["count"]==expected[r["upstream"],r["native"]] for r in observed["joint"])
    unavailable = [note(.1,.3,60,program=43)]
    quality = source_instrument_quality(dict(truth=unavailable),unavailable,unavailable)
    assert quality["unsupported_truth_programs"]==[dict(program=43,notes=1)]
    assert quality["supported_truth_note_fraction"]==0.
    urmp = source_instrument_quality(dict(truth=truth,dataset="urmp"),truth,truth)
    assert urmp["training_exposure"]=="known-dataset-overlap" and not urmp["heldout_confirmed"]
    naming = dict(instrument_naming="pre-merge-v1",rows=4,merge=True,groups=[
        dict(notes=2,chosen=0,argmax=0,expected_credit=0),
        dict(notes=2,chosen=0,argmax=71,expected_credit=0)])
    observed = instrument_naming([json.dumps(naming)],[dict(rows=4,absorb=2,named=1)])
    assert observed[0]["argmax_groups"]==2 and observed[0]["expected_credit_groups"]==1
    components = dict(instrument_components="posterior-top2-v1",rows=4,alpha=.5,groups=[
        dict(notes=2,note=[[0,.7],[71,.2]],head=[[0,.8],[71,.1]],blended=[[0,.8],[71,.1]]),
        dict(notes=2,note=[[71,.7],[0,.2]],head=[[0,.6],[71,.3]],blended=[[71,.5],[0,.4]])])
    heads = instrument_components([json.dumps(components)],observed)
    assert heads[0]["distinct_top"]==dict(note=2,head=1,blended=2)
    assert heads[0]["head_disagreements"]==1
    try:
        instrument_components([],observed)
    except ValueError:
        pass
    else:
        raise AssertionError("Missing posterior evidence accepted")
    try:
        instrument_naming([json.dumps(naming)],[dict(rows=4,absorb=2,named=2)])
    except ValueError:
        pass
    else:
        raise AssertionError("Accepted inconsistent naming partition")
    split = [dict(baseline[0],program=31),*baseline[1:]]
    assert program_partition_metrics(truth,baseline,split)["after"]["split_pairs"]==1
    assert program_partition_metrics(truth,baseline,baseline)["nonregression"]
    assert not program_partition_metrics(truth,baseline[:-1],baseline[:-1])["complete"]
    assert not drum_corpus_summary([])["complete"]
    # A timing-correct mislabeled hit must not vanish behind an apparent
    # pitch-only precision gain. The corpus gate keeps that failure.
    a = dict(pitch_and_timing=dict(onset_f1=.5,offset_f1=.5))
    v = dict(matched_baseline_hits_retained=True,timing_matches_retained=False,
             metrics=dict(pitch_and_timing=dict(onset_f1=.6,offset_f1=.6)),candidate=False)
    row = dict(case="mixed-44k",measured=True,drum_branch_study=dict(
        available=True,selected="kit",selected_events_exact=True,branches=dict(kit=dict(metrics=a)),
        confidence_sweep=dict(nested_subsets_exact=True,variants={k:v for k in ("5","10","15")})))
    assert drum_corpus_summary([row])["variants"]["5"]["regressed_cases"]==["mixed-44k"]
    assert not instrument_corpus_summary([])["candidate_for_further_validation"]
    for source,(base,candidate) in INSTRUMENT_REGRESSIONS.items():
        assert verify_instrument_regression(source,base,candidate)
        try:
            verify_instrument_regression(source,base,"0"*64)
        except ValueError:
            pass
        else:
            raise AssertionError("Changed pinned instrument output accepted")
    assert not verify_instrument_regression("0"*64,None,None)
    assert not instrument_corpus_summary([dict(case="missing",measured=False)])["complete"]
    assert not stem_performance_summary([])["exact"]
    assert not partition_probe_summary([])["complete"]
    profiles = {"lane_post_depthwise":dict(calls=4,elapsed_us=100,failed=0)}
    for i,name in enumerate(LANE_BREAKDOWN_NAMES):
        profiles[name] = dict(calls=4,elapsed_us=i+1,failed=0)
    breakdown = lane_breakdown_summary(dict(layer_profiles=profiles))
    assert breakdown["worker_elapsed_sum_us"]==15 and not breakdown["production_speedup_verified"]
    profiles[LANE_BREAKDOWN_NAMES[0]]["calls"] = 3
    try:
        lane_breakdown_summary(dict(layer_profiles=profiles))
    except ValueError:
        pass
    else:
        raise AssertionError("Accepted incomplete lane breakdown")
    # Shared prediction output is never an implicit production MIDI.
    replay = [dict(partition_replay="shared-predictions-v2",min_notes=n,notes=0,midi_hex="",
                   policy="distinct-evidence-v1" if n==30 else "fixed-minimum")
              for n in REPLAY_MIN_NOTES]
    lines = [json.dumps(r) for r in replay]
    assert partition_replay_payloads(lines)==[(n,0,b"") for n in REPLAY_MIN_NOTES]
    for bad in (replay[:-1],list(reversed(replay)),replay+[replay[0]],
                [dict(replay[0],notes=1),*replay[1:]],
                [dict(replay[0],midi_hex="ff"),*replay[1:]],
                [dict(replay[0],notes=1,midi_hex="zz"),*replay[1:]],
                [dict(replay[0],extra=True),*replay[1:]],
                [*replay[:-1],dict(replay[-1],policy="fixed-minimum")]):
        try:
            partition_replay_payloads([json.dumps(r) for r in bad])
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted malformed replay receipt")
    split_truth = [note(.1,.3,60),note(.5,.7,65,program=71)]
    collapsed = [dict(n,program=0) for n in split_truth]
    assert partition_probe_quality(collapsed,split_truth,split_truth,split_truth)["accepted"]
    assert not partition_probe_quality(collapsed,split_truth,split_truth,collapsed)["accepted"]
    assert not partition_probe_quality(collapsed,split_truth[:1],split_truth,split_truth)["identity_exact"]
    partition = {"instrument_partition":"stage-counts-v3","probe":True,"global_probe":False,"min_notes":1,
                 "rows":4,"chain":2,"global":2,"refine":2,"absorb":2,"named":2,"tracks":2}
    diag = dict(segment_receipts=[dict(repaired=4),dict(repaired=0)])
    assert instrument_partitions([json.dumps(partition)],diag,True)==[partition]
    global_partition = dict(partition,global_probe=True)
    assert instrument_partitions([json.dumps(global_partition)],diag,True,True)==[global_partition]
    for bad in (dict(partition,probe=False),dict(partition,rows=5),dict(partition,**{"global":3})):
        try:
            instrument_partitions([json.dumps(bad)],diag,True)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted mismatched instrument partition receipt")
    # A wrong two-group partition can have the right group count and
    # be unchanged relative to baseline; it is not a verified control.
    crossed = [dict(n,program=i%2) for i,n in enumerate(truth)]
    bad_partition = program_partition_metrics(truth,crossed,crossed)
    assert bad_partition["nonregression"] and bad_partition["after"]["groups"]==2
    assert bad_partition["after"]["merged_pairs"]>0 and bad_partition["after"]["split_pairs"]>0
    good_partition = program_partition_metrics(truth,baseline,baseline)
    metric = dict(worsened=0,ambiguous=0,other=0,changed_notes=0,
                  before_program_parity=dict(onset_f1=1,offset_f1=1),
                  after_program_parity=dict(onset_f1=1,offset_f1=1),
                  candidate_for_further_validation=False)
    def control(name, partition):
        return dict(case=name,measured=True,instrument_study=dict(metrics=metric,
                    annotation_program_partition=partition,upstream_program_partition=partition))
    assert instrument_corpus_summary([control("disjoint-timbres-22k",good_partition),
        control("dual-timbres-22k",good_partition)])["program_partition_controls_verified"]
    assert not instrument_corpus_summary([control("disjoint-timbres-22k",good_partition),
        control("dual-timbres-22k",bad_partition)])["program_partition_controls_verified"]

    # Integer source clock includes two distinct seams and a partial tail.
    frames, rate = 33*22050+11025, 22050
    geometry = source_geometry(frames,rate)
    assert [r["core"] for r in geometry] == [[0,352800],[352800,705600],[705600,738675]]
    assert [r["context"] for r in geometry] == [[0,441000],[264600,738675],[617400,738675]]
    diagnostic = dict(segment_receipts=[dict(r, drum_model=None, router=None, drum_hits=0) for r in geometry],
        stitch_receipt=dict(frames=frames,rate=rate,segments=3,notes=3,duplicates=0,continuations=2),
        stages=[dict(stage="chunk_complete",segment=i,total=3) for i in (1,2,3)])
    assert validate_source_geometry(diagnostic,frames,rate,3)["source_clock_verified"]
    for bad in (dict(diagnostic, segment_receipts=diagnostic["segment_receipts"][:-1]),
                dict(diagnostic, stages=diagnostic["stages"][:1]*3),
                dict(diagnostic, stitch_receipt=dict(diagnostic["stitch_receipt"],frames=frames-1))):
        try:
            validate_source_geometry(bad,frames,rate,3)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted invalid segment geometry")
    truth = [note(15.7,16.3,60), note(16.4,16.8,60), note(31.7,32.3,64)]
    seams = seam_report(truth,truth,33.5)
    assert seams["expected_crossings"] == seams["continuous_crossings"] == 2
    assert seams["all_observed_seams_clean"]
    broken = [dict(truth[0],off=16.), truth[2], note(16.05,16.3,60)]
    seams = seam_report(truth,broken,33.5)
    assert not seams["all_observed_seams_clean"] and seams["continuous_crossings"] == 1
    assert seams["missing_near_attacks"] == seams["unmatched_near_attacks"] == 1
    assert not seam_report(truth,[],33.5)["all_observed_seams_clean"]
    baseline = [note(.1,.4,60,program=71),note(.7,1.,64,program=68),
                note(.3,.4,36,drum=True)]
    reference = [dict(baseline[0],program=68),*baseline[1:]]
    candidate = [dict(baseline[0],program=68),*baseline[1:]]
    score = instrument_candidate_metrics(baseline,candidate,reference)
    assert score["changed_notes"]==score["improved"]==1 and score["candidate_for_further_validation"]
    worsened = instrument_candidate_metrics(reference,baseline,reference)
    assert worsened["worsened"]==1 and not worsened["candidate_for_further_validation"]
    try:
        instrument_candidate_metrics(baseline,[dict(candidate[0],off=.41),*candidate[1:]],reference)
    except ValueError:
        pass
    else:
        raise AssertionError("Instrument candidate changed release")
    # Empty negative control still requires all three explicit sweep receipts.
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        lines = [json.dumps(dict(drum_confidence="selected-margin-v1",margin_percent=i,
                                 notes=0,midi_hex="")) for i in (5,10,15)]
        sweep = compare_drum_confidence(work,dict(id="empty",seconds=1.),[],[],lines,"kit")
        assert sweep["nested_subsets_exact"] and all(not v["candidate"] for v in sweep["variants"].values())
        try:
            compare_drum_confidence(work,dict(id="empty",seconds=1.),[],[],lines[:2],"kit")
        except ValueError:
            pass
        else:
            raise AssertionError("Incomplete confidence study accepted")
    # Full composition classifier can disagree with the per-context
    # classifier without any lost attack. Keep the two gates distinct.
    full = [note(.2,.6,60,program=68),note(16.4,16.8,64,program=68)]
    native = [dict(full[0],program=71),full[1]]
    ctx = [dict(x,owned_attacks=[]) for x in geometry]
    ctx[0]["owned_attacks"]=[native[0]]
    ctx[1]["owned_attacks"]=[native[1]]
    scope = program_scope_report(native,full,ctx,frames,rate)
    assert scope["states"] == {"matches_context_only":1,"matches_both":1}
    assert scope["full_program_parity"]["onset_f1"] == .5
    assert scope["context_program_parity"]["onset_f1"] == 1.
    assert not scope["automatic_program_relabeling"]
    assert program_scope_report(native,full,None,frames,rate)["states"] == {
        "full_program_differs":1,"full_program_equal":1}
    ctx[0]["owned_attacks"]=[native[1]]
    try:
        program_scope_report(native,full,ctx,frames,rate)
    except ValueError:
        pass
    else:
        raise AssertionError("Accepted context attack outside owned core")
    # Hand-built native subset, including two adjacent same-pitch notes
    # at one tick and explicit trailing silence; no mido dependency.
    def chunk(data):
        return b"MTrk" + struct.pack(">I", len(data)) + data
    conductor = b"\0\xff\x51\x03\x07\xa1\x20\xcb\0\xff\x2f\0"
    melodic = (b"\0\xff\x03\x01P\0\xff\x21\x01\0\0\xc0\0"
               b"\0\x90\x3c\x40\x10\x80\x3c\0\0\x90\x3c\x50"
               b"\x10\x80\x3c\0\xca\x60\xff\x2f\0")
    smf = b"MThd\0\0\0\x06" + struct.pack(">HHH",1,2,4800) + chunk(conductor) + chunk(melodic)
    checked = inspect_native_smf(smf, 1.)
    assert checked["end_tick"] == 9600
    assert checked["notes"] == [note(0.,16/9600,60,velocity=64),
                                note(16/9600,32/9600,60,velocity=80)]
    for bad in (smf[:-1], smf+b"\0", smf.replace(b"\x07\xa1\x20",b"\x07\xa1\x21"),
                smf.replace(b"\xca\x60\xff\x2f",b"\xca\x61\xff\x2f"),
                smf.replace(b"\x80\x3c\0\0\x90",b"\x90\x3c\x40\0\x90"),
                smf.replace(b"\0\xc0\0",b"\0\xc9\0")):
        try:
            inspect_native_smf(bad, 1.)
        except ValueError:
            pass
        else:
            raise AssertionError("Invalid native SMF was accepted")
    a = [note(.1,.3,60), note(.2,.4,60), note(.4,.6,67)]
    b = [note(.11,.31,60), note(.21,.42,60), note(.4,.6,67,program=3), note(.9,1.,60)]
    assert compare(a,b)["matched"] == 3
    assert compare(a,b,True)["matched"] == 2
    assert compare(a,b)["false_positive"] == 1
    assert compare([],[])["onset_f1"] == 1
    assert compare([],b)["onset_f1"] == 0
    assert compare(a,[])["onset_f1"] == 0
    assert compare([note(.1,.2,60)],[note(.2,.3,60)])["matched"] == 0
    assert compare([note(.1,.2,60)],[note(.1,.8,60)])["offset_f1"] == 0
    truth = [note(.1,.2,60), note(.25,.45,60), note(.5,.6,36,drum=True), note(.7,.8,38,drum=True)]
    upstream = [note(.11,.22,60), note(.5,.61,36,drum=True)]
    native = [note(.1,.8,60), note(.26,.45,60,program=2), note(.51,.61,36,drum=True),
              note(.95,1.0,39,drum=True)]
    report = truth_attribution(truth, upstream, native)
    assert report["summary"]["pitched"]["onset"] == {
        "both": 1, "upstream_only": 0, "native_only": 1, "neither": 0}
    assert report["summary"]["pitched"]["offset"] == {
        "both": 0, "upstream_only": 1, "native_only": 1, "neither": 0}
    assert report["summary"]["pitched"]["program"]["neither"] == 1
    assert report["summary"]["drums"]["onset"]["neither"] == 1
    assert report["summary"]["drums"]["unmatched_native"] == 1
    assert report["extras"]["native"][0]["index"] == 3
    assert match_notes([note(.1,.2,60), note(.1,.2,60)], [note(.1,.2,60)]) == [(0, 0)]
    assert len(truth_attribution([], [], [])["truth"]) == 0
    # A linked evidence row and a linked grouper row deliberately change
    # release time; confidence is not treated as acoustic loudness.
    lines = []
    for phase, src, off, slot, vel in (
        ("transcriber", None, .5, 1, None),
        ("evidence", 0, .3, None, None),
        ("grouper_input", 0, .3, 1, 100),
    ):
        lines.append(json.dumps(dict(note_trace=phase, count=1, clock="source-seconds")))
        lines.append(json.dumps(dict(note_trace_row=phase, index=0, source=src, on=.1, off=off,
                                     pitch=60, confidence=.75, slot=slot, velocity_proxy=vel)))
    receipt = dict(transcribed=1, repaired=1, inserted=0)
    batches = parse_note_trace(lines, receipt)
    assert trace_identity(lines, receipt) == trace_identity(lines[:], receipt)
    changed = [line.replace('"confidence": 0.75', '"confidence": 0.76') for line in lines]
    assert trace_identity(lines, receipt) != trace_identity(changed, receipt)
    report = stage_quality([note(.1,.3,60,velocity=70)], batches,
                           [note(.1,.3,60,velocity=100)], 1.)
    assert report["stages"]["transcriber"]["metrics"]["offset_f1"] == 0
    assert report["stages"]["evidence"]["metrics"]["offset_f1"] == 1
    assert report["stages"]["evidence"]["metrics"]["velocity_mae"] is None
    assert report["stages"]["grouper_input"]["metrics"]["velocity_mae"] == 30
    assert report["stages"]["final_midi"]["metrics"]["velocity_kind"] == "confidence_proxy"
    release = release_attribution([note(.1,.3,60)], report, [note(.1,.3,60,velocity=100)])
    assert release["summary"] == {"within_tolerance": 1}
    assert release["linked_transitions"]["evidence"] == {"resolved_into_tolerance": 1}
    for end, category in ((.2, "early_not_shortenable"), (.38, "late_within_shortening_bound"),
                          (.8, "late_exceeds_shortening_bound")):
        truth = [note(.1,.3,60)]
        final = [note(.1,end,60)]
        release = release_attribution(truth, stage_quality(truth,batches,final,1.), final)
        assert release["summary"] == {category: 1}
    truth = [note(.1,.3,60)]
    assert release_attribution(truth, stage_quality(truth,batches,[],1.), [])["summary"] == {"missing_onset": 1}
    def variant(layer, wall, rss):
        return dict(exact=True, layers=dict(calls=57, failed=0, elapsed_us=layer),
                    process=dict(wall_seconds=wall, peak_rss_kib=rss))
    kernels = dict(wide=variant(100, 100, 100), split=variant(95, 98, 100), pair=variant(80, 90, 100))
    assert projection_decision(kernels, "wide")["candidate"] == "pair"
    kernels["pair"]["process"]["peak_rss_kib"] = 105
    assert projection_decision(kernels, "wide")["candidate"] == "wide"
    assert not projection_decision(kernels, "wide")["promoted"]
    for bad in (lines[:-1], lines + [lines[-1]], lines[:3] + [
            lines[3].replace('"source": 0', '"source": 2')] + lines[4:]):
        try:
            parse_note_trace(bad, receipt)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted broken stage trace")
    empty = parse_note_trace([json.dumps(dict(note_trace=p, count=0, clock="source-seconds"))
                              for p in TRACE_PHASES], dict(transcribed=0, repaired=0, inserted=0))
    assert stage_quality([], empty, [], 1.)["stages"]["final_midi"]["metrics"]["offset_f1"] == 1
    d = dict(segment_receipts=[dict(router=None, drum_model=None, drum_hits=0)])
    assert router_comparison(dict(drums="skipped"), d, 16000)["passed"]
    branches = [json.dumps(dict(drum_branch=name,selected=name=="kit",notes=0,midi_hex=""))
                for name in ("kit","orchestral")]
    assert parse_drum_branch_receipts(branches,"kit") == {"kit":(0,b""),"orchestral":(0,b"")}
    assert parse_drum_branch_receipts([],None) == {}
    for bad in (branches[:1],branches[::-1],branches+[branches[0]],
                [branches[0].replace('"notes": 0','"notes": 1'),branches[1]]):
        try:
            parse_drum_branch_receipts(bad,"kit")
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted malformed drum branch study")
    metric = percussion_metrics([note(.1,.2,36,drum=True),note(.3,.4,38,drum=True)],
                                [note(.11,.21,36,drum=True),note(.31,.41,45,drum=True)])
    assert metric["timing_only"]["matched"] == 2
    assert metric["pitch_and_timing"]["matched"] == 1
    assert metric["ordered_timing_only_label_pairs"] == [
        dict(truth_pitch=36,predicted_pitch=36,count=1),
        dict(truth_pitch=38,predicted_pitch=45,count=1)]
    stats = performance_summary([dict(case="a",measured=True,source_seconds=2,
        native=dict(wall_seconds=4,peak_rss_kib=100),
        reference=dict(wall_seconds=6,peak_rss_kib=200)),dict(case="b",measured=False)])
    assert not stats["complete"] and stats["native"]["source_weighted_rtf"] == 2.
    assert stats["reference"]["max_peak_rss_kib"] == 200
    d = dict(segment_receipts=[dict(router=.4, drum_model="kit", drum_hits=2)])
    assert router_comparison(dict(drums=dict(router=.42, model="drum-kit", hits=2)), d, 44100)["passed"]
    assert not router_comparison(dict(drums=dict(router=.55, model="orchestral", hits=2)), d, 44100)["passed"]
    baseline = [note(.1,.5,60,velocity=115), note(.2,.3,36,drum=True,velocity=90)]
    alternate = [note(.1,.4,60,velocity=76), baseline[1]]
    receipt = dict(acoustic_receipt="relative-envelope-v1", examined=2, eligible_attacks=1,
                   velocity_changed=1, offset_changed=1, elapsed_ms=1, absolute_velocity=False)
    assert validate_acoustic_result(baseline, alternate, receipt)["offset_changed"] == 1
    per_note = changed_release_quality(
        [note(.1,.3,60), note(.6,.9,67)],
        [note(.1,.5,60), note(.6,.9,67)],
        [note(.1,.35,60), note(.6,.85,67)])
    assert per_note["summary"] == {"improved": 1, "worsened": 1}
    assert not per_note["all_changed_notes_nonregression"]
    assert changed_release_quality([], [note(.1,.5,60)], [note(.1,.4,60)])["summary"] == {"unmatched": 1}
    ambiguous = changed_release_quality(
        [note(.1,.3,60), note(.12,.5,60)],
        [note(.11,.5,60)], [note(.11,.35,60)])
    assert ambiguous["summary"] == {"ambiguous": 1}
    assert not ambiguous["all_changed_notes_nonregression"]
    ambiguous = changed_release_quality(
        [note(.1,.3,60)], [note(.1,.5,60), note(.12,.6,60,program=1)],
        [note(.1,.35,60), note(.12,.6,60,program=1)])
    assert ambiguous["summary"] == {"ambiguous": 1}
    assert not ambiguous["has_improvement"]
    config = dict(dense_kernel="split", worker_cap=4, gru_batch=1, conv_panel=True,
                  attention_panel=True, lane_fused=True, lane_plan=False, lane_panel=64,
                  note_panel=True, tap_fused=True, stem_stream=True, grid_release=True,
                  profile_stream=True, cluster_parallel=True, repair_parallel=True)
    assert tap_workload(dict(stem_stream=True,layer_profiles={
        "tap_accumulate":dict(calls=3,elapsed_us=10,failed=0),
        "tap_stem":dict(calls=3,elapsed_us=5,failed=0)}))==dict(calls=3,elapsed_us=15,failed=0)
    assert tap_workload(dict(stem_stream=False,layer_profiles={
        "tap_accumulate":dict(calls=3,elapsed_us=15,failed=0)}))==dict(calls=3,elapsed_us=15,failed=0)
    forced = dict(config,kernel_mode="forced")
    assert exact_config_matches(config, forced, {})
    assert exact_config_matches(config, dict(forced,worker_cap=1),
                                {"PIANINO_DETTATO_CPU_LIMIT":"1"})
    assert not exact_config_matches(config, dict(forced,lane_fused=False), {})
    assert exact_config_matches(config,dict(forced,lane_plan=True),{"PIANINO_DETTATO_LANE_PLAN":"1"})
    assert exact_config_matches(config,dict(forced,lane_panel=128),{"PIANINO_DETTATO_LANE_PANEL":"128"})
    assert not exact_config_matches(config,dict(forced,lane_panel=128),{})
    assert exact_config_matches(config,dict(forced,grid_release=False),
                                {"PIANINO_DETTATO_GRID_RELEASE":"0"})
    assert not exact_config_matches(config,dict(forced,grid_release=False),{})
    assert exact_config_matches(config,dict(forced,profile_stream=False),
                                {"PIANINO_DETTATO_PROFILE_STREAM":"0"})
    assert not exact_config_matches(config,dict(forced,profile_stream=False),{})
    assert exact_config_matches(config,dict(forced,cluster_parallel=False),
                                {"PIANINO_DETTATO_CLUSTER_PARALLEL":"0"})
    assert not exact_config_matches(config,dict(forced,cluster_parallel=False),{})
    assert exact_config_matches(config,dict(forced,repair_parallel=False),
                                {"PIANINO_DETTATO_REPAIR_PARALLEL":"0"})
    assert not exact_config_matches(config,dict(forced,repair_parallel=False),{})
    repair = repair_workload(dict(layer_profiles={
        "repair_attention_w1":dict(calls=9,elapsed_us=20,failed=0),
        "repair_feedforward_w1":dict(calls=3,elapsed_us=10,failed=0),
        "repair_feedforward_w4":dict(calls=6,elapsed_us=30,failed=0)}))
    assert repair["feedforward"]==dict(calls=9,elapsed_us=40,worker_counts=[1,4])
    assert not exact_config_matches(config, dict(forced,tap_fused=False), {})
    assert exact_config_matches(config, dict(forced,tap_fused=False),
                                {"PIANINO_DETTATO_TAP_FUSED":"0"})
    assert not exact_config_matches(config, dict(forced,gru_batch=True), {})
    assert not exact_config_matches(config, dict(forced,worker_cap=2),
                                    {"PIANINO_DETTATO_CPU_LIMIT":"1"})
    def release_variant(good, improves):
        return dict(release_nonregression=good, release_candidate=improves,
                    release_note_quality=dict(all_changed_notes_nonregression=good))
    def study_row(name, good, improves):
        return dict(case=name, measured=True, acoustic_study=dict(variants={
            "release_v2": release_variant(True, False),
            "release_v3": release_variant(good, improves),
            "release_v4": dict(release_variant(good, False), incremental_v3=release_variant(good, False))}))
    summary = release_study_summary([study_row("a", True, True), study_row("b", False, False)])
    assert not summary["variants"]["release_v3"]["candidate_for_further_validation"]
    summary = release_study_summary([study_row("a", True, True), study_row("b", True, False)])
    assert summary["variants"]["release_v3"]["candidate_for_further_validation"]
    assert not summary["variants"]["release_v3"]["accepted"]
    assert not summary["variants"]["release_v4"]["candidate_for_further_validation"]
    row = study_row("a", True, True)
    row["acoustic_study"]["variants"]["release_v4"] = dict(
        release_variant(True, True), incremental_v3=release_variant(False, False))
    assert not release_study_summary([row])["variants"]["release_v4"]["candidate_for_further_validation"]
    missing = dict(case="missing", measured=True, acoustic_study_requested=True)
    incomplete = release_study_summary([study_row("a", True, True), missing])
    assert not incomplete["coverage_complete"]
    assert not incomplete["variants"]["release_v3"]["candidate_for_further_validation"]
    assert not release_study_summary([missing])["variants"]["release_v3"]["candidate_for_further_validation"]
    assert not release_study_summary([study_row("a", True, True), dict(measured=False)])[
        "variants"]["release_v3"]["candidate_for_further_validation"]
    for bad in ([note(.11,.4,60,velocity=76), baseline[1]],
                [alternate[0], note(.2,.3,36,drum=True,velocity=91)],
                [note(.1,.2,60,velocity=76), baseline[1]]):
        try:
            validate_acoustic_result(baseline, bad, receipt)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted acoustic identity or bounds violation")
    assert dynamics_order([note(.1,.2,60,velocity=30),note(.3,.4,60,velocity=90)],
                          [note(.1,.2,60,velocity=20),note(.3,.4,60,velocity=100)])["concordance"] == 1.
    assert dynamics_order([note(.1,.2,60,velocity=30),note(.3,.4,60,velocity=90)],
                          [note(.1,.2,60,velocity=80),note(.3,.4,60,velocity=80)])["concordance"] == .5
    lines = [json.dumps(dict(receipt, acoustic_study=name, midi_hex="4d546864")) for name in STUDY_VARIANTS]
    assert study_receipts(lines)["v1"][1] == b"MThd"
    counts = dict.fromkeys(ACOUSTIC_DECISION_KEYS, 0)
    counts.update(drum=1, attack_conflict=1, v1=1, v3=1)
    offsets = {"v1": 1, "velocity_only": 0, "release_v2": 1, "combined_v2": 1,
               "release_v3": 2, "combined_v3": 2, "release_v4": 2, "combined_v4": 2}
    decision_receipts = {
        k: (dict(examined=4, eligible_attacks=2, offset_changed=v), b"")
        for k, v in offsets.items()
    }
    decision_line = json.dumps(dict(acoustic_decisions="release-v4", counts=counts))
    assert release_decisions([decision_line], decision_receipts) == counts
    for bad in ([], [decision_line, decision_line],
                [decision_line.replace('"v1": 1', '"v1": 2')]):
        try:
            release_decisions(bad, decision_receipts)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted invalid release-decision receipt")
    for bad in (lines[:-1], lines+[lines[0]], [lines[0].replace("4d546864","zz")]+lines[1:]):
        try:
            study_receipts(bad)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted incomplete or invalid acoustic transport")
    # Previously, a constant offset F1 plus better velocity could
    # conceal deterioration from 3 ms to 30 ms of offset MAE.
    before = dict(onset_f1=1., onset_mae_ms=2., offset_f1=1., offset_mae_ms=3.,
                  velocity_mae=30., relative_dynamics=dict(concordance=.5))
    bad_release = dict(before, offset_mae_ms=30., velocity_mae=10.,
                       relative_dynamics=dict(concordance=.9))
    q = acoustic_quality(before, bad_release)
    assert not q["quality_nonregression"] and not q["quality_improves"]
    assert not q["release_nonregression"] and q["dynamics_improves"]
    bad_order = dict(before, velocity_mae=10., relative_dynamics=dict(concordance=.2))
    assert not acoustic_quality(before, bad_order)["quality_nonregression"]
    good = dict(before, offset_mae_ms=2., velocity_mae=10., relative_dynamics=dict(concordance=.9))
    assert acoustic_quality(before, good)["quality_improves"]
    empty = dict(onset_f1=1., onset_mae_ms=None, offset_f1=1., offset_mae_ms=None,
                 velocity_mae=None, relative_dynamics=dict(concordance=None))
    assert acoustic_quality(empty, empty)["quality_nonregression"]
    assert not acoustic_quality(empty, empty)["quality_improves"]
    assert gru_profile(dict(layer_profiles={
        "layer_7_gru": dict(calls=3, elapsed_us=120, failed=0),
        "layer_15_gru": dict(calls=3, elapsed_us=140, failed=0),
        "layer_4_block": dict(calls=3, elapsed_us=999, failed=0),
    })) == dict(calls=6, elapsed_us=260)
    assert attention_profile(dict(layer_profiles={
        "layer_5_attention": dict(calls=3, elapsed_us=11, failed=0),
        "layer_6_attention": dict(calls=3, elapsed_us=13, failed=0),
        "layer_7_gru": dict(calls=3, elapsed_us=99, failed=0),
    })) == dict(calls=6, elapsed_us=24)
    assert len(RELEASE_V3_REGRESSIONS) == 6
    assert sum(a != b for a, b in RELEASE_V3_REGRESSIONS.values()) == 3
    for source, (base, v3) in RELEASE_V3_REGRESSIONS.items():
        assert all(re.fullmatch(r"[0-9a-f]{64}", value) for value in (source, base, v3))
        assert verify_release_v3_regression(source, base, v3)
        try:
            verify_release_v3_regression(source, base, "0"*64)
        except ValueError:
            pass
        else:
            raise AssertionError("Changed known release-v3 MIDI was accepted")
    assert not verify_release_v3_regression("0"*64, None, None)
    assert len(RELEASE_V4_REGRESSIONS) == 4
    for source, (base, v4, combined) in RELEASE_V4_REGRESSIONS.items():
        assert all(re.fullmatch(r"[0-9a-f]{64}", value) for value in (source,base,v4,combined))
        assert verify_release_v4_regression(source,base,v4,combined)
        for bad in ((base,"0"*64,combined),(base,v4,"0"*64)):
            try:
                verify_release_v4_regression(source,*bad)
            except ValueError:
                pass
            else:
                raise AssertionError("Changed known V4 MIDI was accepted")
    assert not verify_release_v4_regression("0"*64,None,None,None)
    assert len(list(pinned_files())) == 8
    assert sum(row[3] for row in pinned_files()) == 112763490
    # Cross-check every pinned value against the Rust source, before a network request.
    rust = (Path(__file__).resolve().parents[2] / "crates/recognition/src/dettato/assets.rs").read_text()
    for name, revision, _, size, checksum in pinned_files():
        assert f'"{name}"' in rust and f'"{revision}"' in rust
        assert str(size) in rust and f'"{checksum}"' in rust
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        case = sampled_case(folder)
        assert case["kind"] == "sampled-render" and case["rate"] == 44100
        assert len(case["truth"]) == 30 and digest(folder / case["file"]) == case["source_sha256"]
        assert digest(folder / case["truth_midi_file"]) == case["truth_midi_sha256"]
    print("M1_DETTATO_EVALUATOR_SELF_TEST_PASS")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("self-test", "prepare", "graph", "evaluate", "evaluate-long", "evaluate-instrument-scope", "reference-child", "reference-context-child"))
    p.add_argument("--work", type=Path)
    p.add_argument("--host", type=Path)
    p.add_argument("--source", type=Path)
    p.add_argument("--suite", choices=("smoke", "full", "sampled", "acoustic", "study", "release", "attention", "lane", "note", "long", "candidate", "drums", "instruments", "taps", "stem", "lane-plan", "grid-release", "partition-probe", "profile-stream", "global-probe", "cluster", "repair-parallel", "instrument-scope"), default="smoke")
    p.add_argument("--case")
    p.add_argument("--case-timeout", type=int, default=1800)
    p.add_argument("--compare-contexts", action="store_true")
    p.add_argument("--observe-context-grouper", action="store_true")
    p.add_argument("--compare-instruments", action="store_true")
    p.add_argument("--compare-partition-probe", action="store_true")
    p.add_argument("--compare-global-probe", action="store_true")
    p.add_argument("--compare-partition-replay", action="store_true")
    p.add_argument("--profile-lane-breakdown", action="store_true")
    p.add_argument("--compare-workers", action="store_true")
    p.add_argument("--compare-kernel", action="store_true")
    p.add_argument("--compare-acoustic", action="store_true")
    p.add_argument("--compare-gru", action="store_true")
    p.add_argument("--compare-conv", action="store_true")
    p.add_argument("--compare-projection", action="store_true")
    p.add_argument("--compare-attention", action="store_true")
    p.add_argument("--compare-lane", action="store_true")
    p.add_argument("--compare-note", action="store_true")
    p.add_argument("--compare-taps", action="store_true")
    p.add_argument("--compare-stem", action="store_true")
    p.add_argument("--compare-lane-routes", action="store_true")
    p.add_argument("--compare-grid", action="store_true")
    p.add_argument("--compare-profiles", action="store_true")
    p.add_argument("--compare-cluster", action="store_true")
    p.add_argument("--compare-repair", action="store_true")
    args = p.parse_args()
    require(not args.observe_context_grouper or args.action=="reference-context-child",
            "The upstream Grouper observer is only available in the isolated context child")
    require(not args.compare_global_probe or args.compare_partition_probe,
            "Global probe requires --compare-partition-probe")
    require(not args.compare_partition_probe or args.action=="evaluate-long" and args.compare_instruments,
            "Partition probe is available only in full-composition instrument study")
    require(not args.compare_partition_replay or args.action=="evaluate-long" and args.compare_instruments
            and not args.compare_partition_probe, "Replay requires isolated full-composition instrument study")
    require(not args.profile_lane_breakdown or args.action=="evaluate-long",
            "Lane breakdown is an explicit full-composition diagnostic")
    if args.action == "self-test":
        self_test()
        return
    require(args.work is not None, "Specify an isolated work directory")
    work = args.work.resolve()
    if args.action == "prepare":
        prepare(work, args.suite)
    elif args.action == "graph":
        graph(work, args.host.resolve(strict=True))
    elif args.action == "evaluate":
        evaluate(work, args.host.resolve(strict=True), args.source.resolve(strict=True),
                 args.compare_workers, args.compare_kernel, args.compare_acoustic, args.compare_gru,
                 args.compare_conv, args.compare_projection, args.compare_attention, args.compare_lane, args.compare_note,
                 args.compare_taps,args.compare_stem,args.compare_lane_routes,args.compare_grid,
                 args.compare_profiles,args.compare_cluster,args.compare_repair)
    elif args.action == "evaluate-instrument-scope":
        require(args.host is not None and args.source is not None, "Specify native host and pinned upstream source")
        require(not any(value for name, value in vars(args).items()
                        if name.startswith("compare_") or name.startswith("profile_")),
                "Instrument scope requires the isolated baseline/candidate route")
        from dettato_instrument_scope import evaluate_scope
        evaluate_scope(work, args.host.resolve(strict=True), args.source.resolve(strict=True),
                       args.case_timeout)
    elif args.action == "evaluate-long":
        require(args.host is not None and args.source is not None, "Specify native host and pinned upstream source")
        require(not any((args.compare_workers,args.compare_kernel,args.compare_acoustic,args.compare_gru,
                         args.compare_conv,args.compare_projection,args.compare_attention,args.compare_lane,args.compare_note,
                         args.compare_taps,args.compare_stem,args.compare_lane_routes,args.compare_grid,
                         args.compare_profiles,args.compare_cluster,args.compare_repair)),
                "Single-context comparisons are not available in full-composition mode")
        evaluate_long(work, args.host.resolve(strict=True), args.source.resolve(strict=True),
                      args.case_timeout,args.compare_contexts,args.compare_instruments,
                      args.compare_partition_probe,args.compare_global_probe,args.compare_partition_replay,
                      args.profile_lane_breakdown)
    else:
        reference_child(work, args.case, args.source.resolve(strict=True),
                        args.action=="reference-context-child",args.observe_context_grouper)


if __name__ == "__main__":
    main()
