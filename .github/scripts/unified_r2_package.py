"""Build and read a limited R2 Portable without weakening the full M0 contract.

Only immutable assets come from C4. Both executable paths are outputs of the
current frozen Rust build. The ordinary fifteen-file reader remains unchanged.
"""
from __future__ import annotations

import argparse
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import zipfile

import retained_c4 as retained

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "Release3187Package"))
import rust_contract as contract

PIN = "rust/baseline/unified-r2-assets.json"
PACKAGE = "Pianino_Studio_3.18.7_R2_Portable.zip"
APPROVAL = "706fba1d903b14a6625b0e4c093715c40c825356"
PROOF_FILES = (
    PIN, ".github/scripts/unified_r2_package.py", ".github/scripts/unified_r2_download.js", ".github/scripts/retained_c4.py",
    ".github/workflows/pianino-unified-r2.yml", "Release3187Package/rust_contract.py",
    ".github/workflows/pianino-c9.yml", ".github/scripts/c9_retained_inputs.py",
    ".github/scripts/test_c9_retained_inputs.py", "rust/fixtures/neon-etude.mid",
    "rust/baseline/tools/unified_r2_window.py", "rust/baseline/tools/unified_r2_receipt.py",
    "rust/baseline/tools/test_unified_r2_receipt.py", "rust/baseline/tools/test_unified_r2_timing.py",
    "rust/baseline/tools/fixtures/.gitattributes",
    "rust/baseline/tools/fixtures/c9-assist-native-response.json",
    "rust/baseline/tools/fixtures/c10-g01-manual-native.json",
    "rust/baseline/tools/fixtures/c10-g01-storage-native.json",
    "rust/baseline/tools/unified_r2_assist_probe.py", "rust/baseline/tools/test_unified_r2_assist_probe.py",
    "rust/baseline/tools/unified_r2_midi_probe.py", "rust/baseline/tools/test_unified_r2_midi_probe.py",
    "rust/crates/neon/src/bin/assist_native_probe.rs", "rust/crates/neon/src/bin/assist_native_probe/windows.rs",
    "rust/crates/neon/src/bin/assist_native_probe/fixture.rs",
    "rust/crates/neon/src/bin/assist_native_probe/midi.rs",
    "rust/baseline/tools/unified_r2_display.py", "rust/baseline/tools/test_unified_r2_display.py", "rust/fixtures/assist-next-level.hex",
    "rust/fixtures/game-assist-short-bass.hex",
    "rust/baseline/fixtures/unified-r2-skill.json", "rust/baseline/tools/library_dialog.ps1",
    "rust/baseline/tools/accessibility_client.ps1", "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/accessibility_window.py", "rust/baseline/tools/assist_owner_window.py",
    "rust/baseline/tools/assist_owner_receipt.py", "rust/baseline/tools/attempt_review_window.py",
    "rust/baseline/tools/attempt_review_receipt.py", "rust/baseline/tools/desktop_settings_window.py",
    "rust/baseline/tools/browser_window.py", "rust/baseline/tools/browser_receipt.py",
    "rust/baseline/tools/manual_feedback_window.py", "rust/baseline/tools/playback_repeat_receipt.py",
    "rust/baseline/tools/unified_r2_compact_receipt.py", "rust/baseline/tools/test_unified_r2_compact.py",
    "rust/baseline/tools/test_compact_library_scope.py",
)
need, digest, parse = retained.need, retained.digest, retained.parse


def binding(commit):
    retained.identity(commit, 40)
    need(retained.git(ROOT, "rev-parse", "HEAD").decode().strip() == commit, "R2 checkout is not the requested commit")
    tree = retained.git(ROOT, "rev-parse", commit + "^{tree}").decode().strip()
    source = retained.source_files(ROOT, commit, PROOF_FILES)
    return dict(schema="pianino.unified-r2.source.v1", commit=commit, tree=tree,
                design_revision="unified-r2", design_approval_commit=APPROVAL, files=source)


def readme(commit):
    return ("Pianino Studio 3.18.7 Rust — R2, кандидат для ручной проверки\n\n"
            "Распакуйте архив в отдельную новую папку и запустите Pianino_Studio.exe.\n"
            "Для первого запуска MIDI, модели распознавания и прежняя установка не нужны.\n"
            "Добавьте собственную короткую композицию через библиотеку.\n"
            "На главной доступны автоматический, полуавтоматический и ручной режимы.\n"
            "Обучение содержит оценку, упражнения, разбор и повтор.\n"
            "Выбор режима и переход по меню сами по себе не начинают воспроизведение.\n\n"
            "Это отдельный неподписанный кандидат R2; обновление прежней установки не выполняется.\n"
            "Обычный профиль приложения сохраняется в LocalAppData/PianinoStudio/NeonPreview.\n"
            "Игровой Assist открывается кнопкой параметров полуавтоматического режима.\n"
            "Нужны измеренный профиль и виртуальная раскладка; музыка идёт в исходном темпе.\n"
            "Автоматические проверки включают маршрут R2 и собственные тестовые окна Windows.\n"
            "Полный M0, физические устройства, игра и полное ТЗ этим пакетом не объявлены принятыми.\n"
            "Исходный commit: " + commit + "\n").encode("utf-8")


def create(work, binaries, output, commit):
    closure = binding(commit)
    pin = retained.pins(parse((ROOT / PIN).read_bytes()))
    api = parse((work / "producer-api.json").read_bytes())
    retained.producer(api, pin, commit)
    original = retained.inspect_portable(retained.portable_bytes(work / "source-artifact.zip", pin), pin)
    need(not output.exists(), "R2 output must be a new directory")
    files = dict(original.files)
    for source, target in (("pianino-neon.exe", "Pianino_Studio.exe"),
                           ("pianino-profile.exe", "pianino-profile.exe")):
        raw = contract.bounded_file(binaries / source, contract.PAYLOAD_LIMITS[target])
        contract._pe(raw)
        files[target] = raw
    files["README_RU.txt"] = readme(commit)
    build = dict(version="3.18.7", commit=commit, source_tree=closure["tree"], unsigned=True,
                 ordinary_start_without_external_midi=True, dettato_real_model_accepted=False,
                 release_accepted=False, portable_schema=contract.CURRENT_SCHEMA,
                 exe_sha256=digest(files["Pianino_Studio.exe"]),
                 recognition_worker_sha256=digest(files["pianino-profile.exe"]),
                 bank_sha256=contract.BANK_SHA256, webview2_loader_sha256=contract.LOADER_SHA256,
                 font_assets={name: value["sha256"] for name, value in contract.FONT_ASSETS.items()},
                 design_revision="unified-r2", design_approval_commit=APPROVAL,
                 verification_scope="R2 focused native route; ordinary Rust matrix is separate",
                 full_m0_verified=False, full_tz_accepted=False, production_acceptance=False,
                 physical_input=False, physical_sound=False, physical_game=False,
                 immutable_asset_source=original.binding())
    files["build.json"] = contract.json_bytes(build)
    files["SHA256SUMS.txt"] = "".join(
        digest(files[name]) + "  " + name + "\n"
        for name in contract.PAYLOAD_LIMITS if name != "SHA256SUMS.txt").encode("ascii")
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=7) as archive:
        for name in contract.PAYLOAD_LIMITS:
            info = zipfile.ZipInfo(name, (2026, 12, 26, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16
            archive.writestr(info, files[name])
    raw = stream.getvalue()
    portable = contract.inspect_portable(raw, digest(raw), commit, contract.CURRENT_SCHEMA)
    output.mkdir(parents=True)
    (output / PACKAGE).write_bytes(raw)
    retained.write(output / "source-binding.json", closure)
    retained.write(output / "producer-api.json", api)
    retained.write(output / "package.json", dict(schema="pianino.unified-r2.package.v1",
        **portable.binding(), files=retained.expected_inventory(portable.files),
        design_approval_commit=APPROVAL, immutable_assets=original.binding(), full_m0_verified=False))
    bundle = output / "App"
    for name, data in portable.files.items():
        target = bundle / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    retained.write(output / "inventory-before.json", retained.inventory(bundle, portable.files))
    print(json.dumps(dict(portable=PACKAGE, commit=commit, bytes=len(raw), sha256=portable.sha256,
                          full_m0_verified=False)))


def packaged(output, commit):
    closure = binding(commit)
    need(parse((output / "source-binding.json").read_bytes()) == closure, "R2 source binding differs")
    pin = retained.pins(parse((ROOT / PIN).read_bytes()))
    retained.producer(parse((output / "producer-api.json").read_bytes()), pin, commit)
    manifest = parse((output / "package.json").read_bytes())
    need(manifest.get("schema") == "pianino.unified-r2.package.v1"
         and manifest.get("source_commit") == commit and manifest.get("full_m0_verified") is False
         and manifest.get("design_approval_commit") == APPROVAL, "R2 package scope/source changed")
    portable = contract.inspect_portable(contract.bounded_file(output / PACKAGE),
        manifest["portable_sha256"], commit, contract.CURRENT_SCHEMA)
    need(all(manifest.get(k) == v for k, v in portable.binding().items())
         and manifest["files"] == retained.expected_inventory(portable.files), "R2 package inventory differs")
    build = parse(portable.files["build.json"])
    need(build.get("source_tree") == closure["tree"] and build.get("design_revision") == "unified-r2"
         and build.get("design_approval_commit") == APPROVAL and build.get("full_m0_verified") is False
         and build.get("full_tz_accepted") is False and build.get("production_acceptance") is False
         and all(build.get(k) is False for k in ("physical_input", "physical_sound", "physical_game")),
         "R2 build misstates acceptance")
    expected = retained.expected_inventory(portable.files)
    need(parse((output / "inventory-before.json").read_bytes()) == expected, "R2 staged input differs")
    return portable


def run(output, commit):
    need(sys.platform == "win32", "R2 native route needs actual Windows")
    portable = packaged(output, commit)
    bundle = output / "App"
    retained.inventory(bundle, portable.files)
    command = [sys.executable, "-B", str(ROOT / "rust/baseline/tools/unified_r2_window.py"),
               str(bundle / "Pianino_Studio.exe"), str(bundle / "bank.bin"), str(output / "native"), commit]
    start, code = time.monotonic(), "not_started"
    try:
        with (output / "stdout.log").open("xb") as stdout, (output / "stderr.log").open("xb") as stderr:
            process = subprocess.Popen(command, cwd=ROOT, stdout=stdout, stderr=stderr,
                env=dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1"))
            try:
                code = process.wait(timeout=300)
            except subprocess.TimeoutExpired:
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               capture_output=True, timeout=15, check=False)
                process.wait(timeout=15)
                code = "timeout"
    finally:
        retained.write(output / "exit.json", dict(code=code, elapsed_ms=round((time.monotonic()-start)*1000)))
        retained.write(output / "inventory-after.json", retained.inventory(bundle, portable.files))
    need(code == 0, "R2 actual native route failed; original failure evidence retained")


def run_probe(output, binaries, commit):
    packaged(output, commit)
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from unified_r2_assist_probe import run as assist_run
    assist_run(output / "assist-probe", binaries / "assist_native_probe.exe", commit)


def run_compact(output, commit):
    need(sys.platform == "win32", "Compact library route needs actual Windows")
    packaged(output, commit)
    command = [sys.executable, "-B", str(ROOT / "rust/baseline/tools/manual_feedback_window.py"),
               str(output / PACKAGE), str(output / "compact-library"), commit, "--compact-library-only"]
    start, code = time.monotonic(), "not_started"
    try:
        with (output / "compact-stdout.log").open("xb") as stdout, (output / "compact-stderr.log").open("xb") as stderr:
            process = subprocess.Popen(command, cwd=ROOT, stdout=stdout, stderr=stderr,
                env=dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1"))
            try:
                code = process.wait(timeout=180)
            except subprocess.TimeoutExpired:
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               capture_output=True, timeout=15, check=False)
                process.wait(timeout=15)
                code = "timeout"
    finally:
        retained.write(output / "compact-exit.json", dict(code=code, elapsed_ms=round((time.monotonic()-start)*1000)))
    need(code == 0, "Compact library native route failed; preserve the original evidence")


def verify(output, commit):
    portable = packaged(output, commit)
    need(parse((output / "inventory-after.json").read_bytes()) == retained.expected_inventory(portable.files),
         "R2 application changed during native run")
    exit_row = parse((output / "exit.json").read_bytes())
    need(exit_row.get("code") == 0 and type(exit_row.get("code")) is int
         and type(exit_row.get("elapsed_ms")) is int and 0 < exit_row["elapsed_ms"] <= 320000,
         "R2 native process failed or timed out")
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from unified_r2_receipt import verify as native_verify
    from unified_r2_assist_probe import verify as assist_verify
    from unified_r2_midi_probe import verify as midi_verify
    from unified_r2_compact_receipt import verify as compact_verify
    native = native_verify(output / "native", portable, commit)
    assist = assist_verify(output / "assist-probe", commit)
    midi = midi_verify(output / "assist-probe", commit)
    compact_exit = parse((output / "compact-exit.json").read_bytes())
    need(type(compact_exit.get("code")) is int and compact_exit["code"] == 0
         and type(compact_exit.get("elapsed_ms")) is int and 0 < compact_exit["elapsed_ms"] <= 200000,
         "Compact library native process failed or timed out")
    compact = compact_verify(output / "compact-library", portable, commit)
    return dict(schema="pianino.unified-r2.readback.v1", passed=True, **portable.binding(),
                design_revision="unified-r2", design_approval_commit=APPROVAL, native=native, native_assist=assist,
                compact_library=compact, native_midi=midi,
                full_m0_verified=False, physical_input=False, physical_sound=False, physical_game=False,
                full_tz_accepted=False, production_acceptance=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("build", "run", "run-probe", "run-compact", "verify"))
    parser.add_argument("--commit", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--binary-dir", type=Path)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    if args.action == "build":
        need(args.work is not None and args.binary_dir is not None, "R2 build input paths required")
        create(args.work.resolve(), args.binary_dir.resolve(), args.output.resolve(), args.commit)
    elif args.action == "run":
        run(args.output.resolve(), args.commit)
    elif args.action == "run-probe":
        need(args.binary_dir is not None, "Assist native probe binary directory required")
        run_probe(args.output.resolve(), args.binary_dir.resolve(), args.commit)
    elif args.action == "run-compact":
        run_compact(args.output.resolve(), args.commit)
    else:
        need(args.report is not None, "R2 readback report path required")
        try:
            result = verify(args.output.resolve(), args.commit)
        except Exception as error:
            # Preserve the independent refusal itself even if capture stopped
            # before the first snapshot. The command still fails; a missing
            # report must not obscure the actual native failure with another
            # artifact-upload error on either OS.
            retained.write(args.report, dict(schema="pianino.unified-r2.readback.v1", passed=False,
                source_commit=args.commit, failure=dict(type=type(error).__name__, message=str(error)),
                full_m0_verified=False, physical_input=False, physical_sound=False, physical_game=False,
                full_tz_accepted=False, production_acceptance=False))
            raise
        retained.write(args.report, result)
        print(json.dumps(dict(passed=True, commit=args.commit, portable_sha256=result["portable_sha256"])))


if __name__ == "__main__":
    main()
