"""Finalize M only after all configured native/Portable/setup evidence exists.

Published byte readers are reused; local work only reads proof bytes and never
executes artifact binaries. Historical L evidence is not modified.
"""
import argparse
import importlib
import io
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

from m_restore_evidence import L_RESTORE, PREFIX, ROLE, published_module

L_FINALIZER = "rust/progress/studio-3187-20261220-l/ledger/l_finalize_evidence.py"
G_READER = "rust/progress/studio-3187-20261219-g/ledger/g_artifact_readback.py"
RECOUNT_READER = "rust/progress/studio-3187-20261219-k/ledger/recount_rust_ci.py"
ROUTES = (("draft_transfer", "draft-transfer"), ("history_transfer", "history-transfer"), ("saved_draft", "saved-draft"))


def finalize(args):
    repo, package = args.repo.resolve(), args.package.resolve()
    config = json.loads((package / "inputs.json").read_bytes())
    app, setup = config["application_source"], config["setup_source"]
    util = published_module(repo, app, L_FINALIZER, "published_l_finalizer")
    zip_util = published_module(repo, app, L_RESTORE, "published_l_restore_for_finalizer")
    require, read, digest, descriptor = util.require, util.read, util.digest, util.descriptor
    validation = read(package / "m-artifact-validation.json")
    require(validation["passed"] is True and validation["complete"] is True
            and validation["application_source"] == app and validation["setup_source"] == setup
            and isinstance(setup, str), "full configured artifact validation is not complete")
    require({r["kind"] for r in validation["artifacts"]} == set(config["required_artifact_kinds"])
            and {r["artifact_id"] for r in validation["artifacts"]} == {r["artifact_id"] for r in config["artifacts"]},
            "validated artifact set differs from configuration")
    native, focused = args.native.resolve(), args.focused.resolve()
    setup_root, kit = args.setup.resolve(), args.setup_kit.resolve()
    portable_root = native.parent / (native.name + "-portable-members")
    inventories, actual_sources, expected_retained = {}, {}, []
    for artifact in validation["artifacts"]:
        artifact_id = artifact["artifact_id"]
        inventory = read(package / "ci" / f"inventory-{artifact_id}.json")
        metadata = read(package / "ci" / f"artifact-{artifact_id}.json")
        require(inventory["api_matched"] is True and inventory["api_digest_matched"] is True
                and inventory["artifact"] == metadata and inventory["archive"] == artifact["archive"]
                and metadata["size_in_bytes"] == artifact["archive"]["bytes"]
                and metadata["digest"] == "sha256:" + artifact["archive"]["sha256"], "artifact inventory/API binding differs")
        configured = next(r for r in config["artifacts"] if r["kind"] == artifact["kind"])
        require(configured["artifact_id"] == metadata["id"] == artifact_id
                and Path(configured["filename"]).name == configured["filename"], "artifact file configuration differs")
        kind = artifact["kind"]
        run_spec = config["runs"][ROLE[kind]]
        run = read(package / "ci" / f"run-{run_spec['id']}.json")
        commit = setup if kind.startswith("setup") else app
        require(artifact["run_id"] == metadata["workflow_run"]["id"] == run_spec["id"] == run["id"]
                and artifact["source_commit"] == metadata["workflow_run"]["head_sha"] == run["head_sha"] == commit
                and metadata["workflow_run"]["head_branch"] == run["head_branch"] == util.BRANCH
                and run["path"] == run_spec["workflow"]
                and metadata["name"] == f"{PREFIX[kind]}-{run['id']}-{run['run_attempt']}", "artifact run/source/attempt differs")
        require(run["repository"]["full_name"] == "joker1228550/Pianino-Autoplay"
                and metadata["workflow_run"]["repository_id"] == metadata["workflow_run"]["head_repository_id"]
                == run["repository"]["id"], "artifact repository differs")
        raw_zip = (args.artifacts / configured["filename"]).read_bytes()
        require(len(raw_zip) == metadata["size_in_bytes"] and "sha256:" + digest(raw_zip) == metadata["digest"]
                and zip_util.descriptor(configured["filename"], raw_zip) == inventory["archive"],
                "actual artifact ZIP differs from API digest/size")
        with zipfile.ZipFile(io.BytesIO(raw_zip)) as archive:
            actual_members = []
            for name, raw in zip_util.safe_members(archive):
                actual_members.append(zip_util.descriptor(name, raw))
                target = zip_util.retained_path(kind, name)
                if kind == "native" and name.startswith("window/saved-draft/"):
                    target = "native/" + name
                if target is not None:
                    expected_retained.append(dict(**zip_util.descriptor(target, raw), artifact_id=artifact_id,
                        artifact_member=name, crlf_pairs=raw.count(b"\r\n") if Path(name).suffix in (".log", ".txt", ".jsonl") else None))
                if kind == "native" and name == "Pianino_Studio_3.18.7_Rust_Portable.zip":
                    with zipfile.ZipFile(io.BytesIO(raw)) as portable_archive:
                        for member in sorted(zip_util.PORTABLE_META):
                            content = portable_archive.read(member)
                            expected_retained.append(dict(**zip_util.descriptor("native/portable-metadata/" + member, content),
                                artifact_id=artifact_id, artifact_member=name + "!/" + member, crlf_pairs=None))
                source = None
                if kind.startswith("rust-") and name.startswith("crates/"):
                    source = "rust/" + name
                elif kind == "format" and "/rust/crates/" in name:
                    source = "rust/crates/" + name.split("/rust/crates/", 1)[1]
                elif kind == "setup" and name.startswith("proof/source/"):
                    source = name.removeprefix("proof/source/")
                if source is not None:
                    require(util.git_bytes(repo, commit, source) == raw, "actual artifact source differs from Git: " + source)
                    actual_sources.setdefault(kind, []).append(dict(**zip_util.descriptor(source, raw), source_commit=commit))
        require(actual_members == inventory["members"], "artifact inventory differs from actual API-bound ZIP members")
        members = {r["file"]:r for r in inventory["members"]}
        require(len(members) == len(inventory["members"]) == artifact["members"], "artifact inventory coverage differs")
        inventories[artifact["kind"]] = dict(artifact_id=artifact_id, members=members)
    source_closure = read(package / "m-source-closure.json")
    require(source_closure["schema"] == "pianino.block-m.source-closure.v1" and source_closure["passed"] is True
            and source_closure["sources"] == actual_sources
            and {k:len(v) for k,v in actual_sources.items()} == validation["source_snapshots_verified"],
            "source closure differs from actual API-bound sources")
    expected_sources = {p for p in subprocess.check_output(["git", "ls-tree", "-r", "--name-only", app,
        "--", "rust/crates"], cwd=repo).decode().splitlines() if p.endswith(".rs")}
    for kind in ("format", "rust-windows", "rust-linux"):
        require(kind in actual_sources and {r["file"] for r in actual_sources[kind]} == expected_sources
                and len(actual_sources[kind]) == len(expected_sources), "final Rust source snapshot coverage differs")
    extraction_bindings = {}
    for kind, root in (("native", native), ("focused", focused), ("setup", setup_root), ("setup-kit", kit)):
        members = inventories[kind]["members"]
        paths = list(root.rglob("*"))
        require(not root.is_symlink() and all(not p.is_symlink() for p in paths), "linked artifact extraction")
        files = {p.relative_to(root).as_posix():p for p in paths if p.is_file()}
        require(set(files) == set(members), "artifact extraction coverage differs: " + kind)
        for name, path in files.items():
            require(descriptor(path, name) == members[name], "artifact extraction bytes differ: " + kind + "/" + name)
        extraction_bindings[kind] = dict(artifact_id=inventories[kind]["artifact_id"], files=len(files),
            bytes=sum(r["bytes"] for r in members.values()), exact=True)
    base = read(package / "m-application-mechanical.json")
    require(base["schema"] in ("pianino.studio3187.block-g-application-readback.v1", "pianino.studio3187.block-i-application-readback.v1")
            and base["passed"] is True and base["source_commit"] == app, "published Portable reader report differs")
    require(base["portable"]["checked_internal_sha256"] == 7 and base["portable"]["rebuilt_identical_members"] == 8,
            "Portable byte comparison incomplete")
    require(base["build"]["release_accepted"] is False and base["artifact_programs_executed"] is False,
            "Portable reader escalates acceptance")
    require(base["source_tree"] == subprocess.check_output(["git", "rev-parse", app + "^{tree}"], cwd=repo).decode().strip(),
            "Portable source tree differs from Git")
    require(base["build"] == read(portable_root / "build.json"), "Portable build metadata differs from readback")
    portable = {k:base["portable"][k] for k in ("file", "bytes", "sha256")}
    require(inventories["native"]["members"][portable["file"]] == portable, "Portable differs from native artifact")
    native_run = read(package / "ci" / f"run-{config['runs']['native']['id']}.json")
    pins = json.loads(util.git_bytes(repo, setup, "Release3187Package/rust_setup_inputs.json"))["slots"]
    require(pins == validation["setup_pins"] == dict(A=config["previous_application"],
        B=dict(commit=app, portable_sha256=portable["sha256"], run_id=native_run["id"],
            run_attempt=native_run["run_attempt"], sequence=config["setup_sequence"])), "final setup pins differ from bound native Portable")
    for slot in "AB":
        require(inventories["setup"]["members"][f"proof/inputs/portable-{slot}.zip"]["sha256"] == pins[slot]["portable_sha256"],
                "final setup payload differs from Git pins")
    inner = base["portable"]["files"]
    require(len(inner) == 8 and {r["file"] for r in inner} == {p.name for p in portable_root.iterdir()}
            and all(descriptor(portable_root / r["file"], r["file"]) == r for r in inner), "Portable inner bytes differ")
    with zipfile.ZipFile(native / portable["file"]) as archive:
        actual_inner = []
        portable_contents = {}
        for name, raw in zip_util.safe_members(archive):
            require((portable_root / name).read_bytes() == raw, "unpacked Portable differs from bound native ZIP")
            actual_inner.append(zip_util.descriptor(name, raw))
            portable_contents[name] = raw
    require(actual_inner == inner, "Portable report differs from bound ZIP members")
    checked_names = []
    for line in portable_contents["SHA256SUMS.txt"].decode("ascii").splitlines():
        expected, name = line.split("  ", 1)
        require(re.fullmatch("[0-9a-f]{64}", expected) and name in portable_contents
                and name != "SHA256SUMS.txt" and digest(portable_contents[name]) == expected, "actual Portable checksum differs")
        checked_names.append(name)
    require(len(checked_names) == len(set(checked_names)) == 7
            and set(checked_names) == set(portable_contents) - {"SHA256SUMS.txt"}, "actual Portable checksum coverage differs")
    repacked = native.parent / (native.name + "-repacked.zip")
    with zipfile.ZipFile(repacked) as archive:
        rebuilt = list(zip_util.safe_members(archive))
        require([name for name, _ in rebuilt] == list(portable_contents)
                and all(raw == portable_contents[name] for name, raw in rebuilt), "existing packer output differs from actual Portable")
    portable_byte_readback = dict(checked_internal_sha256=len(checked_names), rebuilt_identical_members=len(rebuilt),
        existing_packer_output=descriptor(repacked), packer_reexecuted=False)
    require((package / ".gitattributes").read_bytes() == b"* -text\n", "byte preserving attributes absent")
    retained = read(package / "m-retention-map.json")
    require(retained["schema"] == "pianino.block-m.retention-map.v1" and retained["passed"] is True
            and retained["files"] == expected_retained, "retained coverage differs from actual required ZIP members")
    by_id = {v["artifact_id"]:v["members"] for v in inventories.values()}
    require(len({r["file"] for r in retained["files"]}) == len(retained["files"])
            == validation["retained_artifact_files"], "retained coverage differs")
    for row in retained["files"]:
        raw = (package / row["file"]).read_bytes()
        require(len(raw) == row["bytes"] and digest(raw) == row["sha256"], "retained bytes differ")
        member = row["artifact_member"]
        if "!/" in member:
            archive, name = member.split("!/", 1)
            require(row["artifact_id"] == inventories["native"]["artifact_id"] and archive == portable["file"]
                    and raw == (portable_root / name).read_bytes(), "retained inner Portable bytes differ")
        else:
            require(by_id[row["artifact_id"]][member] == dict(file=member, bytes=row["bytes"], sha256=row["sha256"]),
                    "retained bytes differ from artifact inventory")
        if row.get("crlf_pairs") is not None:
            require(raw.count(b"\r\n") == row["crlf_pairs"], "Windows newline count differs")
    mechanical = published_module(repo, app, G_READER, "published_g_mechanical")
    require(base["python_sources_before_execution"] == mechanical.trusted_python_sources(repo, app),
            "mechanical Python source closure differs from Git")
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(repo / "rust/baseline/tools"))
    sys.path.insert(0, str(repo / "rust/progress/studio-3187-20261219-k/ledger"))
    readers = {key:importlib.import_module(key + "_receipt") for key,_ in ROUTES}
    exe, worker = portable_root / "Pianino_Studio.exe", portable_root / "pianino-profile.exe"
    require((native / "bin/pianino-neon.exe").read_bytes() == exe.read_bytes()
            and (native / "bin/pianino-profile.exe").read_bytes() == worker.read_bytes(), "native binaries differ from Portable")
    results = {}
    for label, root, route_exe, route_worker in (("native", native, exe, worker),
        ("focused", focused, focused / "bin/pianino-neon.exe", focused / "bin/pianino-profile.exe")):
        results[label] = {}
        for key, folder in ROUTES:
            module = readers[key]
            path = root / "window" / folder / "check.json"
            proof = read(path)
            sources = util.check_sources(repo, proof["source_files"], app, module.SOURCE_FILES)
            summary = module.verify(path, route_exe, route_worker, app)
            require(summary["native_passed"] is True, "native route failed")
            if label == "native":
                require(base["build"][key] == summary, "Portable route summary differs")
            producer, reader = ("window", "readback") if label == "focused" and key == "draft_transfer" else (folder, folder + "-readback")
            util.log_summary(root, producer, summary, "PIANINO_" + key.upper() + "_PASS ")
            util.log_summary(root, reader, summary)
            results[label][key] = dict(summary=summary, receipt=descriptor(path, "window/" + folder + "/check.json"),
                source_files_verified_against_git=sources,
                binaries=dict(application=descriptor(route_exe), worker=descriptor(route_worker)))
    bridge = importlib.import_module("draft_bridge_v2")
    bridge_proof = read(native / "draft-bridge-v2/proof.json")
    bridge_sources = util.check_sources(repo, bridge_proof["source_files"], app, bridge.SOURCE_FILES)
    bridge_summary = bridge.readback(native / "draft-bridge-v2", expected_commit=app)
    require(bridge_summary["passed"] is True and bridge_proof["binary_sha256"] == digest(worker.read_bytes()), "bridge worker differs")
    stock_path = "rust/progress/studio-3187-20261219-k/ledger/k_stock_readback.py"
    stock = published_module(repo, app, stock_path, "published_k_stock")
    native_id = next(r["artifact_id"] for r in config["artifacts"] if r["kind"] == "native")
    stock_report = stock.verify(repo, native, app, base["portable"], read(package / "ci" / f"inventory-{native_id}.json"))
    util.write(package / "m-route-readback.json", dict(schema="pianino.block-m.route-readback.v1", passed=True,
        source_commit=app, routes=results, draft_bridge=dict(summary=bridge_summary, source_files=bridge_sources),
        stock_transfer=stock_report, artifact_programs_executed=False))
    setup_repo = args.setup_repo.resolve()
    setup_python = mechanical.trusted_python_sources(setup_repo, setup)
    setup_path = ".github/scripts/rust_setup_receipt.py"
    setup_output = subprocess.check_output([sys.executable, "-B", str(setup_repo / setup_path), "--proof",
        str(setup_root / "proof/rust-setup-native.json"), "--commit", setup], cwd=setup_repo)
    setup_summary = json.loads(setup_output)
    (package / "m-setup-readback.log").write_bytes(setup_output)
    util.write(package / "m-setup-source-readback.json", dict(schema="pianino.block-m.setup-source-readback.v1",
        passed=True, source_commit=setup, reader=descriptor(setup_repo / setup_path, setup_path),
        python_sources_before_execution=setup_python, artifact_programs_executed=False))
    require(setup_summary["passed"] is True and setup_summary["setup_commit"] == setup
            and setup_summary["application_commits"] == {k:v["commit"] for k,v in validation["setup_pins"].items()}, "setup identity differs")
    for flag in ("ordinary_channel_configured", "publisher_trust", "release_accepted"):
        require(setup_summary[flag] is False, "setup escalates acceptance")
    proof = read(setup_root / "proof/rust-setup-native.json")
    kit_meta = read(kit / "build.json")
    require(kit_meta == dict(schema="pianino.rust-setup.kit.v1", setup_commit=setup, channel_configured=False,
        publisher_signature_verified=False, public_release=False, payload_included=False, runtime_trust_override=False), "ordinary kit scope differs")
    require({p.name for p in kit.iterdir()} == {"Pianino_Studio_Setup.exe", "README_RU.md", "build.json", "SHA256SUMS.txt"}, "kit members differ")
    names = []
    for line in (kit / "SHA256SUMS.txt").read_text(encoding="utf-8-sig").splitlines():
        expected, name = line.split("  ", 1)
        require(re.fullmatch("[0-9a-f]{64}", expected) and name in ("Pianino_Studio_Setup.exe", "README_RU.md", "build.json")
                and digest((kit / name).read_bytes()) == expected, "kit checksum differs")
        names.append(name)
    require(len(names) == len(set(names)) == 3, "kit checksum coverage differs")
    require((kit / "Pianino_Studio_Setup.exe").read_bytes() == (setup_root / "proof" / proof["helpers"]["ordinary"]["file"]).read_bytes(), "ordinary helper differs")
    require((kit / "README_RU.md").read_bytes() == util.git_bytes(repo, setup, "Release3187Upgrade/Current/SETUP_RU.md"), "kit README differs")
    kit_report = dict(metadata=kit_meta, checked_internal_sha256=3, ordinary_helper_identical=True,
        files=[descriptor(p) for p in sorted(kit.iterdir())])
    util.write(package / "m-setup-kit-readback.json", dict(schema="pianino.block-m.setup-kit-readback.v1", passed=True, **kit_report))
    captures = {"native/window/saved-draft/" + row["file"] for row in read(native / "window/saved-draft/check.json")["captures"]}
    require(len(captures) == len(readers["saved_draft"].FRAMES), "saved-draft frame count differs")
    visual = {}
    for role in ("root", "independent"):
        path = package / "visual" / (role + ".json")
        review = read(path)
        require(review["source_commit"] == app and review["reviewer"] == role and review["blocking_findings"] == [], "visual reviewer/source differs")
        if review.get("schema") == "pianino.visual-review.v1":
            require(review["result"] == "pass-with-limitations", "visual result differs")
            frames = review["frames"]
            require(all(r["blocking_findings"] == [] for r in frames), "visual blocking finding")
        else:
            require(review["schema"] == "pianino.studio3187.block-m-visual-review.v1" and review["passed"] is True, "visual result differs")
            frames = review["captures"]
        require(len(frames) == len(captures) and {r["file"] for r in frames} == captures, "visual coverage differs")
        for row in frames:
            require(row["reviewed"] is True and row.get("notes", row.get("observation"))
                    and descriptor(package / row["file"], row["file"]) == {k:row[k] for k in ("file", "bytes", "sha256")}, "visual bytes differ")
        visual[role] = descriptor(path, "visual/" + role + ".json")
    recount = read(package / "ci/rust-ci-recount.json")
    require(recount["passed"] is True and recount["source_commit"] == app and recount["run_id"] == config["runs"]["rust"]["id"], "Rust recount source differs")
    recount_source = descriptor(repo / RECOUNT_READER, RECOUNT_READER)
    require((repo / RECOUNT_READER).read_bytes() == util.git_bytes(repo, app, RECOUNT_READER)
            and all(recount["recount_script"][k] == recount_source[k] for k in ("bytes", "sha256")), "reused Rust recount reader differs")
    for row in recount["raw_metadata"] + recount["raw_logs"]:
        require(Path(row["file"]).name == row["file"]
                and descriptor(package / "ci" / row["file"], row["file"]) == row, "Rust recount input bytes differ")
    with tempfile.TemporaryDirectory(prefix="pianino-m-recount-") as scratch:
        root = Path(scratch)
        for row in recount["raw_metadata"] + recount["raw_logs"]:
            shutil.copyfile(package / "ci" / row["file"], root / row["file"])
        recount_output = subprocess.check_output([sys.executable, "-B", str(repo / RECOUNT_READER), "--root", str(root),
            "--commit", app, "--run-id", str(config["runs"]["rust"]["id"])], cwd=repo)
        require(read(root / "rust-ci-recount.json") == recount, "Rust workspace totals differ from exact retained logs")
    (package / "m-recount-readback.log").write_bytes(recount_output)
    workflows = {}
    for name, spec in config["runs"].items():
        run = read(package / "ci" / f"run-{spec['id']}.json")
        jobs = read(package / "ci" / f"jobs-{spec['id']}.json")
        workflows[name] = {key:run[key] for key in ("id", "path", "head_sha", "head_branch", "run_attempt", "status", "conclusion", "html_url")}
        workflows[name]["jobs"] = [{key:j[key] for key in ("id", "name", "run_id", "run_attempt", "head_sha", "status", "conclusion")} for j in jobs["jobs"]]
        commit = setup if name == "setup" else app
        require(run["id"] == spec["id"] and run["path"] == spec["workflow"] and run["head_sha"] == commit
                and run["head_branch"] == util.BRANCH and run["status"] == "completed" and run["conclusion"] == "success",
                "final workflow identity/outcome differs")
        require(jobs["total_count"] == len(jobs["jobs"]) and sorted(j["name"] for j in jobs["jobs"]) == sorted(spec["jobs"])
                and all(j["run_id"] == run["id"] and j["run_attempt"] == run["run_attempt"] and j["head_sha"] == commit
                    and j["status"] == "completed" and j["conclusion"] == "success" for j in jobs["jobs"]), "final job identity/outcome differs")
    evidence = []
    for path in sorted(package.rglob("*")):
        require(not path.is_symlink(), "evidence symlink")
        if path.is_file():
            require(path.suffix != ".pyc" and "__pycache__" not in path.parts, "evidence bytecode")
            evidence.append(descriptor(path, path.relative_to(package.parent).as_posix()))
    report = dict(schema="pianino.studio3187.block-m-readback.v1", date="2026-12-20", branch=util.BRANCH,
        passed=True, application_source=app, setup_source=setup, rust_ci_source=app,
        workflow_runs=workflows, artifacts=validation["artifacts"], portable=base["portable"],
        reused_mechanical_reader_schema=base["schema"],
        portable_final_byte_readback=portable_byte_readback,
        extracted_artifacts_verified_against_inventory=extraction_bindings,
        source_snapshots_verified_against_git={k:len(v) for k,v in actual_sources.items()},
        reused_workspace_recount_reader=dict(**recount_source, source_commit=app,
            legacy_report_locator=recount["recount_script"]["file"]),
        rust_workspace_profiles={n:{k:v[k] for k in ("groups", "passed", "failed", "ignored", "measured", "filtered_out")} for n,v in recount["workspace_profiles"].items()},
        focused_test_summaries_added_to_workspace_totals=False,
        native_routes={k:v["summary"] for k,v in results["native"].items()},
        focused_routes={k:v["summary"] for k,v in results["focused"].items()},
        draft_bridge_v2=bridge_summary, stock_transfer=stock_report["summary"], setup=setup_summary,
        setup_application_pins=validation["setup_pins"], setup_ordinary_kit=kit_report,
        visual_review=dict(passed=True, root_reviewed=len(captures), independently_reviewed=len(captures), reports=visual),
        scope=dict(artifact_programs_executed_locally=False, full_corpus_replayed=False, physical_windows10_checked=False,
            physical_audio=False, physical_game=False, user_playlist_used=False, narrator_manual=False,
            monitor_dpi_changed=False, ordinary_channel_configured=False, publisher_trust=False,
            public_release=False, release_accepted=False, new_gui_path_exercised=True, new_manual_screenshot_review=True,
            engineering_estimate_percent=93, formal_main_rows=43, formal_active_routes=42, formally_accepted_rows=0),
        windows_artifact_logs_preserved_byte_for_byte=True,
        decoded_github_job_logs=dict(files=[r["file"] for r in evidence if "/ci/job-" in r["file"]],
            raw_windows_bytes_claimed=False, purpose="Decoded API text for section-bounded Cargo workspace recount."),
        retained_evidence=evidence, retained_files=len(evidence), retained_bytes=sum(r["bytes"] for r in evidence))
    util.write(args.output, report)
    print(json.dumps(dict(passed=True, retained_files=len(evidence), retained_bytes=report["retained_bytes"],
        saved_draft=report["native_routes"]["saved_draft"], portable_sha256=base["portable"]["sha256"])))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "package", "artifacts", "native", "focused", "setup", "setup-kit", "setup-repo", "output"):
        p.add_argument("--" + name, required=True, type=Path)
    finalize(p.parse_args())
