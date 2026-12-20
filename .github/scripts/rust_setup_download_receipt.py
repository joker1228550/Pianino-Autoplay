"""Independent source-bound readback for explicit signed-package acquisition.

The HTTP fixture is literal loopback in a compile-time internal-test build.
The public kit remains UNCONFIGURED. This reader never executes a PE, installs
software, follows a URL, or treats the fixture key as a publisher authority.
"""
import argparse
import copy
import json
from pathlib import Path
import re
import tempfile
from types import SimpleNamespace

import rust_setup_receipt as setup

common, contract, ROOT = setup.common, setup.contract, setup.ROOT
require, exact, digest = setup.require, setup.exact, setup.digest
UPSTREAM = dict(commit="b5f16d59a3ded3bd78ae61d8d6823df5403e21ee", run_id=50416536651,
                run_attempt=1, artifact_id=17279691478, artifact_bytes=116454672,
                artifact_sha256="9e4decba72e85dd3998d9dcf5718f3b4554b7c5a6c243d58e21fa0fb066df941")
FIXTURE_ANCHOR = "718698c06b79fb8000724b6c36fc65aad1af8bb8e725a65f6a1a37237c6c6f16"
PRIOR_PROOF = dict(file="upstream-proof.json", bytes=93827,
                   sha256="45b00ad872743ef393a061ef97e7179c2f25aab042e984e0ead165b9a2d96407")
PINS = {
    "A": dict(commit="3f3ffe42dcd9685fcd07be2ac3df97b46487ec2a", sequence=3,
              portable_sha256="19ef8bd840caab5eacf501df6e6a8740519947e5fed30ea639f9439c2d3c8d1d",
              run_id=50404046599, run_attempt=1),
    "B": dict(commit="c0d7a458badfa3b931dd12dd1e96a89c8f16c04a", sequence=4,
              portable_sha256="f293a358eaebabb30a577981e6b369d3d3c198658b9376c0fb8be18cc74de888",
              run_id=50414293492, run_attempt=1),
}
SOURCE_FILES = tuple(dict.fromkeys((*setup.SOURCE_FILES,
    ".github/scripts/rust_setup_download_receipt.py", ".github/scripts/rust_setup_download_trial.py",
    ".github/workflows/pianino-rust-setup-download.yml")))
CLAIMS = dict(schema="pianino.rust-setup-download.native.v1", passed=True,
              synthetic_profile=True, user_playlist_used=False, physical_input=False,
              physical_audio=False, inference=False, publisher_signature_verified=False,
              ordinary_channel_configured=False, production_download_channel=False,
              automatic_update=False, runtime_trust_override=False, release_accepted=False,
              transport_fixture="literal-loopback-http-compile-time-test-only")
NEGATIVE = ("bad-key", "bad-signature", "oversized-manifest", "redirect", "auth", "encoded",
            "wrong-length", "truncated", "wrong-hash", "cancel", "deadline", "invalid-url")
CASES = ("ordinary", "ordinary-helper", *NEGATIVE, "review", "apply")
SUFFIXES = (".key", ".pnup4", ".sig", "")


def artifact(value):
    for key, expected in dict(id=UPSTREAM["artifact_id"],
        name=f"pianino-rust-setup-proof-{UPSTREAM['run_id']}-{UPSTREAM['run_attempt']}",
        size_in_bytes=UPSTREAM["artifact_bytes"], expired=False,
        digest="sha256:" + UPSTREAM["artifact_sha256"]).items():
        exact(value.get(key), expected, "fixed upstream artifact " + key)
    exact(value["workflow_run"]["id"], UPSTREAM["run_id"], "upstream run")
    exact(value["workflow_run"]["head_sha"], UPSTREAM["commit"], "upstream setup source")


def fixture(folder):
    info = common.parse_json(contract.bounded_file(folder / "fixture.json", 8192))
    exact(info["upstream"], UPSTREAM, "immutable successful setup input")
    artifact(common.parse_json(contract.bounded_file(folder / "artifact.json", 16384)))
    pins, packages = setup.inputs(folder / "pins.json", {s: folder / ("portable-" + s + ".zip") for s in "AB"})
    exact(pins, dict(schema="pianino.rust-setup.inputs.v1", slots=PINS), "fixed old C/D payloads")
    signatures = setup.signatures(folder / "signatures", pins, packages, UPSTREAM["commit"])
    exact(signatures["public"]["sha256"], FIXTURE_ANCHOR, "fixed pre-existing CI public key")
    exact(info["anchor"], signatures["public"]["sha256"], "compiled fixture anchor")
    exact(info["prior_proof"], PRIOR_PROOF, "fixed successful prior receipt")
    upstream = common.parse_json(contract.bounded_file(folder / "upstream-proof.json", common.MAX_SMALL))
    setup.flags(upstream)
    exact(upstream["setup_commit"], UPSTREAM["commit"], "prior proof source")
    exact(upstream["application_commits"], {s: PINS[s]["commit"] for s in "AB"}, "prior payload commits")
    exact(common.load_file(folder, info["prior_proof"], common.MAX_SMALL),
          (folder / "upstream-proof.json").read_bytes(), "prior proof bytes")
    return info, pins, packages, signatures


def prepare(source, metadata, output):
    require(not output.exists(), "fixture output must be new")
    value = common.parse_json(contract.bounded_file(metadata, 16384))
    artifact(value)
    prior = source / "proof"
    raw = contract.bounded_file(prior / "rust-setup-native.json", common.MAX_SMALL)
    exact((len(raw), digest(raw)), (PRIOR_PROOF["bytes"], PRIOR_PROOF["sha256"]), "fixed upstream proof bytes")
    receipt = common.parse_json(raw)
    setup.flags(receipt)
    exact(receipt["setup_commit"], UPSTREAM["commit"], "fixed successful setup source")
    pins = common.parse_json(common.load_file(prior, receipt["pins"], 8192))
    exact(pins, dict(schema="pianino.rust-setup.inputs.v1", slots=PINS), "fixed fixture pins")
    packages = {s: contract.inspect_portable(common.load_file(prior, receipt["inputs"][s], contract.MAX_ZIP),
                 PINS[s]["portable_sha256"], PINS[s]["commit"]) for s in "AB"}
    signed = setup.signatures(prior / "signatures", pins, packages, UPSTREAM["commit"])
    exact(signed["public"]["sha256"], FIXTURE_ANCHOR, "pre-existing signed fixture key")
    output.mkdir(parents=True)
    (output / "artifact.json").write_bytes(metadata.read_bytes())
    (output / "upstream-proof.json").write_bytes(raw)
    (output / "pins.json").write_bytes(common.load_file(prior, receipt["pins"], 8192))
    for slot in "AB":
        (output / ("portable-" + slot + ".zip")).write_bytes(packages[slot].raw)
    # Only referenced, bounded public evidence is copied, never an executable
    # or a private signing key from the previous artifact.
    destination = output / "signatures"
    destination.mkdir()
    (destination / "setup-signatures.json").write_bytes((prior / "signatures/setup-signatures.json").read_bytes())
    for row in [signed["public"], signed["input"],
                *(r[key] for r in signed["envelopes"] for key in ("manifest", "signature"))]:
        data = common.load_file(prior / "signatures", row, 16384)
        (destination / row["file"]).write_bytes(data)
    info = dict(schema="pianino.rust-setup-download.fixture.v1", upstream=UPSTREAM,
                anchor=signed["public"]["sha256"],
                prior_proof=dict(file="upstream-proof.json", bytes=len(raw), sha256=digest(raw)))
    (output / "fixture.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
    fixture(output)
    return dict(prepared=True, internal_anchor=info["anchor"], publisher_key_used=False)


def flags(value):
    for key, expected in CLAIMS.items():
        exact(value.get(key), expected, "download claim " + key)


def bounded_exit(value):
    require(type(value) is int and 0 <= value < 2**32, "unobserved process completion")


def worker_evidence(owned, name, elapsed, body):
    common.pid(owned["pid"])
    exact(owned["before"], None, "retained download worker was not alive")
    bounded_exit(owned["after"])
    exact(owned["wait_timeout_ms"], 5000, "worker cancellation wait bound")
    exact(owned["reported_pid_after"], 0, "completed worker remains exposed as running")
    require(type(owned["wait_elapsed_ms"]) is int and 0 <= owned["wait_elapsed_ms"] <= 5500, "owned worker did not finish promptly")
    require(type(elapsed) is int and elapsed >= 0, "missing observed acquisition duration")
    if name == "deadline":
        require("общее время" in body and 10_000 <= elapsed <= 18_000, "wall-clock deadline not observed")
    else:
        exact(name, "cancel", "worker lifecycle case")
        require("отменено" in body, "native cancellation did not produce refusal")


def stage_evidence(rows, files):
    exact(rows, [dict(path=name, bytes=len(raw), sha256=digest(raw))
                 for name, raw in sorted(files.items())], "downloaded stage bytes equal signed fixture")


def requests(rows, packages, signed, folder, port):
    require(type(rows) is list and len(rows) < 64, "unbounded HTTP log")
    envelope = next(r for r in signed["envelopes"] if r["name"] == "A")
    original = {
        ".key": common.load_file(folder / "fixtures/signatures", signed["public"], 384),
        ".pnup4": common.load_file(folder / "fixtures/signatures", envelope["manifest"], 1024),
        ".sig": common.load_file(folder / "fixtures/signatures", envelope["signature"], 384),
        "": packages["A"].raw,
    }
    grouped = {name: [] for name in CASES}
    for index, row in enumerate(rows):
        exact(row["index"], index, "HTTP request order")
        require(row["case"] in grouped, "unexpected network request case")
        exact(row["method"], "GET", "only read-only fixture requests")
        exact(row["path"], f"/{row['case']}/portable.zip{row['suffix']}", "exact direct request path")
        require(row["suffix"] in SUFFIXES, "unexpected fixture sidecar")
        exact(row["request_headers"], dict(authorization=None, proxy_authorization=None,
              cookie=None, accept_encoding="identity", host=f"127.0.0.1:{port}"), "literal loopback with no ambient authentication/cookies/compression")
        bounded_exit(row["body_bytes"])
        require(row["body_bytes"] <= len(original[row["suffix"]]) + 1, "fixture response too large")
        grouped[row["case"]].append(row)
    for name, group in grouped.items():
        expected = [] if name in ("ordinary", "ordinary-helper", "invalid-url") else list(SUFFIXES)
        if name in ("bad-key", "bad-signature"): expected = list(SUFFIXES[:3])
        if name == "oversized-manifest": expected = list(SUFFIXES[:2])
        if name in ("redirect", "auth", "encoded"): expected = [".key"]
        exact([r["suffix"] for r in group], expected, "signature-before-ZIP/no-redirect request boundary " + name)
        for row in group:
            suffix = row["suffix"]
            status = 302 if name == "redirect" else 401 if name == "auth" else 200
            exact(row["status"], status, "observed HTTP response")
            raw = original[suffix]
            if (name, suffix) in (("bad-key", ".key"), ("bad-signature", ".sig"), ("wrong-hash", "")):
                raw = bytes([raw[0] ^ 1]) + raw[1:]
            length = 1025 if name == "oversized-manifest" and suffix == ".pnup4" else len(raw) + (1 if name == "wrong-length" and suffix == "" else 0)
            exact(row["content_length"], length, "advertised fixture length")
            exact(row["content_encoding"], "gzip" if name == "encoded" else None, "fixture encoding refusal")
            if name == "truncated" and suffix == "": raw = raw[:1024]
            if name in ("cancel", "deadline") and suffix == "":
                require(0 < row["body_bytes"] < 256, "stall fixture did not transfer a bounded partial body")
                exact(row["body_sha256"], digest(b"x" * row["body_bytes"]), "actual stall bytes")
            elif status == 200 and name not in ("encoded", "oversized-manifest", "wrong-length"):
                exact((row["body_bytes"], row["body_sha256"]), (len(raw), digest(raw)), "actual fixture response bytes")
    return grouped


def verify(path, commit):
    folder = path.parent
    value = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    flags(value)
    exact(value["setup_commit"], common.identity(commit, 40), "new download source identity")
    require(not value.get("process_failures"), "native process cleanup failed")
    info, pins, packages, signed = fixture(folder / "fixtures")
    exact(value["application_commits"], {s: PINS[s]["commit"] for s in "AB"}, "old payloads remain explicitly distinct")
    exact([r["path"] for r in value["source_manifest"]], list(SOURCE_FILES), "transitive download source binding")
    for row in value["source_manifest"]:
        exact(row["file"], "source/" + row["path"], "source path binding")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "source " + row["path"])
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    build = common.parse_json(common.load_file(folder, value["compile"], 8192))
    exact(build, dict(schema="pianino.rust-setup-download.compile.v1", setup_commit=commit,
        rustc="1.88.0", target="x86_64-pc-windows-msvc", ordinary_cfg=["current_setup"], ordinary_anchor=None,
        internal_cfg=["current_setup", "current_setup_test", "current_native_proof"], internal_anchor=info["anchor"],
        publisher_key_used=False, runtime_trust_override=False), "compile-time test authority only")
    helpers = {name: common.load_file(folder, value["helpers"][name], 16 << 20) for name in ("ordinary", "internal")}
    require(all(raw.startswith(b"MZ") for raw in helpers.values()) and helpers["ordinary"] != helpers["internal"], "distinct PE builds required")
    for name in ("ordinary-policy", "internal-policy"):
        raw = common.load_file(folder, value["test_logs"][name], 65536).decode("utf-8-sig")
        require("test result: ok. 3 passed; 0 failed; 0 ignored;" in raw, "actual URL/header model tests " + name)
    rows = common.parse_json(common.load_file(folder, value["http_log"], 65536))
    port = value["fixture_port"]
    require(type(port) is int and 0 < port < 65536, "invalid literal loopback fixture port")
    grouped = requests(rows, packages, signed, folder, port)
    outcomes = value["outcomes"]
    exact([r["case"] for r in outcomes], list(CASES), "complete native download controls")
    exact([r["label"] for r in value["ui"]], [name for name in CASES if name != "ordinary-helper"], "ordered native UI page coverage")
    ui = {r["label"]: r for r in value["ui"]}
    expected_inventory = {name: dict(bytes=len(raw), sha256=digest(raw))
                          for name, raw in common.fixture_files().items()}
    for outcome in outcomes:
        name = outcome["case"]
        exact(outcome["requests"], len(grouped[name]), "actual request count " + name)
        exact(outcome["profile_before"], expected_inventory, "exact fixture before acquisition " + name)
        exact(outcome["profile_after"], expected_inventory, "exact protected profile after acquisition " + name)
        exact(outcome["root_exists"], False, "network/plan created installation " + name)
        exact(outcome["stage_after"], [], "partial download/invalidated plan cleanup " + name)
        if name == "ordinary-helper":
            exact(outcome["exit_code"], 3, "ordinary helper fail-closed status")
            output = common.load_file(folder, outcome["stdout"], 2048)
            match = re.fullmatch(rb"PNDOWNLOAD1 ERROR ([0-9a-f]+)\n", output)
            require(match is not None and "Доверенный издатель не задан" in bytes.fromhex(match[1].decode()).decode(), "helper did not refuse trust before HTTP")
            continue
        row = ui[name]
        common.pid(row["pid"])
        exact(row["class"], "PianinoNativeSetup1", "real native setup class")
        host = "localhost" if name == "invalid-url" else "127.0.0.1"
        exact(row["source"], f"http://{host}:{port}/{name}/portable.zip", "explicit native source field")
        body = common.load_file(folder, row["body"], 131400).decode()
        exact(row["root_exists"], False, "UI planning created install state")
        exact(row["apply_enabled"], name in ("review", "apply"), "explicit reviewed plan gate " + name)
        if name == "ordinary": require("Доверенный издатель не задан" in body, "ordinary guard was replaced by transport rejection")
        elif name in NEGATIVE: require("План не разрешён" in body, "failed acquisition exposed executable plan")
        else:
            require(PINS["A"]["commit"] in body and PINS["A"]["portable_sha256"] in body
                    and "Источник пакета:" in body, "displayed downloaded identity missing")
            exact([r["path"] for r in outcome["stage_files"]], ["portable.zip", "portable.zip.key", "portable.zip.pnup4", "portable.zip.sig"], "complete staged envelope only")
            if name == "review":
                require(outcome["confirmation_cancelled"] is True and outcome["edit_invalidates"] is True, "download auto-installed or stale plan remained")
            else:
                exact(outcome["confirmation_accepted"], True, "downloaded application launched without separate consent")
            envelope = next(r for r in signed["envelopes"] if r["name"] == "A")
            expected = {
                "portable.zip": packages["A"].raw,
                "portable.zip.key": common.load_file(folder / "fixtures/signatures", signed["public"], 384),
                "portable.zip.pnup4": common.load_file(folder / "fixtures/signatures", envelope["manifest"], 1024),
                "portable.zip.sig": common.load_file(folder / "fixtures/signatures", envelope["signature"], 384),
            }
            stage_evidence(outcome["stage_files"], expected)
        if name == "truncated":
            partial = outcome["retained_partial_before_close"]
            require(re.fullmatch(r"pianino-download-[0-9a-f]{32}", partial["directory"]), "owned partial directory identity")
            exact(partial, dict(directory=partial["directory"], bytes=1024, plan_button="Продолжить", worker_pid=0), "recoverable prefix only until wizard close")
            require("Сохранено 1024 из" in body and "Продолжить" in body, "explicit continuation missing")
        else:
            require("retained_partial_before_close" not in outcome, "unexpected retained acquisition")
        if name in ("cancel", "deadline"):
            worker_evidence(outcome["worker"], name, outcome["elapsed_ms"], body)
    exact([r["label"] for r in value["wizard_captures"]], ["ordinary", "review"], "actual native download pages")
    for image in value["wizard_captures"]:
        exact(image["pid"], ui[image["label"]]["pid"], "capture ownership")
        pixels = setup.native_png(common.load_file(folder, image, 8 << 20), image["width"], image["height"])
        exact({k: image[k] for k in pixels}, pixels, "actual wizard raster")
    # One downloaded and independently inspected archive reaches real PNREADY1
    # only after a separate native confirmation. Reconstruct its durable state.
    exact(len(value["trials"]), 1, "one actual downloaded launch")
    trial = value["trials"][0]
    exact((trial["label"], trial["slot"], trial["mode"], trial["terminal"]), ("download-A", "A", "first", "Accepted"), "downloaded application route")
    process, helper = common.pid(trial["pid"]), common.pid(trial["helper_pid"])
    exact(common.pid(trial["manager_pid"]), ui["apply"]["pid"], "download plan and launch wizard ownership")
    require(len({process, helper, trial["manager_pid"]}) == 3, "manager/helper/application process identities overlap")
    exact((trial["helper_exit_code"], trial["child_exit_code"], trial["manager_exit_code"]), (0, 0, None), "real app/helper completion")
    exact(trial["image_sha256"], digest(packages["A"].files["Pianino_Studio.exe"]), "executed pinned application")
    states, raw_states = {}, {}
    exact([r["stage"] for r in value["states"]], ["download-A-waiting", "download-A-ready", "download-A-finished"], "ordered durable checkpoints")
    for row in value["states"]:
        require(len({r["path"] for r in row["files"]}) == len(row["files"]), "duplicate durable file evidence")
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        raw_states[row["stage"]], states[row["stage"]] = files, setup.replay(files, PINS, packages)
    exact(set(states), {"download-A-waiting", "download-A-ready", "download-A-finished"}, "actual durable checkpoints")
    waiting, ready, finished = [states["download-A-" + n] for n in ("waiting", "ready", "finished")]
    require(waiting["active"] is None and ready["active"] is None and finished["active"] == "A", "application ready and close boundary violated")
    exact((finished["events"], finished["previous"], finished["pending"], finished["floor"]),
          ([("Initialize", "A")], None, None, PINS["A"]["sequence"]), "exact first-install durable selection")
    require("launch.pending" not in raw_states["download-A-finished"], "completed download install retained a pending launch")
    attempt = waiting["trials"]["A"][-1]
    exact(attempt[1::2], (process, "Started"), "owned trial PID")
    frame = common.load_file(folder, trial["ready"], 160)
    common.ready_frame(frame, PINS["A"]["portable_sha256"], process, attempt[2])
    exact(ready["trials"]["A"][-1][1:], (process, attempt[2], "Ready"), "durable reply identity")
    lines = common.load_file(folder, trial["log"], 16384).decode("ascii").splitlines()
    exact(lines, [f"PNSETUP-COMMAND1 first {helper}", f"VERIFIED {PINS['A']['sequence']} {PINS['A']['commit']} {PINS['A']['portable_sha256']}",
                  f"STARTED {process}", frame.decode().rstrip("\n"), "ACCEPTED", "EXIT 0"], "actual downloaded app transcript")
    for row, library in zip(value["observations"], (False, True)):
        setup.observation(row, "A", process, library)
    exact(len(value["observations"]), 2, "home and explicit library observations")
    exact([r["step"] for r in value["observations"]], ["download-A-home", "download-A-library"], "observed application phases")
    exact(value["clean_exits"], [dict(label="download-A", slot="A", pid=process, code=0)], "actual app clean close")
    fixture_files = common.fixture_files()
    for row in value["profile_inventories"]:
        require(len({r["path"] for r in row["files"]}) == len(row["files"]), "duplicate profile file evidence")
        exact({r["path"]: common.load_file(folder, r) for r in row["files"]}, fixture_files, "unchanged five-file synthetic profile")
    exact([r["stage"] for r in value["profile_inventories"]], ["initial", "download-A", "final"], "profile evidence coverage")
    retained = value["retained"]
    exact([r["path"] for r in retained["files"]], sorted(common.payload_order(packages["A"].files, packages["A"].schema)),
          "downloaded exact versioned install")
    for row in retained["files"]:
        exact(common.load_file(folder, row, 128 << 20), packages["A"].files[row["path"]], "retained downloaded payload")
    identity = common.load_file(folder, retained["identity"], 131400)
    exact(common.load_file(folder, retained["launcher"], 16 << 20), helpers["internal"], "retained current source launcher")
    exact(identity, common.load_file(folder, retained["intent"], 131400), "completed setup identity")
    bound = setup.setup_identity(identity, info["anchor"], PINS["A"]["portable_sha256"], digest(helpers["internal"]))
    exact(raw_states["download-A-finished"]["profile.identity"], bound, "selected profile remains bound")
    return dict(passed=True, setup_commit=commit, application_commits=value["application_commits"],
        upstream_setup_commit=UPSTREAM["commit"], native_download_cases=len(CASES), actual_http_requests=len(rows),
        policy_tests=6, actual_ready_frames=1, native_pngs=2, explicit_confirmation=True,
        cancellation_owned_job=True, bounded_deadline=True, signature_before_archive=True,
        ordinary_channel_configured=False, production_download_channel=False, release_accepted=False)


def self_test():
    controls = []
    for field in ("publisher_signature_verified", "ordinary_channel_configured", "production_download_channel", "automatic_update", "runtime_trust_override", "release_accepted"):
        changed = dict(CLAIMS, **{field: True})
        controls.append(lambda changed=changed: flags(changed))
    for value in (None, True, "0", -1, 2**32):
        controls.append(lambda value=value: bounded_exit(value))
    good = dict(id=UPSTREAM["artifact_id"], name=f"pianino-rust-setup-proof-{UPSTREAM['run_id']}-1",
        size_in_bytes=UPSTREAM["artifact_bytes"], expired=False, digest="sha256:" + UPSTREAM["artifact_sha256"],
        workflow_run=dict(id=UPSTREAM["run_id"], head_sha=UPSTREAM["commit"]))
    artifact(good)
    for key, value in (("expired", True), ("digest", "sha256:" + "0"*64), ("id", 1)):
        changed = copy.deepcopy(good); changed[key] = value
        controls.append(lambda changed=changed: artifact(changed))
    owned = dict(pid=12, before=None, after=0, wait_timeout_ms=5000, wait_elapsed_ms=50, reported_pid_after=0)
    worker_evidence(owned, "cancel", 200, "Получение отменено")
    worker_evidence(owned, "deadline", 12000, "Превышено общее время")
    for key, value in (("pid", 0), ("before", 0), ("after", None), ("after", True),
                       ("wait_timeout_ms", 10000), ("wait_elapsed_ms", 5501), ("reported_pid_after", 12)):
        changed = dict(owned, **{key: value})
        controls.append(lambda changed=changed: worker_evidence(changed, "cancel", 200, "отменено"))
    for elapsed in (0, 9000, 19000, True):
        controls.append(lambda elapsed=elapsed: worker_evidence(owned, "deadline", elapsed, "общее время"))
    files = {"portable.zip": b"ZIP", "portable.zip.key": b"K"*384,
             "portable.zip.pnup4": b"fixture-only", "portable.zip.sig": b"S"*384}
    staged = [dict(path=name, bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(files.items())]
    stage_evidence(staged, files)
    for changed in (staged[:-1], staged + [staged[0]],
                    [dict(staged[0], sha256="0"*64), *staged[1:]]):
        controls.append(lambda changed=changed: stage_evidence(changed, files))
    # This is a small parser fixture, not a synthesized native PASS receipt.
    # A valid baseline must pass before each request mutation can count.
    with tempfile.TemporaryDirectory(prefix="pianino-download-reader-") as temporary:
        folder = Path(temporary)
        signing = folder / "fixtures/signatures"
        signing.mkdir(parents=True)
        def save(name, raw):
            (signing / name).write_bytes(raw)
            return dict(file=name, bytes=len(raw), sha256=digest(raw))
        signed = dict(public=save("public.bin", files["portable.zip.key"]), envelopes=[dict(name="A",
            manifest=save("a.pnup4", files["portable.zip.pnup4"]), signature=save("a.sig", files["portable.zip.sig"]))])
        packages = {"A": SimpleNamespace(raw=files["portable.zip"])}
        rows = []
        for name in CASES:
            wanted = [] if name in ("ordinary", "ordinary-helper", "invalid-url") else list(SUFFIXES)
            if name in ("bad-key", "bad-signature"): wanted = list(SUFFIXES[:3])
            if name == "oversized-manifest": wanted = list(SUFFIXES[:2])
            if name in ("redirect", "auth", "encoded"): wanted = [".key"]
            for suffix in wanted:
                raw = files["portable.zip" + suffix]
                if (name, suffix) in (("bad-key", ".key"), ("bad-signature", ".sig"), ("wrong-hash", "")):
                    raw = bytes([raw[0] ^ 1]) + raw[1:]
                length = 1025 if name == "oversized-manifest" and suffix == ".pnup4" else len(raw) + (1 if name == "wrong-length" and not suffix else 0)
                if name in ("cancel", "deadline") and not suffix: raw = b"x"
                rows.append(dict(index=len(rows), case=name, suffix=suffix, path=f"/{name}/portable.zip{suffix}", method="GET",
                    status=302 if name == "redirect" else 401 if name == "auth" else 200,
                    content_length=length, content_encoding="gzip" if name == "encoded" else None,
                    body_bytes=len(raw), body_sha256=digest(raw), request_headers=dict(authorization=None,
                        proxy_authorization=None, cookie=None, accept_encoding="identity", host="127.0.0.1:8123")))
        requests(rows, packages, signed, folder, 8123)
        mutations = []
        for header in ("authorization", "proxy_authorization", "cookie"):
            changed = copy.deepcopy(rows); changed[0]["request_headers"][header] = "ambient-secret"
            mutations.append(changed)
        for name in ("redirect", "bad-key", "bad-signature"):
            changed = copy.deepcopy(rows)
            extra = copy.deepcopy(next(r for r in rows if r["case"] == "review" and not r["suffix"]))
            extra.update(case=name, path=f"/{name}/portable.zip", index=len(changed))
            changed.append(extra); mutations.append(changed)
        changed = copy.deepcopy(rows)
        next(r for r in changed if r["case"] == "wrong-hash" and not r["suffix"])["body_sha256"] = digest(files["portable.zip"])
        mutations.append(changed)
        changed = copy.deepcopy(rows)
        next(r for r in changed if r["case"] == "cancel" and not r["suffix"]).update(body_bytes=0, body_sha256=digest(b""))
        mutations.append(changed)
        for changed in mutations:
            try: requests(changed, packages, signed, folder, 8123)
            except (ValueError, UnicodeError): pass
            else: raise AssertionError("changed HTTP evidence accepted")
        request_controls = len(mutations)
    for index, run in enumerate(controls):
        try: run()
        except (ValueError, UnicodeError): pass
        else: raise AssertionError("false download claim accepted: " + str(index))
    return dict(passed=True, negative_controls=len(controls) + request_controls,
                scope="flags-artifact-request-worker-stage-validators-only-no-native-claim")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--prepare", action="store_true")
    for name in ("source", "metadata", "output", "proof"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.self_test: result = self_test()
    elif args.prepare:
        require(args.source and args.metadata and args.output, "fixture preparation paths missing")
        result = prepare(args.source, args.metadata, args.output)
    else:
        require(args.proof is not None, "native download proof missing")
        result = verify(args.proof, args.commit)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
