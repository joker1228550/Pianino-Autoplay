#!/usr/bin/env python3
"""Stage exact C35 retained Portable and original synthetic cfg(test) writer: no build."""
import argparse
from pathlib import Path, PurePosixPath
from hashlib import sha256
import json
import os
import subprocess
import zipfile

from accessibility_receipt import require
from draft_transfer_inputs import inventory as font_inventory
from portable_zip_receipt import portable_input, zip_binding

COMMIT = "c93ead567b7360d22d45aea4da3d1199ad59de94"
PRODUCT = (52519242596, 18144958535, 88434528,
           "bb87fcf1608973a2ace65d7ed11bd38a1f51dfe41f8efd20612ac5aebb070f51")
FIXTURE = (52525542072, 18146162703, 38138165,
           "df9982bc7448f75926f2e5aadc4807f14f8dd1cdc61fa8391f10f160d4e556ec")
PORTABLE = "997b230a8ab98aaecfcf75472e9e43a5f9fb28dfc33321a27726dfc6acd379f4"
PE = "83ba65f35e007fffaf523258374960af50712a899e70e9c2de4597fd2cea3951"
WORKER = "8f50f660692f99daffbcb55a9ec018d6a43399b80df157229213b8ac1a06997a"
BANK = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"


def digest(raw):
    return sha256(raw).hexdigest()


def descriptor(pin):
    run, artifact, size, sha = pin
    return dict(run=run, artifact=artifact, bytes=size, sha256=sha)


def file_sha(path):
    return digest(Path(path).read_bytes())


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def download(root, pin):
    _, artifact, size, expected = pin
    path = root / f"{artifact}.zip"
    subprocess.run(["curl", "--fail", "--silent", "--show-error", "--location",
        "--max-time", "120", "--header", "Authorization: Bearer " + os.environ["GH_TOKEN"],
        "--header", "Accept: application/vnd.github+json", "--output", str(path),
        f"https://api.github.com/repos/joker1228550/Pianino-Autoplay/actions/artifacts/{artifact}/zip"],
        check=True, capture_output=True)
    require(path.stat().st_size == size and file_sha(path) == expected,
            "retained outer artifact bytes differ")
    return path


def unique(z, suffix):
    entries = [v for v in z.infolist() if not v.is_dir()
               and (v.filename == suffix or v.filename.endswith("/" + suffix))]
    require(len(entries) == 1, "retained artifact expected unique " + suffix)
    return z.read(entries[0])


def validate_binding(info, commit, exe, bank, worker, fixture):
    require(commit == COMMIT and info.get("source_commit") == COMMIT
            and info.get("schema") == "pianino.recognition-output.retained-c35.v1"
            and info.get("producer") == descriptor(PRODUCT)
            and info.get("fixture_producer") == descriptor(FIXTURE)
            and info.get("portable", {}).get("sha256") == PORTABLE
            and info.get("portable", {}).get("source_commit") == COMMIT
            and info.get("portable", {}).get("bytes") == 30847253
            and info.get("rebuilt") is False and info.get("production_acceptance") is False,
            "exact retained C35 package identity")
    require(file_sha(exe) == PE and file_sha(worker) == WORKER and file_sha(bank) == BANK
            and info.get("fixture_exe_sha256") == file_sha(fixture),
            "exact original product/writer physical bytes")


def stage(root):
    root.mkdir()
    proof = root / "proof"
    for relative in ("bin", "logs", "window", "native-fixture"):
        (proof / relative).mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(download(root, PRODUCT)) as archive:
        raw = unique(archive, "Pianino_Studio_3.18.7_Rust_Portable.zip")
        require(len(raw) == 30847253 and digest(raw) == PORTABLE, "retained Portable inner bytes differ")
        inner = root / "portable.zip"
        inner.write_bytes(raw)
        native_raw = unique(archive, "portable-zip/check.json")
        native = json.loads(native_raw)
        require(native.get("commit") == COMMIT and native.get("passed") is True
                and native.get("origin") == "delivered-portable-zip"
                and native.get("exe_sha256") == PE and native.get("bank_sha256") == BANK
                and native.get("portable", {}).get("sha256") == PORTABLE,
                "pinned original extracted Portable native check identity")
    value = portable_input(inner, COMMIT)
    require(zip_binding(value) == native["portable"], "native producer Portable inventory changed")
    bin_dir = proof / "bin"
    mapping = {"Pianino_Studio.exe": "pianino-neon.exe", "bank.bin": "piano.bin"}
    for name, raw in value.files.items():
        if name in mapping or name in ("pianino-profile.exe", "WebView2Loader.dll") or name.startswith("fonts/"):
            destination = bin_dir / mapping.get(name, name)
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(raw)
    with zipfile.ZipFile(download(root, FIXTURE)) as archive:
        kept = bin_dir / "recognition-fixture-tests.exe"
        kept.write_bytes(unique(archive, "bin/recognition-fixture-tests.exe"))
        producer_raw = unique(archive, "logs/fixture-producer.json")
        producer = json.loads(producer_raw)
        require(producer["commit"] == COMMIT and producer["exit_code"] == 0
                and producer["exe_sha256"] == file_sha(kept), "original fixture writer identity")
        (proof / "logs/fixture-producer.json").write_bytes(producer_raw)
        for key in ("compiler_artifacts", "stdout", "stderr"):
            item = producer[key]
            require(Path(item["file"]).name == item["file"], "original writer log name")
            raw = unique(archive, "logs/" + item["file"])
            require(len(raw) == item["bytes"] and digest(raw) == item["sha256"], "original writer log changed")
            (proof / "logs" / item["file"]).write_bytes(raw)
        for entry in archive.infolist():
            if entry.is_dir() or "native-fixture/" not in entry.filename:
                continue
            relative = entry.filename.split("native-fixture/", 1)[1]
            name = PurePosixPath(relative)
            require(name.as_posix() == relative and not name.is_absolute()
                    and all(v not in ("..", ".") for v in name.parts)
                    and "\\" not in relative and ":" not in relative, "original fixture path")
            destination = proof / "native-fixture" / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            with destination.open("xb") as file:
                file.write(archive.read(entry))
        original_inputs = unique(archive, "window/recognition-output/focused-inputs.json")
        inputs = json.loads(original_inputs)
    require(inputs["commit"] == COMMIT and inputs["bank_sha256"] == BANK
            and inputs["fonts"] == font_inventory(bin_dir / "fonts")
            and inputs["loader_sha256"] == file_sha(bin_dir / "WebView2Loader.dll"),
            "exact original source assets do not match retained package")
    # This is a new focused staging receipt; only PE/worker identities change
    # from the original C35 writer run's source asset receipt.
    inputs.update(exe_sha256=PE, worker_sha256=WORKER)
    (proof / "inputs.json").write_bytes(json_bytes(inputs))
    info = dict(schema="pianino.recognition-output.retained-c35.v1", source_commit=COMMIT,
        producer=descriptor(PRODUCT), fixture_producer=descriptor(FIXTURE),
        portable=zip_binding(value), native_receipt_sha256=digest(native_raw),
        original_focused_inputs_sha256=digest(original_inputs),
        staged_focused_inputs_sha256=file_sha(proof / "inputs.json"),
        original_fixture_producer_sha256=digest(producer_raw), fixture_exe_sha256=file_sha(kept),
        rebuilt=False, production_acceptance=False)
    validate_binding(info, COMMIT, bin_dir / "pianino-neon.exe",
                     bin_dir / "piano.bin", bin_dir / "pianino-profile.exe", kept)
    (proof / "retained-product.json").write_bytes(json_bytes(info))
    print(json.dumps(info, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    stage(parser.parse_args().root)
