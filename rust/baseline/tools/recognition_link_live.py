"""Exact direct HTTPS -> local encoded bytes -> queue proof, with actual UI.
No model execution, no audio device and no YouTube extraction are asserted.
"""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

import recognition_window as rw
from recognition_options_receipt import BASIC_DEFAULT, DETTATO_DEFAULT

PIN = "114f412c2595a90a81be681a53d668385ab47978"
FIXTURES = Path(__file__).resolve().parents[2] / "fixtures" / "p09"
REPO = "joker1228550/Pianino-Autoplay"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def url(name):
    return f"https://raw.githubusercontent.com/{REPO}/{PIN}/rust/fixtures/p09/{name}"


def cli(exe, *args, code=0):
    result = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=180)
    require(result.returncode == code, f"CLI exit {result.returncode}: {result.stderr[-500:]!r}")
    return result.stdout.decode("utf-8")


def private_download(exe, root, output, source):
    raw = source.encode("ascii")
    packet = b"S" + struct.pack("<H", len(raw)) + raw
    with subprocess.Popen(
        [str(exe), "--recognition-link-download-stdin", str(root), str(output)],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    ) as process:
        try:
            process.stdin.write(packet)
            process.stdin.flush()
            # The cancellation pipe stays open until actual process exit.
            process.wait(timeout=240)
            out, err = process.stdout.read(), process.stderr.read()
            require(process.returncode == 0, f"Native HTTPS acquisition refused: {err[-500:]!r}")
            return out.decode("ascii")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=10)


def receipt(text, data, extension):
    expected = (
        f"status=downloaded\nformat={extension}\nbytes={len(data)}\n"
        f"sha256={digest(data)}\nreadback=verified\nactivation=none\n"
    )
    require(text.replace("\r\n", "\n") == expected, "Download receipt identity differs")


def plan(exe, queue, source, options):
    text = cli(exe, "--recognition-options-plan", queue, source, "10001", "30001", options)
    lines = text.splitlines()
    require(lines[0] == "PIANINO-RECOGNITION-ADD-PLAN-4", "Wrong plan version")
    fields = dict(line.split("=", 1) for line in lines[1:])
    require(len(fields) == len(lines) - 1, "Duplicate plan fields")
    raw = source.read_bytes()
    require(fields["source.sha256"] == digest(raw), "Source digest changed")
    require(int(fields["source.bytes"]) == len(raw), "Source size changed")
    require(fields["options"] == options and fields["writes"] == "none", "Plan changed options")
    require(fields["selection.start-us"] == "10001" and fields["selection.end-us"] == "30001",
            "Range changed")
    payload = "\n".join(lines[:-1]) + "\n"
    require(fields["plan.sha256"] == digest(payload.encode("ascii")), "Plan hash changed")
    return fields["plan.sha256"]


class LinkWindow(rw.Window):
    def __init__(self, exe, target):
        require(rw.set_dpi(rw.C.c_void_p(-4)), "Cannot use physical pixel coordinates")
        self.layout_dpi = None
        self.hwnd = None
        self.clicks = 0
        env = dict(os.environ, PIANINO_RECOGNITION_LINK_OUTPUT=str(target))
        self.process = subprocess.Popen([str(exe), "--recognition-queue", "--ci"], env=env)
        try:
            self.wait(self.locate, "native recognition window", 20)
        except BaseException:
            self.abort()
            raise


def verify_job(queue, job_id, source, options, extension):
    job = queue / "jobs" / job_id
    manifest = (job / "job.manifest").read_text(encoding="ascii")
    saved = job / f"source.{extension}"
    require(saved.read_bytes() == source.read_bytes(), "Encoded audio not retained")
    require(f"options={options}\n" in manifest, "Options not retained")
    require(f"source.sha256={digest(source.read_bytes())}\n" in manifest, "Source not bound")
    require((job / "input.wav").is_file(), "Prepared PCM missing")
    attempt = job / "attempts" / "00000001"
    require((attempt / "queued.manifest").is_file(), "Queue state missing")
    require(not (attempt / "started.manifest").exists(), "Unexpected inference startup")
    require("https://" not in manifest, "URL persisted in durable job")
    return digest((job / "input.wav").read_bytes())


def run(exe, neon, output):
    output.mkdir(parents=True, exist_ok=False)
    cases = []
    with tempfile.TemporaryDirectory(prefix="pianino-link-") as temp:
        root = Path(temp)
        for extension, filename, options, init in [
            ("mp3", "synthetic.mp3", BASIC_DEFAULT, "--recognition-audio-init"),
            ("flac", "synthetic.flac", DETTATO_DEFAULT, "--recognition-dettato-audio-init"),
            ("ogg", "stereo-22050.ogg", DETTATO_DEFAULT, "--recognition-dettato-audio-init"),
        ]:
            queue = root / ("Queue-" + extension)
            cli(exe, init, queue)
            source = root / ("input." + extension)
            original = (FIXTURES / filename).read_bytes()
            source_url = url(filename)
            reply = private_download(exe, queue, source, source_url)
            receipt(reply, original, extension)
            require(source.read_bytes() == original, "Real HTTPS body differs from pinned fixture")
            approval = plan(exe, queue, source, options)
            job_id = approval[:32]
            cli(exe, "--recognition-options-add", queue, job_id, source, approval,
                "10001", "30001", options)
            cases.append(dict(format=extension, bytes=len(original), original_sha256=digest(original),
                              pcm_sha256=verify_job(queue, job_id, source, options, extension),
                              engine=options.split(":")[1]))
        queue = root / "GuiQueue"
        source = root / "gui.ogg"
        original = (FIXTURES / "stereo-22050.ogg").read_bytes()
        with LinkWindow(neon, source) as ui:
            ui.set(rw.ROOT, queue)
            ui.click(rw.INIT_DETTATO)
            ui.wait(lambda: ui.enabled(rw.PLAN), "new audio queue")
            ui.set(rw.WAV, "https://youtu.be/aB_cD-efG12")
            ui.click(rw.PLAN)
            ui.wait(lambda: "YouTube" in ui.text(rw.STATUS), "explicit unsupported video response")
            require(not source.exists() and not ui.enabled(rw.ADD), "Video refusal wrote or approved data")
            ui.set(rw.WAV, url("stereo-22050.ogg"))
            ui.set(rw.RANGE_START, "0.010001")
            ui.set(rw.RANGE_END, "0.030001")
            ui.click(rw.PLAN)
            ui.wait(lambda: ui.enabled(rw.ADD), "verified link and source plan", 240)
            require(Path(ui.text(rw.WAV)) == source, "UI still shows the private source URL")
            require(source.read_bytes() == original, "GUI downloaded different bytes")
            approval = plan(exe, queue, source, DETTATO_DEFAULT)
            require(approval in ui.text(rw.STATUS), "GUI planned a different source")
            require(not ui.row(), "Verify automatically created a job")
            ui.set(rw.RANGE_END, "0.040001")
            ui.wait(lambda: not ui.enabled(rw.ADD), "changed range revokes approval")
            ui.set(rw.RANGE_END, "0.030001")
            ui.click(rw.PLAN)
            ui.wait(lambda: ui.enabled(rw.ADD) and approval in ui.text(rw.STATUS), "local replan")
            ui.click(rw.ADD)
            ui.expect_row(approval[:32], 1, "Ожидает запуска")
            pcm = verify_job(queue, approval[:32], source, DETTATO_DEFAULT, "ogg")
            capture = ui.capture(output / "link-native.png")
            capture["geometry"] = ui.geometry()
        report = dict(schema="pianino.recognition-link.live.v1", cases=cases,
                      gui=dict(source_sha256=digest(original), pcm_sha256=pcm,
                               explicit_add=True, unsupported_youtube_refused=True, capture=capture),
                      private_url_pipe=True, inference_runs=0, physical_audio=False)
    (output / "check.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False))


if __name__ == "__main__":
    require(len(sys.argv) == 4, "usage: recognition_link_live.py profile.exe neon.exe output")
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(sys.argv[3]).resolve())
