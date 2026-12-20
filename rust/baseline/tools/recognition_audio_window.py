"""Actual local MP3/FLAC/Vorbis queue UI; zero model executions or audio devices."""
import json
from pathlib import Path
import shutil
import subprocess

from profile_plan import require
from recognition_audio_receipt import CASES, digest, fields, read_case, verify
from recognition_options_receipt import DETTATO_DEFAULT


def command(exe, *args, code=0):
    run = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=180)
    require(run.returncode == code, f"Audio CLI exit {run.returncode}: {run.stderr[-500:]!r}")
    # Initialisation/cancel replies are localized UTF-8. Machine plans are
    # still encoded as strict ASCII and validated by fields() at each caller.
    return run.stdout.decode("utf-8")


def probe(exe, neon, folder):
    from recognition_window import Window
    import recognition_window as rw
    proof = Path(folder) / "recognition-compressed"
    proof.mkdir()
    fixtures = Path(__file__).resolve().parents[2] / "fixtures/p09"
    captures = []
    cases = []
    for codec, (source_name, _, _, _, _) in CASES.items():
        case = proof / codec
        case.mkdir()
        source = case / source_name
        fixture = "stereo-22050.ogg" if codec == "ogg-vorbis" else f"synthetic.{codec}"
        shutil.copyfile(fixtures / fixture, source)
        original = source.read_bytes()
        live_source = proof / ("selected-" + source_name)
        live_source.write_bytes(original)
        queue = proof / ("Queue-" + codec)
        reference = proof / ("Whole-" + codec)
        command(exe, "--recognition-dettato-audio-init", reference)
        whole = command(exe, "--recognition-plan", reference, live_source)
        whole_fields = fields(whole.encode("ascii"), "PIANINO-RECOGNITION-ADD-PLAN-3")
        whole_id = whole_fields["plan.sha256"][:32]
        command(exe, "--recognition-add", reference, whole_id, live_source, whole_fields["plan.sha256"])
        shutil.copyfile(reference / "jobs" / whole_id / "input.wav", case / "whole.wav")
        with Window(neon) as ui:
            ui.set(rw.ROOT, queue)
            ui.set(rw.WAV, live_source)
            ui.click(rw.INIT_DETTATO)
            ui.wait(lambda: ui.enabled(rw.PLAN), "explicit audio queue")
            require((queue / "recognition-queue.manifest").read_bytes().startswith(
                b"PIANINO-RECOGNITION-QUEUE-2\n"), "GUI created a legacy WAV-only queue")
            ui.set(rw.RANGE_START, "0.010001")
            ui.set(rw.RANGE_END, "0.030001")
            plan = command(exe, "--recognition-options-plan", queue, live_source, "10001", "30001", DETTATO_DEFAULT)
            proposal = fields(plan.encode("ascii"), "PIANINO-RECOGNITION-ADD-PLAN-4")
            approval = proposal["plan.sha256"]
            job_id = approval[:32]
            ui.click(rw.PLAN)
            ui.wait(lambda: ui.enabled(rw.ADD) and approval in ui.text(rw.STATUS), "native source approval")
            ui.set(rw.RANGE_END, "0.035001")
            ui.wait(lambda: not ui.enabled(rw.ADD), "native source selection revokes approval")
            ui.set(rw.RANGE_END, "0.030001")
            ui.click(rw.PLAN)
            ui.wait(lambda: ui.enabled(rw.ADD) and approval in ui.text(rw.STATUS), "renewed native source approval")
            ui.click(rw.ADD)
            ui.expect_row(job_id, 1, "Ожидает запуска")
            require(live_source.read_bytes() == original, "Local source was changed")
            capture = ui.capture(proof / f"{codec}.png")
            capture["geometry"] = ui.geometry()
            captures.append(capture)
        job = queue / "jobs" / job_id
        for name in (source_name, "input.wav", "job.manifest"):
            require((job / name).is_file(), "Published audio job omitted retained input")
            if name == source_name:
                require((job / name).read_bytes() == original, "Retained encoded audio differs")
            shutil.copyfile(job / name, case / name)
        shutil.copyfile(queue / "recognition-queue.manifest", case / "recognition-queue.manifest")
        shutil.copyfile(job / "attempts/00000001/queued.manifest", case / "queued.manifest")
        (case / "plan.txt").write_bytes(plan.encode("ascii"))
        # A restart/retry reads the verified, retained PCM; it cannot depend
        # on a missing external source or silently re-run an OS decoder.
        live_source.unlink()
        command(exe, "--recognition-cancel", queue, job_id, "1")
        changed = bytearray(original)
        changed[-1] ^= 1
        (job / source_name).write_bytes(changed)
        refused = subprocess.run([str(exe), "--recognition-retry", str(queue), job_id, "1"],
                                 capture_output=True, timeout=180)
        require(refused.returncode == 3 and "исходник" in refused.stderr.decode("utf-8"),
                "Retained source tamper was not refused before creating a new attempt")
        require(not (job / "attempts/00000002").exists(), "Tampered source created an attempt")
        (job / source_name).write_bytes(original)
        command(exe, "--recognition-retry", queue, job_id, "1")
        with Window(neon) as ui:
            ui.set(rw.ROOT, queue)
            ui.click(rw.CONNECT)
            ui.expect_row(job_id, 2, "Ожидает запуска")
            require(not ui.enabled(rw.ADD), "Reopen retained obsolete add approval")
            require(not (job / "attempts/00000002/started.manifest").exists(), "Reopen auto-started inference")
        cases.append(read_case(case, codec))
    report = dict(schema="pianino.recognition-compressed.native.v1", passed=True,
                  neon_sha256=digest(Path(neon).read_bytes()), worker_sha256=digest(Path(exe).read_bytes()),
                  additional_inference=0, activation=False, clean_exits=6, stale_range_disabled=True,
                  external_source_removed=True, source_tamper_refused=True, cases=cases, captures=captures)
    (proof / "check.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    result = verify(proof, report["neon_sha256"], report["worker_sha256"])
    (proof / "readback.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    return result
