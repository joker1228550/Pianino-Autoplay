"""Tiny real-CLI draft-profile lifecycle proof; no user corpus or GUI required.

create_inputs is also used by the Windows UI proof. It prepares one published
legacy base and two V2 history archives with identical project bytes and distinct
historical identities. Every migration/archive is produced by the real helper.
"""
from hashlib import sha256
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess

from draft_profile_receipt import (PROFILE, digest, inspect_package, inventory,
                                   parse_plan, parse_session, read_tree, version)
from history_transfer_fixture import FIRST, SECOND, materialize
from history_transfer_receipt import archive as read_archive
from legacy_recovery_fixture import library, one_hash, source_files
from profile_plan import native_shortcuts, require

SCHEMA = "pianino.draft-profile.cli.v1"
SOURCE_FILES = (
    "rust/crates/neon/src/draft_profile.rs",
    "rust/crates/neon/src/draft_profile_tests.rs",
    "rust/crates/neon/src/bin/profile/draft_profile.rs",
    "rust/crates/neon/src/bin/profile/draft_history.rs",
    "rust/crates/neon/src/bin/profile/recovery_apply.rs",
    "rust/crates/neon/src/bin/profile/recovery_offer.rs",
    "rust/crates/neon/src/bin/profile/plan.rs",
    "rust/baseline/tools/draft_profile_fixture.py",
    "rust/baseline/tools/draft_profile_receipt.py",
    "rust/baseline/tools/legacy_recovery_fixture.py",
    "rust/baseline/tools/history_transfer_fixture.py",
    "rust/baseline/tools/history_transfer_receipt.py",
)


def command(worker, args, expected=0, *, record=None, label=None, environment=None):
    env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
    if environment:
        env.update(environment)
    result = subprocess.run([str(worker), *map(str, args)], capture_output=True, env=env, timeout=30)
    row = dict(label=label or str(args[0]), args=list(map(str, args)), expected=expected,
               exit=result.returncode, stdout_bytes=len(result.stdout), stdout_sha256=digest(result.stdout),
               stdout=result.stdout.decode("utf-8"), stderr_bytes=len(result.stderr),
               stderr_sha256=digest(result.stderr), stderr=result.stderr.decode("utf-8"))
    if record is not None:
        record(row)
    require(result.returncode == expected,
            f"draft-profile CLI {row['label']} exit {result.returncode}, expected {expected}: {row['stderr'][-600:]}")
    return result.stdout


def create_inputs(worker, root, record=None):
    """Return Paths and exact payload bytes; root must be a fresh private path.

    `base` is the published pianino-<plan> directory. Each `archives` row has
    Path `path`, identity `sha256`/`origin`, selected `members`, and a `payloads`
    mapping of every available .pianino member to bytes. `project_bytes` is the
    common selected primary.pianino payload. `selection_args` is ready for the
    N CLI. The optional record callback receives one dict per companion call.
    """
    worker, root = Path(worker).absolute(), Path(root).absolute()
    require(worker.is_file() and not root.exists() and not root.is_symlink(),
            "draft-profile fixture needs an existing helper and a new root")
    root.mkdir(parents=True)
    for name in ("App", "Local", "Published", "Archives"):
        (root / name).mkdir()
    for name, raw in source_files().items():
        path = root / "App" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
    target = root / "UnusedActive"
    base_args = [root / "App", root / "Local", "--plan", target]
    before = inventory(root)
    planned = command(worker, base_args, record=record, label="base-plan")
    require(inventory(root) == before and not target.exists(), "draft-profile base plan wrote files")
    plan_hash = one_hash(planned.decode("utf-8"), "План SHA-256: ")
    staged = command(worker, [*base_args, "--stage-once", root / "Published", plan_hash],
                     record=record, label="base-stage-once")
    base = root / "Published" / ("pianino-" + plan_hash)
    candidate = base / "attempt-00"
    revision = one_hash(staged.decode("utf-8"), "Ревизия SHA-256: ")
    require(digest((candidate / "candidate.manifest").read_bytes()) == revision
            and not target.exists(), "draft-profile published base receipt")
    history = materialize(root)
    archives = []
    for label, identity in (("first", FIRST), ("second", SECOND)):
        preview = command(worker, ["--plan-legacy-version-v2", history, identity, "primary"],
                          record=record, label=label + "-archive-plan")
        archive_hash = one_hash(preview.decode("utf-8"), "Черновики SHA-256: ")
        path = root / "Archives" / label
        command(worker, ["--stage-legacy-version-v2", history, identity, "primary", archive_hash, path],
                record=record, label=label + "-archive-stage")
        _, contents = read_archive(path, archive_hash, "primary", identity)
        payloads = {name: raw for name, raw in contents.items() if name.endswith(".pianino")}
        require("primary.pianino" in payloads, "draft-profile fixture has no primary project")
        archives.append(dict(label=label, path=path, sha256=archive_hash,
                             origin="history:primary:" + identity, members=["primary.pianino"],
                             payloads=payloads))
    project_bytes = archives[0]["payloads"]["primary.pianino"]
    require(archives[0]["sha256"] != archives[1]["sha256"]
            and project_bytes == archives[1]["payloads"]["primary.pianino"],
            "draft-profile fixture must preserve different identities with identical projects")
    selections = [value for row in archives for value in
                  (row["path"], row["sha256"], ",".join(row["members"]))]
    return dict(root=root, base=base, candidate=candidate, archives=archives,
                selection_args=selections, project_bytes=project_bytes, plan_sha256=plan_hash,
                base_revision=revision, protected=inventory(root), target=target)


def _save_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def _capture(source, destination):
    require(not destination.exists(), "draft-profile duplicate evidence snapshot")
    shutil.copytree(source, destination)
    require(inventory(source) == inventory(destination), "draft-profile snapshot bytes differ")


def _manual_copy(raw):
    parsed = version(raw, require_manual=True)
    title = "Новая ручная правка N".encode("utf-8")
    serial = parsed["serial"] + 1000
    payload = parsed["payload"]
    body = (b"PNRCOV01" + struct.pack("<QQIB", serial, parsed["timestamp"] + 1, len(payload), 4)
            + sha256(payload).digest() + struct.pack("<H", len(title)) + title)
    output = body + sha256(body).digest() + payload
    name = f"pn-{serial:016x}.pnversion"
    version(output, name, require_manual=True)
    return name, output


@contextmanager
def _exclusive_lock(path):
    """Hold the same OS lease boundary used by a live child window."""
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes
        api = ctypes.WinDLL("kernel32", use_last_error=True)
        api.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD,
                                   ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
        api.CreateFileW.restype = wintypes.HANDLE
        api.CloseHandle.argtypes = [wintypes.HANDLE]
        api.CloseHandle.restype = wintypes.BOOL
        handle = api.CreateFileW(str(path), 0xC0000000, 0, None, 3, 0x00200000, None)
        require(handle not in (None, ctypes.c_void_p(-1).value), "draft-profile fixture lease unavailable")
        try:
            yield
        finally:
            require(api.CloseHandle(handle), "draft-profile fixture lease close failed")
    else:
        import fcntl
        with path.open("r+b") as handle:
            fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
            try:
                yield
            finally:
                fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


def run(worker, root, *, commit=None):
    root, worker = Path(root).absolute(), Path(worker).absolute()
    require(not root.exists(), "draft-profile CLI proof output already exists")
    require(commit is None or re.fullmatch(r"[0-9a-f]{40}", commit), "draft-profile invalid source commit")
    root.mkdir(parents=True)
    commands = []
    inputs = create_inputs(worker, root / "Sources", commands.append)
    before = inventory(inputs["root"])
    args = [inputs["base"], *inputs["selection_args"]]

    def call(label, values, expected=0):
        return command(worker, values, expected, record=commands.append, label=label)

    proposal = call("plan", ["--plan-draft-profile", *args])
    plan = parse_plan(proposal)
    require(call("repeat-plan", ["--plan-draft-profile", *args]) == proposal
            and inventory(inputs["root"]) == before, "draft-profile plan was not stable/read-only")
    require(plan["base_plan"] == inputs["plan_sha256"] and plan["revision"] == inputs["base_revision"]
            and len(plan["selections"]) == 2 and plan["archives"] == 2,
            "draft-profile proposal chose another base or count")
    first = inputs["archives"][0]
    call("duplicate-selection", ["--plan-draft-profile", inputs["base"],
         first["path"], first["sha256"], "primary.pianino,primary.pianino"], 3)
    call("duplicate-archive", ["--plan-draft-profile", *args,
         first["path"], first["sha256"], "primary.pianino"], 3)
    package = root / "Package"

    def create_args(destination, confirmation=plan["sha256"]):
        return ["--create-draft-profile", inputs["base"], destination,
                confirmation, *inputs["selection_args"]]

    call("wrong-confirmation", create_args(package, "0" * 64), 3)
    require(not package.exists(), "draft-profile wrong confirmation wrote destination")
    stale_targets = []
    for label, name in (("stale-selected", "primary.pianino"), ("stale-unselected", "backup.json")):
        path = first["path"] / name
        original = path.read_bytes()
        path.write_bytes(original + b" ")
        destination = root / label
        stale_targets.append(destination)
        call(label, create_args(destination), 3)
        require(not destination.exists(), "draft-profile changed archive published a profile")
        path.write_bytes(original)
    occupied = root / "Occupied"
    occupied.mkdir()
    (occupied / "keep.txt").write_bytes(b"owned sentinel\r\n")
    occupied_before = inventory(occupied)
    call("occupied-output", create_args(occupied), 3)
    require(inventory(occupied) == occupied_before, "draft-profile replaced an occupied destination")
    for label, parent in (("nested-archive", first["path"]), ("nested-base", inputs["base"])):
        nested = parent / "Nested"
        call(label, create_args(nested), 3)
        require(not nested.exists(), "draft-profile nested destination was created")
    require(inventory(inputs["root"]) == before, "draft-profile refused operation changed inputs")
    _capture(inputs["root"], root / "Inputs-before")
    receipt_raw = call("create", create_args(package))
    receipt = parse_session(receipt_raw)
    require(receipt_raw == (package / "draft-profile.manifest").read_bytes()
            and receipt["plan"]["sha256"] == plan["sha256"], "draft-profile creation receipt differs")
    initial = inspect_package(package, inputs)
    require(len(initial["selected_manual_files"]) == 2
            and len({row["sha256"] for row in initial["versions"]}) == 1
            and len({row["title"] for row in initial["versions"]}) == 2,
            "draft-profile identical projects lost distinct history identities")
    require(call("inspect-initial", ["--inspect-draft-profile", package]) == receipt_raw,
            "draft-profile initial inspection receipt differs")
    require(call("resume-initial", ["--resume-draft-profile", package, receipt["sha256"]]) == receipt_raw,
            "draft-profile initial resume differs")
    call("resume-stale", ["--resume-draft-profile", package, "0" * 64], 3)
    with _exclusive_lock(package / "session.lock"):
        call("second-session-refused", ["--resume-draft-profile", package, receipt["sha256"]], 3)
    require(call("released-session", ["--resume-draft-profile", package, receipt["sha256"]]) == receipt_raw,
            "draft-profile cooperating session lease was not released")
    call("repeat-create", create_args(package), 3)
    require(inspect_package(package, inputs) == initial and inventory(inputs["root"]) == before,
            "draft-profile read/repeat operation changed initial data")
    _capture(package, root / "Initial-package")
    # Remove only this fresh proof's synthetic sources. Resume must be fully
    # independent of the old source directory and of the package's location.
    shutil.rmtree(inputs["root"])
    relocated = root / "Перемещённый-профиль-🎹"
    package.rename(relocated)
    require(not package.exists() and not inputs["root"].exists(), "draft-profile sources were not removed")
    require(call("resume-relocated", ["--resume-draft-profile", relocated, receipt["sha256"]]) == receipt_raw
            and inspect_package(relocated, inputs) == initial, "draft-profile moved detached profile differs")
    profile = relocated / "Working" / PROFILE
    # Mutate three live stores through their documented formats. Remove one
    # imported manual version as a legitimate user change and add a new one.
    shortcuts = profile / "shortcuts.v1"
    shortcuts.write_bytes(native_shortcuts([116, 117, 118]))
    library_path = profile / "Music/music.pnlib"
    raw = bytearray(library_path.read_bytes())
    rows = library(bytes(raw))
    raw[rows[0]["favorite_offset"]] = 1
    raw[-32:] = sha256(raw[:-32]).digest()
    library(bytes(raw))
    library_path.write_bytes(raw)
    versions = profile / "Versions"
    first_name, removed_name = initial["selected_manual_files"]
    manual_name, manual_bytes = _manual_copy((versions / first_name).read_bytes())
    (versions / removed_name).unlink()
    (versions / manual_name).write_bytes(manual_bytes)
    live_before = inventory(relocated)
    live = inspect_package(relocated, inputs, initial=False)
    require(live["immutable_sha256"] == initial["immutable_sha256"]
            and len(live["selected_manual_files"]) == 1 and len(live["versions"]) == 2,
            "draft-profile independent live reader used initial equality")
    for label, command_name in (("inspect-live", "--inspect-draft-profile"), ("resume-live", "--resume-draft-profile")):
        tail = [receipt["sha256"]] if command_name.startswith("--resume") else []
        require(call(label, [command_name, relocated, *tail]) == receipt_raw,
                "draft-profile legitimate live edit refused")
        require(inventory(relocated) == live_before and not (versions / removed_name).exists(),
                "draft-profile reopen reset live settings or reimported a removed manual")
    _capture(relocated, root / "Live-package")
    corrupted = []
    for label, relative in (
        ("session-marker", "draft-profile.manifest"),
        ("initial-marker", "Working/initial-native.manifest"),
        ("applied-marker", "Working/applied-recovery.manifest"),
        ("reference-data", "Reference/shortcuts.v1"),
    ):
        path = relocated / relative
        original = path.read_bytes()
        path.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
        call("corrupt-" + label, ["--resume-draft-profile", relocated, receipt["sha256"]], 3)
        try:
            inspect_package(relocated, inputs, initial=False)
        except (ValueError, UnicodeError, KeyError):
            corrupted.append(label)
        else:
            raise ValueError("independent draft-profile reader accepted damaged " + label)
        path.write_bytes(original)
    # Creating symlinks may require privileges on Windows. Report an explicit
    # unsupported result; do not count a skipped OS operation as a passed test.
    link = root / "Linked-package"
    symlink = dict(exercised=False, refused=False)
    try:
        link.symlink_to(relocated, target_is_directory=True)
    except (OSError, NotImplementedError) as error:
        symlink["unavailable"] = type(error).__name__
    else:
        try:
            symlink["exercised"] = True
            call("symlink-package", ["--resume-draft-profile", link, receipt["sha256"]], 3)
            symlink["refused"] = True
        finally:
            link.unlink()
    require(inventory(relocated) == live_before, "draft-profile refusal/reopen changed live bytes")
    final = inspect_package(relocated, inputs, initial=False)
    proof = dict(schema=SCHEMA, commit=commit, passed=True, worker_sha256=digest(worker.read_bytes()),
                 commands=commands, initial=initial, live=live, final=final, corrupted_refused=corrupted,
                 read_only_plan=True, distinct_equal_projects=True, source_removed=True, relocated=True,
                 concurrent_session_refused=True, released_session_reopened=True,
                 live_settings_preserved=True, removed_manual_not_reimported=True, symlink=symlink,
                 full_corpus=False, native_gui=False, physical_audio=False, physical_game=False,
                 production_acceptance=False, scope="small-owned-cli-fixture")
    _save_json(root / "proof.json", proof)
    return proof


def main():
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("worker", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--inputs-only", action="store_true")
    args = parser.parse_args()
    if args.inputs_only:
        inputs = create_inputs(args.worker, args.output)
        print(json.dumps(dict(base=str(inputs["base"]), plan_sha256=inputs["plan_sha256"],
                              base_revision=inputs["base_revision"],
                              archives=[{key: str(value) if isinstance(value, Path) else value
                                         for key, value in row.items() if key != "payloads"}
                                        for row in inputs["archives"]]), ensure_ascii=False, indent=2))
    else:
        proof = run(args.worker, args.output, commit=args.commit)
        print(json.dumps(dict(passed=proof["passed"], commands=len(proof["commands"]),
                              manual_versions=len(proof["initial"]["versions"]),
                              symlink=proof["symlink"], production_acceptance=False)))


if __name__ == "__main__":
    main()
