"""Exercise the native durable queue with the already pinned reference render.
No live devices, downloads or user files. The same MIDI is then played by
the existing Windows window suite. Compare its bytes, not just note counts.
"""
import hashlib
import io
import json
import shutil
import subprocess
import struct
import sys
import time
import wave
from pathlib import Path

from profile_plan import require, snapshot
from recognition_options_receipt import BASIC_DEFAULT, DETTATO_DEFAULT

ID = "00000000000000000000000000000088"
OTHER = "00000000000000000000000000000089"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def command(exe, *args, code=0):
    proc = subprocess.run([str(exe), *map(str, args)], capture_output=True,
                          encoding="utf-8", errors="strict", timeout=180)
    require(proc.returncode == code, f"Native queue exit {proc.returncode}, expected {code}: {proc.stderr[-400:]}")
    require("PN_PRIVATE_SOURCE" not in proc.stdout and "PN_PRIVATE_SOURCE" not in proc.stderr,
            "Private source path escaped")
    return proc.stdout


def selected_input_probe(exe, neon, queue, folder):
    from recognition_window import Window
    import recognition_window as rw
    from recognition_selection_receipt import verify, fields
    proof = folder / "recognition-selection"
    proof.mkdir()
    root = queue.with_name("Native-selected-wav")
    wav = root.with_name("Native-selected-source.wav")
    pcm = b"".join(struct.pack("<hh", n % 30000, -(n % 20000)) for n in range(96000))
    with wave.open(str(wav), "wb") as out:
        out.setnchannels(2)
        out.setsampwidth(2)
        out.setframerate(48000)
        out.writeframes(pcm)
    original = wav.read_bytes()
    captures = []
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.set(rw.WAV, wav)
        ui.click(rw.INIT_DETTATO)
        ui.wait(lambda: ui.enabled(rw.PLAN), "selected WAV queue")
        ui.set(rw.RANGE_START, "0.5")
        ui.set(rw.RANGE_END, "1.25")
        plan = command(exe, "--recognition-options-plan", root, wav, "500000", "1250000", DETTATO_DEFAULT)
        approval = fields(plan.encode("ascii"), "PIANINO-RECOGNITION-ADD-PLAN-4")["plan.sha256"]
        job_id = approval[:32]
        ui.click(rw.PLAN)
        ui.wait(lambda: ui.enabled(rw.ADD) and approval in ui.text(rw.STATUS), "selected WAV approval")
        ui.set(rw.RANGE_END, "1.5")
        ui.wait(lambda: not ui.enabled(rw.ADD), "changed range revoked approval")
        require(not (root / "jobs" / job_id).exists(), "Range preview published a job")
        ui.set(rw.RANGE_END, "1.25")
        ui.click(rw.PLAN)
        ui.wait(lambda: ui.enabled(rw.ADD) and approval in ui.text(rw.STATUS), "rechecked selected WAV")
        geometry = ui.geometry()
        captures.append(ui.capture(proof / "range-preview.png"))
        ui.click(rw.ADD)
        ui.expect_row(job_id, 1, "Ожидает запуска")
        captures.append(ui.capture(proof / "range-queued.png"))
        require(wav.read_bytes() == original, "Native selection changed original source")
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.click(rw.CONNECT)
        ui.expect_row(job_id, 1, "Ожидает запуска")
        require(not ui.enabled(rw.ADD), "Restart retained stale add approval")
    job = root / "jobs" / job_id
    for name in ("source.wav", "input.wav", "job.manifest"):
        shutil.copyfile(job / name, proof / name)
    require((proof / "source.wav").read_bytes() == original, "Queue omitted exact full source")
    (proof / "plan.txt").write_bytes(plan.encode("ascii"))
    report = dict(schema="pianino.recognition-selection.native.v1", passed=True,
                  neon_sha256=digest(neon.read_bytes()), worker_sha256=digest(exe.read_bytes()),
                  stale_range_disabled=True, reopened_queued=True, clean_exits=2,
                  source_preserved=True, additional_inference=0, activation=False,
                  captures=captures, geometry=geometry)
    (proof / "check.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    result = verify(proof, report["neon_sha256"], report["worker_sha256"])
    (proof / "readback.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print("M1_RECOGNITION_SELECTION_PASS exact frames 24000..60000, retained original, stale approval refusal, restart without inference")
    return result


def checkpoint_probe(exe, model, queue, neon):
    # The previous direct P06 test already evaluated this exact duration of
    # silence. Run it here once through the actual queue and then restore
    # the same activation window without a second model evaluation.
    root = queue.with_name("Native-checkpoint-proof")
    silence = root.with_name("Native-checkpoint-silence.wav")
    with wave.open(str(silence), "wb") as audio:
        audio.setnchannels(1)
        audio.setsampwidth(2)
        audio.setframerate(22050)
        audio.writeframes(b"\0" * 44100)
    source = silence.read_bytes()
    from recognition_window import Window
    import recognition_window as rw
    command(exe, "--recognition-init", root)
    command(exe, "--recognition-add", root, ID, silence, digest(source))
    job = root / "jobs" / ID
    cache = job / "basic-pitch-checkpoints"
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.set(rw.MODEL, model)
        ui.click(rw.CONNECT)
        ui.expect_row(ID, 1, "Ожидает запуска")
        require(not ui.enabled(rw.SAVE_WINDOWS) and not ui.enabled(rw.RESUME),
                "Cache start enabled without verification")
        ui.click(rw.CHECK_CACHE)
        ui.wait(lambda: ui.enabled(rw.SAVE_WINDOWS)
                and "Кэша нет." in ui.text(rw.STATUS), "Verified absent cache")
        require(not ui.enabled(rw.RESUME), "Absent cache offered resume")
        ui.click(rw.SAVE_WINDOWS)
        ui.expect_row(ID, 1, "Ноты не найдены", 60)
        ui.wait(lambda: ui.text(rw.PROGRESS) == "Окна модели: 1/1 · из кэша: 0 · новых: 1",
                "Silence was computed and checkpointed by UI")
    verified = command(exe, "--recognition-checkpoints", root, ID, 1)
    require("windows.completed=1\n" in verified and "windows.total=1\n" in verified
            and "writes=none\n" in verified, "Checkpoint inspection")
    before = snapshot(cache)
    block = cache / "window-000000.pchk"
    original = block.read_bytes()
    require(original.startswith(b"PNBPCHK1") and len(original) < 16 * 1024 * 1024,
            "Wrong native checkpoint envelope")
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.set(rw.MODEL, model)
        ui.click(rw.CONNECT)
        ui.expect_row(ID, 1, "Ноты не найдены")
        ui.click(rw.RETRY)
        ui.expect_row(ID, 2, "Ожидает запуска")
        require(not ui.enabled(rw.RESUME), "Stale cache confirmation survived retry")
        ui.click(rw.CHECK_CACHE)
        ui.wait(lambda: ui.enabled(rw.RESUME), "Verified cache after restart")
        require(not ui.enabled(rw.SAVE_WINDOWS), "Existing cache could be overwritten")
        ui.click(rw.RESUME)
        ui.expect_row(ID, 2, "Ноты не найдены", 60)
        ui.wait(lambda: ui.text(rw.PROGRESS) == "Окна модели: 1/1 · из кэша: 1 · новых: 0",
                "Silence was restored by UI without computation")
    require(snapshot(cache) == before, "Checkpoint was recomputed or changed")
    require(not (job / "attempts/00000002/transcription.mid").exists(),
            "Silence incorrectly produced MIDI")
    block.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
    damaged = snapshot(cache)
    command(exe, "--recognition-checkpoints", root, ID, 2, code=3)
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.set(rw.MODEL, model)
        ui.click(rw.CONNECT)
        ui.expect_row(ID, 2, "Ноты не найдены")
        ui.click(rw.RETRY)
        ui.expect_row(ID, 3, "Ожидает запуска")
        ui.click(rw.CHECK_CACHE)
        ui.wait(lambda: "недоступны или повреждены" in ui.text(rw.STATUS),
                "UI refuses corrupt cache")
        require(ui.enabled(rw.RUN) and not ui.enabled(rw.RESUME)
                and not ui.enabled(rw.SAVE_WINDOWS), "Corruption changed ordinary run availability")
    refused = command(exe, "--recognition-resume", root, ID, 3, model)
    require("checkpoint-error=refused;next=explicit-fresh-run\n" in refused
            and "status=failed\n" in refused and "source=computed" not in refused
            and snapshot(cache) == damaged, "Corrupt checkpoint silently recalculated")
    require(silence.read_bytes() == source, "Source audio changed")
    print("M1_BASIC_PITCH_CHECKPOINT_PASS actual pinned silence, zero recomputed windows, tamper refusal")
    return {"passed": True, "computed_windows": 1, "restored_windows": 1,
            "recomputed_windows": 0, "tamper_refused": True,
            "cache_sha256": digest(original), "source_unchanged": True,
            "ui_new_and_resume": True, "ui_tamper_refused": True}


def dettato_ui_probe(exe, queue, neon, frames):
    # No trained weights are present. Exercise the actual Windows controls,
    # native WAV plan and immutable queue, not a substitute inference model.
    from recognition_window import Window
    import recognition_window as rw
    root = queue.with_name("Native-dettato-ui")
    wav = root.with_name("Native-dettato-ui-48k.wav")
    missing = root.with_name("Native-dettato-models-absent")
    missing.mkdir()
    with wave.open(str(wav), "wb") as audio:
        audio.setnchannels(1)
        audio.setsampwidth(2)
        audio.setframerate(48000)
        audio.writeframes(b"\0" * 96000)
    source = wav.read_bytes()
    input_sha = digest(source)
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.set(rw.MODEL, missing)
        ui.set(rw.WAV, wav)
        ui.click(rw.INIT_DETTATO)
        ui.wait(lambda: ui.enabled(rw.PLAN)
                and "Dettato (эксперимент)" in ui.text(201), "Explicit Dettato queue")
        require("четырёх" in ui.text(203), "Wrong model input label")
        plan = command(exe, "--recognition-options-plan", root, wav, "0", "end", DETTATO_DEFAULT)
        approval = plan.split("plan.sha256=", 1)[1].strip()
        require(len(approval) == 64 and plan.count("plan.sha256=") == 1, "Explicit Dettato plan identity")
        job_id = approval[:32]
        geometry = ui.geometry()
        ui.click(rw.PLAN)
        ui.wait(lambda: ui.enabled(rw.ADD) and approval in ui.text(rw.STATUS),
                "48 kHz source verified")
        ui.click(rw.ADD)
        ui.expect_row(job_id, 1, "Ожидает запуска")
        require(not ui.enabled(rw.RESUME) and not ui.enabled(rw.SAVE_WINDOWS),
                "Unchecked cache controls enabled")
        ui.click(rw.CHECK_CACHE)
        ui.wait(lambda: ui.enabled(rw.SAVE_WINDOWS)
                and "сохранением сегментов" in ui.text(rw.STATUS), "Absent Dettato cache")
        captures = [ui.capture(frames / "recognition-dettato-queued.png")]
        ui.click(rw.SAVE_WINDOWS)
        ui.expect_row(job_id, 1, "Ошибка", 60)
        ui.wait(lambda: "Модели Dettato недоступны" in ui.text(rw.PROGRESS),
                "Missing weights reported without fallback")
    job = root / "jobs" / job_id
    require("engine=dettato-native\n" in (job / "job.manifest").read_text(encoding="utf-8"),
            "Queue selected the wrong engine")
    require(not (job / "attempts/00000001/transcription.mid").exists()
            and not (job / "dettato-checkpoints").exists(),
            "Missing weights produced data")
    # Independent canonical zero-track PNDTCHK1 fixture: valid serialization,
    # not model output. The real backend must verify all bytes and the UI
    # must route resume to Dettato, which still requires pinned weights.
    cache = job / "dettato-checkpoints"
    cache.mkdir()
    model_lock = "c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605"
    manifest = (
        "PIANINO-DETTATO-CHECKPOINTS-1\n"
        "algorithm=dettato-native-segments-v1\nversion=3.18.7\n"
        "platform=windows/x86_64\nprofile=release\n"
        f"job.sha256={digest((job / 'job.manifest').read_bytes())}\n"
        f"source.sha256={input_sha}\nmodels.lock.sha256={model_lock}\n"
        "rate=48000\noriginal.rate=48000\nsamples=48000\nsegments=1\n"
        "layout=context-tracks-f64le\n"
    ).encode("utf-8")
    (cache / "dettato-checkpoints.manifest").write_bytes(manifest)
    pcm = hashlib.sha256(b"PNDT-PCM-F32LE-65536-1" + struct.pack("<Q", 48000)
                         + hashlib.sha256(bytes(48000 * 4)).digest()).digest()
    payload = struct.pack("<d7IBd", 0.0, *([0] * 7), 0, 0.0)
    block = cache / "segment-000000.pchk"
    data = (b"PNDTCHK1" + hashlib.sha256(manifest).digest() + struct.pack("<I", 0)
            + pcm + hashlib.sha256(payload).digest() + payload)
    block.write_bytes(data)
    before = snapshot(cache)
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.set(rw.MODEL, missing)
        ui.click(rw.CONNECT)
        ui.expect_row(job_id, 1, "Ошибка")
        require("Dettato" in ui.text(201), "Engine lost after restart")
        ui.click(rw.RETRY)
        ui.expect_row(job_id, 2, "Ожидает запуска")
        require(not ui.enabled(rw.RESUME), "Resume inherited stale confirmation")
        ui.click(rw.CHECK_CACHE)
        ui.wait(lambda: ui.enabled(rw.RESUME)
                and "Контрольные точки проверены: 1/1." in ui.text(rw.STATUS),
                "Verified Dettato segment after reopening")
        require(not ui.enabled(rw.SAVE_WINDOWS), "Existing segment could be overwritten")
        captures.append(ui.capture(frames / "recognition-dettato-cache.png"))
        ui.click(rw.RESUME)
        ui.expect_row(job_id, 2, "Ошибка", 60)
        ui.wait(lambda: "Модели Dettato недоступны" in ui.text(rw.PROGRESS),
                "Resume still requires verified original weights")
    require(snapshot(cache) == before, "Resume changed preserved fixture")
    block.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
    damaged = snapshot(cache)
    with Window(neon) as ui:
        ui.set(rw.ROOT, root)
        ui.set(rw.MODEL, missing)
        ui.click(rw.CONNECT)
        ui.expect_row(job_id, 2, "Ошибка")
        ui.click(rw.RETRY)
        ui.expect_row(job_id, 3, "Ожидает запуска")
        ui.click(rw.CHECK_CACHE)
        ui.wait(lambda: "недоступны или повреждены" in ui.text(rw.STATUS),
                "Damaged Dettato block refused")
        require(ui.enabled(rw.RUN) and not ui.enabled(rw.RESUME)
                and not ui.enabled(rw.SAVE_WINDOWS), "Invalid cache enabled a resume")
        ui.click(rw.CANCEL)
        ui.expect_row(job_id, 3, "Отменено")
    require(snapshot(cache) == damaged and wav.read_bytes() == source,
            "Corruption check modified preserved bytes")
    require(not list(job.glob("attempts/*/transcription.mid")),
            "Missing weights must not create MIDI")
    print("M1_DETTATO_WINDOW_PASS explicit engine, 48 kHz, verified synthetic receipt, reopen/retry, missing weights and tamper refusal")
    return {"passed": True, "geometry": geometry, "native_rate": 48000,
            "synthetic_receipt": True, "real_model_inference": False,
            "restart_and_retry": True, "missing_weights_refused": True,
            "tamper_refused": True, "no_midi": True, "closed_cleanly": True,
            "neon_sha256": digest(neon.read_bytes()), "worker_sha256": digest(exe.read_bytes()),
            "source_sha256": input_sha, "checkpoint_sha256": digest(data), "captures": captures}


def run(exe, model, wav, expected, queue, output, ui=None, neon=None):
    source = wav.read_bytes()
    fixture = expected.read_bytes()
    input_sha = digest(source)
    job_id = ID
    if ui:
        import recognition_window as rw
        ui.set(rw.ROOT, queue)
        ui.set(rw.MODEL, model)
        ui.set(rw.WAV, wav)
        ui.click(rw.INIT)
        ui.wait(lambda: ui.enabled(rw.PLAN), "new isolated queue connected")
        explicit_plan = command(exe, "--recognition-options-plan", queue, wav, "0", "end", BASIC_DEFAULT)
        approval = explicit_plan.split("plan.sha256=", 1)[1].strip()
        require(len(approval) == 64 and explicit_plan.count("plan.sha256=") == 1, "Explicit BP plan identity")
        job_id = approval[:32]
        geometry = ui.geometry()
        ui.set(rw.ROOT, queue.with_name("not-connected"))
        require(not ui.enabled(rw.PLAN) and not ui.enabled(rw.REFRESH),
                "Edited root still enabled previous queue writes")
        ui.set(rw.ROOT, queue)
        ui.click(rw.PLAN)
        ui.wait(lambda: ui.enabled(rw.ADD) and approval in ui.text(rw.STATUS),
                "confirmed WAV proposal")
        ui.set(rw.WAV, wav.with_name("different.wav"))
        require(not ui.enabled(rw.ADD), "Changed WAV still enabled stale confirmation")
        ui.set(rw.WAV, wav)
    else:
        command(exe, "--recognition-init", queue)
    plan = command(exe, "--recognition-plan", queue, wav)
    require(f"input.sha256={input_sha}\n" in plan and "writes=none\n" in plan, "Wrong source proposal")
    command(exe, "--recognition-add", queue, job_id, wav, "0" * 64, code=3)
    require(not list((queue / "jobs").iterdir()), "Wrong SHA wrote a task")
    if ui:
        ui.click(rw.ADD)
        ui.expect_row(job_id, 1, "Ожидает запуска")
        captures = [ui.capture(output.parent / "recognition-queued.png")]
    else:
        command(exe, "--recognition-add", queue, job_id, wav, input_sha)
    command(exe, "--recognition-add", queue, OTHER, wav, input_sha, code=3)
    job = queue / "jobs" / job_id
    require((job / "input.wav").read_bytes() == source, "Input snapshot differs")
    queued = command(exe, "--recognition-list", queue)
    require(f"job={job_id};attempt=1;status=queued;current=true\n" in queued, "Missing queued state")
    first = job / "attempts/00000001"
    require(not (first / "started.manifest").exists(), "Automatic inference started")
    if ui:
        ui.click(rw.CANCEL)
        ui.expect_row(job_id, 1, "Отменено")
    else:
        command(exe, "--recognition-cancel", queue, job_id, 1)
    command(exe, "--recognition-run", queue, job_id, 1, model, code=3)
    require(not (first / "transcription.mid").exists(), "Cancelled attempt published MIDI")
    if ui:
        ui.click(rw.RETRY)
        ui.expect_row(job_id, 2, "Ожидает запуска")
        require(not ui.enabled(rw.VERIFY) and not ui.enabled(rw.EXPORT),
                "Unstarted job enabled result operations")
    else:
        command(exe, "--recognition-retry", queue, job_id, 1)
    command(exe, "--recognition-run", queue, job_id, 1, model, code=3)
    before = snapshot(first)
    final_attempt = 2
    interrupted = None
    if ui:
        # Terminate a real CLI worker only after at least one activation
        # window has been durably published. Resume the same computation
        # through the GUI; no second full P06 inference is needed.
        attempt = job / "attempts/00000002"
        cache = job / "basic-pitch-checkpoints"
        first_window = cache / "window-000000.pchk"
        proc = subprocess.Popen([str(exe), "--recognition-run-checkpoint", str(queue),
                                 job_id, "2", str(model)],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            deadline = time.monotonic() + 60
            while not first_window.exists():
                require(proc.poll() is None and time.monotonic() < deadline,
                        "External worker did not publish its first window")
                time.sleep(.005)
            require((attempt / "started.manifest").exists() and proc.poll() is None,
                    "External worker exited before interruption")
            proc.kill()
            proc.wait(timeout=10)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=10)
        require(not (attempt / "outcome.manifest").exists()
                and not (attempt / "transcription.mid").exists(),
                "Interrupted worker published a terminal result")
        saved = snapshot(cache)
        restored_windows = len(list(cache.glob("window-*.pchk")))
        require(1 <= restored_windows < 7, "Interruption did not leave a partial P06 cache")
        ui.click(rw.REFRESH)
        ui.expect_row(job_id, 2, "Запущено или прервано")
        require(not ui.enabled(rw.RETRY) and not ui.enabled(rw.RUN),
                "Interrupted attempt could silently restart")
        require("Прогресс доступен только" in ui.text(rw.PROGRESS),
                "External disk state incorrectly claimed local progress")
        ui.click(rw.RECOVER)
        ui.expect_row(job_id, 2, "Прервано")
        require((attempt / "recovered.manifest").exists(),
                "Explicit GUI recovery did not publish receipt")
        interrupted = snapshot(attempt)
        ui.click(rw.RETRY)
        ui.expect_row(job_id, 3, "Ожидает запуска")
        require(not ui.enabled(rw.RESUME) and not ui.enabled(rw.SAVE_WINDOWS),
                "New attempt inherited an unchecked cache")
        ui.click(rw.CHECK_CACHE)
        ui.wait(lambda: ui.enabled(rw.RESUME)
                and f"Контрольные точки проверены: {restored_windows}/7." in ui.text(rw.STATUS),
                "Partial musical cache verified by window")
        require(not ui.enabled(rw.SAVE_WINDOWS), "Existing musical cache could be overwritten")
        final_attempt = 3
    # Detach the source name before inference. The worker reads only the
    # explicitly committed WAV image. Restore the fixture for other tests.
    hidden = wav.with_name("PN_PRIVATE_SOURCE-detached.wav")
    require(not hidden.exists(), "Occupied fixture path")
    wav.rename(hidden)
    try:
        if ui:
            ui.click(rw.RESUME)
            ui.expect_row(job_id, final_attempt, "Готово · нужна проверка", 180)
            ui.wait(lambda: ui.enabled(rw.VERIFY), "worker terminated and current result available")
            require(not ui.enabled(rw.RUN) and not ui.enabled(rw.EXPORT),
                    "Ready result enabled run or unverified export")
            result = command(exe, "--recognition-list", queue)
            require(f"job={job_id};attempt={final_attempt};status=ready;current=true\n" in result,
                    "Window did not publish the real model result")
        else:
            result = command(exe, "--recognition-run", queue, job_id, final_attempt, model)
            require("status=ready\n" in result, "Reference inference failed")
    finally:
        hidden.rename(wav)
    if ui:
        with wave.open(io.BytesIO(source), "rb") as wav_file:
            step = wav_file.getframerate() // 22050
            samples = (wav_file.getnframes() + step - 1) // step
        windows = (samples + 36164 - 1) // 36164
        expected_progress = (f"Окна модели: {windows}/{windows} · из кэша: "
                             f"{restored_windows} · новых: {windows - restored_windows}")
        ui.wait(lambda: ui.text(rw.PROGRESS) == expected_progress,
                "Actual restored/computed window counts retained after exit")
        after = snapshot(cache)
        require(all(after.get(name) == value for name, value in saved.items()),
                "Resume changed previously committed or partial cache bytes")
        require(len(list(cache.glob("window-*.pchk"))) == windows,
                "Resume did not publish all activation windows")
        checked_cache = command(exe, "--recognition-checkpoints", queue, job_id, final_attempt)
        require(f"windows.completed={windows}\n" in checked_cache,
                "Full musical cache not independently verified")
    second = job / f"attempts/{final_attempt:08}"
    midi = second / "transcription.mid"
    actual = midi.read_bytes()
    require(actual == fixture, "Queued model MIDI differs from pinned reference")
    if ui:
        ui.click(rw.VERIFY)
        ui.wait(lambda: ui.enabled(rw.EXPORT) and digest(actual) in ui.text(rw.STATUS),
                "verified actual MIDI")
        captures.append(ui.capture(output.parent / "recognition-ready.png"))
    checked = command(exe, "--recognition-check-result", queue, job_id, final_attempt)
    require("status=verified\n" in checked and "notes=53\n" in checked and
            f"result.sha256={digest(actual)}\n" in checked, "Wrong verified result")
    marker = (second / "outcome.manifest").read_text(encoding="utf-8")
    require(f"result.sha256={digest(actual)}\n" in marker and
            f"job.sha256={digest((job / 'job.manifest').read_bytes())}\n" in marker and
            f"attempt={final_attempt}\n" in marker and "status=ready\n" in marker,
            "Outcome not bound to immutable job")
    state = snapshot(queue)
    command(exe, "--recognition-run", queue, job_id, final_attempt, model, code=3)
    command(exe, "--recognition-retry", queue, job_id, final_attempt, code=3)
    command(exe, "--recognition-recover", queue, job_id, final_attempt, code=3)
    require(snapshot(queue) == state and snapshot(first) == before,
            "Terminal or earlier attempt was modified")
    if ui:
        require(snapshot(job / "attempts/00000002") == interrupted,
                "Recovered attempt was modified by subsequent inference")
    midi.write_bytes(actual[:-1] + bytes([actual[-1] ^ 1]))
    command(exe, "--recognition-check-result", queue, job_id, final_attempt, code=3)
    if ui:
        ui.click(rw.VERIFY)
        ui.wait(lambda: ui.enabled(rw.REFRESH) and not ui.enabled(rw.EXPORT)
                and not ui.enabled(rw.VERIFY), "tampered result refused by window")
    midi.write_bytes(actual)
    command(exe, "--recognition-check-result", queue, job_id, final_attempt)
    if ui:
        ui.click(rw.REFRESH)
        ui.click(rw.VERIFY)
        ui.wait(lambda: ui.enabled(rw.EXPORT) and digest(actual) in ui.text(rw.STATUS),
                "restored result reverified")
    exported = queue.with_name("Native-recognition-export")
    command(exe, "--recognition-export-result", queue, job_id, final_attempt, "0" * 64, exported, code=3)
    require(not exported.exists(), "Wrong result hash wrote an export")
    if ui:
        ui.set(rw.OUTPUT, exported)
        ui.click(rw.EXPORT)
        ui.wait(lambda: "Экспорт проверен." in ui.text(rw.STATUS),
                "detached verified export")
        ui.close()
    else:
        command(exe, "--recognition-export-result", queue, job_id, final_attempt, digest(actual), exported)
    receipt = digest((exported / "recognition-result.manifest").read_bytes())
    require(set(p.name for p in exported.iterdir()) ==
            {"job.manifest", "transcription.mid", "recognition-result.manifest"}, "Unexpected private attachment")
    command(exe, "--recognition-export-result", queue, job_id, final_attempt, digest(actual), exported, code=3)
    offline = queue.with_name("Native-recognition-offline")
    queue.rename(offline)
    try:
        checked = command(exe, "--recognition-check-export", exported, receipt)
        require("status=verified-export\n" in checked, "Detached export verification failed")
        with output.open("xb") as file:
            file.write((exported / "transcription.mid").read_bytes())
    finally:
        offline.rename(queue)
    require(output.read_bytes() == fixture and wav.read_bytes() == source, "Export or original source changed")
    print("M1_NATIVE_RECOGNITION_PASS exact pinned Basic Pitch MIDI, 53 notes, cancel/retry, detached input, tamper and no overwrite")
    proof = {"passed": True, "notes": 53, "source_sha256": input_sha, "job_id": job_id,
             "options": BASIC_DEFAULT if ui else None,
             "result_sha256": digest(actual), "attempts": final_attempt,
             "explicit_only": True, "detached_input": True,
             "stale_and_tamper_refused": True}
    if ui:
        proof["native_ui"] = {
            "passed": True, "closed_cleanly": True, "geometry": geometry,
            "clicks": ui.clicks, "neon_sha256": digest(neon.read_bytes()),
            "worker_sha256": digest(exe.read_bytes()),
            "exact_result": True, "auto_activation": False,
            "tamper_refused": True, "external_recovery": True,
            "inference_windows": windows, "captures": captures,
            "checkpoint_music": {"passed": True, "restored": restored_windows,
                                 "computed": windows - restored_windows,
                                 "total": windows, "preserved_prefix": True},
        }
        print("M1_RECOGNITION_WINDOW_PASS real controls, interrupted worker recovery, actual progress, pinned inference and detached export")
    return proof


def read_studio_session(path):
    """Independently read the app-written PNSTUD01; never manufacture a record."""
    data = path.read_bytes()
    require(41 <= len(data) <= 161 and data[:8] == b"PNSTUD01"
            and hashlib.sha256(data[:-32]).digest() == data[-32:],
            "Studio session signature, bounds or checksum differs")
    flags = data[8]
    require(1 <= flags <= 7 and (not flags & 4 or flags & 2), "Invalid Studio session flags")
    at = 9
    opened = None
    draft = None
    if flags & 1:
        require(at + 48 <= len(data) - 32, "Truncated Studio session choice")
        ident = struct.unpack_from("<Q", data, at)[0]
        opened = dict(id=ident, sha256=data[at + 8:at + 40].hex(),
                      frame=struct.unpack_from("<Q", data, at + 40)[0])
        require(ident > 0, "Zero Studio session ID")
        at += 48
    if flags & 2:
        require(at + 32 <= len(data) - 32, "Truncated Studio session pin")
        draft = dict(sha256=data[at:at + 32].hex(), link=None)
        at += 32
        if flags & 4:
            require(at + 40 <= len(data) - 32, "Truncated Studio session pin link")
            ident = struct.unpack_from("<Q", data, at)[0]
            require(ident > 0, "Zero Studio session pin ID")
            draft["link"] = dict(id=ident, sha256=data[at + 8:at + 40].hex())
            at += 40
    require(at == len(data) - 32, "Unexpected Studio session tail")
    return dict(opened=opened, draft=draft)


def studio_result_probe(neon, bank, queue, job_id, attempt, expected, frames):
    """Reuse the exact already-computed result; never launch inference here."""
    from recognition_window import HostedWindow
    import recognition_window as rw
    original = expected.read_bytes()
    result_hash = digest(original)
    immutable = snapshot(queue / "jobs")
    profile = queue.with_name("Native-recognition-studio-profile")
    staged = queue / "studio-results" / f"{job_id}-{attempt}-{result_hash}"
    observations = []
    projects = queue / "studio-projects" / staged.name
    working = []

    def collect_copy():
        copies = sorted(projects.glob("open-*/transcription.mid"))
        require(len(copies) == len(working) + 1 and copies[:-1] == working,
                "Open did not create one new independent working source")
        require(all(path.read_bytes() == original for path in copies),
                "Working source differs from the exact recognized MIDI")
        working.append(copies[-1])
    with HostedWindow(neon, bank, profile) as ui:
        first = ui.hwnd
        ui.open_queue()
        require(ui.hwnd == first, "Repeated Home command created a second queue")
        ui.close_queue()
        require(ui.metric(315) == 1, "Closing the queue replaced the empty Studio")
        ui.open_queue()
        ui.set(rw.ROOT, queue)
        ui.click(rw.CONNECT)
        ui.expect_row(job_id, attempt, "Готово · нужна проверка")
        require(not ui.enabled(rw.OPEN_STUDIO), "Opening enabled before exact result verification")
        ui.click(rw.VERIFY)
        ui.wait(lambda: ui.enabled(rw.OPEN_STUDIO) and result_hash in ui.text(rw.STATUS),
                "verified result may open")
        geometry = ui.geometry()
        captures = [ui.capture(frames / "recognition-studio-ready.png")]
        for count in (1, 2):
            before = snapshot(staged) if staged.exists() else None
            ui.click(rw.OPEN_STUDIO)
            ui.wait(lambda: ui.metric(692) == count and ui.metric(697) == 1
                    and ui.source_hash() == result_hash, "exact result installed in current Studio")
            state = dict(installed=ui.metric(692), active=ui.metric(690), worker=ui.metric(691),
                         kind=ui.metric(695), terminal=ui.metric(697), home=ui.metric(315),
                         notes=ui.metric(70), frame=ui.metric(0), audition=ui.metric(43))
            require(state == dict(installed=count, active=0, worker=0, kind=1, terminal=1,
                                  home=0, notes=53, frame=0, audition=0),
                    "Result opening changed playback or document identity")
            observations.append(state)
            collect_copy()
            require((staged / "transcription.mid").read_bytes() == original,
                    "Studio staging changed the recognized MIDI")
            require(set(p.name for p in staged.iterdir()) ==
                    {"job.manifest", "transcription.mid", "recognition-result.manifest"},
                    "Studio staging attached unrelated data")
            if before is not None:
                require(snapshot(staged) == before, "Repeated opening rewrote the immutable staging")
        staged_before = snapshot(staged)
        ui.wait(lambda: rw.foreground_window() == ui.main and rw.is_visible(ui.main),
                "visible foreground Studio result")
        captures.append(ui.capture_studio(frames / "recognition-studio-opened.png"))
        # Real ordinary editor commands create a dirty note, not an injected
        # state. Opening another result must not discard it or start a loader.
        ui.tap(0x45)
        ui.wait(lambda: ui.metric(30) == 1, "notes view opened")
        ui.tap(13)
        ui.wait(lambda: ui.metric(30) == 2, "note editor opened")
        ui.tap(0x56)
        ui.tap(13)
        ui.wait(lambda: ui.metric(30) == 1 and ui.metric(42) > 0, "real note edit applied")
        ui.tap(27)
        ui.wait(lambda: ui.metric(30) == 0, "dirty score returned to Studio")
        edits = ui.metric(42)
        velocity = ui.metric(33)
        ui.click(rw.OPEN_STUDIO)
        ui.wait(lambda: "Остались правки" in ui.text(rw.STATUS), "dirty score replacement refused")
        collect_copy()
        require(ui.metric(692) == 2 and ui.metric(42) == edits and ui.metric(33) == velocity
                and ui.metric(690) == 0 and ui.metric(0) == 0,
                "Refused opening changed the existing edits or playback")
        captures.append(ui.capture(frames / "recognition-studio-edits-preserved.png"))
        # Explicit ordinary Save writes beside the editable project target,
        # leaving the detached source inventory and all queue attempts intact.
        ui.tap(0x45)
        ui.wait(lambda: ui.metric(30) == 1, "notes reopened for Save")
        project = working[1].with_suffix(".pianino")
        ui.tap(0x53)
        ui.wait(lambda: ui.metric(37) == 1 and project.exists(), "edited project saved separately")
        saved_project = project.read_bytes()
        ui.tap(27)
        ui.click(rw.OPEN_STUDIO)
        ui.wait(lambda: ui.metric(692) == 3 and ui.metric(697) == 1
                and ui.source_hash() == result_hash, "original reopened after separate Save")
        state = dict(installed=ui.metric(692), active=ui.metric(690), worker=ui.metric(691),
                     kind=ui.metric(695), terminal=ui.metric(697), home=ui.metric(315),
                     notes=ui.metric(70), frame=ui.metric(0), audition=ui.metric(43))
        require(state == dict(installed=3, active=0, worker=0, kind=1, terminal=1,
                              home=0, notes=53, frame=0, audition=0)
                and ui.metric(42) == 0 and project.read_bytes() == saved_project,
                "Opening overwrote the saved edit or changed playback")
        observations.append(state)
        collect_copy()
        # The next explicit Open owns another real source file. It can be
        # edited and saved again without overwriting the earlier .pianino.
        second_project = working[-1].with_suffix(".pianino")
        ui.tap(0x45)
        ui.wait(lambda: ui.metric(30) == 1, "second notes view opened")
        ui.tap(13)
        ui.wait(lambda: ui.metric(30) == 2, "second note editor opened")
        ui.tap(0x56)
        ui.tap(0x56)
        ui.tap(13)
        ui.wait(lambda: ui.metric(30) == 1 and ui.metric(42) > 0, "second real edit applied")
        ui.tap(0x53)
        ui.wait(lambda: ui.metric(37) == 1 and second_project.exists(), "reopened result saved separately again")
        require(second_project != project and second_project.read_bytes() != saved_project
                and project.read_bytes() == saved_project,
                "Second Save overwrote the first edit or reused its target")
        ui.tap(27)
        ui.close_queue()
        require(ui.metric(692) == 3, "Closing the queue replaced the parent document")
        # File Save does not silently add a library entry. The ordinary
        # explicit SaveStudio command is the route to a resumable Choice.
        library = ui.library
        session_path = library / "studio.pns"
        prior = read_studio_session(session_path)
        expected_pin = dict(sha256=digest(saved_project), link=None)
        require(prior == dict(opened=None, draft=expected_pin),
                "Earlier Switch pin did not retain the first saved project")
        ui.open_music(frames / "recognition-studio-pointer")
        require(ui.metric(191) == 0 and ui.metric(278) == 0 and ui.metric(280) == 0,
                "File Save silently added or linked a library record")
        ui.click_main(760, 130)  # Ordinary «Действия…».
        ui.wait(lambda: ui.metric(261) == 1, "library actions opened")
        before_confirmation = snapshot(library)
        ui.click_main(720, 32)  # Ordinary «Из студии…».
        ui.wait(lambda: ui.metric(277) == 1, "explicit library Save confirmation")
        require(ui.metric(280) == 0 and snapshot(library) == before_confirmation,
                "Library Save published before confirmation")
        ui.click_main(720, 32)  # Ordinary «Подтвердить».
        ui.wait(lambda: ui.metric(280) == 1 and ui.metric(198) == 0,
                "exact edited project saved into My music")
        require(ui.metric(197) == 0 and ui.metric(278) == 1 and ui.metric(279) == 1
                and ui.state() == "Ready" and ui.metric(0) == 0 and ui.metric(43) == 0,
                "Explicit library Save failed or changed playback")
        saved_library = list(library.glob("*.pianino"))
        require(len(saved_library) == 1 and saved_library[0].read_bytes() == second_project.read_bytes()
                and read_studio_session(session_path) == prior,
                "Library snapshot lost edits or changed the previous session pin")
        ui.tap(27)  # Leave actions, then return to the unchanged Studio.
        ui.tap(27)
        ui.wait(lambda: ui.metric(190) == 0, "saved project returned from My music")
        first_pid = ui.process.pid
    # Close writes the ordinary library Choice and keeps the prior Switch pin.
    saved_choice = dict(id=1, sha256=digest(second_project.read_bytes()), frame=0)
    session_readback = read_studio_session(session_path)
    require(session_readback == dict(opened=saved_choice, draft=expected_pin),
            "Close did not publish the saved edited Choice or replaced the prior pin")
    library_before_resume = snapshot(library)
    retained_projects = (project.read_bytes(), second_project.read_bytes())
    with HostedWindow(neon, bank, profile, open_queue=False) as resumed:
        require(resumed.process.pid != first_pid and resumed.library == library
                and resumed.metric(315) == 1 and resumed.metric(286) == 0
                and resumed.state() == "Ready" and resumed.metric(0) == 0,
                "Relaunch did not start a separate, silent Home in the same profile")
        resumed.open_music(frames / "recognition-studio-pointer")
        resumed.click_main(320, 32)  # The real «Сеанс» button.
        resumed.wait(lambda: resumed.metric(281) == 1, "explicit saved session shown")
        require(resumed.metric(282) == 1 and resumed.metric(283) == 0
                and resumed.metric(284) == 1 and resumed.metric(285) == 0,
                "Displayed saved Choice or previous draft differs")
        width, _ = resumed.logical_size()
        resumed.click_main(width - 163, 194)  # The real «Продолжить» button.
        resumed.wait(lambda: resumed.metric(190) == 0 and resumed.metric(692) == 1
                     and resumed.metric(697) == 1, "saved edited Choice continued")
        resumed_state = dict(installed=resumed.metric(692), active=resumed.metric(690),
                             worker=resumed.metric(691), kind=resumed.metric(695),
                             terminal=resumed.metric(697), home=resumed.metric(315),
                             notes=resumed.metric(70), frame=resumed.metric(0),
                             audition=resumed.metric(43), edits=resumed.metric(42),
                             velocity=resumed.metric(33), saved=resumed.metric(37),
                             linked=resumed.metric(286), transport=resumed.state())
        require(resumed_state == dict(installed=1, active=0, worker=0, kind=5, terminal=1,
                                      home=0, notes=53, frame=0, audition=0, edits=1,
                                      velocity=82, saved=1, linked=1, transport="Ready")
                and resumed.source_hash() == result_hash,
                "Continue lost the saved edit, source identity or silent transport")
        resumed.wait(lambda: rw.foreground_window() == resumed.main and rw.is_visible(resumed.main),
                     "visible foreground resumed Studio")
        captures.append(resumed.capture_studio(frames / "recognition-studio-resumed.png"))
    require(snapshot(library) == library_before_resume
            and (project.read_bytes(), second_project.read_bytes()) == retained_projects
            and read_studio_session(session_path) == session_readback,
            "Continuing changed the saved library, prior pin or either working project")
    require(snapshot(queue / "jobs") == immutable, "Opening or repeating changed queue attempts")
    require(snapshot(staged) == staged_before,
            "Editing in Studio rewrote the immutable recognition result")
    source_proof = frames / "recognition-studio-source"
    source_proof.mkdir()
    for name in ("job.manifest", "transcription.mid", "recognition-result.manifest"):
        shutil.copyfile(staged / name, source_proof / name)
    project_files = {}
    for name, source in (("recognition-studio-project-first.pianino", project),
                         ("recognition-studio-project-second.pianino", second_project)):
        shutil.copyfile(source, frames / name)
        project_files[name] = digest((frames / name).read_bytes())
    session_files = {}
    for name, source in (("recognition-studio-library.pianino", saved_library[0]),
                         ("recognition-studio-session.pns", session_path)):
        shutil.copyfile(source, frames / name)
        session_files[name] = digest((frames / name).read_bytes())
    session_proof = dict(explicit_library_save=True, confirmation_required=True, restarted=True,
                         same_profile=True, saved_edits_restored=True, prior_pin_preserved=True,
                         retained_projects=True, auto_playback=False, clean_exit=True,
                         choice=saved_choice, prior_pin=expected_pin, readback=session_readback,
                         snapshot=resumed_state, files=session_files)
    print("T18_RESULT_STUDIO_PASS exact owned result, same process/profile, repeat without inference, dirty-score refusal, explicit library Save/Close/Continue, no autoplay")
    return dict(schema="pianino.recognition-studio.v1", passed=True, additional_inference=0, same_process=True, isolated_profile=True,
                neon_sha256=digest(neon.read_bytes()), bank_sha256=digest(bank.read_bytes()),
                worker_sha256=digest(neon.with_name("pianino-profile.exe").read_bytes()),
                project_files=project_files, saved_project_preserved=True, repeated_save=True,
                working_copies=len(working), working_midi_sha256=[digest(path.read_bytes()) for path in working],
                foreground_result=True, source_files={p.name: digest(p.read_bytes()) for p in source_proof.iterdir()},
                result_sha256=result_hash, attempts_preserved=True, staging_preserved=True,
                repeat_reused=True, dirty_score_preserved=True, auto_playback=False,
                queue_close_kept_studio=True, clean_exit=True, geometry=geometry,
                snapshots=observations, captures=captures, session=session_proof)


if __name__ == "__main__":
    paths = [Path(p).resolve() for p in sys.argv[1:]]
    if len(paths) not in (7, 8, 9):
        raise SystemExit("profile model wav expected queue output proof [neon [bank]]")
    exe, model, wav, expected, queue, output, proof = paths[:7]
    if len(paths) >= 8:
        from recognition_window import Window
        neon = paths[7]
        # Fail on geometry before running the expensive model. These are
        # real controls and font metrics, not a claim about changing the
        # physical DPI of the runner's monitor.
        import recognition_window as rw
        previews = []
        for dpi in (96, 120, 144):
            with Window(neon, layout_dpi=dpi) as preview:
                geo = preview.geometry()
                preview.click(rw.INIT)
                require("Стенд масштаба" in preview.text(rw.STATUS),
                        "Layout preview accepted a write operation")
                previews.append(geo)
        print("M1_RECOGNITION_LAYOUT_PASS 96/120/144 read-only previews")
        with Window(neon) as ui:
            result = run(exe, model, wav, expected, queue, output, ui, neon)
        result["native_ui"]["layout_previews"] = previews
        if len(paths) == 9:
            result["studio_result"] = studio_result_probe(
                neon, paths[8], queue, result["job_id"],
                result["attempts"], expected, proof.parent)
            from recognition_options_window import probe as options_probe
            result["options_probe"] = options_probe(
                neon, exe, paths[8], model, queue, result["job_id"], proof.parent)
        print("M1_RECOGNITION_NEON_PASS native frames and 96/120/144 layout previews")
        result["checkpoint_probe"] = checkpoint_probe(exe, model, queue, neon)
        result["dettato_ui_probe"] = dettato_ui_probe(exe, queue, neon, proof.parent)
        result["selected_input_probe"] = selected_input_probe(exe, neon, queue, proof.parent)
        from recognition_audio_window import probe as compressed_input_probe
        result["compressed_input_probe"] = compressed_input_probe(exe, neon, proof.parent)
    else:
        result = run(exe, model, wav, expected, queue, output)
    with proof.open("x", encoding="utf-8") as file:
        json.dump(result, file, indent=2)
        file.write("\n")
