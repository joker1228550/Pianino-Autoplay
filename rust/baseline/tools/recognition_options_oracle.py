"""Small synthetic option/ending oracle from the exact preserved legacy worker.

No model, song or source worker is copied into the product or this fixture.
Run explicitly with the preserved source ZIP; normal Rust tests read the result.
"""
import argparse
import hashlib
import importlib.util
from pathlib import Path
import struct
import tempfile
import zipfile

import numpy as np

ARCHIVE = "b1fd0839d72642d3e9b6fa765818d775c87f3c7494ce54c3a8a2cc80f6d8dda1"
MEMBERS = {
    "basic_pitch_core.py": "73fcee070beecba2089228128ddfc1cf704dbc906f571c7a053249768a7b81ff",
    "worker.py": "be42742ddc746f2ee9f5d72bcbc3a508ea54c9ce2b1a0adcf75eeaec9dcccf71",
    "dettato_worker.py": "cfa1c74aeff03a908c2c281fc5054041a5994d07221a199e98ece319ccb26473",
    "midi_writer.py": "c012060ddaf20ba74f40226b2564be3ee4865d60c25b21f8425777098b5cfdfd",
    "tests/test_worker.py": "b6534fca149698f4ca29c377472c3c8ea4a9e77dc7d474335a2071060ecdc345",
}


def bits(value, kind="d"):
    return struct.pack(">" + kind, value).hex()


def module(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def generate(archive):
    if hashlib.sha256(archive.read_bytes()).hexdigest() != ARCHIVE:
        raise ValueError("Legacy source archive identity differs")
    output = ["PN-RECOGNITION-OPTIONS-ORACLE-1", "archive=" + ARCHIVE,
              "numpy=" + np.__version__]
    with tempfile.TemporaryDirectory(prefix="pn-options-oracle-") as directory:
        directory = Path(directory)
        with zipfile.ZipFile(archive) as source:
            for name, digest in MEMBERS.items():
                data = source.read("Source/SongRecognitionWorker/" + name)
                if hashlib.sha256(data).hexdigest() != digest:
                    raise ValueError("Legacy worker identity differs: " + name)
                path = directory / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
                output.append("source=" + name + ":" + digest)
        core = module(directory / "basic_pitch_core.py", "legacy_basic_pitch")
        writer = module(directory / "midi_writer.py", "legacy_midi_writer")
        spans = [(3, 30, 0, .75, .5), (3, 30, 39, .625, .5),
                 (3, 30, 87, .5, .5), (40, 47, 12, .8, .75),
                 (55, 63, 18, .8, .75), (80, 104, 39, .625, 0),
                 (125, 158, 51, .3, 0), (175, 200, 43, .875, .49)]
        # Values on both sides of thresholds, strict min length, MIDI edges,
        # inference-only and remaining-energy notes, plus a source-clock seam.
        cases = [
            ("defaults", {}), ("onset-high", {"onset": .75, "melodia": False, "infer": False}),
            ("onset-low", {"onset": .49, "melodia": False, "infer": False}),
            ("frame-high", {"frame": .7}), ("frame-low", {"frame": .05}),
            ("minimum-short", {"minimum": 20.0}), ("minimum-long", {"minimum": 400.5}),
            ("minimum-half-even", {"minimum": 7.5 * 1000.0 * 256.0 / 22050.0}),
            ("midi-single", {"low": 60, "high": 60}),
            ("midi-upper-edge", {"low": 108, "high": 108}),
            ("no-inferred-attacks", {"infer": False}),
            ("no-melodia", {"melodia": False}), ("quiet-ending-on", {"tail_pcm": True}),
            ("quiet-ending-off", {"tail_pcm": True, "tail": False}),
        ]
        for name, changes in cases:
            opts = dict(onset=.5, frame=.3, minimum=80.0, low=21, high=108,
                        infer=True, melodia=True, tail=True, tail_pcm=False)
            opts.update(changes)
            frames = np.zeros((260, 88), np.float32)
            onsets = frames.copy()
            for a, b, key, energy, peak in spans:
                frames[a:b, key] = energy
                onsets[a, key] = peak
            samples = (260 // 142) * 36164 + (260 % 142) * 256
            pcm = np.zeros(samples, dtype="<f4")
            ranges = [(0, 1764, .25)] if opts["tail_pcm"] else [(0, samples, .125)]
            for first, end, value in ranges:
                pcm[first:end] = value
            pcm_path = directory / "source.pcm"
            pcm.tofile(pcm_path)
            events = core.decode_notes(frames, onsets, onset_threshold=opts["onset"],
                frame_threshold=opts["frame"], minimum_note_length_ms=opts["minimum"],
                infer_onsets=opts["infer"], melodia=opts["melodia"],
                minimum_midi=opts["low"], maximum_midi=opts["high"])
            notes = core.timed_notes(events, core.frame_times(260), samples / 22050.0)
            notes, _ = core.suppress_quiet_tail_onsets(notes, pcm_path, enabled=opts["tail"])
            wire = "PNRO1:basic-pitch:{}:{}:{}:{}:{}:{}:{}:{}:2".format(
                bits(opts["onset"]), bits(opts["frame"]), bits(opts["minimum"]),
                opts["low"], opts["high"], int(opts["infer"]), int(opts["melodia"]), int(opts["tail"]))
            output += ["case=" + name, "frames=260", "samples=" + str(samples), "options=" + wire]
            output += [f"span={a},{b},{p},{bits(v, 'f')},{bits(o, 'f')}" for a,b,p,v,o in spans]
            output += [f"pcm={a},{b},{bits(v, 'f')}" for a,b,v in ranges]
            output += ["note={},{},{},{}".format(bits(n["startSeconds"]), bits(n["endSeconds"]),
                         n["pitch"], n["velocity"]) for n in notes]
            output += ["midi=" + writer.midi_bytes(notes, samples / 22050.0).hex(), "end"]
        # Same filter is called by Dettato at 44.1 kHz after stitching. Keep
        # a quiet middle, silence, a true quiet new attack and a held note.
        for enabled in (True, False):
            for scale in (1., .000001):
                samples = 176400
                ranges = [(0, 3528, .25 * scale), (28224, 31752, .25 * scale),
                          (50236, 53764, .0001 * scale)]
                pcm = np.zeros(samples, dtype="<f4")
                for a,b,v in ranges:
                    pcm[a:b] = v
                pcm_path = directory / "tail.pcm"
                pcm.tofile(pcm_path)
                notes = [dict(startSeconds=at / 44100., endSeconds=3., pitch=60+i, velocity=60)
                         for i, at in enumerate((200, 24000, 38000, 52000, 120000))]
                kept, _ = core.suppress_quiet_tail_onsets(notes, pcm_path, enabled=enabled, sample_rate=44100)
                output += [f"tail={int(enabled)}-{scale}", "samples=" + str(samples),
                           "enabled=" + str(int(enabled))]
                output += [f"pcm={a},{b},{bits(v, 'f')}" for a,b,v in ranges]
                output += ["onset=" + bits(n["startSeconds"]) for n in notes]
                output += ["keep=" + "".join("1" if note in kept else "0" for note in notes), "end"]
    return ("\n".join(output) + "\n").encode("ascii")


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument("--legacy-zip", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    data = generate(args.legacy_zip)
    if args.check:
        if args.output.read_bytes() != data:
            raise ValueError("Pinned legacy oracle changed")
    else:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_bytes(data)
    print("legacy-options-oracle=verified;sha256=" + hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    main()
