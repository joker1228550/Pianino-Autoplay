"""Actual Windows AAC decoding, HTTPS acquisition, native picker and queue.

Fixtures are generated sine tones, one with a 16x16 black AVC frame track.
No copyrighted recordings, third-party downloads, model runs or audio device.
"""
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import sys

import recognition_window as rw
from recognition_link_live import cli, private_download, receipt, LinkWindow, verify_job
from recognition_options_receipt import BASIC_DEFAULT, DETTATO_DEFAULT

REPO = "joker1228550/Pianino-Autoplay"
FIXTURES = Path(__file__).resolve().parents[2] / "fixtures" / "recognition"


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def fields(text, header):
    lines = text.splitlines()
    require(lines.pop(0) == header, "Unexpected receipt version")
    result = dict(line.split("=", 1) for line in lines)
    require(len(result) == len(lines), "Duplicate receipt fields")
    return result


def plan(exe, queue, source, options, start, end):
    text = cli(exe, "--recognition-options-plan", queue, source, start, end, options)
    result = fields(text, "PIANINO-RECOGNITION-ADD-PLAN-4")
    require(result["source.sha256"] == digest(source.read_bytes()), "Original changed")
    require(result["source.decoder"] == "windows-mf-isobmff-aac-v1", "Wrong decoder identity")
    require(result["source.codec"] == source.suffix[1:] + "-aac", "Wrong container identity")
    require(result["plan.sha256"] == digest(("\n".join(text.splitlines()[:-1]) + "\n").encode("ascii")),
            "Plan hash mismatch")
    return result


def queue(exe, folder, init):
    cli(exe, init, folder)


def add(exe, folder, source, options, start, end, p):
    job_id = p["plan.sha256"][:32]
    cli(exe, "--recognition-options-add", folder, job_id, source,
        p["plan.sha256"], start, end, options)
    verify_job(folder, job_id, source, options, source.suffix[1:])
    return folder / "jobs" / job_id


def read_pcm(job, p):
    raw = (job / "input.wav").read_bytes()
    channels = int(p["source.channels"])
    rate = int(p["source.rate"])
    count = int(p["selection.end-frame"]) - int(p["selection.first-frame"])
    require(raw[:4] == b"RIFF" and raw[8:12] == b"WAVE", "Not WAV")
    require(struct.unpack_from("<HHI", raw, 20) == (3, channels, rate), "Float PCM geometry changed")
    require(len(raw) == 44 + count * channels * 4, "Wrong exact frame count")
    require(all(math.isfinite(x[0]) for x in struct.iter_unpack("<f", raw[44:])), "Nonfinite PCM")
    require(digest(raw) == p["input.sha256"], "Wrong PCM digest")
    return raw[44:]


def run(exe, neon, proof, pin):
    require(len(pin) == 40 and all(c in "0123456789abcdef" for c in pin), "Pin must be immutable")
    proof.mkdir(parents=True, exist_ok=False)
    cases = []
    for extension, rate, expected, options, init in [
        ("m4a", 48000, "39b15db2f0b8b727ebdd7769df54ba4361f4cfea749bb999862c3a5a127a28b3",
         BASIC_DEFAULT, "--recognition-audio-init"),
        ("mp4", 44100, "b2ad492faa44ac14eed580660197abd6d18369056e57ce729276bde4f526b682",
         DETTATO_DEFAULT, "--recognition-dettato-audio-init"),
    ]:
        name = f"synthetic-aac.{extension}"
        original = (FIXTURES / name).read_bytes()
        require(digest(original) == expected, "Synthetic source pin mismatch")
        full = proof / f"full-{extension}"
        selected = proof / f"selected-{extension}"
        queue(exe, full, init)
        queue(exe, selected, init)
        source = proof / name
        link = f"https://raw.githubusercontent.com/{REPO}/{pin}/rust/fixtures/recognition/{name}"
        reply = private_download(exe, full, source, link)
        receipt(reply, original, extension)
        require(source.read_bytes() == original, "HTTPS source altered")
        whole = plan(exe, full, source, options, 0, "end")
        whole_job = add(exe, full, source, options, 0, "end", whole)
        whole_pcm = read_pcm(whole_job, whole)
        start, end = 10001, 30001
        p = plan(exe, selected, source, options, start, end)
        require(int(p["source.rate"]) == rate and int(p["source.channels"]) == 1, "Wrong native descriptor")
        first = int(p["selection.first-frame"])
        last = int(p["selection.end-frame"])
        require((first, last) == ((start * rate + 999999) // 1000000,
                                  (end * rate + 999999) // 1000000), "Wrong range")
        if extension == "mp4":
            # The real native panel uses the picker result, not a scripted path
            # inserted into the edit. CI substitutes only the chosen file.
            os.environ["PIANINO_RECOGNITION_INPUT"] = str(source)
            try:
                with LinkWindow(neon, proof / "unused.mp4") as ui:
                    ui.set(rw.ROOT, selected)
                    ui.click(rw.CONNECT)
                    ui.wait(lambda: ui.enabled(rw.PLAN), "connected queue")
                    require("Выбрать" in ui.text(rw.PLAN), "Empty source should offer a file picker")
                    ui.set(rw.RANGE_START, "0.010001")
                    ui.set(rw.RANGE_END, "0.030001")
                    ui.click(rw.PLAN)
                    ui.wait(lambda: ui.enabled(rw.ADD), "local video source plan")
                    require(Path(ui.text(rw.WAV)) == source, "Picker source not applied")
                    require(p["plan.sha256"] in ui.text(rw.STATUS), "GUI plan differs")
                    require(not ui.row(), "Picker automatically created job")
                    ui.click(rw.ADD)
                    ui.expect_row(p["plan.sha256"][:32], 1, "Ожидает запуска")
                    capture = ui.capture(proof / "aac-video-window.png")
                    capture["geometry"] = ui.geometry()
            finally:
                del os.environ["PIANINO_RECOGNITION_INPUT"]
            job = selected / "jobs" / p["plan.sha256"][:32]
            verify_job(selected, job.name, source, options, extension)
        else:
            job = add(exe, selected, source, options, start, end, p)
        pcm = read_pcm(job, p)
        require(pcm == whole_pcm[first * 4:last * 4], "Selected PCM not exact slice of full decode")
        # Retained encoded source and selected PCM must suffice for a restart.
        source.unlink()
        cli(exe, "--recognition-cancel", selected, job.name, 1)
        cli(exe, "--recognition-retry", selected, job.name, 1)
        retained = job / f"source.{extension}"
        require(retained.read_bytes() == original, "Source lost after restart")
        cli(exe, "--recognition-cancel", selected, job.name, 2)
        corrupted = bytearray(original)
        corrupted[-1] ^= 1
        retained.write_bytes(corrupted)
        cli(exe, "--recognition-retry", selected, job.name, 2, code=3)
        retained.write_bytes(original)
        require(not (job / "attempts/00000003").exists(), "Damaged original admitted")
        cases.append(dict(format=extension, rate=rate, channels=1, source_sha256=expected,
                          decoded_frames=int(whole["source.frames"]), first=first, end=last,
                          pcm_sha256=digest(pcm), range_exact=True, retained_exact=True))
        # Malformed or protected containers are refused before any queue change.
        for kind, raw in [
            ("truncated", original[:-1]),
            ("encrypted", original.replace(b"mp4a", b"enca", 1)),
            ("external", original.replace(b"url \0\0\0\1", b"url \0\0\0\0", 1)),
        ]:
            bad = proof / f"{kind}.{extension}"
            bad.write_bytes(raw)
            cli(exe, "--recognition-options-plan", selected, bad, 0, "end", options, code=3)
    result = dict(schema="pianino.recognition-aac.native.v1", cases=cases,
                  capture=capture, exact_https=True, explicit_add=True,
                  inference_runs=0, physical_audio=False, youtube_acquisition=False)
    (proof / "check.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n",
                                      encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    require(len(sys.argv) == 5, "worker.exe neon.exe proof-directory commit-sha")
    run(*(Path(x).resolve() for x in sys.argv[1:4]), sys.argv[4])
