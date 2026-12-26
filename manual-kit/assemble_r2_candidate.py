"""Assemble an isolated R2 handoff only from successful, byte-bound CI artifacts.

This is independent of the historical C4/M0 assembler. It neither launches a
Windows executable nor downloads anything. The product's exact R2 reader is
rerun against the original native artifact before any deliverable is written.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "Release3187Package"))
import rust_contract as contract
from build_r2_guide import documents, SCENARIOS, FALSE_FLAGS
from verify_source_archive import verify as verify_source_archive

REPOSITORY = "joker1228550/Pianino-Autoplay"
WORKFLOW = ".github/workflows/pianino-unified-r2.yml"
PORTABLE = "Pianino_Studio_3.18.7_R2_Portable.zip"
SOURCE_PREFIX = "Pianino_Studio_3.18.7_R2_Source/"
KIT_PREFIX = "Pianino_Test_R2/"
LAUNCHER_SHA = "ae4449c489c4a3f05947c04e98917c98344254931e0ea4835492dcf0b8f5d067"
FOLDERS = ("App", "Profile", "Imported", "Evidence")
READBACK_FLAGS = ("full_m0_verified", "physical_input", "physical_sound", "physical_game",
                  "full_tz_accepted", "production_acceptance")
NATIVE_TRUE = ("ordinary_start", "learning_entry", "assessment_entry", "synthetic_skill_selection_applied",
               "assist_explicit_start", "saved_review_repeat_return", "persisted_choices_and_skill",
               "restart_without_playback", "inline_learning_start_stop_return", "no_unearned_level_offer",
               "earned_level_preview_cancel_prepare", "common_header_controls_checked",
               "current_assistance_caption_checked", "game_preparation_navigation_checked",
               "game_assist_preparation_checked")
ASSIST_TRUE = ("native_observer_checked", "owned_helper_lifecycle_checked", "injected_no_hits_checked",
               "pause_resume_checked", "fixed_adaptive_checked")
ASSIST_CASES = ["adaptive-pause-complete", "fixed-complete", "stop-owned-key", "focus-loss", "drop-owned-key"]
EARNED_SOURCE_SHA = "37b4ec9ff223e18410e75f4b526302ba3f5be7bc23826e830b410d3bad1bfe9a"


def need(value, message):
    if not value:
        raise ValueError(message)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def encoded(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False) + "\n").encode("utf-8")


def read_json(path):
    return contract.read_json(contract.bounded_file(path, 2 << 20))


def pin(value, width):
    need(type(value) is str and re.fullmatch(r"[a-f0-9]{%d}" % width, value) is not None
         and value != "0" * width, "Missing or invalid exact source/artifact identity")


def positive(value, maximum=1 << 53):
    need(type(value) is int and 0 < value <= maximum, "Missing or invalid bounded numeric identity")


def record(path, maximum=1 << 30):
    before = path.lstat()
    need(stat.S_ISREG(before.st_mode) and not getattr(before, "st_file_attributes", 0) & 0x400
         and 0 < before.st_size <= maximum, "Missing, linked or oversized artifact")
    hasher, size = hashlib.sha256(), 0
    with path.open("rb") as stream:
        opened = os.fstat(stream.fileno())
        need((opened.st_dev, opened.st_ino, opened.st_size) == (before.st_dev, before.st_ino, before.st_size),
             "Artifact identity changed")
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            size += len(chunk)
            need(size <= maximum, "Artifact grew beyond its limit")
            hasher.update(chunk)
    after = path.lstat()
    need(size == before.st_size and (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns)
         == (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns), "Artifact changed while reading")
    return dict(bytes=size, sha256=hasher.hexdigest())


def verify_api(api, archives):
    """Read-only validation of metadata retained from actual GitHub API calls."""
    need(type(api) is dict and set(api) == {"schema", "repository", "run", "jobs", "artifacts"}
         and api["schema"] == "pianino.unified-r2.delivery-api.v1" and api["repository"] == REPOSITORY,
         "R2 GitHub API envelope is missing or belongs to another repository")
    run = api["run"]
    need(type(run) is dict and set(run) == {"id", "run_attempt", "head_sha", "tree_id", "path", "status",
                                          "conclusion", "repository", "head_repository"}, "Wrong R2 run metadata")
    positive(run["id"])
    positive(run["run_attempt"], 1000)
    pin(run["head_sha"], 40)
    pin(run["tree_id"], 40)
    need(run["path"] == WORKFLOW and run["status"] == "completed" and run["conclusion"] == "success"
         and run["repository"] == run["head_repository"] == REPOSITORY,
         "R2 workflow is not the exact successful completed product run")
    jobs = api["jobs"]
    need(type(jobs) is list and len(jobs) == 2, "R2 native and Linux jobs are required")
    job_ids, job_names = set(), set()
    for job in jobs:
        need(type(job) is dict and set(job) == {"id", "name", "status", "conclusion"}, "Wrong R2 job metadata")
        positive(job["id"])
        need(type(job["name"]) is str and job["id"] not in job_ids and job["name"] not in job_names
             and job["name"] in ("native", "readback")
             and job["status"] == "completed" and job["conclusion"] == "success",
             "Actual successful native and Linux jobs are missing, duplicate or failed")
        job_ids.add(job["id"])
        job_names.add(job["name"])
    artifacts = api["artifacts"]
    need(type(artifacts) is dict and set(artifacts) == set(archives) == {"native", "readback"},
         "Both original GitHub artifact ZIPs are required")
    artifact_ids = set()
    for role, archive in archives.items():
        item = artifacts[role]
        need(type(item) is dict and set(item) == {"id", "name", "size_in_bytes", "digest", "expired", "workflow_run"},
             "Wrong GitHub artifact metadata")
        positive(item["id"])
        positive(item["size_in_bytes"], 1 << 30)
        prefix = "pianino-unified-r2" + ("-readback" if role == "readback" else "")
        need(item["name"] == f'{prefix}-{run["id"]}-{run["run_attempt"]}' and item["id"] not in artifact_ids
             and item["expired"] is False and item["workflow_run"] == {"id": run["id"], "head_sha": run["head_sha"]}
             and type(item["workflow_run"].get("id")) is int, "GitHub artifact belongs to another run or attempt")
        digest = item["digest"]
        need(type(digest) is str and digest.startswith("sha256:"), "GitHub artifact digest is absent")
        pin(digest[7:], 64)
        need(record(archive) == dict(bytes=item["size_in_bytes"], sha256=digest[7:]),
             "Original downloaded artifact differs from GitHub API bytes/digest")
        artifact_ids.add(item["id"])
    return dict(commit=run["head_sha"], tree=run["tree_id"])


def extract_artifact(archive, destination):
    """Bounded extraction to a new temporary tree, including CRC for every file."""
    need(not destination.exists(), "Artifact destination must be new")
    with zipfile.ZipFile(archive) as zipped:
        items, names, total = zipped.infolist(), {}, 0
        need(0 < len(items) <= 50000, "Artifact entry count is out of bounds")
        for item in items:
            name = item.filename.rstrip("/")
            parts = PurePosixPath(name)
            need(name and parts.as_posix() == name and not parts.is_absolute()
                 and not {".", ".."}.intersection(parts.parts) and not any(c in name for c in "\\:\0")
                 and item.orig_filename == item.filename and name.casefold() not in names,
                 "Unsafe or duplicate artifact member")
            kind = stat.S_IFMT(item.external_attr >> 16)
            need(not item.flag_bits & 1 and item.compress_type in (0, 8)
                 and kind in (0, stat.S_IFREG, stat.S_IFDIR) and (kind != stat.S_IFDIR or item.is_dir())
                 and (not item.is_dir() or item.file_size == 0), "Unsupported artifact member")
            total += item.file_size
            need(item.file_size <= 256 << 20 and total <= 2 << 30, "Artifact expansion bound exceeded")
            names[name.casefold()] = item.is_dir()
        for name in names:
            need(all(names.get(str(parent), True) for parent in PurePosixPath(name).parents if str(parent) != "."),
                 "Artifact file is also a directory ancestor")
        destination.mkdir()
        files = set()
        for item in items:
            path = destination.joinpath(*PurePosixPath(item.filename).parts)
            if item.is_dir():
                path.mkdir(parents=True, exist_ok=True)
                continue
            path.parent.mkdir(parents=True, exist_ok=True)
            count = 0
            with zipped.open(item) as source, path.open("xb") as target:
                for chunk in iter(lambda: source.read(1 << 20), b""):
                    count += len(chunk)
                    need(count <= item.file_size, "Artifact member grew during extraction")
                    target.write(chunk)
            need(count == item.file_size, "Artifact member length differs")
            files.add(item.filename)
    return files


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True, timeout=30).stdout


def verify_checkout(repository, product):
    need(repository.is_dir() and not repository.is_symlink(), "Exact product checkout is required")
    commit = product["commit"]
    need(git(repository, "rev-parse", "HEAD").decode().strip() == commit
         and git(repository, "rev-parse", commit + "^{tree}").decode().strip() == product["tree"],
         "Checkout does not match the actual successful R2 product commit/tree")
    need(not git(repository, "diff", "HEAD", "--name-only").strip(), "Product checkout has modified tracked files")
    imports = (".github/scripts", "Release3187Package", "rust/baseline/tools")
    for extra in ((), ("--ignored",)):
        need(not git(repository, "ls-files", "--others", *extra, "--exclude-standard", "--", *imports).strip(),
             "Untracked import input could replace the frozen R2 reader")
    need(git(repository, "show", commit + ":Release3187Package/rust_contract.py")
         == (ROOT / "Release3187Package/rust_contract.py").read_bytes(),
         "Assembler Portable contract differs from the product's exact contract")


def verify_readbacks(native_raw, linux_raw, fresh_raw, product):
    need(native_raw == linux_raw == fresh_raw, "Native, Linux and fresh artifact readback bytes differ")
    report = contract.read_json(native_raw)
    need(report.get("schema") == "pianino.unified-r2.readback.v1" and report.get("passed") is True
         and report.get("source_commit") == product["commit"] and report.get("design_revision") == "unified-r2"
         and all(report.get(key) is False for key in READBACK_FLAGS),
         "R2 readback failed, belongs to another source or promotes acceptance")
    native = report.get("native")
    need(type(native) is dict and native.get("schema") == "pianino.unified-r2.native-readback.v1"
         and native.get("passed") is True and native.get("commit") == product["commit"]
         and all(native.get(key) is True for key in NATIVE_TRUE)
         and native.get("navigation_destinations") == 8 and native.get("modes_visible") == 3
         and native.get("learning_tabs") == 4 and native.get("actual_processes") == 3
         and native.get("game_assist_difficulties") == 6 and native.get("game_assist_gameplay_input") is False
         and native.get("earned_level_live_repeats") == 2
         and native.get("earned_level_source_sha256") == EARNED_SOURCE_SHA
         and native.get("earned_level_before_human_note_ids") == [1, 3, 5, 7]
         and native.get("earned_level_after_human_note_ids") == [1, 2, 3, 4, 5, 6, 7, 8]
         and all(native.get(key) is False for key in ("physical_input", "physical_sound", "physical_game",
                    "physical_skill_assessment", "full_tz_accepted", "production_acceptance", "forced_completion")),
         "R2 actual modes, learning, immutable review, restart and earned-level preview proof is incomplete")
    assist = report.get("native_assist")
    need(type(assist) is dict and assist.get("schema") == "pianino.unified-r2.assist-native-readback.v1"
         and assist.get("passed") is True and assist.get("commit") == product["commit"]
         and assist.get("case_names") == ASSIST_CASES
         and all(assist.get(key) is True for key in ASSIST_TRUE)
         and all(assist.get(key) is False for key in ("physical_input", "physical_game", "production_acceptance")),
         "R2 owned native Assist observer, pause, stop and cleanup proof is incomplete")
    for key in ("probe_sha256", "receipt_sha256"):
        pin(assist.get(key), 64)
    return report


def launcher_bytes(repository, commit):
    raw = contract.bounded_file(repository / "manual-kit/Start_Test.cmd", 64 << 10)
    need(sha(raw) == LAUNCHER_SHA and raw == git(repository, "show", commit + ":manual-kit/Start_Test.cmd"),
         "Ordinary manual launcher changed")
    return raw


def kit_readback(path, files, commit):
    with zipfile.ZipFile(path) as zipped:
        names = zipped.namelist()
        expected = {KIT_PREFIX + name for name in files} | {KIT_PREFIX + name + "/" for name in FOLDERS[1:]}
        need(len(names) == len(set(names)) and set(names) == expected and zipped.comment == commit.encode("ascii")
             and zipped.testzip() is None, "Manual kit ZIP inventory, commit or CRC differs")
        need({item.filename[len(KIT_PREFIX):]: zipped.read(item) for item in zipped.infolist() if not item.is_dir()} == files,
             "Manual kit readback differs from its exact input bytes")


def write_kit(destination, files, product):
    need(destination.suffix.lower() == ".zip" and not destination.exists() and not destination.is_symlink(),
         "Destination must be a new ZIP")
    temporary = destination.with_name(destination.name + ".part")
    need(not temporary.exists() and not temporary.is_symlink(), "A previous incomplete output exists")
    with zipfile.ZipFile(temporary, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zipped:
        zipped.comment = product["commit"].encode("ascii")
        for name in FOLDERS[1:]:
            info = zipfile.ZipInfo(KIT_PREFIX + name + "/", (2026, 12, 26, 0, 0, 0))
            info.external_attr = (0o40755 << 16) | 0x10
            zipped.writestr(info, b"")
        for name, raw in sorted(files.items()):
            info = zipfile.ZipInfo(KIT_PREFIX + name, (2026, 12, 26, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            zipped.writestr(info, raw)
    kit_readback(temporary, files, product["commit"])
    need(not destination.exists(), "Destination appeared during assembly")
    temporary.rename(destination)


def assemble(repository, api_path, native_archive, linux_archive, source_zip, destination):
    need(destination.suffix.lower() == ".zip" and not destination.exists(), "Destination must be a new ZIP")
    need(destination.parent.is_dir() and not destination.parent.is_symlink(), "Ordinary output directory required")
    api = read_json(api_path)
    archives = dict(native=native_archive, readback=linux_archive)
    product = verify_api(api, archives)
    verify_checkout(repository, product)
    launcher = launcher_bytes(repository, product["commit"])
    with tempfile.TemporaryDirectory(prefix="pianino-r2-readback-") as temporary:
        temporary = Path(temporary)
        native, linux = temporary / "native-artifact", temporary / "linux-artifact"
        native_files = extract_artifact(native_archive, native)
        need({"result-native.json", PORTABLE}.issubset(native_files), "Actual native output or original Portable is absent")
        need(extract_artifact(linux_archive, linux) == {"result-linux.json"}, "Linux readback artifact inventory differs")
        # Run only the already frozen Python reader. Never execute an EXE or a
        # helper from the evidence artifact, and never synthesize its result.
        fresh = temporary / "fresh-readback.json"
        process = subprocess.run([sys.executable, "-B", str(repository / ".github/scripts/unified_r2_package.py"),
            "verify", "--commit", product["commit"], "--output", str(native), "--report", str(fresh)],
            cwd=repository, capture_output=True, timeout=60,
            env=dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1", PYTHONNOUSERSITE="1"))
        need(process.returncode == 0, "Authoritative R2 reader refused original native evidence: "
             + process.stderr.decode("utf-8", errors="replace")[-3000:])
        raw = contract.bounded_file(native / "result-native.json", 2 << 20)
        report = verify_readbacks(raw, contract.bounded_file(linux / "result-linux.json", 2 << 20),
                                  contract.bounded_file(fresh, 2 << 20), product)
        portable = contract.inspect_portable(contract.bounded_file(native / PORTABLE), report["portable_sha256"],
                                              product["commit"], contract.CURRENT_SCHEMA)
        need(len(portable.files) == 15 and all(report.get(k) == v for k, v in portable.binding().items()),
             "R2 readback and exact fifteen-file Portable differ")
        source = verify_source_archive(repository, source_zip, product["commit"], SOURCE_PREFIX)
        # Recheck original artifact identities after extraction/readback.
        need(verify_api(api, archives) == product, "Original artifact changed during assembly")
        acceptance = {"manual_smoke": "not_run", **dict.fromkeys(FALSE_FLAGS, False)}
        app_files = [{"path": name, "bytes": len(data), "sha256": sha(data)} for name, data in sorted(portable.files.items())]
        manifest = dict(schema="pianino.manual-r2.app-files.v1", product=product, portable_sha256=portable.sha256,
                        inventory_sha256=portable.inventory_sha256, files=app_files)
        binding = dict(schema="pianino.manual-r2.binding.v1", binding_state="ready_for_manual_test", product=product,
            design_revision="unified-r2", original_portable=dict(filename=PORTABLE, bytes=len(portable.raw),
                sha256=portable.sha256, studio_exe_sha256=sha(portable.files["Pianino_Studio.exe"])),
            github=api, automation=dict(passed=True, native_linux_fresh_same_bytes=True, result_file="Automation_Readback_R2.json",
                result_sha256=sha(raw), scope="focused-r2-ordinary-native-route", full_m0_verified=False),
            complete_source=source, launcher=dict(filename="Start_Test.cmd", sha256=sha(launcher), logic_changed=False),
            app_manifest=dict(filename="App_Manifest_R2.json", expected_file_count=15,
                sha256=sha(encoded(manifest)), app_bytes_changed=False), acceptance=acceptance,
            manual_observations={name: "not_run" for name, _ in SCENARIOS})
        files = {"App/" + name: data for name, data in portable.files.items()}
        files.update(documents(binding))
        files.update({"Start_Test.cmd": launcher, "Candidate_Binding_R2.json": encoded(binding),
                      "App_Manifest_R2.json": encoded(manifest), "Automation_Readback_R2.json": raw,
                      "Automation_GitHub_R2.json": encoded(api), "Source_Readback_R2.json": encoded(source)})
        need({name[4:]: data for name, data in files.items() if name.startswith("App/")} == portable.files
             and not any(name.startswith(("Profile/", "Imported/", "Evidence/")) for name in files),
             "App bytes or initially empty profile folders changed")
        write_kit(destination, files, product)
    return dict(schema="pianino.manual-r2.assembly.v1", product=product, archive=destination.name, **record(destination),
        app_files=15, app_bytes_unchanged=True, crc_verified=True, all_kit_bytes_read_back=True,
        empty_profile_folders_retained=True, authoritative_r2_reader_rerun=True, native_linux_fresh_same_bytes=True,
        source=source, acceptance=acceptance)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, default=ROOT)
    for name in ("api", "native-artifact", "linux-artifact", "source", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    result = assemble(args.repository.absolute(), args.api.absolute(), args.native_artifact.absolute(),
                      args.linux_artifact.absolute(), args.source.absolute(), args.output.absolute())
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
