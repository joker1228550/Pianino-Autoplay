"""Stop only our disposable migration child after its first write; replay its confirmed plan."""
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "rust/baseline/tools"))
from profile_plan import command, fingerprint, require, revision_receipt, snapshot


def exercise(root):
    # Reuse the three damaged indexes and exact approved backups from portable_recovery.
    exe = root / "Студия B/pianino-profile.exe"
    work = root / "Сбой переноса"
    app, local, target = (work / key for key in ("App", "Local", "Active"))
    original = snapshot(app)
    plan = [exe, app, local, "--plan", target, "--recover-json", "settings",
            "--recover-json", "library", "--recover-json", "workspace"]
    sha = fingerprint(command(plan, 0))
    batch = work / "Перезапуск"
    batch.mkdir()
    operation = [*plan, "--stage-once", batch, sha]
    parent = batch / ("pianino-" + sha)
    abandoned = parent / "attempt-00"
    deadline = time.monotonic() + 15
    with subprocess.Popen(operation, stdout=subprocess.DEVNULL) as child:
        try:
            while child.poll() is None and time.monotonic() < deadline:
                if not abandoned.exists():
                    time.sleep(.001)
                elif (abandoned / "library.pianino.zip").is_file():
                    child.kill()
                    break
        finally:
            if child.poll() is None:
                child.kill()
        require(child.wait(timeout=5) != 0 and abandoned.is_dir(), "No interruption")
    interrupted = snapshot(abandoned)
    require("library.pianino.zip" in interrupted and "candidate.manifest" not in interrupted,
            "Missed publication window")
    recovered = parent / "attempt-01"
    receipt = revision_receipt(command(operation, 0), recovered)
    before = snapshot(parent)
    require(revision_receipt(command(operation, 0), recovered) == receipt, "Changed retry receipt")
    require(snapshot(parent) == before and snapshot(abandoned) == interrupted
            and len(list(parent.glob("attempt-*"))) == 2, "Duplicate retry or abandoned work lost")
    command([exe, "--check-revision", recovered, receipt], 0)
    require(snapshot(app) == original and not target.exists(), "Source or active root modified")
    print("PORTABLE_RESTART_PASS interrupted files", len(interrupted), "verified", receipt)


if __name__ == "__main__":
    exercise(Path(sys.argv[1]).resolve())
