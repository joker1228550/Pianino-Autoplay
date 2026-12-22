#!/usr/bin/env python3
"""Read the bounded native model-management proof without running its binaries.

The public fixture is a test publisher only. This reader checks retained bytes,
command output, native-window observations and source/binary identity; it does
not treat an install receipt as a replacement for runtime authentication.
"""
import argparse
import copy
import io
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import zlib
import zipfile

from accessibility_receipt import parse_json, require

ROOT = Path(__file__).resolve().parents[3]
FIXTURE = ROOT / "rust/crates/neon/src/model_package/fixtures"
SCHEMA = "pianino.models.focused.v1"
ENGINE = "basic-pitch"
MODEL = "basic-pitch-icassp-2022.onnx"
MODEL_HASH = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
NO_PUBLISHER = "Ключ издателя моделей ещё не настроен в этой сборке."
SELECTED = "Проверенная модель выбрана в распознавании. Анализ не запущен."
IDS = tuple(range(101, 120)) + (201, 202, 203, 204, 205)
STAGES = ("planned", "installed", "selected", "corrupt", "repaired", "reselected",
          "rollback-refused", "rolled-back", "returned")
CASES = (("ordinary_plan", False), ("ordinary_runtime_anchor", False),
         ("plan", True), ("install", True), ("check", True),
         ("duplicate", False), ("stale", False), ("signature", False),
         ("payload", False), ("extra", False), ("cancel", False),
         ("corrupt", False), ("repair", True), ("recheck", True))
CASES += (("zip_ordinary", False), ("zip_plan_store", True), ("zip_plan_deflate", True),
          ("zip_stale", False), ("zip_repacked", False), ("zip_signature", False),
          ("zip_payload", False), ("zip_extra", False), ("zip_traversal", False),
          ("zip_cancel", False), ("zip_install_store", True), ("zip_check_store", True),
          ("zip_install_deflate", True), ("zip_duplicate", False), ("zip_corrupt", False),
          ("zip_repair", True), ("zip_recheck", True))
FALSE_FLAGS = ("production_acceptance", "inference", "physical_input",
               "physical_sound", "user_playlist", "network_acquisition")

TEST_RUNS = {
    "core": ([
        "model_package::archive::tests::model_archive_inventory_matches_every_authenticated_byte_and_no_extra_name",
        "model_package::archive::tests::model_zip_envelope_is_read_without_inflating_untrusted_payload",
        "model_package::publisher::manifest::tests::current_build_and_browser_payloads_have_separate_bounded_contract",
        "model_package::publisher::manifest::tests::exact_sets_select_a_schema_and_historical_six_needs_explicit_reading",
        "model_package::publisher::manifest::tests::fonts_require_exact_metadata_and_cannot_masquerade_as_legacy",
        "model_package::publisher::manifest::tests::independent_font_pins_include_licenses_and_provenance",
        "model_package::publisher::manifest::tests::schema_purpose_key_sequence_and_exact_bytes_are_not_interchangeable",
        "model_package::receipt::tests::archive_preview_requires_exact_container_identity_and_cannot_claim_installation",
        "model_package::receipt::tests::exact_receipt_rejects_trailing_or_injected_progress_status_and_paths",
        "model_package::channel::tests::signed_channel_receipt_is_canonical_and_does_not_invent_archive_size_or_activation",
        "model_package::channel::tests::channel_downgrade_and_same_sequence_conflict_are_distinct_from_repair",
        "model_package::selection::tests::exact_generation_switch_rollback_and_repeat_are_explicit",
        "model_package::selection::tests::stale_path_cross_engine_and_changed_identity_do_not_authorize_rollback",
        "model_package::selection::tests::a_package_preview_or_mismatched_path_is_not_an_installed_choice",
        "model_package::tests::actual_cng_signature_checks_exact_signed_fixture_and_changed_inputs",
        "model_package::tests::current_native_inventory_is_the_only_accepted_graph_set",
        "model_package::tests::signature_domain_version_purpose_and_canonical_bounds_are_strict",
        "model_package::tests::unsigned_runtime_keys_and_changed_repair_engine_cannot_authorize_a_package",
    ], []),
    "storage": (["plan::models::tests::" + name for name in (
        "cancellation_is_local_bounded_and_does_not_delete_other_files",
        "archive_generation_uses_verified_owned_members_and_same_ready_contract",
        "archive_cancellation_keeps_old_generation_and_never_publishes_partial_ready",
        "corruption_in_ready_generation_requires_new_verified_repair",
        "each_cancellation_boundary_keeps_old_generation_and_no_partial_ready",
        "new_generation_is_complete_verified_and_original_remains_byte_exact",
        "stale_sources_extra_files_wrong_journal_and_nested_targets_are_refused",
    )], []),
    "selection-store": (["model_selection_store::tests::" + name for name in (
        "independent_engine_histories_survive_restart_and_explicit_rollback",
        "stale_writer_and_invalid_rollback_do_not_overwrite_verified_choice",
        "corrupt_unknown_truncated_and_busy_files_are_preserved",
    )], []),
    "zip": (["model_zip::tests::" + name for name in (
        "model_zip_store_deflate_and_envelope_share_strict_transport",
        "model_zip_bounds_names_links_and_ambiguous_layout_fail_before_payload_decode",
    )], []),
    "supervisor": (["win::recognition::command::tests::" + name for name in (
        "cancelled_preparation_never_launches_a_companion",
        "native_preparation_timeout_reaps_its_owned_process",
        "link_pipe_separates_live_progress_from_the_exact_cancellation_error",
        "preparation_pipe_bound_is_enforced_and_short_bytes_remain_exact",
    )], ["win::recognition::command::tests::preparation_timeout_fixture"]),
    "owned-1": (["win::data::process::tests::companion_exit_closes_job_before_joining_output_readers"], []),
    "owned-2": (["win::data::process::tests::hard_parent_exit_ends_child_before_timeout"], []),
    "owned-3": (["win::recognition::tests::owned_worker_progress_preserves_complete_records_and_refuses_truncated_or_oversized_lines"], []),
}


def digest(raw):
    return sha256(raw).hexdigest()


def row(name, raw):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def sources():
    return sorted([
        ".github/workflows/pianino-models-focused.yml",
        "Release3187Upgrade/Current/signed.rs",
        "Release3187Upgrade/Current/manifest.rs",
        "rust/crates/neon/src/model_package.rs",
        "rust/crates/neon/src/model_package/manifest.rs",
        "rust/crates/neon/src/model_package/receipt.rs",
        "rust/crates/neon/src/model_package/selection.rs",
        "rust/crates/neon/src/model_package/channel.rs",
        "rust/crates/neon/src/bin/profile/recognition_link.rs",
        "rust/crates/neon/src/bin/profile/recognition_link/model_channel.rs",
        "rust/crates/neon/src/recognition_ui.rs",
        "rust/crates/neon/src/network/checked_transport.rs",
        "rust/crates/neon/src/network/http.rs",
        "rust/crates/neon/src/model_selection_store.rs",
        "rust/crates/neon/src/desktop_settings/disk.rs",
        "rust/crates/neon/src/main.rs",
        "rust/crates/neon/src/model_package/archive.rs",
        "rust/crates/neon/src/bundle/zip.rs",
        "rust/crates/neon/src/bundle/zip/tests.rs",
        "rust/crates/neon/src/model_package/tests.rs",
        *["rust/crates/neon/src/model_package/fixtures/" + n
          for n in ("models.manifest", "publisher.rsa", "models.sig")],
        "rust/crates/neon/src/bin/profile/models.rs",
        "rust/crates/neon/src/bin/profile/models/tests.rs",
        "rust/crates/neon/src/bin/profile/plan.rs",
        "rust/crates/neon/src/bin/profile/destination.rs",
        "rust/crates/neon/src/bin/profile/publication.rs",
        "rust/crates/neon/src/win/model_manager.rs",
        "rust/crates/neon/src/win/document.rs",
        "rust/crates/neon/src/win/recognition.rs",
        "rust/crates/neon/src/win/recognition/command.rs",
        "rust/crates/neon/src/win/data/process.rs",
        "rust/crates/neon/src/win.rs",
        "rust/crates/neon/src/lib.rs",
        "rust/crates/recognition/src/graph.rs",
        "rust/crates/recognition/src/lib.rs",
        "rust/crates/recognition/src/dettato/assets.rs",
        "rust/baseline/tools/model_package_receipt.py",
        "rust/baseline/tools/model_package_window.py",
        "rust/baseline/tools/recognition_window.py",
        "rust/baseline/tools/accessibility_client.cs",
        "rust/baseline/tools/accessibility_client.ps1",
    ])


def tree(folder):
    require(folder.is_dir() and not folder.is_symlink(), "model evidence directory absent")
    result = {}
    for path in sorted(folder.rglob("*")):
        require(not path.is_symlink(), "linked model evidence")
        if path.is_file():
            raw = path.read_bytes()
            require(len(raw) <= 2 * 1024 * 1024, "model fixture member bound")
            result[path.relative_to(folder).as_posix()] = raw
    require(len(result) <= 16, "model fixture membership bound")
    return result


def inventory(values):
    return [row(name, raw) for name, raw in sorted(values.items())]


def fixture_metadata():
    return {name: (FIXTURE / name).read_bytes()
            for name in ("models.manifest", "models.sig", "publisher.rsa")}


def package_bytes(folder):
    values = tree(folder)
    fixed = fixture_metadata()
    expected = {"LICENSE.txt", "NOTICE.txt", MODEL, *fixed}
    require(set(values) == expected, "signed package exact member set differs")
    require(all(values[n] == raw for n, raw in fixed.items()), "signed fixture metadata differs")
    require(values["LICENSE.txt"] == (ROOT / "rust/crates/recognition/BasicPitch-Apache-2.0.txt").read_bytes(),
            "model license differs")
    require(values["NOTICE.txt"] == (ROOT / "rust/crates/recognition/NOTICE.md").read_bytes(),
            "model NOTICE differs")
    require(len(values[MODEL]) == 230444 and digest(values[MODEL]) == MODEL_HASH,
            "real pinned Basic Pitch model differs")
    lines = values["models.manifest"].decode("ascii").splitlines()
    require(lines[:8] == ["PNMODEL1", "PianinoStudio.Rust.Models", "windows-x86_64", "3.18.7",
                          "RSA3072-SHA256-PKCS1", digest(values["publisher.rsa"]), ENGINE, "1"],
            "model fixture purpose or publisher differs")
    for line in lines[8:]:
        name, size, pin = line.removeprefix("file=").split(";")
        require(name in values and int(size) == len(values[name]) and pin == digest(values[name]),
                "model fixture signed payload differs")
    require(len(lines) == 11, "model fixture entries differ")
    return values


def ready(values):
    total = sum(len(values[n]) for n in (MODEL, "LICENSE.txt", "NOTICE.txt"))
    return ("PNMODEL-INSTALLED-1\nmanifest=" + digest(values["models.manifest"]) +
            "\nengine=basic-pitch\nsequence=1\nbytes=" + str(total) + "\n").encode()


def installed(values):
    return dict(values, **{"models.installation": ready(values), "models.ready": ready(values)})


def corrupt(values):
    value = dict(values)
    model = bytearray(value[MODEL])
    model[11] ^= 1
    value[MODEL] = bytes(model)
    return value


def receipt(raw):
    text = raw.decode("utf-8")
    require(len(raw) <= 128 * 1024 and "\r" not in text and text.endswith("\n"), "model stdout bound")
    lines = text.splitlines()
    while lines and lines[0].startswith("progress="):
        phase, count, total = lines.pop(0).removeprefix("progress=").split(";")
        require(phase in ("verify-source", "before-create", "copy", "verify-installed", "before-ready")
                and count.isascii() and count.isdecimal() and total.isascii() and total.isdecimal()
                and str(int(count)) == count and str(int(total)) == total
                and 0 <= int(count) <= int(total) <= 128 * 1024 * 1024 + 17408,
                "invalid model progress record")
    archive = bool(lines and lines[0] == "status=model-archive-verified")
    keys = ("status", "engine", "sequence", "manifest", "files", "bytes") + (
        ("archive.path", "archive.sha256") if archive else ("model.path",)) + ("activation",)
    require(len(lines) == len(keys), "model response field count")
    result = {}
    for key, line in zip(keys, lines):
        require(line.startswith(key + "="), "model response field order")
        result[key] = line[len(key) + 1:]
    require(result["status"] in ("model-package-verified", "model-installed-verified", "model-archive-verified")
            and result["engine"] == ENGINE and result["sequence"] == "1"
            and result["files"] == "3" and result["activation"] == "none"
            and re.fullmatch(r"[0-9a-f]{64}", result["manifest"])
            and result["bytes"].isascii() and result["bytes"].isdecimal()
            and 0 < int(result["bytes"]) <= 128 * 1024 * 1024
            and PureWindowsPath(result["archive.path" if archive else "model.path"]).is_absolute()
            and (not archive or re.fullmatch(r"[0-9a-f]{64}", result["archive.sha256"])), "model response contract")
    return result


def file_bytes(output, descriptor):
    name = descriptor.get("file", "")
    path = Path(name)
    require(name and not path.is_absolute() and ".." not in path.parts and "\\" not in name,
            "model evidence relative file")
    data = (output / path).read_bytes()
    require(row(name, data) == descriptor, "retained model evidence file changed: " + name)
    return data


def archive_sources(report, output, values):
    descriptors = report.get("archives", {})
    expected = ("store", "deflate", "signature", "payload", "extra", "traversal")
    require(set(descriptors) == set(expected), "model ZIP source inventory")
    result = {}
    for label in expected:
        require(descriptors[label].get("file") == label + ".zip", "model ZIP source name")
        raw = file_bytes(output, descriptors[label])
        require(len(raw) < 2 * 1024 * 1024, "native ZIP fixture bound")
        target = dict(values)
        if label in ("signature", "payload"):
            name = "models.sig" if label == "signature" else MODEL
            changed = bytearray(target[name]); changed[11] ^= 1; target[name] = bytes(changed)
        elif label in ("extra", "traversal"):
            target["extra.txt" if label == "extra" else "../escaped.txt"] = b"not permitted\n"
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            require(archive.namelist() == sorted(target) and not archive.comment,
                    "retained ZIP member order or comment differs")
            for item in archive.infolist():
                require(item.compress_type == (zipfile.ZIP_STORED if label == "store" else zipfile.ZIP_DEFLATED)
                        and not item.extra and not item.comment and not item.is_dir()
                        and item.file_size == len(target[item.filename]), "retained ZIP member metadata")
                require(archive.read(item) == target[item.filename], "retained ZIP source bytes differ")
        result[label] = raw
    require(digest(result["store"]) != digest(result["deflate"]), "ZIP container CAS controls are identical")
    return result


def png_colors(raw, size):
    require(raw.startswith(b"\x89PNG\r\n\x1a\n") and len(raw) < 4 * 1024 * 1024, "model PNG bound")
    width, height = size
    require(1 <= width <= 2048 and 1 <= height <= 1536, "model PNG dimensions")
    cursor, payload, kinds = 8, bytearray(), []
    while cursor < len(raw):
        require(cursor + 12 <= len(raw), "model PNG truncated chunk")
        length, = struct.unpack_from(">I", raw, cursor)
        kind = raw[cursor + 4:cursor + 8]
        block = raw[cursor + 8:cursor + 8 + length]
        require(cursor + length + 12 <= len(raw) and zlib.crc32(kind + block) & 0xffffffff ==
                struct.unpack_from(">I", raw, cursor + 8 + length)[0], "model PNG chunk checksum")
        kinds.append(kind)
        if kind == b"IHDR":
            require(block == struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0), "model PNG pixel format")
        elif kind == b"IDAT":
            payload.extend(block)
        elif kind == b"IEND":
            require(length == 0, "model PNG end chunk")
        cursor += length + 12
    require(kinds == [b"IHDR", b"IDAT", b"IEND"], "model PNG exact chunk inventory")
    decoder = zlib.decompressobj()
    stride = width * 3 + 1
    pixels = decoder.decompress(bytes(payload), stride * height + 1)
    require(len(pixels) == stride * height and decoder.eof and not decoder.unused_data
            and not decoder.unconsumed_tail, "model PNG inflated bound")
    colors = set()
    for offset in range(0, len(pixels), stride):
        require(pixels[offset] == 0, "model PNG captured-row filter")
        colors.update(pixels[n:n + 3] for n in range(offset + 1, offset + stride, 3))
    return len(colors)


def test_logs(logs):
    runs = []
    for name, (passed, ignored) in TEST_RUNS.items():
        raw = (logs / (name + ".stdout.log")).read_bytes()
        require(len(raw) <= 256 * 1024, "bounded native test stdout")
        text = raw.decode("utf-8-sig").replace("\r\n", "\n")
        actual = re.findall(r"^test ([a-zA-Z0-9_:]+) \.\.\. (ok|ignored)(?:, [^\n]*)?$", text, re.M)
        require(sorted(n for n, status in actual if status == "ok") == sorted(passed)
                and sorted(n for n, status in actual if status == "ignored") == sorted(ignored),
                "native selected test names/count differ: " + name)
        summary = re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; \d+ filtered out; finished in [0-9.]+s$", text, re.M)
        require(summary == [(str(len(passed)), "0", str(len(ignored)), "0")],
                "native selected test summary differs: " + name)
        require((logs / (name + ".exit.txt")).read_text(encoding="utf-8-sig").strip() == "exit_code=0",
                "native test exit differs: " + name)
        runs.append(dict(name=name, passed=len(passed), ignored=len(ignored),
                         stdout=row(name + ".stdout.log", raw)))
    return dict(schema="pianino.models.native-tests.v1", passed=True, runs=runs,
                actual_cng=True, actual_owned_process=True, inference=False,
                production_acceptance=False)


def verify(report, output, binary, ordinary, commit):
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("passed") is True and report.get("fixture_trust_only") is True,
            "model focused identity or outcome")
    require(all(report.get(key) is False for key in FALSE_FLAGS), "model proof overclaims scope")
    native_tests = test_logs(output.parent.parent / "logs")
    for key, path in (("exe_sha256", binary / "pianino-neon.exe"),
                      ("worker_sha256", binary / "pianino-profile.exe"),
                      ("ordinary_worker_sha256", ordinary)):
        require(report.get(key) == digest(path.read_bytes()), "model proof exact binary differs")
    require(report["worker_sha256"] != report["ordinary_worker_sha256"], "test and ordinary worker conflated")
    require(report.get("source_files") == [row(n, (ROOT / n).read_bytes()) for n in sources()],
            "model proof source files differ")
    values = package_bytes(output / "package")
    require(report.get("test_anchor") == digest(values["publisher.rsa"]), "fixture trust differs")
    require(report.get("package_before") == report.get("package_after") == inventory(values),
            "model signed source was changed")
    archives = archive_sources(report, output, values)
    require(tree(output / "cli/installed-a") == corrupt(installed(values)), "original CLI generation changed")
    require(tree(output / "cli/installed-b") == installed(values), "CLI repair generation differs")
    require(tree(output / "ui/installed-a") == corrupt(installed(values)), "original UI generation changed")
    require(tree(output / "ui/installed-b") == installed(values), "UI repair generation differs")
    require(tree(output / "cli/zip-a") == corrupt(installed(values)), "original ZIP generation changed")
    require(tree(output / "cli/zip-b") == installed(values), "DEFLATE generation differs")
    require(tree(output / "cli/zip-c") == installed(values), "ZIP repair generation differs")
    for absent in ("cli/cancelled", "cli/stale", "cli/ordinary-install",
                   "cli/zip-stale", "cli/zip-repacked", "cli/zip-cancelled", "escaped.txt"):
        require(not (output / absent).exists(), "refused operation created an installation")
    cli = report.get("cli_runs", [])
    require([(r.get("label"), r.get("success")) for r in cli] == list(CASES), "model CLI case inventory")
    for entry, (label, success) in zip(cli, CASES):
        raw = file_bytes(output, entry["stdout"])
        error = file_bytes(output, entry["stderr"])
        require(type(entry.get("duration_ms")) is int and 0 <= entry["duration_ms"] <= 20000,
                "model CLI time bound")
        require(entry.get("exit_code") == (0 if success else 3), "model CLI exit differs")
        require(entry.get("binary_sha256") == report["ordinary_worker_sha256" if "ordinary" in label else "worker_sha256"],
                "model CLI used an unbound binary")
        args = entry.get("args", [])
        require(args and args[0] in ("--models-plan", "--models-install", "--models-check", "--models-repair",
                                    "--models-zip-plan", "--models-zip-install", "--models-zip-repair"),
                "unexpected model companion command")
        if label.startswith("zip_"):
            expected_mode = "--models-check" if label in ("zip_check_store", "zip_corrupt", "zip_recheck") else \
                "--models-zip-repair" if label == "zip_repair" else \
                "--models-zip-install" if label in ("zip_stale", "zip_repacked", "zip_cancel", "zip_install_store", "zip_install_deflate", "zip_duplicate") else "--models-zip-plan"
            require(args[0] == expected_mode, "ZIP scenario executed a different production command")
            if expected_mode in ("--models-zip-install", "--models-zip-repair"):
                offset = int(expected_mode == "--models-zip-repair")
                require(len(args) == 6 + offset, "ZIP CAS command arity")
                source = "store" if label in ("zip_stale", "zip_install_store", "zip_duplicate") else "deflate"
                pin = "0" * 64 if label == "zip_stale" else digest(archives["store" if label == "zip_repacked" else source])
                require(PureWindowsPath(args[1 + offset]).name == source + ".zip"
                        and args[3 + offset] == digest(values["models.manifest"])
                        and args[4 + offset] == pin, "ZIP exact-container CAS scenario differs")
            elif expected_mode == "--models-zip-plan":
                source = "store" if label == "zip_plan_store" else "deflate" if label in ("zip_ordinary", "zip_plan_deflate") else label.removeprefix("zip_")
                require(len(args) == 2 and PureWindowsPath(args[1]).name == source + ".zip",
                        "ZIP plan did not read the retained case input")
        if success:
            result = receipt(raw)
            require(error == b"" and result["manifest"] == digest(values["models.manifest"])
                    and int(result["bytes"]) == sum(len(values[n]) for n in (MODEL, "LICENSE.txt", "NOTICE.txt")),
                    "successful model response differs")
            if args[0] == "--models-zip-plan":
                source = "store" if label == "zip_plan_store" else "deflate"
                require(result["status"] == "model-archive-verified"
                        and result["archive.sha256"] == digest(archives[source])
                        and PureWindowsPath(result["archive.path"]) == PureWindowsPath(args[1]),
                        "ZIP preview does not bind its exact source container")
            else:
                selected = args[2] if args[0] in ("--models-install", "--models-zip-install") else args[3] if args[0] in ("--models-repair", "--models-zip-repair") else args[1]
                require(PureWindowsPath(result["model.path"]) == PureWindowsPath(selected) / MODEL,
                        "model receipt refers to another destination")
        else:
            require(error and len(error) <= 256 * 1024 and b"status=model-" not in raw,
                    "model refusal lacks bounded error or claims success")
            if "ordinary" in label:
                require(NO_PUBLISHER in error.decode("utf-8"), "ordinary binary accepted test trust")
    process = report.get("process", {})
    require(type(process.get("pid")) is int and process["pid"] > 0
            and process.get("image_sha256") == report["exe_sha256"]
            and process.get("window_class") == "Pianino.Neon.Preview.M1"
            and report.get("process_exit") == 0, "model Studio ownership or exit")
    observations = report.get("observations", [])
    require([o.get("stage") for o in observations] == list(STAGES), "model native observation inventory")
    for o in observations:
        require(o.get("pid") == process["pid"] and o.get("class") == "Pianino.Neon.Models"
                and o.get("owner_hwnd") == report.get("recognition_hwnd")
                and o.get("queue_count") == 0 and o.get("owner_enabled") is False
                and o.get("ids") == list(IDS), "model native ownership or unintended queue mutation")
        controls = o["controls"]
        require(sorted(map(int, controls)) == list(IDS), "model native control inventory")
        for key, c in controls.items():
            rect = c.get("rect", [])
            require(c.get("pid") == process["pid"] and c.get("visible") is True and len(rect) == 4
                    and 0 <= rect[0] < rect[2] <= o["client"][0]
                    and 0 <= rect[1] < rect[3] <= o["client"][1], "model native control geometry")
        if o["stage"] in ("selected", "reselected"):
            root = "installed-a" if o["stage"] == "selected" else "installed-b"
            require(controls["113"]["text"] == SELECTED
                    and PureWindowsPath(o["selected_model"]).parts[-3:] == ("ui", root, MODEL),
                    "explicit Use did not select the verified generation")
        if o["stage"] in ("rollback-refused", "rolled-back", "returned"):
            root = "installed-a" if o["stage"] == "rolled-back" else "installed-b"
            require(PureWindowsPath(o["selected_model"]).parts[-3:] == ("ui", root, MODEL)
                    and controls["116"]["enabled"] is True
                    and root in controls["204"]["text"], "Rollback selected another generation")
            if o["stage"] == "rollback-refused":
                require(controls["113"]["text"].startswith("Возврат отклонён."),
                        "Damaged previous model was accepted")
            else:
                require(controls["113"]["text"] == "Предыдущая модель выбрана. Анализ не запущен.",
                        "Verified rollback did not complete explicitly")
        if o["stage"] == "corrupt":
            require(controls["111"]["enabled"] is False, "corrupt model remains usable without repair")
    require(observations[0]["selected_model"] == observations[1]["selected_model"],
            "installation selected a model without Use")
    require(observations[2]["selected_model"] == observations[3]["selected_model"] == observations[4]["selected_model"],
            "repair changed selection before explicit Use")
    require(report.get("owner_reenabled") is True and report.get("queue_count_after") == 0,
            "model panel close changed queue or owner lifecycle")
    captures = report.get("captures", [])
    require([c.get("stage") for c in captures] == ["planned", "reselected"], "model native capture inventory")
    for c in captures:
        raw = file_bytes(output, c["file"])
        require(png_colors(raw, c["size"]) == c.get("colors")
                and c.get("pid") == process["pid"] and c.get("colors", 0) >= 16,
                "model native capture bytes differ")
    transcript = file_bytes(output, report["uia_transcript"])
    commands = report.get("commands", [])
    require(any(c.get("request") == dict(op="invoke", id="home.recognition", text="", number=0)
                for c in commands) and b'"api":"System.Windows.Automation"' in transcript.replace(b" ", b""),
            "model native route did not use the ordinary UIA Home command")
    lines = transcript.splitlines(keepends=True)
    require(len(lines) == len(commands) + 1, "UIA transcript command count")
    for command, raw in zip(commands, lines[1:]):
        require(command["response_sha256"] == digest(raw) and command["response_bytes"] == len(raw)
                and parse_json(raw).get("ok") is True, "UIA command raw response differs")
    actions = report.get("native_actions", [])
    require([a.get("id") for a in actions] == [101, 103, 104, 106, 111, 109, 104, 110, 111, 116, 116, 116, 114],
            "model UIA action order")
    require(PureWindowsPath(actions[0]["value"]).name == "deflate.zip",
            "native model install did not use the selected ZIP")
    actual = [c["request"] for c in commands if c["label"].startswith("model_action_")]
    require(len(actual) == len(actions), "model UIA action transcript missing")
    for action, request in zip(actions, actual):
        require(action.get("pid") == process["pid"] and request == dict(
            op=action["operation"], id=str(action["id"]), text=action["value"] or "", number=0),
            "model action bypassed actual UI Automation pattern")
    require(file_bytes(output, report["uia_stderr"]) == b"", "UIA client failed")
    return dict(schema=SCHEMA + ".readback", passed=True, commit=commit,
                cli_cases=len(cli), native_observations=len(observations),
                signed_model_bytes=len(values[MODEL]), fixture_trust_only=True,
                zip_sources=len(archives), zip_container_cas=True,
                native_test_runs=len(native_tests["runs"]), production_acceptance=False, inference=False)


def controls(report, output, binary, ordinary, commit):
    count = 0
    for alter in (lambda r: r.update(production_acceptance=True),
                  lambda r: r.update(worker_sha256=r["ordinary_worker_sha256"]),
                  lambda r: r["cli_runs"][0].update(exit_code=0),
                  lambda r: r["observations"][0].update(queue_count=1),
                  lambda r: r["source_files"].pop(),
                  lambda r: r["observations"][2]["controls"]["113"].update(text="Installed"),
                  lambda r: r["archives"].pop("deflate"),
                  lambda r: r["cli_runs"][17]["args"].__setitem__(4, r["archives"]["store"]["sha256"]),
                  lambda r: r["native_actions"][0].update(value="C:\\folder")):
        changed = copy.deepcopy(report)
        alter(changed)
        try:
            verify(changed, output, binary, ordinary, commit)
        except (ValueError, AssertionError, KeyError):
            count += 1
        else:
            raise ValueError("changed model evidence was accepted")
    return count


def self_test():
    value = ("status=model-installed-verified\nengine=basic-pitch\nsequence=1\nmanifest=" +
             "1" * 64 + "\nfiles=3\nbytes=244048\nmodel.path=C:\\Models\\" + MODEL + "\nactivation=none\n").encode()
    require(receipt(value)["engine"] == ENGINE, "model receipt valid control")
    count = 0
    for changed in (value + b"\n", value.replace(b"activation=none", b"activation=started"),
                    value.replace(b"files=3", b"files=4"), b"progress=copy;3;2\n" + value,
                    value.replace(b"engine=basic-pitch", b"engine=dettato")):
        try:
            receipt(changed)
        except (ValueError, AssertionError):
            count += 1
        else:
            raise ValueError("invalid receipt accepted")
    archive = value.replace(b"model-installed-verified", b"model-archive-verified").replace(
        b"model.path=C:\\Models\\" + MODEL.encode(), b"archive.path=C:\\Models\\signed.zip\narchive.sha256=" + b"2" * 64)
    require(receipt(archive)["archive.sha256"] == "2" * 64, "archive preview valid control")
    for changed in (archive.replace(b"archive.sha256=" + b"2" * 64 + b"\n", b""),
                    archive.replace(b"2" * 64, b"bad"),
                    archive.replace(b"model-archive-verified", b"model-installed-verified"),
                    archive.replace(b"archive.path=", b"model.path="), archive + b"\n"):
        try:
            receipt(changed)
        except (ValueError, AssertionError):
            count += 1
        else:
            raise ValueError("invalid ZIP preview accepted")
    return dict(self_test=True, refused=count, native=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", nargs="?")
    parser.add_argument("binary", nargs="?")
    parser.add_argument("ordinary", nargs="?")
    parser.add_argument("commit", nargs="?")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--tests", metavar="LOG_DIRECTORY")
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    if args.tests:
        print(json.dumps(test_logs(Path(args.tests).resolve(strict=True)), sort_keys=True))
    elif args.self_test:
        print(json.dumps(self_test(), sort_keys=True))
    else:
        output, binary, ordinary = (Path(p).resolve(strict=True)
                                    for p in (args.output, args.binary, args.ordinary))
        report = parse_json((output / "check.json").read_bytes())
        result = verify(report, output, binary, ordinary, args.commit)
        if args.negative_controls:
            result["negative_controls"] = controls(report, output, binary, ordinary, args.commit)
        print(json.dumps(result, sort_keys=True))
