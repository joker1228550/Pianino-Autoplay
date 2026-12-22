"""Actual pinned Basic Pitch graph and native queue at old and new source rates.

The 48/96 kHz inputs are deterministic integer-interpolated variants of the
same stock-piano render. They are not independent annotated music or a
quality-admission corpus. Compare exact queue/host bytes for each input.
"""
from array import array
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import wave

import recognition_window as rw
from recognition_options_receipt import BASIC_DEFAULT


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def command(exe, *args, code=0):
    p = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=360)
    require(p.returncode == code, f"Unexpected exit {p.returncode}: {p.stderr[-1000:]!r}")
    return p.stdout.decode("utf-8").replace("\r\n", "\n")


def fields(text, header=None):
    lines = text.splitlines()
    if header is not None:
        require(lines.pop(0) == header, "Wrong receipt header")
    result = dict(line.split("=", 1) for line in lines if not line.startswith("window="))
    require(len(result) == len([x for x in lines if not x.startswith("window=")]), "Duplicate fields")
    return result


def variant(source, dest, target):
    with wave.open(str(source), "rb") as wav:
        channels, width, rate, frames, kind, _ = wav.getparams()
        require(channels in (1, 2) and width == 2 and kind == "NONE", "Expected pinned PCM16 render")
        require(rate in (22050, 44100) and frames > 0, "Unexpected reference geometry")
        pcm = array("h")
        pcm.frombytes(wav.readframes(frames))
    if sys.byteorder != "little":
        pcm.byteswap()
    count = (frames * target + rate // 2) // rate
    out = array("h")
    for j in range(count):
        index, frac = divmod(j * rate, target)
        index = min(index, frames - 1)
        next_index = min(index + 1, frames - 1)
        for ch in range(channels):
            a, b = pcm[index * channels + ch], pcm[next_index * channels + ch]
            out.append((a * (target - frac) + b * frac + target // 2) // target)
    if sys.byteorder != "little":
        out.byteswap()
    with wave.open(str(dest), "wb") as wav:
        wav.setparams((channels, 2, target, count, "NONE", "not compressed"))
        wav.writeframes(out.tobytes())
    return count


def run(worker, host, neon, model, source, expected, output):
    output.mkdir(parents=True, exist_ok=False)
    old = source.read_bytes()
    baseline = output / "legacy.mid"
    command(host, "--basic-pitch", model, source, baseline)
    require(baseline.read_bytes() == expected.read_bytes(), "Old rate changed reference MIDI")
    result = []
    for rate in (48000, 96000):
        wav = output / f"source-{rate}.wav"
        frames = variant(source, wav, rate)
        raw = wav.read_bytes()
        inspect = command(worker, "--recognition-source-inspect", wav, 0, "end")
        probe = fields(inspect, "PIANINO-SOURCE-INSPECTION-1")
        require(probe["source.sha256"] == digest(raw), "Standalone probe source mismatch")
        require(int(probe["rate"]) == rate and int(probe["frames"]) == frames, "Probe clock mismatch")
        require(probe["classification"] == "not-run" and probe["activation"] == "none",
                "Probe must not pretend to classify or launch")
        queue = output / f"queue-{rate}"
        command(worker, "--recognition-audio-init", queue)
        plan = command(worker, "--recognition-options-plan", queue, wav, 0, "end", BASIC_DEFAULT)
        combined = command(worker, "--recognition-options-plan-inspect", queue, wav, 0, "end", BASIC_DEFAULT)
        canonical, assessment = combined.split("PIANINO-SOURCE-PROBE-1\n", 1)
        require(canonical == plan, "Extended probe changed canonical plan")
        approved = fields(plan, "PIANINO-RECOGNITION-ADD-PLAN-4")
        details = fields(assessment)
        job_id = approved["plan.sha256"][:32]
        require(details["plan.sha256"] == approved["plan.sha256"]
                and details["input.sha256"] == approved["input.sha256"],
                "Probe not bound to exact plan and input")
        require(not list((queue / "jobs").iterdir()), "Preflight created a job")
        if rate == 48000:
            with rw.Window(neon) as ui:
                ui.set(rw.ROOT, queue)
                ui.click(rw.CONNECT)
                ui.wait(lambda: ui.enabled(rw.PLAN), "connect existing compatible queue")
                ui.set(rw.WAV, wav)
                ui.click(rw.PLAN)
                ui.wait(lambda: ui.enabled(rw.ADD), "native expanded rate preflight", 180)
                require("48000 Гц" in ui.text(rw.DETAIL), "Rate not shown in native panel")
                require("тип записи не определён" in ui.text(rw.DETAIL), "False model classification")
                require(approved["plan.sha256"] in ui.text(rw.STATUS), "UI changed plan identity")
                ui.set(rw.RANGE_END, "0.5")
                ui.wait(lambda: not ui.enabled(rw.ADD), "stale range revokes approval")
                capture = ui.capture(output / "source-preflight.png")
                capture["geometry"] = ui.geometry()
        command(worker, "--recognition-options-add", queue, job_id, wav, approved["plan.sha256"], 0, "end", BASIC_DEFAULT)
        job = queue / "jobs" / job_id
        require((job / "source.wav").read_bytes() == raw, "Encoded original not retained")
        require(digest((job / "input.wav").read_bytes()) == approved["input.sha256"], "Selected bytes mismatch")
        mode = "--recognition-run-checkpoint" if rate == 48000 else "--recognition-run"
        result_text = command(worker, mode, queue, job_id, 1, model)
        require("status=ready\n" in result_text, "Actual model did not produce MIDI")
        midi = job / "attempts" / "00000001" / "transcription.mid"
        verified = fields(command(worker, "--recognition-check-result", queue, job_id, 1))
        require(verified["status"] == "verified" and int(verified["notes"]) > 0,
                "Queue readback or note recognition failed")
        host_mid = output / f"host-{rate}.mid"
        command(host, "--basic-pitch", model, wav, host_mid)
        require(host_mid.read_bytes() == midi.read_bytes(), "Queue and standalone graph output differ")
        require(verified["result.sha256"] == digest(midi.read_bytes()), "MIDI receipt mismatch")
        require(wav.read_bytes() == raw, "Source was altered")
        if rate == 48000:
            cache = fields(command(worker, "--recognition-checkpoints", queue, job_id, 1))
            require(cache["status"] == "checkpoint-verified"
                    and cache["windows.completed"] == cache["windows.total"], "New-rate checkpoint readback failed")
        else:
            cache = None
        result.append(dict(rate=rate, source_frames=frames, source_sha256=digest(raw),
                           samples=int(verified["samples"]), notes=int(verified["notes"]),
                           result_sha256=verified["result.sha256"], checkpoint=cache,
                           exact_host_queue=True))
    require(source.read_bytes() == old, "Reference source changed")
    report = dict(schema="pianino.source-rate.native.v1", cases=result,
                  legacy_midi_sha256=digest(expected.read_bytes()), legacy_exact=True,
                  graph_sha256=digest(model.read_bytes()), capture=capture,
                  quality_admission=False, physical_audio=False, inference_runs=5)
    (output / "check.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False))


if __name__ == "__main__":
    require(len(sys.argv) == 8, "usage: worker.exe host.exe neon.exe model.onnx reference.wav expected.mid output")
    run(*(Path(x).resolve() for x in sys.argv[1:]))
