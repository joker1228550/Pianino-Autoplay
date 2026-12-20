"""Restore configured block-M artifacts with exact-byte provenance.

Common byte/ZIP/retention primitives are imported from the published L ledger.
Unknown artifact identities are never synthesized. No PE is executed.
"""
import argparse
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import sys
import zipfile

L_RESTORE = "rust/progress/studio-3187-20261220-l/ledger/l_restore_evidence.py"
ROLE = {"native":"native", "focused":"focused", "setup":"setup", "setup-kit":"setup",
        "rust-windows":"rust", "rust-linux":"rust", "numeric":"rust", "format":"rust",
        "versions-diagnostic":"versions", "accessibility-diagnostic":"accessibility"}
PREFIX = {"native":"windows-piano-proof", "focused":"pianino-draft-transfer-focused",
          "setup":"pianino-rust-setup-proof", "setup-kit":"Pianino_Studio_Setup_UNCONFIGURED",
          "rust-windows":"pianino-rust-windows-2022", "rust-linux":"pianino-rust-ubuntu-24.04",
          "numeric":"dettato-numeric-review", "format":"pianino-format",
          "versions-diagnostic":"pianino-versions-diagnosis",
          "accessibility-diagnostic":"pianino-studio-accessibility-diagnosis"}


def published_module(repo, commit, relative, name):
    path = repo / relative
    exact = subprocess.check_output(["git", "show", commit + ":" + relative], cwd=repo)
    if path.read_bytes() != exact:
        raise ValueError("Published helper differs from Git: " + relative)
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def restore(args):
    repo, package = args.repo.resolve(), args.package.resolve()
    config = json.loads((package / "inputs.json").read_bytes())
    app, setup = config["application_source"], config["setup_source"]
    util = published_module(repo, app, L_RESTORE, "published_l_restore")
    require, descriptor, digest = util.require, util.descriptor, util.digest
    require(config["schema"] == "pianino.block-m.inputs.v1", "configuration schema differs")
    entries = config["artifacts"]
    require(entries and len({r["kind"] for r in entries}) == len(entries), "artifact kinds absent or duplicated")
    inventory, retained, sources, archives = [], [], {}, {}
    for entry in entries:
        artifact_id, filename, kind = entry["artifact_id"], entry["filename"], entry["kind"]
        require(kind in ROLE and Path(filename).name == filename, "invalid artifact configuration")
        expected = config["runs"][ROLE[kind]]
        commit = setup if kind.startswith("setup") else app
        require(expected is not None and isinstance(commit, str), "unknown source/run identity")
        metadata = json.loads((package / "ci" / f"artifact-{artifact_id}.json").read_bytes())
        raw_zip = (args.artifacts / filename).read_bytes()
        require(metadata["id"] == artifact_id and metadata["size_in_bytes"] == len(raw_zip)
                and metadata["digest"] == "sha256:" + digest(raw_zip), "artifact bytes differ")
        run_id = metadata["workflow_run"]["id"]
        require(run_id == expected["id"], "artifact belongs to another run")
        run = json.loads((package / "ci" / f"run-{run_id}.json").read_bytes())
        jobs = json.loads((package / "ci" / f"jobs-{run_id}.json").read_bytes())
        require(run["path"] == expected["workflow"] and run["head_sha"] == metadata["workflow_run"]["head_sha"] == commit
                and run["head_branch"] == metadata["workflow_run"]["head_branch"] == util.BRANCH,
                "artifact workflow/source differs")
        require(run["repository"]["full_name"] == "joker1228550/Pianino-Autoplay"
                and metadata["workflow_run"]["repository_id"] == metadata["workflow_run"]["head_repository_id"] == run["repository"]["id"],
                "artifact repository differs")
        attempt = run["run_attempt"]
        require(type(attempt) is int and attempt > 0 and run["status"] == "completed" and run["conclusion"] == "success"
                and metadata["name"] == f"{PREFIX[kind]}-{run_id}-{attempt}", "artifact attempt/outcome differs")
        require(jobs["total_count"] == len(jobs["jobs"]) and sorted(j["name"] for j in jobs["jobs"]) == sorted(expected["jobs"]),
                "workflow jobs incomplete or unexpected")
        require(all(j["head_sha"] == commit and j["run_id"] == run_id and j["run_attempt"] == attempt
                    and j["status"] == "completed" and j["conclusion"] == "success" for j in jobs["jobs"]), "job identity differs")
        rows = []
        with zipfile.ZipFile(io.BytesIO(raw_zip)) as archive:
            for name, raw in util.safe_members(archive):
                row = descriptor(name, raw)
                rows.append(row)
                target = util.retained_path(kind, name)
                if kind == "native" and name.startswith("window/saved-draft/"):
                    target = "native/" + name
                if target is not None:
                    dest = package / target
                    require(not dest.exists() or dest.read_bytes() == raw, "retained destination differs: " + target)
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    dest.write_bytes(raw)
                    require(dest.read_bytes() == raw, "copy changed bytes")
                    retained.append(dict(**descriptor(target, raw), artifact_id=artifact_id, artifact_member=name,
                        crlf_pairs=raw.count(b"\r\n") if Path(name).suffix in (".log", ".txt", ".jsonl") else None))
                source = None
                if kind.startswith("rust-") and name.startswith("crates/"):
                    source = "rust/" + name
                elif kind == "format" and "/rust/crates/" in name:
                    source = "rust/crates/" + name.split("/rust/crates/", 1)[1]
                elif kind == "setup" and name.startswith("proof/source/"):
                    source = name.removeprefix("proof/source/")
                if source is not None:
                    require(util.git_bytes(repo, commit, source) == raw, "source snapshot differs from Git: " + source)
                    sources.setdefault(kind, []).append(dict(**descriptor(source, raw), source_commit=commit))
                if kind == "native" and name == "Pianino_Studio_3.18.7_Rust_Portable.zip":
                    with zipfile.ZipFile(io.BytesIO(raw)) as inner:
                        for member in sorted(util.PORTABLE_META):
                            content = inner.read(member)
                            target = "native/portable-metadata/" + member
                            dest = package / target
                            dest.parent.mkdir(parents=True, exist_ok=True)
                            dest.write_bytes(content)
                            retained.append(dict(**descriptor(target, content), artifact_id=artifact_id,
                                artifact_member=name + "!/" + member, crlf_pairs=None))
        util.write_json(package / "ci" / f"inventory-{artifact_id}.json", dict(
            schema="pianino.block-m.artifact-inventory.v1", artifact=metadata,
            archive=descriptor(filename, raw_zip), api_matched=True, api_digest_matched=True, members=rows))
        inventory.append(dict(artifact_id=artifact_id, kind=kind, run_id=run_id, source_commit=commit,
            archive=descriptor(filename, raw_zip), members=len(rows), retained_members=sum(r["artifact_id"] == artifact_id for r in retained)))
        archives[kind] = dict((r["file"], r) for r in rows)
    require(len({r["file"] for r in retained}) == len(retained), "duplicate retained destination")
    expected_sources = {p for p in subprocess.check_output(["git", "ls-tree", "-r", "--name-only", app,
        "--", "rust/crates"], cwd=repo).decode().splitlines() if p.endswith(".rs")}
    for kind in ("format", "rust-windows", "rust-linux"):
        if kind in archives:
            require(kind in sources and {r["file"] for r in sources[kind]} == expected_sources
                    and len(sources[kind]) == len(expected_sources),
                    "Rust source snapshot coverage differs")
    if "format" in archives:
        require((package / "ci/rustfmt.patch").read_bytes() == b"", "format patch is not empty")
    complete = set(archives) == set(config["required_artifact_kinds"])
    pins = None
    if "setup" in archives:
        require("native" in archives, "setup requires verified native artifact")
        pins = json.loads(util.git_bytes(repo, setup, "Release3187Package/rust_setup_inputs.json"))["slots"]
        portable = archives["native"]["Pianino_Studio_3.18.7_Rust_Portable.zip"]
        run = json.loads((package / "ci" / f"run-{config['runs']['native']['id']}.json").read_bytes())
        require(pins == dict(A=config["previous_application"], B=dict(commit=app, portable_sha256=portable["sha256"],
            run_id=run["id"], run_attempt=run["run_attempt"], sequence=config["setup_sequence"])), "setup pins differ")
        for slot in "AB":
            require(archives["setup"][f"proof/inputs/portable-{slot}.zip"]["sha256"] == pins[slot]["portable_sha256"], "setup payload differs")
    summary = dict(schema="pianino.block-m.artifact-validation.v1", passed=True, complete=complete,
        application_source=app, setup_source=setup, artifact_count=len(inventory), artifacts=inventory,
        artifact_programs_executed_locally=False, full_corpus_replayed=False,
        reused_published_helper=descriptor(L_RESTORE, (repo / L_RESTORE).read_bytes()),
        source_snapshots_verified={k:len(v) for k,v in sources.items()},
        setup_pins=pins, setup_payloads_bound_to_pins=pins is not None, retained_artifact_files=len(retained))
    util.write_json(package / "m-artifact-validation.json", summary)
    util.write_json(package / "m-source-closure.json", dict(schema="pianino.block-m.source-closure.v1", passed=True, sources=sources))
    util.write_json(package / "m-retention-map.json", dict(schema="pianino.block-m.retention-map.v1", passed=True,
        bytes_preserved=True, windows_artifact_logs_newlines_preserved=True, files=retained))
    print(json.dumps(dict(passed=True, complete=complete, artifact_count=len(inventory), retained_files=len(retained),
        retained_bytes=sum(r["bytes"] for r in retained), sources={k:len(v) for k,v in sources.items()})))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "package", "artifacts"):
        p.add_argument("--" + name, type=Path, required=True)
    restore(p.parse_args())
