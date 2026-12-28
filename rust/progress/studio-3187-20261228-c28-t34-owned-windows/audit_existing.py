#!/usr/bin/env python3
"""Re-read the retained, complete failed T34 run; execute no Windows binary."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
from diagnostic_cycle_receipt import verify  # noqa: E402

COMMIT = "bf45b1e8afcf35fa983cab4a2076a993bd904e2f"
# The exact byte identity is checked before interpreting any recorded data.
READER_SHA256 = "2c674fe41b4a34eccf3fd65d3427aa5643cdc5d1587c45d0cb81261bf6961de4"
ARTIFACTS = {
    "short": (18007147975, 31618670, "28adb9c1c4dd3c1ced1541933f067c677377a3611d92c337644b9caad291faa5"),
    "steady": (18007058578, 32019857, "2486dc10e7d850ebed497ffe3abf651c00274a6b203430ddc89425ad3df7950b"),
}


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def run(archive_root):
    assert sha((ROOT / "rust/baseline/tools/diagnostic_cycle_receipt.py").read_bytes()) == READER_SHA256
    out = Path(__file__).parent
    retained = out / "retained"
    retained.mkdir(exist_ok=True)
    summary = dict(schema="pianino.t34.complete-failure.user-attribution.v1",
        date="2026-12-28", timezone="Europe/Moscow", run_id=52188803394,
        run_url="https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52188803394",
        commit=COMMIT, reader_sha256=READER_SHA256, modes={},
        resource_thresholds_changed=False, root_cause_proven=False,
        full_t34=False, continuous_21000_seconds=False, new_window_observer_native_executed=False)
    for mode, (artifact_id, size, digest) in ARTIFACTS.items():
        path = archive_root / f"t34-{mode}-52188803394.zip"
        raw = path.read_bytes()
        assert len(raw) == size and sha(raw) == digest
        with zipfile.ZipFile(path) as archive, tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            prefix = "proof/window/diagnostic-export/"
            names = ["cycles.json", "cycle-progress.jsonl", "accessibility-client-transcript.jsonl"]
            if mode == "short":
                names.append("cycle-uia-2/accessibility-client-transcript.jsonl")
            kept = []
            for name in names:
                data = archive.read(prefix + name)
                destination = folder / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(data)
                packed = gzip.compress(data, mtime=0)
                retained_name = mode + "-" + name.replace("/", "-") + ".gz"
                (retained / retained_name).write_bytes(packed)
                kept.append(dict(archive_entry=prefix + name, original_bytes=len(data), original_sha256=sha(data),
                                 retained="retained/"+retained_name, gzip_bytes=len(packed), gzip_sha256=sha(packed)))
            exe = folder / "pianino-neon.exe"
            exe.write_bytes(archive.read("proof/bin/pianino-neon.exe"))
            e = json.loads((folder / "cycles.json").read_text(encoding="utf-8"))
            inputs = json.loads(archive.read("proof/inputs.json"))
            assert inputs["commit"] == e["commit"] == COMMIT
            assert inputs["exe_sha256"] == e["exe_sha256"] == sha(exe.read_bytes())
            assert inputs["full_corpus"] is False and inputs["user_playlist"] is False
            result = verify(folder, COMMIT, exe, steady=mode == "steady", diagnose=True)
            assert result["strict_screen_passed"] is False
            try:
                verify(folder, COMMIT, exe, steady=mode == "steady")
            except ValueError as error:
                assert str(error) == "recomputed settled resource limit failed"
            else:
                raise AssertionError("historical failed resource screen unexpectedly passed")
            (out / f"{mode}-independent-readback.json").write_text(
                json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            changes = []
            for before, after in zip(e["cycles"], e["cycles"][1:]):
                delta = {key: after[key] - before[key] for key in ("handles", "gdi", "user_objects")
                         if after[key] != before[key]}
                if delta:
                    a, b = before["handle_types"]["by_type"], after["handle_types"]["by_type"]
                    changes.append(dict(before_cycle=before["index"], after_cycle=after["index"],
                        elapsed_ms=after["elapsed_ms"], resource_delta=delta,
                        numeric_type_delta={key: b.get(key, 0) - a.get(key, 0)
                            for key in sorted(a.keys() | b.keys(), key=int) if a.get(key, 0) != b.get(key, 0)}))
            summary["modes"][mode] = dict(artifact_id=artifact_id, artifact_bytes=size, artifact_sha256=digest,
                artifact_url=f"https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52188803394/artifacts/{artifact_id}",
                exe_sha256=e["exe_sha256"], process=e["process"], cycles=len(e["cycles"]),
                process_exit=e["process_exit"], studio_exit_before_cleanup=e["studio_exit_before_cleanup"],
                diagnostic_reader="PASS", strict_reader="FAIL: recomputed settled resource limit failed",
                commands=[len(e["commands"])] + ([len(e["cycle_uia_second"]["commands"])] if mode == "short" else []),
                handle_medians_before=result["handle_medians_before"], handle_medians_after=result["handle_medians_after"],
                private_growth=result["private_growth"], provider_lifetime=result["provider_lifetime"],
                actual_elapsed_ms=result["actual_elapsed_ms"], resource_changes=changes, exact_retained_receipts=kept)
    (out / "latest-strict-failure.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return {mode: {key: row[key] for key in ("cycles", "diagnostic_reader", "strict_reader", "private_growth")}
            for mode, row in summary["modes"].items()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive_root", type=Path)
    print(json.dumps(run(parser.parse_args().archive_root), sort_keys=True))
