"""Offline identity checks for the frozen .NET reference. No application code runs."""
import argparse
from collections import Counter
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import re
import sys
from zipfile import ZipFile, BadZipFile

BASE = Path(__file__).resolve().parent.parent
PINS = {
    "native2.zip": "2ce7ffb4e5f12fb402bd33a31384d8321aacdb5000b105316451fd48426aef21",
    "dpi.zip": "d3c3127854d5d02d2e2c81b6436b1fa62f6825a6ff8182567f2a3bbb1e6e9709",
    "packages.zip": "811f25eb162281917741074eee83ea27ca451cda56876cf4c5d6a2a1f8777a7b",
    "preflight.zip": "702c87afeb1240f73c6f5c7c63a72a2f9cc21a0c47e5265dc34295d19bb75d19",
}
TREE = "0a8b1616f51b79963863b196d41e4084b274f76728786f52c0f69063b36b0909"
FULL = "3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5"
UPDATE = "acb1b46c45a3e36c56f8559e30b38d30c4552a739c7e1efc096995f40417f4e7"
RECEIPT = "8a222882edea2597f745f667e120cde2e8ef74ebe05ac143d748902036bca3ea"
APP = "Tower Unite Instrument Autoplayer.exe"
HELPER = "Pianino.Updater.exe"
EXE = "f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29"
UPDATER = "add199f18ca8b37d940a10905c86d2af348b8a7ae482b1dc2f23757dc6bc2203"
ROOT = "Pianino_Studio_3.18.7_Neon"
MANIFEST = BASE / "reference.json"
COMMANDS = BASE / "commands.json"


def require(ok, label):
    if not ok:
        raise ValueError(label)


def sha(data):
    return sha256(data).hexdigest()


def canonical(obj):
    return json.dumps(obj, sort_keys=True, ensure_ascii=False, separators=(',', ':')).encode()


def unzip(data, prefix=""):
    with ZipFile(BytesIO(data)) as z:
        names = z.namelist()
        require(len(names) == len({n.casefold() for n in names}), "duplicate ZIP member")
        require(all(n.startswith(prefix) for n in names), "unexpected ZIP root")
        return {n[len(prefix):]: z.read(n) for n in names}


def corpus(files):
    rows = []
    for name, data in sorted(files.items()):
        if not name.startswith("App/playlist/"):
            continue
        lines = data.decode("utf-8-sig").splitlines()
        require(lines[0].startswith("Version: "), name)
        fmt = lines[0].split(" ", 1)[1]
        row = {"file": name, "bytes": len(data), "sha256": sha(data), "format": fmt,
               "bom": data.startswith(b"\xef\xbb\xbf"), "crlf": data.count(b"\r\n"),
               "lf": data.count(b"\n") - data.count(b"\r\n")}
        if fmt == "3.2":
            doc = json.loads("\n".join(lines[1:]))
            require(doc["Format"] == fmt, name)
            row["fields"] = len(doc)
            row["midi_events"] = len(doc.get("MidiEvents") or [])
            row["timed_notes"] = len(doc.get("TimedNotes") or [])
        else:
            require(all(s in lines for s in ("DELAYS", "CUSTOM NOTES", "SPEEDS", "NOTES")), name)
        rows.append(row)
    return rows


def collect(folder):
    def read(name):
        data = (folder / name).read_bytes()
        require(sha(data) == PINS[name], "archive SHA-256: " + name)
        return unzip(data)

    packages = read("packages.zip")
    full = packages[ROOT + "_Full_UNSIGNED.zip"]
    update = packages[ROOT + "_Update_UNSIGNED.zip"]
    receipt = packages["package-receipt3187.json"]
    require((sha(full), sha(update), sha(receipt)) == (FULL, UPDATE, RECEIPT), "package identity")
    r = json.loads(receipt)
    f, u = unzip(full, ROOT + "/"), unzip(update)
    require((len(full), len(update), len(f), len(u)) == (28267933, 25058203, 197, 25), "size")
    info = json.loads(f["package-info.json"])
    require(info["files_sha256"] == {k: sha(v) for k, v in f.items() if k != "package-info.json"}, "Full manifest")
    m = json.loads(u.pop("update-manifest.json"))
    require((m["SchemaVersion"], m["Product"], m["EntryPoint"], m["Version"]) ==
            (1, "PianinoStudio", APP, "3.18.7.0"), "Update header")
    require(len(u) == len(m["Files"]) == 24 and set(u) == {"App/" + x["Path"] for x in m["Files"]}, "Update contents")
    for item in m["Files"]:
        key = "App/" + item["Path"]
        require(f[key] == u[key] and len(u[key]) == item["Length"] and sha(u[key]) == item["Sha256"], key)
    require(not r["published"] and not r["signed"] and not r["publication_ready"], "unexpected release status")
    n = read("native2.zip")
    d = read("dpi.zip")
    p = json.loads(read("preflight.zip")["acceptance.json"])
    require(p["compile_only"] and not p["scenarios"] and not p["native_upgrade_verified"], "preflight status")
    builds = json.loads(n["Evidence/Build/build-identity.json"])
    a, b = builds["builds"]
    require(builds["passed"] and a["outputs_sha256"] == b["outputs_sha256"] and
            a["packages_sha512"] == b["packages_sha512"], "non-identical builds")
    source = json.loads(n["Evidence/source-identity.json"])
    require(source["candidate_tree_sha256"] == r["source_tree_sha256"] == builds["candidate_tree_sha256"] == TREE, "tree")
    require(sha(canonical(source["source_files_sha256"])) == TREE, "source inventory")
    require(source["repository_commit"] == r["native_commit"] and int(source["run_id"]) == 48888743154, "commit")
    runtime = unzip(n["Delivery/Pianino_Studio_3.18.7_Native_Candidate_Runtime.zip"], "Runtime/")
    hashes = {k: sha(v) for k, v in runtime.items()}
    require(hashes == json.loads(n["Evidence/Build/runtime-identity.json"])["files"], "runtime SHA-256")
    require({k[4:]: v for k, v in u.items() if k != "App/update-channel.json"} ==
            {k: v for k, v in runtime.items() if not k.startswith("Pianino.RegressionTests.")}, "runtime contents")
    gates = {}
    for name in sorted(r["gates"]):
        path = "Evidence/Gates/" + name + "/"
        g = json.loads(n[path + "identity.json"])
        log = n[path + "run.log"]
        require(g["name"] == name and g["passed"] and g["failures"] == 0 and g["checks"] == r["gates"][name]
                and g["native_windows"] and g["runtime_unchanged"] and g["process"]["exit_code"] == 0
                and g["process"]["log_sha256"] == sha(log), name)
        for k, digest in g["screenshots_sha256"].items():
            require(sha(n[path + "artifacts/" + k]) == digest, name + "/" + k)
        gates[name] = {"checks": g["checks"], "screenshots": len(g["screenshots_sha256"]),
                       "elapsed_s": g["process"]["elapsed_seconds"], "log_sha256": sha(log),
                       "legacy_args": g["process"]["command"][1:]}
    core = n["Evidence/performance3187.log"].decode("utf-16")
    require("PERFORMANCE3187_CORE_PASS 187" in core and len(re.findall("^PASS ", core, re.M)) == 187, "Performance core")
    require(b"PASS 3180 all 41 existing library/composition commands" in n["Evidence/Gates/neon-ui3180/run.log"], "menu")
    require(json.loads(n["Evidence/Windows/environment.json"])["dpi"] == {"x": 96, "y": 96}, "96 DPI")
    dp = json.loads(d["dpi-report.json"])
    wins = json.loads(d["measured-windows.json"])
    require(dp["runtime_files"] == hashes and dp["passed"] and dp["results"] == [["178", "0"]]
            and dp["measured_120"] and dp["source_tree_sha256"] == TREE, "120 DPI")
    require(all(x["native_dpi"] == x["graphics_x"] == x["graphics_y"] == 120 for x in wins), "window DPI")
    require(dp["screenshots_sha256"] == {k: sha(v) for k, v in d.items() if k.endswith(".png")}, "DPI images")
    model = json.loads(n["Evidence/Integrations/dettato-runtime3175/identity.json"])
    require(model["passed"] and r["capture_status"] == "UNAVAILABLE", "recognition evidence")
    return {
        "schema": "pianino-m0-reference-v1", "version": r["version"], "archives": PINS,
        "legacy_commit": r["native_commit"], "source_tree": TREE, "base_archive": source["source_archive_sha256"],
        "source_count": len(source["source_files_sha256"]), "sdk": builds["sdk_version"],
        "runtime_sha256": hashes, "full_sha256": sha(full), "update_sha256": sha(update),
        "receipt_sha256": sha(receipt), "signed": False, "published": False,
        "licenses_sha256": {k: sha(v) for k, v in f.items() if k.startswith("Licenses/")},
        "songs": corpus(f), "native_gates": gates, "performance_core": 187,
        "native_screenshots": {k: sha(v) for k, v in n.items() if k.startswith("Evidence/Gates/") and k.endswith(".png")},
        "fixtures": {k: sha(v) for k, v in n.items() if k.endswith((".wav", ".mid"))},
        "synthetic_benchmark": {k: model[k] for k in ("backend", "install_seconds", "inference_seconds",
                                                       "note_count", "ui_responsiveness", "fixture_sha256")},
        "dpi120_windows": sorted({w["window"] for w in wins}), "dpi120_checks": 178,
        "dpi120_screenshots": dp["screenshots_sha256"], "capture": r["capture_status"],
        "compile_only": [x["version"] for x in p["compiled_baselines"] if x["compiled"]],
        "actual_upgrade_scenarios": len(p["scenarios"]),
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--archives", type=Path, help="directory containing the four original ZIP archives")
    ap.add_argument("--spec", type=Path, help="check the reference values and section 18.2 in the Russian specification")
    ap.add_argument("--sources", type=Path, help="verify a restored, clean CandidateA source directory")
    args = ap.parse_args()
    m = json.loads(MANIFEST.read_bytes())
    require(sha(canonical(m)) == "58aa6fc3d3be8b4234c61b43b553e0bc73303d4fb8fbaec2d643e79e5d568577", "reference identity")
    require(m["archives"] == PINS and m["runtime_sha256"][APP] == EXE and m["runtime_sha256"][HELPER] == UPDATER, "entry points")
    require((m["full_sha256"], m["update_sha256"], m["receipt_sha256"]) == (FULL, UPDATE, RECEIPT), "packages")
    commands = json.loads(COMMANDS.read_bytes())
    require(sha(canonical(commands)) == "e8cea051c8cf67cb146745ddf2f1f69309661c7706f92d544c94727b5b48c537", "command map")
    require([i["id"] for i in commands["items"]] == list(range(1, 42)), "41 distinct commands")
    lines = (BASE.parent / "reference/sources.sha256").read_text(encoding="utf-8-sig").splitlines()
    files = {path: digest for digest, path in (line.split("  ", 1) for line in lines)}
    require(len(files) == len(lines) == m["source_count"] == 1017 and sha(canonical(files)) == m["source_tree"] == TREE, "source index")
    require(files[commands["source"]] == commands["sha256"], "source menu identity")
    songs = m["songs"]
    require(len(songs) == len({x["file"].casefold() for x in songs}) == 128, "playlist count")
    require(Counter(x["format"] for x in songs) == {"2.2c": 8, "3.0": 22, "3.2": 98}, "playlist versions")
    groups = m["native_gates"]
    counts = {k: (g["checks"], g["screenshots"]) for k, g in groups.items()}
    checks = sum(x[0] for x in counts.values()) + m["performance_core"]
    images = sum(x[1] for x in counts.values())
    require((len(groups), checks, images) == (65, 34745, 408), "native totals")
    require(len(m["native_screenshots"]) == images and len(m["dpi120_screenshots"]) == 28 and
            len(m["dpi120_windows"]) == 5 and m["dpi120_checks"] == 178, "DPI totals")
    print("M0 INDEX PASS | 1017 source hashes | 41 command IDs | 128 documents | 65 groups | 34745 checks | 408 + 28 screenshots")
    if args.spec:
        spec = args.spec.read_text(encoding="utf-8-sig")
        pins = spec.split("## 02.", 1)[-1].split("## 03.", 1)[0]
        require(all(x in pins for x in [TREE, EXE, UPDATER, FULL, UPDATE, RECEIPT]), "spec section 02")
        table = spec.split("### 18.2.", 1)[-1].split("</details>", 1)[0]
        rows = re.findall(r"^\| `([^`]+)` \| (\d+) \| (\d+) \|", table, re.M)
        require(len(rows) == 65 and counts == {k: (int(n), int(p)) for k, n, p in rows}, "spec section 18.2")
        print("SPEC PASS | sections 02 and 18.2")
    if args.archives:
        require(collect(args.archives) == m, "reconstructed evidence differs")
        print("ARCHIVES PASS | native2.zip dpi.zip packages.zip preflight.zip")
    if args.sources:
        actual = {}
        for path in args.sources.rglob("*"):
            require(not path.is_symlink(), "source link: " + str(path))
            if path.is_file():
                actual[path.relative_to(args.sources).as_posix()] = sha(path.read_bytes())
        require(actual == files, "source tree differs or contains extra files")
        print("SOURCE BYTES PASS | clean restored tree")
    print("Legacy evidence only. No Rust parity, live input or release claim.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, BadZipFile) as error:
        sys.exit("M0 verification failed: " + str(error))
