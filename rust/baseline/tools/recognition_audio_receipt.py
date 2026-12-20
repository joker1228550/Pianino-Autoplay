"""Independent, offline readback of native compressed-source queue preparation."""
import hashlib
import json
import math
from pathlib import Path
import struct

from profile_plan import require
from recognition_options_receipt import DETTATO_DEFAULT
from recognition_selection_receipt import MODEL, fields

CASES = {
    "mp3": ("source.mp3", "windows-mf-native-float-v1", 44100, 2,
            "60f905b2ce34f381e0262a6caec599e068b7e65f57b52180608b9c7a167bd639"),
    "flac": ("source.flac", "windows-mf-native-float-v1", 44100, 1,
             "649dfe6705541e1846163f1bfaf8af6a936935a9905d48e4e043ac0cf4531061"),
    "ogg-vorbis": ("source.ogg", "lewton-native-float-v1", 22050, 2,
                   "495f8bdc26386cf9fac58266274735f96699db04bc5202c3cca4bafeced84a33"),
}


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def wav(raw, rate, channels):
    require(len(raw) >= 44 and raw[:4] == b"RIFF" and raw[8:12] == b"WAVE"
            and struct.unpack_from("<I", raw, 4)[0] + 8 == len(raw)
            and raw[12:20] == b"fmt \x10\0\0\0" and raw[36:40] == b"data"
            and struct.unpack_from("<I", raw, 40)[0] == len(raw) - 44,
            "Noncanonical prepared float WAV")
    require(struct.unpack_from("<HHIIHH", raw, 20) ==
            (3, channels, rate, rate * channels * 4, channels * 4, 32),
            "Prepared source rate/channels/precision changed")
    require((len(raw) - 44) % (channels * 4) == 0, "Partial PCM frame")
    require(all(math.isfinite(v[0]) for v in struct.iter_unpack("<f", raw[44:])),
            "Nonfinite native PCM")
    return (len(raw) - 44) // (channels * 4)


def read_case(folder, codec):
    name, decoder, rate, channels, original_sha = CASES[codec]
    source = (folder / name).read_bytes()
    full = (folder / "whole.wav").read_bytes()
    selected = (folder / "input.wav").read_bytes()
    require(digest(source) == original_sha, "Retained encoded fixture differs")
    total = wav(full, rate, channels)
    count = wav(selected, rate, channels)
    first, end = ((us * rate + 999999) // 1000000 for us in (10001, 30001))
    require(0 < first < end <= total and count == end - first,
            "Selected native frame indices differ")
    stride = channels * 4
    require(selected[44:] == full[44 + first * stride:44 + end * stride],
            "Selected PCM is not the exact decoded source interval")
    if codec == "flac":
        require(total == 1764, "FLAC fixture native tail differs")
    if codec == "ogg-vorbis":
        require(total == 24255 and any(full[i:i+4] != full[i+4:i+8]
                                     for i in range(44, len(full), 8)),
                "Vorbis native tail or stereo separation differs")
    source_fields = (f"selection=decoded-frames\nsource.codec={codec}\nsource.decoder={decoder}\n"
                     f"source.channels={channels}\nsource.bytes={len(source)}\n"
                     f"source.sha256={original_sha}\nsource.rate={rate}\nsource.frames={total}\n"
                     f"selection.start-us=10001\nselection.end-us=30001\n"
                     f"selection.first-frame={first}\nselection.end-frame={end}\n")
    inputs = f"input.bytes={len(selected)}\ninput.sha256={digest(selected)}\n"
    receipt = ("PIANINO-RECOGNITION-ADD-PLAN-4\n" + inputs
               + f"samples={count}\nengine=dettato-native\noptions={DETTATO_DEFAULT}\n" + source_fields + "writes=none\n").encode()
    approval = digest(receipt)
    require((folder / "plan.txt").read_bytes() == receipt + f"plan.sha256={approval}\n".encode(),
            "Compressed plan is not canonical or approval differs")
    job = (f"PIANINO-RECOGNITION-JOB-4\nid={approval[:32]}\n" + inputs
           + f"engine=dettato-native\nmodel.sha256={MODEL}\noptions={DETTATO_DEFAULT}\n" + source_fields).encode()
    require((folder / "job.manifest").read_bytes() == job,
            "Compressed job source/layout/model binding differs")
    require((folder / "recognition-queue.manifest").read_bytes() ==
            b"PIANINO-RECOGNITION-QUEUE-2\nengine=dettato-native\nsource=local-audio\nstartup=manual\n",
            "Compressed preparation did not use explicit audio queue capability")
    queued = (f"PIANINO-RECOGNITION-ATTEMPT-1\njob.sha256={digest(job)}\nattempt=1\nphase=queued\n").encode()
    require((folder / "queued.manifest").read_bytes() == queued,
            "Initial attempt not bound to exact source job")
    return dict(codec=codec, source_sha256=original_sha, prepared_sha256=digest(selected),
                source_rate=rate, source_channels=channels, source_frames=total,
                first_frame=first, end_frame=end, selected_frames=count)


def verify(folder, neon_sha, worker_sha):
    root = Path(folder)
    report = json.loads((root / "check.json").read_bytes())
    require(report["schema"] == "pianino.recognition-compressed.native.v1"
            and report["passed"] is True and report["additional_inference"] == 0
            and type(report["additional_inference"]) is int
            and report["neon_sha256"] == neon_sha and report["worker_sha256"] == worker_sha
            and type(report["clean_exits"]) is int and report["clean_exits"] == 6
            and report["stale_range_disabled"] is True
            and report["external_source_removed"] is True and report["source_tamper_refused"] is True
            and report["activation"] is False, "Wrong compressed native scope")
    cases = [read_case(root / name, name) for name in CASES]
    require(report["cases"] == cases, "Reported compressed descriptors differ from retained bytes")
    from browser_receipt import png_pixels
    from collections import Counter
    captures = report["captures"]
    require([c["file"] for c in captures] == [f"{name}.png" for name in CASES], "Missing codec window captures")
    for capture in captures:
        raw = (root / capture["file"]).read_bytes()
        require(digest(raw) == capture["sha256"], "Compressed window frame changed")
        width, height, rgb = png_pixels(raw, frame_size=(capture["width"], capture["height"]))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(capture["theme"] == "neon" and capture["colors"] == len(colors)
                and len(colors) >= 16 and colors[(8, 9, 20)] > 1000
                and colors[(20, 22, 43)] > 1000 and colors[(68, 255, 223)] > 20,
                "Blank or wrong-theme compressed preparation window")
        geometry = capture["geometry"]
        require(geometry["controls"] == geometry["fonts_checked"] == 38
                and geometry["labels_fitted"] == 28 and geometry["overlaps"] == 0
                and geometry["preview_only"] is False
                and geometry["client"] == [width, height]
                and [width, height] == [764 * geometry["layout_dpi"] // 96,
                                       570 * geometry["layout_dpi"] // 96],
                "Compressed geometry omitted native controls")
    return dict(passed=True, cases=cases, additional_inference=0, native=True,
                external_source_removed=True, source_tamper_refused=True,
                physical_audio=False, musical_acceptance=False)


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("neon", type=Path)
    parser.add_argument("worker", type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.folder, digest(args.neon.read_bytes()),
                            digest(args.worker.read_bytes())), indent=2))
