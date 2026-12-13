"""Read the original 3.18.7 Evidence directory and compare the ID 38 records."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
IMAGE = "Gates/playlist-view/artifacts/library-import-report.png"


def check(ok, label):
    if not ok:
        raise ValueError(label)


def verified(path, expected):
    data = path.read_bytes()
    check(sha256(data).hexdigest() == expected, f"SHA-256 mismatch for {path.name}")
    return data


def verify(evidence):
    manifest = json.loads((RUST / "baseline/reference.json").read_bytes())
    check(manifest["version"] == "3.18.7.0", "unexpected version")
    commands = json.loads((RUST / "baseline/commands.json").read_bytes())["items"]
    items = [(c["original"], c["menu"], c["action_ru"]) for c in commands if c["id"] == 38]
    check(items == [("c[12]", "playlistCollectionsMenu", "Последний отчёт импорта")], "ID 38")
    sources = (RUST / "reference/sources.sha256").read_text(encoding="utf-8-sig")
    hashes = {path: h for h, path in (row.split("  ", 1) for row in sources.splitlines())}
    for release, suffix, tokens in (
        ("Release3180", "Collections", ("Последний отчёт импорта…", "ready && lastLibraryImport311 != null",
                                        "lastLibraryImport311 != previousReport", "ShowLibraryImportReport311Async()")),
        ("Release3175", "LibraryReport311", ("item.MusicStatus", "item.AppearanceStatus",
                                            "result.CollectionsPending", "result.CollectionWarning",
                                            "BuildReport(result, retryError)", "Повторить незавершённое",
                                            "Enabled = result.HasIncomplete", "LibraryBundleService.RetryIncompleteAsync")),
    ):
        key = f"Tower Unite Instrument Autoplayer/GUI/GraphicalUserInterface.{suffix}.cs"
        text = verified(RUST.parent / release / "Overlay/files" / key, hashes[key]).decode("utf-8-sig")
        check(all(token in text for token in tokens), suffix)
    core = manifest["native_gates"]["core"]
    data = verified(evidence / "Gates/core/run.log", core["log_sha256"])
    lines = data.decode("utf-8-sig").splitlines()
    check(sum(s.startswith("PASS ") for s in lines) == core["checks"] == 2924, "core PASS count")
    check(lines[604] == "[Library queries, import repair and adaptation summary 3.11]", "section")
    verified(evidence / IMAGE, manifest["native_screenshots"]["Evidence/" + IMAGE])
    print("3.18.7 ID 38: 2 C# files, core log and reference image match")
    for n in range(620, 630):
        check(lines[n - 1].startswith("PASS "), f"core line {n}")
        print(n, lines[n - 1])

    # Check the narrower M1.44 claim separately. No selective retry is implied.
    checkpoint = json.loads((HERE.parent / "checkpoint.json").read_bytes())
    verified(HERE.parent / "bundle-report.png", checkpoint["images"]["bundle-report.png"])
    observations = [(c["step"], c["metric"], c["value"]) for c in checkpoint["bundle_checks"]
                    if "report" in c["step"]]
    expected = [
        ("Bundle Import no old report", 258, 0),
        ("Bundle Import no report before confirmation", 258, 0),
        ("Bundle Import report available", 258, 1),
        ("Bundle last report open", 251, 6),
        ("Bundle report has all songs", 252, 3),
        ("Bundle report saved explicitly", 259, 1),
    ]
    check(observations[:len(expected)] == expected, "M1.44 report checks")
    print("M1.44: 6 report observations and screenshot verified.")
    proof = json.loads((HERE / "checkpoint.json").read_bytes())
    for name in ("retry-pending.png", "retry-busy.png", "retry-conflict.png", "retry-done.png"):
        verified(HERE / name, proof["images"][name])
    tests = (RUST / "crates/neon/src/bundle/retry_tests.rs").read_text(encoding="utf-8")
    for n in range(620, 630):
        check(tests.count(f"fn pass_{n}_") == 1, f"test for line {n}")
    check(proof["retry"]["checks"] == len(proof["retry_checks"]) == 41, "retry checks")
    check(proof["retry"]["repaired_sha256"] == proof["retry"]["recovered_sha256"], "repair differed")
    check(proof["retry"]["preserved_conflict_sha256"] == sha256(b"local edits").hexdigest(), "local edit")
    for row in proof["retry_frames"]:
        check(row["sha256"] == proof["images"][row["file"]], "frame hash")
        check((row["width"], row["height"], row["dpi"]) == (880, 520, 96), "frame size")
    print("M1.49: 10 mapped Rust tests, 41 recorded observations and 4 frames verified.")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("evidence", type=Path, help="directory containing Gates/core/run.log")
    verify(cli.parse_args().evidence)
