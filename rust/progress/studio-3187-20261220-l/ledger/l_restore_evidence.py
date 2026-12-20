"""Restore exact block-L evidence bytes from digest-bound GitHub artifacts.

This copies evidence and validates source bindings. It never runs downloaded
executables. Existing producer/reader tools perform the semantic readbacks.
"""
import argparse
from hashlib import sha256
import io
import json
from pathlib import Path, PurePosixPath
import stat
import subprocess
import zipfile

APP = "76db7892b7f1dbc75407989552b8834797809d31"
SETUP = "2c575e5967d910d03a496440770efe539bc9e865"
BRANCH = "implementation/neon-studio-20261207"
ARTIFACTS = (
    (17340152835, "block-l-native.zip", "native"),
    (17339962190, "block-l-17339962190.zip", "focused"),
    (17340058746, "block-l-setup-proof.zip", "setup"),
    (17340322913, "block-l-setup-kit.zip", "setup-kit"),
    (17340356653, "block-l-17340356653.zip", "rust-windows"),
    (17339797872, "block-l-17339797872.zip", "rust-linux"),
    (17339977172, "block-l-17339977172.zip", "numeric"),
    (17340380266, "block-l-17340380266.zip", "versions-diagnostic"),
    (17340046512, "block-l-17340046512.zip", "accessibility-diagnostic"),
    (17340205235, "block-l-format-source.zip", "format"),
)
NATIVE_FILES = {
    "inputs.json", "profile-corpus.json", "profile-disk.json",
    "legacy-timing-oracle.json", "portable-stock.json", "native-recognition.json",
    "receipt.json", "window/window-check.json", "window/portable-stock-uia.json",
    "window/accessibility-client-portable-stock-transcript.jsonl",
    "window/accessibility-client-portable-stock-stderr.txt",
}
PORTABLE_META = {"README_RU.txt", "THIRD_PARTY_NOTICES.txt", "build.json", "SHA256SUMS.txt"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def descriptor(name, raw):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes((json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode())


def git_bytes(repo, commit, name):
    return subprocess.check_output(["git", "show", commit + ":" + name], cwd=repo)


def safe_members(z):
    names = set()
    for entry in z.infolist():
        p = PurePosixPath(entry.filename)
        require(entry.filename not in names, "duplicate ZIP member")
        require(p.as_posix() == entry.filename.rstrip("/") and not p.is_absolute()
                and ".." not in p.parts and "\\" not in entry.filename
                and ":" not in entry.filename, "unsafe ZIP member")
        require(not stat.S_ISLNK(entry.external_attr >> 16), "ZIP symlink")
        names.add(entry.filename)
        if not entry.is_dir():
            yield entry.filename, z.read(entry)


def retained_path(kind, name):
    if kind == "native":
        if name in NATIVE_FILES or name.startswith(("window/history-transfer/", "window/draft-transfer/", "draft-bridge-v2/", "logs/")):
            return "native/" + name
    elif kind == "focused":
        if not name.startswith("bin/"):
            return "focused/" + name
    elif kind == "setup":
        if name.startswith("proof/") and Path(name).suffix.lower() not in (".exe", ".dll", ".pdb", ".zip"):
            if Path(name).suffix.lower() != ".bin" or name == "proof/signatures/setup-public.bin":
                return "setup/" + name
    elif kind == "setup-kit":
        if name != "Pianino_Studio_Setup.exe":
            return "setup/ordinary-kit-metadata/" + name
    elif kind.startswith("rust-"):
        if name.startswith("evidence/") and Path(name).suffix.lower() in (".json", ".csv", ".txt", ".png"):
            return "ci/" + kind + "/" + name.removeprefix("evidence/")
    elif kind == "numeric":
        return "ci/numeric/" + name
    elif kind == "versions-diagnostic":
        if not name.endswith(".bgra"):
            return "diagnostics/versions/" + name
    elif kind == "accessibility-diagnostic":
        return "diagnostics/accessibility/" + name
    elif kind == "format" and name == "_temp/rustfmt.patch":
        return "ci/rustfmt.patch"
    return None


def restore(args):
    repo, package = args.repo.resolve(), args.package.resolve()
    inventory, retained, sources, archives = [], [], {}, {}
    for artifact_id, filename, kind in ARTIFACTS:
        metadata = json.loads((package / "ci" / f"artifact-{artifact_id}.json").read_bytes())
        raw_zip = (args.artifacts / filename).read_bytes()
        require(metadata["id"] == artifact_id and metadata["size_in_bytes"] == len(raw_zip)
                and metadata["digest"] == "sha256:" + digest(raw_zip), "artifact bytes differ: " + filename)
        run_id = metadata["workflow_run"]["id"]
        run = json.loads((package / "ci" / f"run-{run_id}.json").read_bytes())
        expected_source = SETUP if kind.startswith("setup") else APP
        require(run["head_sha"] == metadata["workflow_run"]["head_sha"] == expected_source
                and run["head_branch"] == metadata["workflow_run"]["head_branch"] == BRANCH,
                "artifact source differs")
        require(run["repository"]["full_name"] == "joker1228550/Pianino-Autoplay"
                and metadata["workflow_run"]["repository_id"] == run["repository"]["id"]
                and metadata["workflow_run"]["head_repository_id"] == run["repository"]["id"],
                "artifact repository differs")
        require(run["status"] == "completed" and run["conclusion"] == "success"
                and run["run_attempt"] == 1 and metadata["name"].endswith(f"-{run_id}-1"),
                "artifact run/attempt not completed successfully")
        jobs = json.loads((package / "ci" / f"jobs-{run_id}.json").read_bytes())
        require(jobs["total_count"] == len(jobs["jobs"]) and jobs["jobs"], "jobs page incomplete")
        require(all(j["head_sha"] == expected_source and j["run_id"] == run_id and j["run_attempt"] == 1
                    and j["status"] == "completed" and j["conclusion"] == "success" for j in jobs["jobs"]),
                "job source/status differs")
        rows = []
        with zipfile.ZipFile(io.BytesIO(raw_zip)) as archive:
            for name, raw in safe_members(archive):
                row = descriptor(name, raw)
                rows.append(row)
                target = retained_path(kind, name)
                if target is not None:
                    dest = package / target
                    require(not dest.exists() or dest.read_bytes() == raw, "existing retained bytes differ: " + target)
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    dest.write_bytes(raw)
                    require(dest.read_bytes() == raw, "copy changed bytes")
                    retained.append(dict(**descriptor(target, raw), artifact_id=artifact_id,
                        artifact_member=name, crlf_pairs=raw.count(b"\r\n") if Path(name).suffix in (".log", ".txt", ".jsonl") else None))
                source_name = None
                if kind.startswith("rust-") and name.startswith("crates/"):
                    source_name = "rust/" + name
                elif kind == "format" and "/rust/crates/" in name:
                    source_name = "rust/crates/" + name.split("/rust/crates/", 1)[1]
                elif kind == "setup" and name.startswith("proof/source/"):
                    source_name = name.removeprefix("proof/source/")
                if source_name is not None:
                    exact = git_bytes(repo, expected_source, source_name)
                    require(exact == raw, "artifact source differs from Git: " + source_name)
                    sources.setdefault(kind, []).append(dict(**descriptor(source_name, raw), source_commit=expected_source))
                if kind == "native" and name == "Pianino_Studio_3.18.7_Rust_Portable.zip":
                    with zipfile.ZipFile(io.BytesIO(raw)) as inner:
                        for member in PORTABLE_META:
                            content = inner.read(member)
                            dest_name = "native/portable-metadata/" + member
                            dest = package / dest_name
                            dest.parent.mkdir(parents=True, exist_ok=True)
                            dest.write_bytes(content)
                            retained.append(dict(**descriptor(dest_name, content), artifact_id=artifact_id,
                                artifact_member=name + "!/" + member, crlf_pairs=None))
        inv = dict(schema="pianino.block-l.artifact-inventory.v1", artifact=metadata,
                   archive=descriptor(filename, raw_zip), api_digest_matched=True, api_matched=True, members=rows)
        write_json(package / "ci" / f"inventory-{artifact_id}.json", inv)
        inventory.append(dict(artifact_id=artifact_id, kind=kind, run_id=run_id,
            source_commit=expected_source, archive=descriptor(filename, raw_zip), members=len(rows),
            retained_members=sum(r["artifact_id"] == artifact_id for r in retained)))
        archives[kind] = dict((r["file"], r) for r in rows)
    require(len({r["file"] for r in retained}) == len(retained), "duplicate retained destination")
    require(len(sources["format"]) == len(sources["rust-windows"]) == len(sources["rust-linux"]) == 584,
            "source snapshot coverage differs")
    for kind in ("format", "rust-windows", "rust-linux"):
        require({r["file"] for r in sources[kind]} == {r["file"] for r in sources["format"]}, "source snapshot paths differ")
    require((package / "ci/rustfmt.patch").read_bytes() == b"", "format patch is not empty")
    setup_pins = json.loads(git_bytes(repo, SETUP, "Release3187Package/rust_setup_inputs.json"))
    portable = archives["native"]["Pianino_Studio_3.18.7_Rust_Portable.zip"]
    require(setup_pins["slots"]["B"] == dict(commit=APP, portable_sha256=portable["sha256"],
        run_id=50562546520, run_attempt=1, sequence=14), "L setup pin differs from native Portable")
    require(archives["setup"]["proof/inputs/portable-B.zip"]["sha256"] == portable["sha256"], "setup B payload differs")
    require(archives["setup"]["proof/inputs/portable-A.zip"]["sha256"] == setup_pins["slots"]["A"]["portable_sha256"], "setup A payload differs")
    summary = dict(schema="pianino.block-l.artifact-validation.v1", passed=True,
        application_source=APP, setup_source=SETUP, artifact_count=len(inventory), artifacts=inventory,
        artifact_programs_executed_locally=False, full_corpus_replayed=False,
        source_snapshots_verified={k:len(v) for k,v in sources.items()},
        source_snapshot_comparison="Exact bytes from each archive against git show of the declared commit; no newline normalization.",
        setup_pins=setup_pins["slots"], setup_payloads_bound_to_pins=True,
        portable=portable, retained_artifact_files=len(retained))
    write_json(package / "l-artifact-validation.json", summary)
    write_json(package / "l-source-closure.json", dict(schema="pianino.block-l.source-closure.v1", passed=True, sources=sources))
    write_json(package / "l-retention-map.json", dict(schema="pianino.block-l.retention-map.v1", passed=True,
        bytes_preserved=True, windows_artifact_logs_newlines_preserved=True, files=retained))
    print(json.dumps(dict(passed=True, artifact_count=len(inventory), retained_files=len(retained),
        retained_bytes=sum(r["bytes"] for r in retained), sources={k:len(v) for k,v in sources.items()})))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "package", "artifacts"):
        p.add_argument("--" + name, type=Path, required=True)
    restore(p.parse_args())
