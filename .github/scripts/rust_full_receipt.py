"""Independent readback of an exact native Full → Setup → initial library.

Reads actual archives, signatures, process logs, UIA replies and profile bytes.
Never runs a PE, installs, seeds data, signs, downloads or grants release trust.
The public native gate contains one active song, two saved trash identities and
raw metadata. Personal data remains outside this evidence and its acceptance.
"""
import argparse
import copy
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import re
import struct
import sys
import zipfile

import rust_candidate_receipt as common
import rust_setup_receipt as setup
import rust_full_music as music

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "Release3187Package"))
import rust_contract as contract
import current_delivery as resources

require, exact, digest = common.require, common.exact, common.digest
PIN_SCHEMA = "pianino.rust-full.inputs.v1"
PIN_SOURCE = "Release3187Package/rust_full_inputs.json"
WORKFLOW = ".github/workflows/pianino-rust-full.yml"
SCHEMA = "pianino.rust-full.native.v2"
MUSIC = common.PROFILE + "/Music/"
SELECTOR = "Pianino_Full.pnfull"
FULL_FILES = {
    "Pianino_Studio_Setup.exe": 16 << 20, "SETUP_RU.md": 128 << 10,
    "setup-build.json": 8192, SELECTOR: 1024, "portable.zip": 256 << 20,
    "README_RU.txt": 64 << 10, "full.json": 64 << 10, "SHA256SUMS.txt": 4096,
    "resources/current-bundle/current-bundle.json": 512 << 10,
    "resources/current-bundle/current.pianino.zip": 256 << 20,
}
FLAGS = dict(synthetic_initial_music=True, personal_music_used=False, private_full_accepted=False,
             personal_full_accepted=False, accessibility_accepted=False,
             physical_audio=False, physical_input=False, inference=False, release_accepted=False,
             ordinary_channel_configured=False, application_recompiled=False, application_ci_mode=True)
TRIALS = (("new", "B", "first", 1), ("reopen-restore", "B", "launch-installed", 1),
          ("reopen-restored", "B", "launch-installed", 3), ("existing", "B", "first", 1),
          ("update-A", "A", "first", 0), ("update-B", "B", "install-first", 0))
SENTINELS = {"User-preserved/settings.json": b'{"opaqueFuture":1.2300e+02,"synthetic":true}\r\n',
             "User-preserved/original.txt": "Сохранить исходные пользовательские байты.\r\n".encode()}
RACE_FILE = MUSIC + "foreign-owner.txt"
RACE_BYTES = b"Created after review; must never be replaced.\r\n"
INITIAL_TESTS = (
    "setup::initial_contract::tests::full_selector_is_exact_bounded_and_cannot_supply_runtime_trust",
    "setup::initial_contract::tests::initial_manifest_must_be_pinned_by_the_already_signed_portable_build",
    "setup::initial_contract::tests::personal_selector_preserves_scope_counts_and_refuses_version_downgrade",
    "setup::initial_contract::tests::personal_manifest_binds_retained_package_and_metadata_count",
)


def sources():
    inherited = [name for name in setup.SOURCE_FILES
                 if not name.startswith(".github/workflows/") and name != "Release3187Package/rust_setup_inputs.json"]
    return tuple(dict.fromkeys((*inherited, __file_relative(),
        ".github/scripts/rust_full_trial.py", ".github/scripts/test_rust_full_receipt.py",
        ".github/scripts/rust_full_music.py", ".github/scripts/rust_full_capture.py",
        WORKFLOW, PIN_SOURCE, "Release3187Package/full_distribution.py",
        "Release3187Package/test_full_distribution.py", "Release3187Package/full_fixture.py",
        "Release3187Package/current_delivery.py", "Release3187Package/test_current_delivery.py",
        "Release3187Package/test_personal_full_distribution.py",
        "rust/baseline/tools/package_portable.py", "rust/baseline/tools/legacy_recovery_fixture.py",
        "rust/baseline/tools/music_profile_fixture.py", "rust/baseline/tools/browser_receipt.py",
        "rust/baseline/tools/accessibility_receipt.py", "rust/fixtures/t08-tail.autoplay",
        "rust/fixtures/t05-streams.autoplay", "rust/fixtures/p06-dusk.mid",
        ".github/workflows/pianino-rust3187-reference.yml", "rust/fixtures/neon-etude.mid",
        "rust/crates/neon/src/bin/profile/current_bundle.rs",
        "rust/crates/neon/src/bin/profile/current_bundle/initial.rs",
        "rust/crates/neon/src/bin/profile/current_bundle/native_full.rs",
        "rust/crates/neon/src/bin/profile/current_bundle/personal_tests.rs",
        "rust/crates/neon/src/bin/profile/legacy_library.rs",
        "rust/crates/neon/src/bin/profile/music_transfer.rs",
        "rust/crates/neon/src/bin/profile/music_transfer_tests.rs",
        "rust/crates/neon/src/current_bundle.rs", "rust/crates/neon/src/current_bundle/codec.rs",
        "rust/crates/neon/src/current_bundle/personal.rs", "rust/crates/neon/src/current_bundle/tests.rs",
        "rust/crates/neon/src/music_transfer.rs", "rust/crates/neon/src/music_transfer/paths.rs",
        "rust/crates/neon/src/music_transfer/working.rs", "rust/crates/neon/src/win/import/current.rs",
        "rust/crates/neon/src/win/music/legacy.rs", "rust/crates/neon/src/canvas/legacy.rs",
        "rust/crates/neon/src/canvas/music.rs", "rust/crates/neon/src/win/music.rs",
        "rust/crates/neon/src/legacy_restore.rs", "rust/crates/neon/src/legacy_restore/archive.rs",
        "rust/crates/neon/src/legacy_restore/receipt.rs", "rust/crates/neon/src/legacy_restore/owner.rs",
        "rust/crates/neon/src/library/restore.rs",
        "rust/crates/neon/src/catalog_destination/mapping.rs",
        "rust/crates/neon/src/bundle.rs", "rust/crates/neon/src/library.rs")))


def __file_relative():
    return Path(__file__).resolve().relative_to(ROOT).as_posix()


def pins_value(document):
    exact(set(document), {"schema", "slots"}, "Full input fields")
    exact(document["schema"], PIN_SCHEMA, "Full input schema")
    return setup.pins_value(dict(document, schema="pianino.rust-setup.inputs.v1"))


def inputs(path, paths):
    document = common.parse_json(contract.bounded_file(path, 8192))
    pins = pins_value(document)
    packages = {slot: contract.inspect_portable(contract.bounded_file(paths[slot]),
                pins[slot]["portable_sha256"], pins[slot]["commit"]) for slot in "AB"}
    for slot, package in packages.items():
        exact(package.schema, contract.CURRENT_SCHEMA, "unchanged complete Portable " + slot)
        exact(package.inventory_sha256, common.inventory(package.files, package.schema), "independent inventory " + slot)
    exact(contract.read_json(packages["B"].files["build.json"]).get("current_bundle_scope"),
          music.SCOPE, "public fixture scope must be explicit")
    return document, packages


def signature_inputs(document, packages, commit):
    value = setup.signature_inputs(dict(document, schema="pianino.rust-setup.inputs.v1"), packages, commit)
    value["pins"] = document
    return value


def signatures(folder, document, packages, commit):
    value = common.parse_json(contract.bounded_file(folder / "setup-signatures.json", 16384))
    for key, expected in dict(schema="pianino.rust-setup.signatures.v1", commit=commit,
        publisher_key_used=False, private_key_exported=False, outer_packages_signed=False, release_accepted=False).items():
        exact(value.get(key), expected, "established internal signature scope " + key)
    public = common.load_file(folder, value["public"], 384)
    exact((value["public"]["file"], len(public)), ("setup-public.bin", 384), "internal public key")
    wanted = signature_inputs(document, packages, commit)
    exact(common.parse_json(common.load_file(folder, value["input"], 16384)), wanted, "actual exact signing inputs")
    exact([row["name"] for row in value["envelopes"]], ["A", "B"], "two real original Portable signatures")
    for row, packet in zip(value["envelopes"], wanted["packets"]):
        exact((row["manifest"]["file"], row["signature"]["file"]),
              ("setup-" + row["name"] + ".manifest", "setup-" + row["name"] + ".sig"), "signature filenames")
        raw = common.load_file(folder, row["manifest"], 1024)
        exact(raw, "\n".join(digest(public) if v == "@ANCHOR@" else v for v in packet["fields"]).encode(),
              "exact unchanged Portable envelope")
        common.verify_rsa(public, raw, common.load_file(folder, row["signature"], 384))
    return value, digest(public)


def artifact_origin(value, pin, commit):
    exact(set(value), {"schema", "proof_commit", "repository", "source_commit", "run_id", "run_attempt",
                      "workflow_path", "source_status", "source_conclusion", "artifact"}, "source artifact fields")
    for key, expected in dict(schema="pianino.rust-full.artifact.v1", proof_commit=commit,
        source_commit=pin["commit"], run_id=pin["run_id"], run_attempt=pin["run_attempt"],
        workflow_path=".github/workflows/pianino-rust3187-reference.yml", source_status="completed",
        source_conclusion="success").items():
        exact(value[key], expected, "successful exact source " + key)
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", value["repository"]), "source repository format")
    artifact = value["artifact"]
    exact(set(artifact), {"id", "name", "source_run_id", "source_commit", "bytes", "sha256", "api_digest", "expired"},
          "source artifact identity fields")
    for key, expected in dict(name=f"windows-piano-proof-{pin['run_id']}-{pin['run_attempt']}",
        source_run_id=pin["run_id"], source_commit=pin["commit"], expired=False).items():
        exact(artifact[key], expected, "actual artifact " + key)
    require(type(artifact["id"]) is int and artifact["id"] > 0
            and type(artifact["bytes"]) is int and 0 < artifact["bytes"] <= 1 << 30, "bounded source artifact")
    exact(artifact["api_digest"], "sha256:" + common.identity(artifact["sha256"]), "GitHub artifact digest")
    return artifact


def selector(raw, portable, manifest, archive, summary):
    header = "PNFULL2" if "package_manifest_sha256" in summary else "PNFULL1"
    require(type(raw) is bytes and len(raw) <= (1024 if header == "PNFULL2" else 512), "bounded Full selector")
    keys = ("tracks", "originals", "covers", "bytes")
    if header == "PNFULL2":
        keys += ("trash", "optional_auto_missing", "metadata_files", "package_manifest_sha256")
    wanted = (header + "\n" + portable.sha256 + "\n" + str(len(manifest)) + "\n" + digest(manifest) + "\n"
        + str(len(archive)) + "\n" + digest(archive) + "\n"
        + "".join(str(summary[k]) + "\n" for k in keys) + "END " + header + "\n").encode()
    exact(raw, wanted, "independently derived Full selector; no paths or runtime authority")


def full_archive(raw, portable, ordinary, commit):
    require(type(raw) is bytes and 0 < len(raw) <= 544 << 20, "bounded native Full")
    files = {}
    with zipfile.ZipFile(io.BytesIO(raw)) as source:
        members = source.infolist()
        exact([row.filename for row in members], sorted(FULL_FILES), "closed deterministic Full inventory")
        exact(source.comment, b"", "no hidden ZIP comment")
        end = 0
        for info in members:
            exact(info.header_offset, end, "contiguous deterministic Full local records")
            require(0 < info.file_size <= FULL_FILES[info.filename] and info.compress_type == 0
                    and info.compress_size == info.file_size and info.flag_bits == 0 and not info.extra
                    and not info.comment and info.external_attr == 0x20 and info.create_system == 0
                    and info.create_version == info.extract_version == 20
                    and info.date_time == (1980, 1, 1, 0, 0, 0), "unexpected Full ZIP member attributes")
            fields = struct.unpack_from("<4s5H3I2H", raw, end)
            exact(fields[:4], (b"PK\x03\x04", 20, 0, 0), "deterministic local header")
            exact((fields[6], fields[7], fields[8], fields[9], fields[10]),
                  (info.CRC, info.file_size, info.file_size, len(info.filename), 0), "local ZIP lengths/CRC")
            exact(raw[end+30:end+30+len(info.filename)], info.filename.encode(), "literal Full member location")
            end += 30 + len(info.filename) + info.file_size
            with source.open(info) as stream:
                data = stream.read(info.file_size + 1)
            exact(len(data), info.file_size, "complete bounded member")
            files[info.filename] = data
        exact(source.start_dir, end, "no hidden local records")
        require(len(raw) >= 22 and raw[-22:-18] == b"PK\x05\x06", "canonical Full ZIP end")
        footer = struct.unpack("<4s4H2IH", raw[-22:])
        exact(footer, (b"PK\x05\x06", 0, 0, 10, 10, len(raw)-end-22, end, 0), "closed Full central directory")
    exact(files["portable.zip"], portable.raw, "Full contains the exact already tested Portable")
    exact(files["Pianino_Studio_Setup.exe"], ordinary, "Full ordinary Setup bytes")
    metadata = common.parse_json(files["setup-build.json"])
    exact(metadata, dict(schema="pianino.rust-setup.kit.v1", setup_commit=commit, channel_configured=False,
        publisher_signature_verified=False, public_release=False, payload_included=False, runtime_trust_override=False),
        "ordinary Setup kit has no runtime trust")
    manifest = files["resources/current-bundle/current-bundle.json"]
    archive = files["resources/current-bundle/current.pianino.zip"]
    summary = resources.inspect_resources(portable.files["build.json"], manifest, archive)
    selector(files[SELECTOR], portable, manifest, archive, summary)
    schema = "pianino-native-full-v2" if "package_manifest_sha256" in summary else "pianino-native-full-v1"
    exact(common.parse_json(files["full.json"]), dict(schema=schema, kind="full",
        application=portable.binding(), setup=dict(source_commit=commit, sha256=digest(ordinary), bytes=len(ordinary)),
        current_bundle=resources.package_pin(portable.files["build.json"]), initial_music=summary,
        initial_policy="only-new-music-directory", channel_configured=False, publisher_signature_verified=False,
        public_release=False, full_release_accepted=False,
        files=[dict(path=name, bytes=len(data), sha256=digest(data)) for name, data in sorted(files.items())
               if name not in ("full.json", "SHA256SUMS.txt")]), "independent Full metadata and inventory")
    exact(files["SHA256SUMS.txt"], "".join(f"{digest(data)}  {name}\n" for name, data in sorted(files.items())
        if name != "SHA256SUMS.txt").encode(), "independent Full member hashes")
    require(b"UNCONFIGURED" in files["README_RU.txt"]
            and ("music уже существует" if "package_manifest_sha256" in summary else "существующая")
                in files["README_RU.txt"].decode().lower(),
            "Full help must describe actual unconfigured and preservation limits")
    return files, summary


def public_resources(manifest, archive):
    if common.parse_json(manifest).get("schema") == "pianino-current-bundle-v2":
        return music.public_resources(manifest, archive)
    from test_current_delivery import prepared_bytes
    expected_manifest, expected_archive, _ = prepared_bytes()
    exact((manifest, archive), (expected_manifest, expected_archive), "only public one-song fixture; no private active/trash")
    with zipfile.ZipFile(io.BytesIO(archive)) as source:
        return {name: source.read(name) for name in source.namelist()}


def snapshot(folder, rows):
    require(type(rows) is list and len(rows) <= 32, "bounded actual synthetic profile inventory")
    paths = [row["path"] for row in rows]
    exact(paths, sorted(set(paths)), "ordered unique actual profile paths")
    for name in paths:
        common.safe_relative(name)
    return {row["path"]: common.load_file(folder, row, 2 << 20) for row in rows}


def initial_library(files, summary, bundle):
    if "package_manifest_sha256" in summary:
        return music.profile(files, summary, bundle, SENTINELS)["rows"]
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    import legacy_recovery_fixture as independent
    index = files[MUSIC + "music.pnlib"]
    rows = independent.library(index)
    library = common.parse_json(bundle["library.json"])
    expected = library["Songs"][0]["Entry"]
    exact(len(rows), 1, "one actually indexed initial song")
    row = rows[0]
    exact((row["sha256"], row["title"], row["favorite"], row["checked"], row["tags"]),
          (expected["ContentHash"], expected["Title"], False, False, []), "actual initial row comes from pinned active song")
    exact(files[MUSIC + row["path"]], bundle["songs/" + expected["FileName"]], "actual indexed music bytes")
    info = str(PurePosixPath(row["path"]).with_suffix(".info"))
    exact(set(files), set(SENTINELS) | {MUSIC + "music.pnlib", MUSIC + "initial-full.v1", MUSIC + row["path"], MUSIC + info},
          "initial publication has only exact index, score, metadata and marker")
    sidecar = common.parse_json(files[MUSIC + info])
    require(len(sidecar["Songs"]) == 1 and not sidecar["Collections"]
            and sidecar["Songs"][0]["Entry"]["Title"] == expected["Title"]
            and sidecar["Songs"][0]["Entry"]["ContentHash"] == expected["ContentHash"], "actual song metadata belongs to source")
    wanted = ("PNINITIAL1\n" + summary["manifest_sha256"] + "\n" + summary["archive_sha256"] + "\n1\n"
              + digest(index) + "\nEND PNINITIAL1\n").encode()
    exact(files[MUSIC + "initial-full.v1"], wanted, "atomic initial marker binds the actual index")
    for name, data in SENTINELS.items():
        exact(files[name], data, "unrelated profile setting preserved")
    return rows


def semantic(raw, summary, published):
    keys = ("manifest_sha256", "archive_sha256", "tracks", "originals", "covers", "bytes")
    header = "PNCURRENT1"
    if "package_manifest_sha256" in summary:
        header = "PNCURRENT2"
        keys = keys[:-1] + ("trash", "optional_auto_missing", "metadata_files", "package_manifest_sha256", "bytes")
    exact(raw, (header + "\n" + "".join(f"{key}={summary[key]}\n" for key in keys)
                + f"published={'true' if published else 'false'}\nEND {header}\n").encode(), "actual exact companion result")


def initial_log(raw, summary):
    require(type(raw) is bytes and len(raw) <= 8192 and b"\r" not in raw, "bounded initial import log")
    header = re.match(rb"PNINITIAL-COMMAND1 ([1-9][0-9]*)\n", raw)
    require(header is not None and raw.endswith(b"PNINITIAL-EXIT1 0\n"), "real companion process header and successful exit")
    common.pid(int(header[1]))
    semantic(raw[header.end():-len(b"PNINITIAL-EXIT1 0\n")], summary, True)


def trial_observation(observed, pid, opened, count):
    exact(observed["pid"], pid, "observed same Studio PID")
    exact(observed["client"], [960, 600], "bounded actual Studio client")
    # Metric 315 describes Book::is_home(), not the currently drawn panel.
    # Opening My Music changes app.music; it must not load a composition,
    # leave the empty document state, advance playback or produce sound.
    exact([observed[key] for key in ("home", "notes", "frame", "audio", "library_open", "binding_error")],
          [1, 0, 0, 0, int(opened), 0], "silent actual first profile UI")
    if opened:
        exact([observed[key] for key in ("library_count", "library_rows", "library_marked", "library_current")],
              [count, count, min(count, 1), 0], "actual visible library count, selection and idle state")


def trial(folder, row, package, mode, count, sequence):
    require(row["mode"] == mode and row["helper_exit_code"] == row["child_exit_code"] == 0,
            "real helper and Studio exited normally")
    pid, helper = common.pid(row["pid"]), common.pid(row["helper_pid"])
    require(pid != helper and row["manager_pid"] not in (pid, helper), "distinct owned native processes")
    exact(row["image_sha256"], digest(package.files["Pianino_Studio.exe"]), "actual retained Studio image")
    raw = common.load_file(folder, row["log"], 16384)
    lines = raw.decode("ascii").splitlines()
    expected = [f"PNSETUP-COMMAND1 {mode} {helper}",
                f"VERIFIED {sequence} {package.source_commit} {package.sha256}"]
    if mode == "launch-installed":
        expected += [f"INSTALLED {package.sha256} {sequence} {sequence} - -"]
    expected += [f"STARTED {pid}"]
    exact(lines[:len(expected)], expected, "actual helper owner and installed source selection")
    before = common.load_file(folder, row["before_library"], 16384)
    require(raw.startswith(before) and b"PNREADY1 " not in before and b"ACCEPTED\n" not in before,
            "startup cannot be acknowledged before the actual library opens")
    frames = [line for line in raw.splitlines(keepends=True) if line.startswith(b"PNREADY1 ")]
    nonce = None
    if mode == "launch-installed":
        exact(frames, [], "ordinary reopen cannot synthesize first-install Ready")
        exact(lines[len(expected):], ["EXIT 0"], "previously accepted installed launcher exited normally")
    else:
        require(len(frames) == 1, "one actual Ready frame")
        nonce = frames[0].decode().split()[3]
        common.ready_frame(frames[0], package.sha256, pid, nonce)
        exact(lines[len(expected):], [frames[0].decode().rstrip("\n"), "ACCEPTED", "EXIT 0"],
              "actual initial startup acknowledgement and exit")
    for name, opened in (("home", False), ("library", True)):
        trial_observation(row[name], pid, opened, count)
    return nonce


def uia(folder, value):
    evidence = value["uia"]
    exact(evidence["client"], setup.UIA_READY, "actual independent UIA client")
    exact(evidence["exit_code"], 0, "UIA process exit")
    lines = common.load_file(folder, evidence["transcript"], 1 << 20).splitlines(keepends=True)
    exact(setup.uia_json(lines[0]), setup.UIA_READY, "raw UIA startup")
    require(len(evidence["commands"]) <= 128 and len(lines) == len(evidence["commands"]) + 1, "complete bounded UIA transcript")
    responses = {}
    for number, (command, raw) in enumerate(zip(evidence["commands"], lines[1:]), 1):
        exact((command["ordinal"], command["response_bytes"], command["response_sha256"]),
              (number, len(raw), digest(raw)), "actual UIA response binding")
        require(command["label"] not in responses, "unique UIA command label")
        response = setup.uia_json(raw)
        require(response.get("ok") is True, "UIA command failed")
        responses[command["label"]] = response["result"]
    for row in value["ui"]:
        nodes = responses[row["label"] + "_snapshot"]
        controls = {item["id"]: item for item in setup.setup_geometry(row["geometry"], row["dialog"])}
        ids = ["6", "7"] if row["dialog"] else ["101", "102", "103", "203", "302"]
        exact([item["id"] for item in nodes], ids, "review/consent UIA controls")
        for node in nodes:
            setup.uia_native_control(node, controls[node["id"]], row["geometry"])
        row_nodes = {node["id"]: node for node in nodes}
        if not row["dialog"]:
            exact(row_nodes["302"]["text"].replace("\r\n", "\n").strip(), row["status"].replace("\r\n", "\n").strip(), "live reviewed status")
            exact(row_nodes["203"]["enabled"], row["apply_enabled"], "live confirmation availability")
    return responses


def verify_document(folder, value, commit):
    exact(value.get("schema"), SCHEMA, "native Full evidence schema")
    exact(value.get("proof_commit"), common.identity(commit, 40), "source-bound Full proof")
    exact(value.get("passed"), True, "native sequence completed")
    for key, expected in FLAGS.items():
        exact(value.get(key), expected, "honest Full scope " + key)
    document = common.parse_json(common.load_file(folder, value["pins"], 8192))
    exact(document, common.parse_json(contract.bounded_file(ROOT / PIN_SOURCE, 8192)), "published real immutable inputs")
    pins = pins_value(document)
    packages = {slot: contract.inspect_portable(common.load_file(folder, value["inputs"][slot], contract.MAX_ZIP),
                pins[slot]["portable_sha256"], pins[slot]["commit"]) for slot in "AB"}
    exact(contract.read_json(packages["B"].files["build.json"]).get("current_bundle_scope"),
          music.SCOPE, "public Full is explicitly a fixture")
    for slot in "AB":
        artifact_origin(common.parse_json(common.load_file(folder, value["artifacts"][slot], 16384)), pins[slot], commit)
    signed, anchor = signatures(folder / "signatures", document, packages, commit)
    ordinary = common.load_file(folder, value["helpers"]["ordinary"], 16 << 20)
    internal = common.load_file(folder, value["helpers"]["internal"], 16 << 20)
    require(ordinary != internal, "ordinary and internal cfg must remain separate")
    for binary in (ordinary, internal):
        contract._pe(binary)
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    for row, role in zip(value["compile"], ("ordinary", "internal")):
        exact(row["role"], role, "actual compilation order")
        exact(row["cfg"], ["current_setup"] + (["current_setup_test", "current_native_proof"] if role == "internal" else []), "exact native build cfg")
        exact(row["exit_code"], 0, "native compiler completed")
        exact(row["anchor"], digest((folder / "signatures/setup-public.bin").read_bytes()) if role == "internal" else None, "compile-time authority only")
        exact(common.load_file(folder, row["log"], 65536), b"", "warning-free native compile log")
    exact(len(value["compile"]), 2, "exact ordinary/internal compile coverage")
    tests = value["native_tests"]
    exact(tests["compile_exit_code"], 0, "actual native test harness compilation")
    exact(common.load_file(folder, tests["compile_log"], 65536), b"", "native tests warning-free compilation")
    exact([row["name"] for row in tests["runs"]], list(INITIAL_TESTS), "exact native Full contract test names")
    for row in tests["runs"]:
        exact(row["exit_code"], 0, "actual Full test process exit")
        exact(common.load_file(folder, row["stderr"], 4096), b"", "native test stderr")
        stdout = common.load_file(folder, row["stdout"], 32768).decode().replace("\r\n", "\n")
        require(stdout.count("running 1 test\n") == 1 and stdout.count("test " + row["name"] + " ... ok\n") == 1
            and re.search(r"^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
                          + str(setup.SETUP_TEST_COUNT - 1) + r" filtered out; finished in [^\n]+$", stdout, re.M),
            "actual exact native test result")
    raw = common.load_file(folder, value["full"], 544 << 20)
    files, summary = full_archive(raw, packages["B"], ordinary, commit)
    exact(value["deterministic_repeat"], dict(bytes=len(raw), sha256=digest(raw)), "second actual Full has identical bytes")
    bundle = public_resources(files["resources/current-bundle/current-bundle.json"], files["resources/current-bundle/current.pianino.zip"])
    fixture = common.parse_json(common.load_file(folder, value["fixture"], 16384))
    for key, expected in dict(schema="pianino.full.public-fixture.v2", scope=music.SCOPE,
        synthetic_fixture=True, user_playlist=False, personal_music_used=False, active=1, trash=2,
        pending_queue=1, metadata_files=2, public_fixture_only=True, personal_full_accepted=False,
        companion_sha256=digest(packages["B"].files["pianino-profile.exe"]),
        current_bundle=resources.package_pin(packages["B"].files["build.json"]), initial_music=summary).items():
        exact(fixture.get(key), expected, "actual original Portable fixture receipt " + key)
    exact(fixture["source_manifest"], [dict(path=name, bytes=len(data), sha256=digest(data))
        for name, data in sorted(music.source_files().items())], "actual fixture source provenance")
    commands = fixture["actual_commands"]
    exact([row["command"] for row in commands], ["--preview-legacy-music", "--export-legacy-music",
        "--prepare-personal-current-bundle"], "real fixture producer route")
    for row in commands:
        exact(row["exit_code"], 0, "actual fixture companion exit")
    for row, published in zip(commands[:2], (False, True)):
        wanted = ("PIANINO-MUSIC-TRANSFER-1\nmanifest_sha256=" + summary["package_manifest_sha256"]
            + f"\nscope=music-only\nactive=1\ntrash=2\noptional_auto_missing=1\nfiles={len(bundle)-1}\n"
            + f"published={'true' if published else 'false'}\nsettings_migrated=false\nautoplay=false\n")
        exact(row["stdout"], wanted, "actual public music export receipt")
    semantic(commands[2]["stdout"].encode(), summary, True)
    full_candidate = contract.read_candidate(folder / value["software_full"]["file"], value["software_full"]["sha256"], expected_commit=pins["B"]["commit"])
    update_candidate = contract.read_candidate(folder / value["software_update"]["file"], value["software_update"]["sha256"], expected_commit=pins["B"]["commit"],
        previous=packages["A"], previous_sequence=pins["A"]["sequence"])
    exact((full_candidate.manifest["kind"], update_candidate.manifest["kind"]), ("full", "update"), "actual candidate roles")
    exact((full_candidate.manifest["release_sequence"], update_candidate.manifest["release_sequence"]),
          (pins["B"]["sequence"], pins["B"]["sequence"]), "same actual candidate sequence")
    exact(full_candidate.portable.raw, packages["B"].raw, "unchanged Full software payload")
    exact(update_candidate.portable.raw, packages["B"].raw, "same exact Update software payload")
    exact([row["label"] for row in value["trials"]], [row[0] for row in TRIALS], "all native Full/Update routes")
    for row, (label, slot, mode, count) in zip(value["trials"], TRIALS):
        exact(row["slot"], slot, "native source selection")
        exact(row["helper_image_sha256"], digest(internal), "actual retained helper is the source-built internal Setup")
        exact(row["root"], "new" if label.startswith("reopen-") else "update" if label.startswith("update-") else label,
              "actual installed root for each launch")
        trial(folder, row, packages[slot], mode, count, pins[slot]["sequence"])
    profiles = {row["stage"]: snapshot(folder, row["files"]) for row in value["profiles"]}
    exact(set(profiles), {"new-before", "new-after", "existing-before", "existing-after",
        "update-before", "update-after-A", "update-after-B", "race-before", "race-after", "ordinary-before", "ordinary-after",
        "new-before-cancel", "new-cancelled", "new-restored", "new-reopened", "new-retried"}, "exact profile readback stages")
    for stage in ("new-before", "update-before", "update-after-A", "update-after-B", "race-before", "ordinary-before", "ordinary-after"):
        exact(profiles[stage], SENTINELS, "no seed or profile change " + stage)
    initial = music.profile(profiles["new-after"], summary, bundle, SENTINELS)
    for stage in ("new-before-cancel", "new-cancelled"):
        exact(profiles[stage], profiles["new-after"], "native preview/cancellation changed no profile bytes")
    music.profile(profiles["new-restored"], summary, bundle, SENTINELS, restored=True)
    for stage in ("new-reopened", "new-retried"):
        exact(profiles[stage], profiles["new-restored"], "reopen/duplicate restoration cannot change stored music")
    exact(profiles["existing-before"], setup.fixture_files(), "actual saved existing Music fixture")
    exact(profiles["existing-after"], profiles["existing-before"], "existing Music/profile preserved byte for byte")
    exact(profiles["race-after"], {**SENTINELS, RACE_FILE: RACE_BYTES}, "racing destination remains intact")
    logs = {row["root"]: {r["path"]: common.load_file(folder, r, 16384) for r in row["files"]} for row in value["initial_logs"]}
    exact(set(logs), {"new", "existing", "update", "race"}, "all initial-music log inventories")
    exact(len(logs["new"]), 1, "one real initial companion")
    initial_log(next(iter(logs["new"].values())), summary)
    for name in ("existing", "update", "race"):
        exact(logs[name], {}, "no initial companion ran for " + name)
    states = {row["root"]: snapshot(folder, row["files"]) for row in value["states"]}
    for name in ("new", "existing", "update"):
        state = setup.replay(states[name], pins, packages)
        exact((state["active"], state["pending"], state["routes"]["B"]), ("B", None, "Accepted"), "actual accepted installed state " + name)
        expected_events = [("Initialize", "A"), ("Offer", "B"), ("Activate", "B")] if name == "update" else [("Initialize", "B")]
        exact(state["events"], expected_events, "actual durable initial/update transitions")
    exact(states["race"], {}, "failed initial seed has no accepted trial or deployment")
    for row in value["retained"]:
        slots = set("AB" if row["root"] == "update" else "B")
        exact(set(row["releases"]), slots, "exact retained version selection")
        exact(set(row["packages"]), slots, "exact retained original package selection")
        exact(common.load_file(folder, row["launcher"], 16 << 20), internal, "retained exact native launcher")
        identity = common.load_file(folder, row["identity"], 131400)
        exact(common.load_file(folder, row["intent"], 131400), identity, "installation intent and complete identity agree")
        first = "A" if row["root"] == "update" else "B"
        profile_identity = setup.setup_identity(identity, anchor, packages[first].sha256, digest(internal))
        profile_words = identity.decode().split("\n")[2]
        actual_profile = b"".join(int(profile_words[i:i+4], 16).to_bytes(2, "little") for i in range(0, len(profile_words), 4)).decode("utf-16-le")
        require(actual_profile.removeprefix("\\\\?\\").casefold() == row["profile_path"].replace("/", "\\").casefold(),
                "retained setup profile is the actual selected profile")
        if row["root"] != "race":
            exact(states[row["root"]]["profile.identity"], profile_identity, "durable first launch belongs to the selected profile")
        for slot, payloads in row["releases"].items():
            exact(snapshot_large(folder, payloads), packages[slot].files, "retained exact application files " + row["root"] + slot)
            signed_row = next(item for item in signed["envelopes"] if item["name"] == slot)
            expected_package = {"portable.zip": packages[slot].raw,
                "portable.zip.key": common.load_file(folder / "signatures", signed["public"], 384),
                "portable.zip.pnup4": common.load_file(folder / "signatures", signed_row["manifest"], 1024),
                "portable.zip.sig": common.load_file(folder / "signatures", signed_row["signature"], 384)}
            exact([item["path"] for item in row["packages"][slot]], list(expected_package), "four retained signed package inputs")
            exact({item["path"]: common.load_file(folder, item, contract.MAX_ZIP) for item in row["packages"][slot]},
                  expected_package, "preserved original signed Portable inputs")
        if row["root"] == "new":
            exact(snapshot(folder, row["resources"]), {"current-bundle.json": files["resources/current-bundle/current-bundle.json"],
                "current.pianino.zip": files["resources/current-bundle/current.pianino.zip"]}, "retained initial source bytes")
        else:
            exact(row["resources"], [], "existing/update/race retains no optional seed")
    exact([row["root"] for row in value["retained"]], ["new", "existing", "update", "race"], "exact retained install scope")
    responses = uia(folder, value)
    labels = {row["label"]: row for row in value["ui"]}
    require(len(labels) == len(value["ui"]), "unique native review stages")
    for row in value["retained"]:
        label = "update-A-plan" if row["root"] == "update" else row["root"] + "-plan"
        nodes = {node["id"]: node for node in responses[label + "_snapshot"]}
        exact(nodes["103"]["value"], row["profile_path"], "actual UIA selected profile binding")
    require("Начальная музыка Full · партий: 1." in labels["new-plan"]["status"] and labels["new-plan"]["apply_enabled"], "new Full plan visibly names its actual seed")
    require("Сохранённая корзина: 2 записей; метаданные: 2 файлов." in labels["new-plan"]["status"]
            and "Восстановление корзины выполняется отдельно по вашей команде." in labels["new-plan"]["status"],
            "native review must disclose saved trash/metadata and separate restoration consent")
    require("уже есть Music" in labels["existing-plan"]["status"] and labels["existing-plan"]["apply_enabled"], "existing library preservation is explicit")
    require("Начальная музыка Full" not in labels["update-B-plan"]["status"], "Update cannot offer seed")
    require("Доверенный издатель не задан" in labels["ordinary-refused"]["status"]
            and not labels["ordinary-refused"]["apply_enabled"], "ordinary Full remains unconfigured")
    require("Действие не завершено" in labels["race-failed"]["status"] and "изменилась после просмотра" in labels["race-failed"]["status"], "seed race cannot become successful installation")
    exact(value["ordinary_installation_exists"], False, "ordinary refusal created no installation")
    exact(value["cancelled_installation_exists"], False, "cancelled explicit consent created no installation")
    exact(value["race_studio_logs"], [], "failed seed did not run Studio")
    exact([row["label"] for row in value["confirmations"]], ["new-cancel", "new", "existing", "update-A", "update-B", "race"], "explicit native consent for every action")
    for row in value["confirmations"]:
        require(row["dialog_pid"] == row["manager_pid"] and row["dialog_hwnd"] > 0, "confirmation belongs to actual wizard")
        exact(row["choice"], "no" if row["label"] == "new-cancel" else "yes", "observed explicit choice")
        require(row["label"] + "-confirmation" in labels, "actual confirmation UIA snapshot absent")
        commands = [command for command in value["uia"]["commands"] if command["label"] == row["label"] + "_choice"]
        require(len(commands) == 1 and commands[0]["request"] == dict(op="invoke", id="7" if row["choice"] == "no" else "6")
                and responses[row["label"] + "_choice"] is True, "explicit consent comes from the actual native dialog")
    copied = value["copy_route"]
    for row, published in ((copied["preview"], False), (copied["copy"], True)):
        exact(row["exit_code"], 0, "existing GUI companion command on native Full")
        exact(common.load_file(folder, row["stderr"], 4096), b"", "copy command stderr")
        semantic(common.load_file(folder, row["stdout"], 4096), summary, published)
    exact(snapshot(folder, copied["files"]), {"current-bundle.json": files["resources/current-bundle/current-bundle.json"],
        "current.pianino.zip": files["resources/current-bundle/current.pianino.zip"]}, "existing copy entry retains the complete exact active archive")
    exact([row["root"] for row in value["wizard_exits"]],
          ["ordinary", "new", "reopen-restore", "reopen-restored", "existing", "update", "race"], "every actual wizard process closed")
    exits = {row["root"]: row for row in value["wizard_exits"]}
    for row in exits.values():
        common.pid(row["pid"])
        exact(row["exit_code"], 0, "native wizard normal exit")
    for row in value["trials"]:
        manager = "update" if row["label"].startswith("update-") else row["label"]
        exact(row["manager"], manager, "actual retained launcher/wizard role")
        exact(row["manager_pid"], exits[manager]["pid"], "same actual manager completed")
    exact([row["path"] for row in value["source_manifest"]], list(sources()), "complete exact Full/helper reader source closure")
    for row in value["source_manifest"]:
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "exact source-bound proof " + row["path"])
    for row in value["wizard_captures"]:
        raw_image = common.load_file(folder, row, 4 << 20)
        geometry = row["geometry"]
        setup.setup_geometry(geometry, row["dialog"])
        _checked, rgb = setup.native_png(raw_image, *geometry["client"], dialog=row["dialog"], pixels=True)
        setup.neon_controls(rgb, *geometry["client"], geometry)
    require({row["label"] for row in value["wizard_captures"]} >= {"ordinary-refused", "new-plan", "existing-plan", "race-failed"}, "actual reviewed wizard images missing")
    installed = next(row for row in value["retained"] if row["root"] == "new")
    observations = music.native(folder, value["music"], {row["label"]: row for row in value["trials"]},
        installed["profile_path"], digest(packages["B"].files["pianino-profile.exe"]),
        initial["origin_sha256"], packages["B"].sha256)
    exact([row["label"] for row in value["captures"]], ["new", *music.FRAMES], "actual first library and restore/reopen frames")
    image = value["captures"][0]
    exact((image["label"], image["pid"], image["width"], image["height"], image["scene"]),
          ("new", value["trials"][0]["pid"], 960, 600, "library-selected-one"), "initial image belongs to real first profile")
    checked_image = common.png(common.load_file(folder, image, 4 << 20), 960, 600, "library-selected-one")
    for key in ("colors", "palette", "scene_region"):
        exact(image[key], checked_image[key], "independent initial library PNG " + key)
    for image in value["captures"][1:]:
        observed = observations[image["label"]]
        exact((image["pid"], image["hwnd"], image["width"], image["height"], image["scene"], image["marked"], image["theme"]),
              (observed["pid"], observed["hwnd"], 960, 600, "saved-trash", music.FRAMES[image["label"]], "neon"),
              "saved-trash screenshot belongs to the actual observed state")
        checked = music.png(common.load_file(folder, image, 4 << 20), image["marked"])
        music.capture_geometry(image["geometry"])
        require(type(image["capture_flags"]) is int and image["capture_flags"] in (1, 3),
                "actual owned Full PrintWindow capture flags")
        for key in ("colors", "palette", "regions", "row_rgb", "row_pixels"):
            exact(image[key], checked[key], "independent actual saved-trash PNG " + key)
    return dict(schema="pianino.rust-full.readback.v2", passed=True, proof_commit=commit,
        application=packages["B"].binding(), full_sha256=digest(raw), initial_music=summary,
        initial_profile_index_verified=True, existing_profile_unchanged=True, update_seed_absent=True,
        raw_music_origin_verified=True, two_distinct_trash_ids_restored=True,
        restore_cancel_unchanged=True, installed_reopen_verified=True, duplicate_restore_unchanged=True,
        pending_queue_preserved_inactive=True, native_music_actions=len(value["music"]["commands"]),
        native_music_observations=len(observations),
        seed_failure_halts_before_studio=True, unchanged_portable=True, **FLAGS)


def snapshot_large(folder, rows):
    require(len(rows) == 15, "retained complete fifteen-file release")
    exact([row["path"] for row in rows], sorted(contract.PAYLOAD_LIMITS), "retained release membership")
    return {row["path"]: common.load_file(folder, row, contract.PAYLOAD_LIMITS[row["path"]]) for row in rows}


def negative_controls(folder, original, commit):
    def profile_row(value, stage):
        return next(row for row in value["profiles"] if row["stage"] == stage)
    def observation(value, step):
        return next(row for row in value["music"]["observations"] if row["step"] == step)
    changes = {
        "personal-acceptance": lambda v: v.update(private_full_accepted=True),
        "personal-full-acceptance": lambda v: v.update(personal_full_accepted=True),
        "accessibility-overclaim": lambda v: v.update(accessibility_accepted=True),
        "ordinary-trust": lambda v: v.update(ordinary_channel_configured=True),
        "wrong-actual-row-count": lambda v: v["trials"][0]["library"].update(library_count=65),
        "library-loaded-document": lambda v: v["trials"][0]["library"].update(home=0),
        "library-autoplay": lambda v: v["trials"][0]["library"].update(audio=1),
        "library-not-open": lambda v: v["trials"][0]["library"].update(library_open=0),
        "update-seeded": lambda v: v["trials"][-1]["library"].update(library_count=1),
        "studio-wrong-image": lambda v: v["trials"][0].update(image_sha256="0" * 64),
        "companion-did-not-exit": lambda v: v["trials"][0].update(helper_exit_code=1),
        "missing-source-binding": lambda v: v["source_manifest"].pop(),
        "race-accepted": lambda v: v.update(race_studio_logs=["00000000-first.log"]),
        "ordinary-created-install": lambda v: v.update(ordinary_installation_exists=True),
        "missing-user-consent": lambda v: v["confirmations"].pop(),
        "lost-original-metadata-backup": lambda v: profile_row(v, "new-after").update(files=[row
            for row in profile_row(v, "new-after")["files"] if not row["path"].endswith(".json.bak")]),
        "cancel-wrote-library": lambda v: profile_row(v, "new-cancelled").update(
            files=copy.deepcopy(profile_row(v, "new-restored")["files"])),
        "implicit-trash-activation": lambda v: observation(v, "r1-trash-initial")["values"].update({"191": 3}),
        "same-native-id-for-two-trash-records": lambda v: observation(v, "r1-restored-c")["values"].update({"615": 2}),
        "pending-queue-activated": lambda v: observation(v, "r2-queue-inactive")["values"].update({"617": 1}),
        "reopen-lost-restored-state": lambda v: observation(v, "r2-reopened-c")["values"].update({"614": 1}),
        "duplicate-restore-added-records": lambda v: observation(v, "r2-retry-completed")["values"].update({"609": 2}),
        "missing-native-restore-confirmation": lambda v: v["music"]["commands"].pop(11),
        "foreign-restore-window": lambda v: observation(v, "r1-confirm-restore").update(hwnd=0),
        "companion-reports-old-trash": lambda v: v["music"]["listings"][1].update(
            stdout=copy.deepcopy(v["music"]["listings"][0]["stdout"])),
        "reopen-profile-changed": lambda v: profile_row(v, "new-reopened").update(
            files=copy.deepcopy(profile_row(v, "new-after")["files"])),
    }
    rejected = []
    for label, change in changes.items():
        value = copy.deepcopy(original)
        change(value)
        try:
            verify_document(folder, value, commit)
        except (ValueError, KeyError, TypeError, IndexError):
            rejected.append(label)
        else:
            raise ValueError("false Full claim accepted: " + label)
    return rejected


def extract_artifacts(folder, commit):
    document = common.parse_json(contract.bounded_file(ROOT / PIN_SOURCE, 8192))
    pins = pins_value(document)
    for slot in "AB":
        meta = common.parse_json(contract.bounded_file(folder / f"artifact-{slot}.json", 16384))
        origin = artifact_origin(meta, pins[slot], commit)
        path = folder / f"source-{slot}.zip"
        require(path.is_file() and not path.is_symlink() and path.stat().st_size == origin["bytes"], "original artifact size")
        hashed = hashlib.sha256()
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1 << 20), b""):
                hashed.update(chunk)
        exact(hashed.hexdigest(), origin["sha256"], "original GitHub artifact digest")
        names = {"Pianino_Studio_3.18.7_Rust_Portable.zip": contract.MAX_ZIP}
        if slot == "B":
            names.update({"resources/current-bundle/current-bundle.json": 512 << 10,
                          "resources/current-bundle/current.pianino.zip": 256 << 20, "full-fixture.json": 16384})
        selected = {}
        with zipfile.ZipFile(path) as archive:
            members = archive.infolist()
            require(0 < len(members) <= 10000, "bounded original artifact entries")
            for name, limit in names.items():
                matches = [entry for entry in members if entry.filename == name]
                require(len(matches) == 1, "exact original member absent or ambiguous: " + name)
                item = matches[0]
                require(0 < item.file_size <= limit and not item.flag_bits & 1 and item.compress_type in (0, 8), "bounded artifact member")
                with archive.open(item) as stream:
                    selected[name] = stream.read(item.file_size + 1)
                exact(len(selected[name]), item.file_size, "complete original member")
        package = contract.inspect_portable(selected.pop("Pianino_Studio_3.18.7_Rust_Portable.zip"), pins[slot]["portable_sha256"], pins[slot]["commit"])
        with (folder / f"portable-{slot}.zip").open("xb") as target:
            target.write(package.raw)
        if slot == "B":
            public_resources(selected["resources/current-bundle/current-bundle.json"], selected["resources/current-bundle/current.pianino.zip"])
            resources.inspect_resources(package.files["build.json"], selected["resources/current-bundle/current-bundle.json"], selected["resources/current-bundle/current.pianino.zip"])
            for name, raw in selected.items():
                destination = folder / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                with destination.open("xb") as target:
                    target.write(raw)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--signature-inputs", action="store_true")
    parser.add_argument("--extract-artifacts", type=Path)
    parser.add_argument("--proof", type=Path)
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--commit")
    for name in ("pins", "a-zip", "b-zip", "output"):
        parser.add_argument("--" + name, type=Path)
    args = parser.parse_args()
    if args.self_test:
        import unittest
        import test_rust_full_receipt
        result = unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromModule(test_rust_full_receipt))
        require(result.wasSuccessful(), "Full reader controls failed")
        return
    common.identity(args.commit, 40)
    if args.extract_artifacts:
        extract_artifacts(args.extract_artifacts, args.commit)
    elif args.signature_inputs:
        document, packages = inputs(args.pins, {"A": args.a_zip, "B": args.b_zip})
        with args.output.open("xb") as target:
            target.write(contract.json_bytes(signature_inputs(document, packages, args.commit)))
    else:
        value = common.parse_json(contract.bounded_file(args.proof, 2 << 20))
        result = verify_document(args.proof.parent, value, args.commit)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(args.proof.parent, value, args.commit)
        print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
