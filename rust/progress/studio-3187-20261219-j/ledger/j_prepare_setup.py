"""Pin setup to byte-verified I and J Portable inputs after both J CIs pass."""
import argparse
import json
from pathlib import Path
import subprocess

from j_artifact_readback import COMMIT, RUN_ID, trusted_primitives
from j_setup_readback import VERIFIED_I_PIN, checked_application, checked_setup_pins


def run(args):
    repo = args.repo.resolve()
    assert not args.output.exists(), "setup preparation report already exists"
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo).decode().strip()
    assert head == COMMIT, "setup preparation requires the exact J application checkout"
    primitives, helper = trusted_primitives(repo, COMMIT)
    application, native = checked_application(primitives, args)
    assert native["run_id"] == RUN_ID
    # The shared I reader defines native/setup. Add the explicitly observed
    # development workflow contract before using its common identity checks.
    primitives.WORKFLOWS["rust"] = (
        ".github/workflows/pianino-rust3187.yml",
        ("rust (windows-2022)", "rust (ubuntu-24.04)", "format", "numeric-review"),
    )
    development = primitives.completed_workflow(
        json.loads(args.development_run.read_bytes()),
        json.loads(args.development_jobs.read_bytes()), COMMIT, "rust")
    path = repo / "Release3187Package/rust_setup_inputs.json"
    original = path.read_bytes()
    exact = subprocess.check_output(["git", "show", COMMIT + ":Release3187Package/rust_setup_inputs.json"], cwd=repo)
    assert original == exact, "setup pins contain unrelated local changes"
    pins = json.loads(original)
    assert pins["schema"] == "pianino.rust-setup.inputs.v1"
    assert pins["slots"]["B"] == VERIFIED_I_PIN, "the previous Portable is not verified I"
    pins["slots"] = {
        "A": dict(VERIFIED_I_PIN),
        "B": dict(commit=COMMIT, portable_sha256=application["portable"]["sha256"],
                  run_id=native["run_id"], run_attempt=native["attempt"], sequence=12),
    }
    checked_setup_pins(pins["slots"], application, native)
    updated = (json.dumps(pins, ensure_ascii=False, indent=2) + "\n").encode()
    assert updated != original
    path.write_bytes(updated)
    report = dict(
        schema="pianino.studio3187.block-j-setup-input-readback.v1", passed=True,
        application_commit=COMMIT, application_workflow=native, development_workflow=development,
        application_readback=primitives.record(args.application_report),
        old_pins=json.loads(original), new_pins=pins,
        old_pins_sha256=primitives.sha(original), new_pins_sha256=primitives.sha(updated),
        reused_readback_primitives=helper,
        setup_native_verification="pending", ordinary_channel_configured=False,
        new_gui_path_exercised=False, physical_acceptance=False, release_accepted=False,
    )
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps(dict(passed=True, slots=pins["slots"], setup_native_verification="pending")))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for flag in ("repo", "application-report", "application-run", "application-jobs",
                 "application-metadata", "development-run", "development-jobs", "output"):
        parser.add_argument("--" + flag, type=Path, required=True)
    run(parser.parse_args())
