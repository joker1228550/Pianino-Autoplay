"""Read the retained native range preparation without executing a PE or model."""
from collections import Counter
import hashlib
import io
import json
from pathlib import Path
import wave

from profile_plan import require
from recognition_options_receipt import DETTATO_DEFAULT

MODEL = "c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605"


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def fields(raw, header):
    text = raw.decode("ascii")
    rows = text.split("\n")
    require(text.endswith("\n") and "\r" not in text and rows[0] == header,
            "Wrong range receipt header")
    result = {}
    for row in rows[1:-1]:
        key, value = row.split("=", 1)
        require(key not in result, "Duplicate range field")
        result[key] = value
    return result


def verify(folder, neon_sha, worker_sha):
    root = Path(folder)
    report = json.loads((root / "check.json").read_bytes())
    require(report["schema"] == "pianino.recognition-selection.native.v1"
            and report["passed"] is True and type(report["additional_inference"]) is int
            and report["additional_inference"] == 0
            and report["neon_sha256"] == neon_sha and report["worker_sha256"] == worker_sha
            and report["stale_range_disabled"] is True
            and report["reopened_queued"] is True and type(report["clean_exits"]) is int
            and report["clean_exits"] == 2
            and report["source_preserved"] is True and report["activation"] is False,
            "Wrong native selection scope or process identities")
    original = (root / "source.wav").read_bytes()
    selected = (root / "input.wav").read_bytes()
    job_raw = (root / "job.manifest").read_bytes()
    plan_raw = (root / "plan.txt").read_bytes()
    with wave.open(io.BytesIO(original)) as a, wave.open(io.BytesIO(selected)) as b:
        require((a.getframerate(), a.getnchannels(), a.getsampwidth(), a.getnframes()) ==
                (48000, 2, 2, 96000), "Unexpected bounded range source")
        require((b.getframerate(), b.getnchannels(), b.getsampwidth(), b.getnframes()) ==
                (48000, 2, 2, 36000), "Wrong prepared sample count or format")
        a.setpos(24000)
        require(a.readframes(36000) == b.readframes(36000), "Selected encoded PCM changed")
    selection = (f"selection=wav-frames\nsource.bytes={len(original)}\n"
                 f"source.sha256={digest(original)}\nsource.rate=48000\nsource.frames=96000\n"
                 "selection.start-us=500000\nselection.end-us=1250000\n"
                 "selection.first-frame=24000\nselection.end-frame=60000\n")
    input_fields = f"input.bytes={len(selected)}\ninput.sha256={digest(selected)}\n"
    expected_plan = ("PIANINO-RECOGNITION-ADD-PLAN-4\n" + input_fields
                     + f"samples=36000\nengine=dettato-native\noptions={DETTATO_DEFAULT}\n" + selection + "writes=none\n").encode("ascii")
    approval = digest(expected_plan)
    require(plan_raw == expected_plan + f"plan.sha256={approval}\n".encode("ascii"),
            "Plan source/range binding or canonical approval differs")
    expected_job = (f"PIANINO-RECOGNITION-JOB-4\nid={approval[:32]}\n" + input_fields
                    + f"engine=dettato-native\nmodel.sha256={MODEL}\noptions={DETTATO_DEFAULT}\n" + selection).encode("ascii")
    require(job_raw == expected_job, "Job model, source/range binding or canonical fields differ")
    from browser_receipt import png_pixels
    require([p["file"] for p in report["captures"]] == ["range-preview.png", "range-queued.png"],
            "Missing actual range UI frames")
    geometry = report["geometry"]
    require(type(geometry["layout_dpi"]) is int and geometry["preview_only"] is False
            and geometry["client"] == [764 * geometry["layout_dpi"] // 96,
                                    570 * geometry["layout_dpi"] // 96]
            and 48 <= geometry["layout_dpi"] <= 192, "Unbounded range window geometry")
    for frame in report["captures"]:
        raw = (root / frame["file"]).read_bytes()
        require(digest(raw) == frame["sha256"], "Range frame changed")
        require([frame["width"], frame["height"]] == geometry["client"], "Range capture owner dimensions differ")
        pixels = png_pixels(raw, frame_size=(frame["width"], frame["height"]))
        require((pixels[0], pixels[1]) == (frame["width"], frame["height"]), "Range frame size differs")
        colors = Counter(zip(pixels[2][0::3], pixels[2][1::3], pixels[2][2::3]))
        require(frame["theme"] == "neon" and type(frame["capture_flags"]) is int
                and frame["capture_flags"] in (1, 3) and frame["colors"] == len(colors)
                and len(colors) >= 16 and colors[(8, 9, 20)] > 1000
                and colors[(20, 22, 43)] > 1000 and colors[(43, 48, 75)] > 30
                and colors[(68, 255, 223)] > 20, "Blank or wrong-theme range owner frame")
    require(geometry["controls"] == 38 and geometry["overlaps"] == 0
            and geometry["fonts_checked"] == 38 and geometry["labels_fitted"] == 28,
            "Range fields were not included in native layout measurement")
    return dict(passed=True, source_sha256=digest(original), selected_sha256=digest(selected),
                native=True, frames=36000, retained_source_frames=96000,
                first_frame=24000, end_frame=60000, exact_encoded_pcm=True,
                stale_range_disabled=True, reopened_queued=True, additional_inference=0,
                physical_input=False, musical_acceptance=False)
