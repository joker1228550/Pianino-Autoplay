#!/usr/bin/env python3
"""Re-evaluate C7 retained bytes using the separately identified corrected reader.

Pass the unchanged GitHub ZIP, its extracted root, an exact C7 source checkout,
and the checkout containing the reviewed correction. This never runs an EXE,
changes evidence, or treats the original failed job as successful.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import zipfile

COMMIT = "277ac355ce84a5cb47f67508db4eb560b25af2fa"
TREE = "28dfdf3fba4d6f300b2fa8ef2c18515ea6190f0d"
ZIP_SHA256 = "16a441795caa751ed6f28da436a5d3028f30de2625abc20061a4194ab10a8b35"


def require(value, reason):
    if not value:
        raise ValueError(reason)


def record(path):
    raw = path.read_bytes()
    return dict(bytes=len(raw), sha256=sha256(raw).hexdigest())


def replay(archive, root, source, evaluator):
    require(record(archive) == dict(bytes=9734395, sha256=ZIP_SHA256), "original C7 ZIP identity")
    require(subprocess.check_output(["git", "rev-parse", COMMIT + "^{tree}"], cwd=source).decode().strip()
            == TREE, "original C7 source tree")
    with zipfile.ZipFile(archive) as zipped:
        for item in zipped.infolist():
            if item.is_dir():
                continue
            path = root / item.filename
            require(path.resolve().is_relative_to(root.resolve()) and path.is_file() and not path.is_symlink(),
                    "retained ZIP member path")
            require(path.read_bytes() == zipped.read(item), "extracted C7 member changed: " + item.filename)

    sys.dont_write_bytecode = True
    sys.path.insert(0, str(evaluator / "rust/baseline/tools"))
    import r2_personal_assist_receipt as c5
    import r2_settings_receipt as settings
    import r2_import_receipt as importing

    # Only the source authority changes. The original producer's source files
    # are still checked against its Git blobs. The evaluator code is separately
    # recorded below. No check, binary, transcript or result is patched.
    modules = {"personal-assist": c5, "settings": settings, "import": importing}
    for module in modules.values():
        module.ROOT = source
    reports, sources = {}, {}
    for name, module in modules.items():
        reports[name] = json.loads((root / name / "check.json").read_bytes())
        rows = module.source_binding(COMMIT)
        require(reports[name]["commit"] == COMMIT and reports[name]["tree"] == TREE
                and reports[name]["source_files"] == rows, "original source binding: " + name)
        sources[name] = dict(files=len(rows), bytes=sum(row["bytes"] for row in rows),
                             check=record(root / name / "check.json"))
    results = {name: modules[name].verify(root / name, COMMIT) for name in ("settings", "import")}

    before = reports["personal-assist"]
    require(before["execution_completed"] is False and before["failure"]["message"]
            == "R2 native visible state did not settle: fixed-playing", "preserve incomplete C5")
    transcript = (root / "personal-assist/accessibility-client-transcript.jsonl").read_bytes().splitlines(keepends=True)
    playing = []
    for command in before["commands"]:
        if command["label"].startswith("fixed-playing-snapshot-"):
            line = transcript[command["ordinal"]]
            require(len(line) == command["response_bytes"] and sha256(line).hexdigest() == command["response_sha256"],
                    "original C5 response binding")
            response = json.loads(line)
            if response.get("ok") is True:
                nodes = {node["automation_id"]: node for node in response["result"]["nodes"]}
                if c5.playing_studio(nodes):
                    playing.append(command["label"])

    inputs = json.loads((root / "inputs.json").read_bytes())
    binaries = []
    for name, prefix in (("pianino-neon.exe", "exe"), ("pianino-profile.exe", "worker")):
        raw = c5.checked_binary(root / "bin", name, inputs, prefix)
        binaries.append(dict(file=name, sha256=sha256(raw).hexdigest(), observed_bytes=len(raw),
            producer_expected_bytes=inputs.get(prefix + "_bytes"), format="AMD64 PE32+"))

    tools = evaluator / "rust/baseline/tools"
    evaluator_files = []
    for module in tuple(sys.modules.values()):
        path = Path(getattr(module, "__file__", "") or ".").resolve()
        if path.is_file() and path.is_relative_to(tools.resolve()):
            evaluator_files.append(dict(file=str(path.relative_to(evaluator)), **record(path)))
    return dict(schema="pianino.c7.corrected-readback.v1", commit=COMMIT, tree=TREE,
        run_id=51957143574, job_id=160641927935, artifact_id=17915807493,
        original_job_conclusion="failure", original_zip=dict(bytes=9734395, sha256=ZIP_SHA256),
        evaluator_commit=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=evaluator).decode().strip(),
        evaluator_files=sorted(evaluator_files, key=lambda row: row["file"]), source_bindings=sources,
        binaries=binaries, corrected_readbacks=results,
        personal_assist=dict(execution_completed=False, passed=False, original_failure=before["failure"],
            actual_playing_snapshots_satisfying_corrected_predicate=playing,
            full_native_rerun_required=True), physical_input=False, physical_sound=False, full_tz_accepted=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("archive", "root", "source", "evaluator", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    result = replay(args.archive, args.root, args.source.resolve(), args.evaluator.resolve())
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({"original_job": "failure", "corrected_settings": True,
                      "corrected_import": True, "complete_c5": False}))
