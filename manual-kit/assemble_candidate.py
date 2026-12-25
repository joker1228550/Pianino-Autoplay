"""Assemble an isolated manual-test kit from one independently verified Portable.

This tool never executes an application, fetches a file or changes an acceptance
flag. It refuses unbound staging and preserves every original App byte. The
separate product source ZIP remains a separate deliverable.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "Release3187Package"))
import rust_contract as contract
from build_manual_guide import SCENARIOS

LAUNCHER_SHA = "d65531ca57cdb97fa8de8e8db41dcbcfae403dd8f3a771f80b9953750bca0ebf"
FOLDERS = ("App", "Profile", "Imported", "Evidence")
DOCUMENTS = ("Start_Test.cmd", "Pianino_Manual_Test_C3_RU.md", "Candidate_Binding_C3.json",
             "Pianino_Manual_Test_C3_RU.html", "README_KIT_LAYOUT_C3.md")
FALSE_FLAGS = ("physical_keyboard_verified", "physical_game_verified", "physical_audio_verified",
               "t18_accepted", "t34_accepted", "t43_accepted", "full_tz_accepted")


def need(value, message):
    if not value:
        raise ValueError(message)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def read_json(path):
    need(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 2 << 20,
         "Missing, oversized or linked binding")
    return contract.read_json(path.read_bytes())


def check(stage, archive, source_zip):
    need(stage.is_dir() and not stage.is_symlink(), "Kit staging directory is not ordinary")
    need(all((stage / name).is_file() and not (stage / name).is_symlink()
             and 0 < (stage / name).stat().st_size <= 2 << 20 for name in DOCUMENTS),
         "Kit lacks a complete ordinary launcher, binding, Markdown/HTML guide or layout README")
    binding = read_json(stage / DOCUMENTS[2])
    need(binding.get("schema") == "pianino.manual-test-kit.binding.v1"
         and binding.get("binding_state") == "ready_for_manual_test", "Kit is still UNBOUND")
    product = binding["product"]
    contract.hex_value(product["commit"], 40, "Invalid source commit")
    contract.hex_value(product["tree"], 40, "Invalid source tree")
    tree = subprocess.check_output(["git", "rev-parse", product["commit"] + "^{tree}"],
                                   cwd=ROOT, text=True).strip()
    need(tree == product["tree"], "Product source tree differs")
    pinned_contract = subprocess.check_output(
        ["git", "show", product["commit"] + ":Release3187Package/rust_contract.py"], cwd=ROOT)
    need(pinned_contract == (ROOT / "Release3187Package/rust_contract.py").read_bytes(),
         "Portable contract differs from the product")
    for key in ("verified_m0", "native_manual_target", "native_manual_admission"):
        proof = binding[key]
        need(proof.get("passed") is True, key + " is not independently verified")
        need(type(proof.get("run_id")) is int and proof["run_id"] > 0
             and type(proof.get("run_attempt")) is int and proof["run_attempt"] > 0,
             key + " lacks exact run identity")
        contract.hex_value(proof["result_sha256"], 64, key + " lacks exact readback identity")
        if key != "verified_m0":
            base = proof["product_base_commit"]
            contract.hex_value(base, 40, key + " lacks the tested product base")
            actual = subprocess.check_output(["git", "rev-parse", base + ":rust/crates"], cwd=ROOT)
            expected = subprocess.check_output(["git", "rev-parse", product["commit"] + ":rust/crates"], cwd=ROOT)
            need(actual == expected, key + " tested different product sources")
    acceptance = binding["acceptance"]
    need(acceptance.get("manual_smoke") == "not_run"
         and all(acceptance.get(k) is False for k in FALSE_FLAGS), "Unexpected acceptance promotion")
    pin = binding["original_portable"]
    need(archive.is_file() and not archive.is_symlink() and archive.name == pin["filename"]
         and archive.stat().st_size == pin["bytes"], "Wrong original Portable file")
    portable = contract.inspect_portable(contract.bounded_file(archive), pin["sha256"],
                                         product["commit"], schema=contract.CURRENT_SCHEMA)
    need(len(portable.files) == 15 and sha(portable.files["Pianino_Studio.exe"]) == pin["studio_exe_sha256"],
         "Portable executable differs")
    launcher = (stage / DOCUMENTS[0]).read_bytes()
    need(sha(launcher) == LAUNCHER_SHA and launcher == (ROOT / "manual-kit/Start_Test.cmd").read_bytes(),
         "Launcher differs from the actual native CMD proof")
    guide = (stage / DOCUMENTS[1]).read_text(encoding="utf-8")
    need(product["commit"] in guide and pin["sha256"] in guide
         and "НЕ ПРИВЯЗАНО" not in guide and "черновик будущей передачи" not in guide,
         "Guide is not bound to the verified candidate")
    html_guide = (stage / DOCUMENTS[3]).read_text(encoding="utf-8")
    need(product["commit"] in html_guide and pin["sha256"] in html_guide
         and html_guide.count('data-case="') == len(SCENARIOS)
         and all(html_guide.count(f'data-case="{name}"') == 1 for name, _ in SCENARIOS)
         and html_guide.count('<option value="not_run">') == len(SCENARIOS),
         "HTML guide lacks the bound candidate or its initial observation fields")
    need(source_zip.is_file() and not source_zip.is_symlink(), "Missing complete source ZIP")
    source_pin = binding["complete_source"]
    need(source_pin.get("git_commit") == product["commit"] and source_pin.get("filename") == source_zip.name
         and source_pin.get("bytes") == source_zip.stat().st_size, "Source ZIP metadata differs")
    with source_zip.open("rb") as stream:
        need(hashlib.file_digest(stream, "sha256").hexdigest() == source_pin.get("sha256"),
             "Source ZIP differs from the separately verified archive")
    with zipfile.ZipFile(source_zip) as zipped:
        need(zipped.comment == product["commit"].encode("ascii") and zipped.testzip() is None,
             "Source ZIP Git commit or CRC differs")
    for name in FOLDERS:
        path = stage / name
        need(path.is_dir() and not path.is_symlink() and not any(path.iterdir()),
             "Expected a fresh empty " + name + " directory")
    need(all(p.suffix in (".md", ".json", ".cmd", ".html") and p.is_file() and not p.is_symlink()
             for p in stage.iterdir() if p.name not in FOLDERS), "Unexpected staging member")
    return binding, portable


def assemble(stage, archive, source_zip, destination):
    need(destination.suffix == ".zip" and not destination.exists(), "Destination must be a new ZIP")
    binding, portable = check(stage, archive, source_zip)
    manifest = {"schema": "pianino.manual-test-kit.app-files.v1",
                "source_commit": binding["product"]["commit"],
                "portable_sha256": portable.sha256, "inventory_sha256": portable.inventory_sha256,
                "files": [{"path": name, "bytes": len(raw), "sha256": sha(raw)}
                          for name, raw in portable.files.items()]}
    manifest_raw = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode()
    manifest_name = "App_Manifest_C3.json"
    need(not (stage / manifest_name).exists(), "App manifest already exists")
    for name, raw in portable.files.items():
        target = stage / "App" / name
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as stream:
            stream.write(raw)
    (stage / manifest_name).write_bytes(manifest_raw)
    binding["app_manifest"] = {"expected_file_count": 15, "filename": manifest_name,
                               "bytes": len(manifest_raw), "sha256": sha(manifest_raw),
                               "files": manifest["files"], "app_bytes_changed": False}
    with source_zip.open("rb") as stream:
        source_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    binding["complete_source"] = {"filename": source_zip.name, "bytes": source_zip.stat().st_size,
                                  "sha256": source_sha, "git_commit": binding["product"]["commit"]}
    (stage / DOCUMENTS[2]).write_text(json.dumps(binding, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    files = {p.relative_to(stage).as_posix(): p.read_bytes() for p in stage.rglob("*") if p.is_file()}
    need({name[4:]: data for name, data in files.items() if name.startswith("App/")} == portable.files,
         "App changed while assembling")
    prefix = "Pianino_Test_C3/"
    temporary = destination.with_name(destination.name + ".part")
    need(not temporary.exists(), "A previous incomplete output exists")
    with zipfile.ZipFile(temporary, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zipped:
        zipped.comment = binding["product"]["commit"].encode("ascii")
        for name in ("Profile", "Imported", "Evidence"):
            info = zipfile.ZipInfo(prefix + name + "/", (2026, 12, 25, 0, 0, 0))
            info.external_attr = (0o40755 << 16) | 0x10
            zipped.writestr(info, b"")
        for name, raw in sorted(files.items()):
            info = zipfile.ZipInfo(prefix + name, (2026, 12, 25, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            zipped.writestr(info, raw)
    with zipfile.ZipFile(temporary) as zipped:
        need(zipped.testzip() is None and len(zipped.namelist()) == len(set(zipped.namelist())), "Kit ZIP failed CRC or uniqueness")
        need({p.filename[len(prefix):]: zipped.read(p) for p in zipped.infolist() if not p.is_dir()} == files,
             "Kit readback differs from staged bytes")
        need(all(prefix + name + "/" in zipped.namelist() for name in ("Profile", "Imported", "Evidence")),
             "Empty profile folders missing")
    temporary.rename(destination)
    with destination.open("rb") as stream:
        output_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    return {"schema": "pianino.manual-test-kit.assembly.v1", "product": binding["product"],
            "archive": destination.name, "bytes": destination.stat().st_size, "sha256": output_sha,
            "app_files": 15, "app_bytes_unchanged": True, "crc_verified": True,
            "all_kit_bytes_read_back": True, "empty_profile_folders_retained": True,
            "source": binding["complete_source"], "acceptance": binding["acceptance"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("stage", "portable", "source", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    result = assemble(args.stage.resolve(strict=True), args.portable.resolve(strict=True),
                      args.source.resolve(strict=True), args.output.absolute())
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
