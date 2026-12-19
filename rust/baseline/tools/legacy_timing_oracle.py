"""Compare production Rust timing with three unmodified historical CLR methods.

Only 216 owned scalar vectors run. No legacy application, profile, library,
audio device or keyboard output is opened. Raw exports and generated C# remain
next to the receipt for independent review.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess

GUI = "Release3183/Overlay/files/Tower Unite Instrument Autoplayer/GUI/GraphicalUserInterface.cs"
GUI_SHA = "cfb48e82b550755366c0eacdbde8b6a4de9b69adc680d112c31720ee8f07aebb"
IMPORTER = "src/Tower Unite Instrument Autoplayer/Core/VirtualPianoImporter.cs"
IMPORTER_SHA = "1919d924d988731d0aea743421dfe245659c0e0a122f415190d782aca2001575"
METHODS = ("private void NudgeTempo(double factor)",
           "private bool NudgeCustomPauseDelay(char character, double factor)",
           "private void NudgeCustomDelaysOnly(double factor)")
HEADER = ("id\tdirection\tmode\tnormal_before\tfast_before\tpause_before\tmanual_before\tstandard_present"
          "\tnormal_after\tfast_after\tshort_ms\tlong_ms\textended_ms\tspace_ms\tat_ms\tmanual_chars")
VALUES = (0, 1, 2, 5, 15, 25, 45, 55, 65, 95, 105, 999,
          3_272_727, 3_272_728, 3_599_985, 3_599_999, 3_600_000)
ROOT = Path(__file__).resolve().parents[3]
SCRIPT = "rust/baseline/tools/legacy_timing_oracle.py"
HARNESS = "rust/baseline/tools/legacy_timing_oracle.cs"
SOURCE_FILES = (
    GUI, IMPORTER, "rust/Cargo.toml", "rust/Cargo.lock", "rust/crates/midi/Cargo.toml",
    "rust/crates/midi/src/legacy.rs", "rust/crates/midi/src/legacy/text.rs",
    "rust/crates/midi/src/legacy/timing.rs", "rust/crates/midi/src/legacy/timing/codec.rs",
    "rust/crates/midi/src/notation.rs", "rust/crates/midi/examples/legacy_timing_oracle.rs",
    HARNESS, SCRIPT,
)
TRUE_CLAIMS = ("original_methods_extracted_verbatim", "source_unchanged",
               "normal_fast_decimal_verified", "custom_pause_binary64_verified",
               "manual_and_missing_entry_guards_verified", "nonstandard_pauses_preserved")
FALSE_CLAIMS = ("physical_audio", "physical_input", "full_legacy_application")
RECEIPT_FIELDS = {
    "schema", "commit", "status", "cases", "gui_sha256", "importer_sha256",
    "extracted_methods_sha256", "harness_sha256", "generated_source_sha256",
    "native_probe_sha256", "clr_probe_sha256", "native_probe_bytes", "clr_probe_bytes",
    "native_receipt_sha256", "clr_receipt_sha256", "source_manifest", "cases_data",
    *TRUE_CLAIMS, *FALSE_CLAIMS,
}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def extract_method(source, signature):
    require(source.count(signature) == 1, "Legacy method signature changed")
    begin = source.index(signature)
    brace = source.index("{", begin)
    depth = 1
    end = brace + 1
    while depth and end < len(source):
        if source[end] == "{":
            depth += 1
        elif source[end] == "}":
            depth -= 1
        end += 1
    require(depth == 0, "Unclosed historical method")
    # The hash-pinned three methods have no braces in string literals/comments.
    return source[begin:end]


def inputs():
    result = []
    for direction in ("slower", "faster"):
        for mode in ("all", "plain", "pauses"):
            for value in VALUES:
                for manual in (False, True):
                    for present in (True, False):
                        if not present and value != 55:
                            continue
                        result.append([str(len(result)), direction, mode, str(max(1, value)),
                                       str(max(1, 3_600_000 - value)), str(value),
                                       str(int(manual)), str(int(present))])
    return result


def read_rows(data):
    require(len(data) <= 128 * 1024, "Oracle output exceeds bounded receipt size")
    lines = data.decode("utf-8").splitlines()
    require(len(lines) == 217 and lines[0] == HEADER, "Oracle header/case count changed")
    expected = inputs()
    rows = []
    for line, wanted in zip(lines[1:], expected):
        cells = line.split("\t")
        require(len(cells) == 16 and cells[:8] == wanted, "Oracle vector identity/order differs")
        for cell in cells[8:10]:
            require(re.fullmatch(r"[0-9]+", cell) and 1 <= int(cell) <= 3_600_000,
                    "Normal/Fast is outside its declared range")
        for cell in cells[10:15]:
            require(cell == "-" or (re.fullmatch(r"[0-9]+", cell) and 0 <= int(cell) <= 3_600_000),
                    "Pause result is invalid")
        require(re.fullmatch(r"(?:[0-9a-f]{4}(?:,[0-9a-f]{4})*)?", cells[15]) is not None,
                "Manual-character list is invalid")
        rows.append(dict(zip(HEADER.split("\t"), cells)))
    return rows


def verify(native, legacy):
    rows = read_rows(native)
    require(rows == read_rows(legacy), "Rust timing differs from executed original CLR methods")
    return rows


def bounded_file(path, limit):
    path = Path(path)
    require(path.is_file() and not path.is_symlink(), "Missing ordinary artifact file: " + path.name)
    require(path.stat().st_size <= limit, "Artifact exceeds bound: " + path.name)
    data = path.read_bytes()
    require(len(data) <= limit, "Artifact grew beyond bound: " + path.name)
    return data


def source_bytes(repository, commit, clean=False):
    require(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "Exact source commit required")
    sources = {}
    for name in SOURCE_FILES:
        data = subprocess.check_output(["git", "show", commit + ":" + name],
                                       cwd=repository, timeout=30)
        require(len(data) <= 2 << 20, "Bound source file is too large: " + name)
        if clean:
            require(bounded_file(repository / name, 2 << 20) == data,
                    "Source modified after checkout: " + name)
        sources[name] = data
    require(sha256(sources[GUI]).hexdigest() == GUI_SHA, "Historical GUI source pin differs")
    require(sha256(sources[IMPORTER]).hexdigest() == IMPORTER_SHA, "Historical pause constants pin differs")
    return sources


def generated_source(sources):
    gui = sources[GUI].decode("utf-8-sig")
    importer = sources[IMPORTER].decode("utf-8-sig")
    methods = [extract_method(gui, signature) for signature in METHODS]
    constants = []
    for name in ("ShortPauseChar", "LongPauseChar", "ExtendedPauseChar"):
        found = re.findall(r"public const char " + name + r" = '[^']';", importer)
        require(len(found) == 1, "Historical pause constant missing or ambiguous")
        constants.append(found[0])
    harness = sources[HARNESS].decode("utf-8")
    require(harness.count("/* LEGACY_METHODS */") == 1 and harness.count("/* LEGACY_CONSTANTS */") == 1,
            "Oracle insertion markers differ")
    text = harness.replace("/* LEGACY_METHODS */", "\n\n".join(methods)).replace(
        "/* LEGACY_CONSTANTS */", "\n".join(constants))
    return text.encode("utf-8"), {signature: sha256(method.encode()).hexdigest()
                                 for signature, method in zip(METHODS, methods)}


def source_manifest(sources):
    return [dict(path=name, file="legacy-timing-source/" + name,
                 bytes=len(sources[name]), sha256=sha256(sources[name]).hexdigest())
            for name in SOURCE_FILES]


def pe64(data):
    require(len(data) >= 1024 and data[:2] == b"MZ", "Oracle probe is not a retained PE")
    offset = int.from_bytes(data[60:64], "little")
    require(64 <= offset <= len(data) - 26 and data[offset:offset + 4] == b"PE\0\0",
            "Oracle probe PE header is invalid")
    require(int.from_bytes(data[offset + 4:offset + 6], "little") == 0x8664 and
            int.from_bytes(data[offset + 24:offset + 26], "little") == 0x20b,
            "Oracle probe is not the native x64 test binary")


def strict_json(data):
    def object_pairs(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "Duplicate oracle JSON field")
            result[key] = value
        return result
    def bad_constant(_value):
        raise ValueError("Non-finite oracle JSON number")
    return json.loads(data.decode("utf-8"), object_pairs_hook=object_pairs, parse_constant=bad_constant)


def verify_artifact(output_path, commit, *, repository=None):
    """Read exact evidence without executing either probe or trusting its flags.

    This can run on Linux for downloaded Windows artifacts. Original sources
    are checked against the supplied Git commit, not the current worktree.
    """
    path = Path(output_path)
    folder = path.parent
    repo = ROOT if repository is None else Path(repository)
    value = strict_json(bounded_file(path, 512 << 10))
    require(type(value) is dict and set(value) == RECEIPT_FIELDS, "Oracle receipt fields differ")
    require(value["schema"] == "pianino.legacy-timing.clr-oracle.v1" and
            value["status"] == "passed" and value["commit"] == commit,
            "Oracle schema, commit or result differs")
    require(type(value["cases"]) is int and value["cases"] == 216, "Oracle case count differs")
    for key in TRUE_CLAIMS:
        require(value[key] is True, "Oracle claim differs: " + key)
    for key in FALSE_CLAIMS:
        require(value[key] is False, "Oracle overclaims its scope: " + key)
    sources = source_bytes(repo, commit)
    manifest = source_manifest(sources)
    require(value["source_manifest"] == manifest, "Oracle Git-bound source manifest differs")
    for row in manifest:
        require(bounded_file(folder / row["file"], 2 << 20) == sources[row["path"]],
                "Retained oracle source differs: " + row["path"])
    generated, methods = generated_source(sources)
    require(bounded_file(folder / "legacy-timing-generated.cs", 2 << 20) == generated,
            "Generated C# does not contain the exact original methods and harness")
    require(value["gui_sha256"] == GUI_SHA and value["importer_sha256"] == IMPORTER_SHA and
            value["extracted_methods_sha256"] == methods and
            value["harness_sha256"] == sha256(sources[HARNESS]).hexdigest() and
            value["generated_source_sha256"] == sha256(generated).hexdigest(),
            "Original method or generated source hash differs")
    for stem in ("native", "clr"):
        binary = bounded_file(folder / ("legacy-timing-" + stem + ".exe"), 32 << 20)
        pe64(binary)
        require(type(value[stem + "_probe_bytes"]) is int and
                value[stem + "_probe_bytes"] == len(binary) and
                value[stem + "_probe_sha256"] == sha256(binary).hexdigest(),
                "Retained " + stem + " probe identity differs")
    native = bounded_file(folder / "legacy-timing-native.tsv", 128 << 10)
    legacy = bounded_file(folder / "legacy-timing-clr.tsv", 128 << 10)
    rows = verify(native, legacy)
    require(value["native_receipt_sha256"] == sha256(native).hexdigest() and
            value["clr_receipt_sha256"] == sha256(legacy).hexdigest(), "Oracle raw export hashes differ")
    require(value["cases_data"] == rows, "Reported cases differ from both actual TSV exports")
    return dict(passed=True, commit=commit, cases=216, source_files=len(manifest),
                original_methods_extracted_verbatim=True, retained_probes_verified=True,
                normal_fast_decimal_verified=True, custom_pause_binary64_verified=True,
                manual_and_missing_entry_guards_verified=True, nonstandard_pauses_preserved=True,
                physical_audio=False, physical_input=False, full_legacy_application=False)


def collect(args):
    require(os.name == "nt", "Execute the original methods on native Windows CLR")
    require(re.fullmatch(r"[0-9a-f]{40}", args.commit) is not None, "Exact source commit required")
    repo = args.repository.resolve()
    native = args.native.resolve()
    output = args.output.resolve()
    require(native.is_file(), "Rust exporter is missing")
    require(not output.exists(), "Refuse to replace an existing oracle receipt")
    output.parent.mkdir(parents=True, exist_ok=True)
    sources = source_bytes(repo, args.commit, clean=True)
    source, methods = generated_source(sources)
    manifest = source_manifest(sources)
    generated = output.parent / "legacy-timing-generated.cs"
    clr = output.parent / "legacy-timing-clr.exe"
    retained_native = output.parent / "legacy-timing-native.exe"
    native_tsv = output.parent / "legacy-timing-native.tsv"
    legacy_tsv = output.parent / "legacy-timing-clr.tsv"
    source_folder = output.parent / "legacy-timing-source"
    for file in (generated, clr, retained_native, native_tsv, legacy_tsv, source_folder):
        require(not file.exists(), "Refuse to replace existing oracle evidence")
    native_binary = bounded_file(native, 32 << 20)
    pe64(native_binary)
    with retained_native.open("xb") as file:
        file.write(native_binary)
    with generated.open("xb") as file:
        file.write(source)
    for row in manifest:
        path = output.parent / row["file"]
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as file:
            file.write(sources[row["path"]])
    csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    require(csc.is_file(), "Windows Framework64 C# compiler is unavailable")
    subprocess.run([str(csc), "/nologo", "/optimize+", "/platform:x64", "/target:exe",
                    "/out:" + str(clr), str(generated)], check=True, timeout=60)
    clr_binary = bounded_file(clr, 32 << 20)
    pe64(clr_binary)
    subprocess.run([str(retained_native), str(native_tsv)], check=True, timeout=30)
    subprocess.run([str(clr), str(native_tsv), str(legacy_tsv)], check=True, timeout=30)
    native_bytes, legacy_bytes = native_tsv.read_bytes(), legacy_tsv.read_bytes()
    rows = verify(native_bytes, legacy_bytes)
    require(source_bytes(repo, args.commit, clean=True) == sources,
            "Original source changed during oracle execution")
    require(bounded_file(retained_native, 32 << 20) == native_binary and
            bounded_file(clr, 32 << 20) == clr_binary, "Executed oracle probe changed")
    receipt = dict(
        schema="pianino.legacy-timing.clr-oracle.v1", commit=args.commit, status="passed",
        cases=len(rows), original_methods_extracted_verbatim=True, source_unchanged=True,
        gui_sha256=GUI_SHA, importer_sha256=IMPORTER_SHA,
        extracted_methods_sha256=methods,
        harness_sha256=sha256(sources[HARNESS]).hexdigest(), generated_source_sha256=sha256(source).hexdigest(),
        native_probe_sha256=sha256(native_binary).hexdigest(), clr_probe_sha256=sha256(clr_binary).hexdigest(),
        native_probe_bytes=len(native_binary), clr_probe_bytes=len(clr_binary),
        native_receipt_sha256=sha256(native_bytes).hexdigest(), clr_receipt_sha256=sha256(legacy_bytes).hexdigest(),
        normal_fast_decimal_verified=True, custom_pause_binary64_verified=True,
        manual_and_missing_entry_guards_verified=True, nonstandard_pauses_preserved=True,
        physical_audio=False, physical_input=False, full_legacy_application=False,
        source_manifest=manifest, cases_data=rows)
    with output.open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n")
    verify_artifact(output, args.commit, repository=repo)
    print("LEGACY_TIMING_CLR_ORACLE_PASS 216 vectors; original decimal/double expressions and explicit manual guards")


def self_test():
    """Malformed-artifact controls only; never emits executed-CLR evidence."""
    import copy
    import tempfile
    with tempfile.TemporaryDirectory(prefix="pianino-timing-reader-fixture-") as temporary:
        base = Path(temporary)
        repo, folder = base / "fixture-repository", base / "fixture-artifact"
        repo.mkdir(); folder.mkdir()
        sources = {name: (ROOT / name).read_bytes() for name in SOURCE_FILES}
        for name, data in sources.items():
            path = repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        for command in (["git", "init", "-q"], ["git", "add", "--", "."],
                        ["git", "-c", "user.name=Reader Fixture", "-c", "user.email=fixture@example.invalid",
                         "commit", "-qm", "Synthetic artifact-reader fixture; no native execution"]):
            subprocess.run(command, cwd=repo, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
        commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, timeout=30).decode().strip()
        source, methods = generated_source(sources)
        manifest = source_manifest(sources)
        # A minimal structural PE marker and equal synthetic tables exercise
        # the readback guard, not Windows execution or numerical equivalence.
        binary = bytearray(1024)
        binary[:2] = b"MZ"; binary[60:64] = (64).to_bytes(4, "little")
        binary[64:68] = b"PE\0\0"; binary[68:70] = (0x8664).to_bytes(2, "little")
        binary[88:90] = (0x20b).to_bytes(2, "little")
        lines = [HEADER]
        for cells in inputs():
            normal, fast, pause = cells[3:6]
            optional = [pause] * 3 if cells[7] == "1" else ["-"] * 3
            lines.append("\t".join(cells + [normal, fast, *optional, pause, pause, ""]))
        table = ("\n".join(lines) + "\n").encode()
        for row in manifest:
            path = folder / row["file"]; path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(sources[row["path"]])
        (folder / "legacy-timing-generated.cs").write_bytes(source)
        for stem in ("native", "clr"):
            (folder / ("legacy-timing-" + stem + ".exe")).write_bytes(binary)
            (folder / ("legacy-timing-" + stem + ".tsv")).write_bytes(table)
        value = dict(schema="pianino.legacy-timing.clr-oracle.v1", commit=commit, status="passed", cases=216,
                     gui_sha256=GUI_SHA, importer_sha256=IMPORTER_SHA,
                     extracted_methods_sha256=methods, harness_sha256=sha256(sources[HARNESS]).hexdigest(),
                     generated_source_sha256=sha256(source).hexdigest(),
                     native_probe_sha256=sha256(binary).hexdigest(), clr_probe_sha256=sha256(binary).hexdigest(),
                     native_probe_bytes=len(binary), clr_probe_bytes=len(binary),
                     native_receipt_sha256=sha256(table).hexdigest(), clr_receipt_sha256=sha256(table).hexdigest(),
                     source_manifest=manifest, cases_data=read_rows(table),
                     **{key: True for key in TRUE_CLAIMS}, **{key: False for key in FALSE_CLAIMS})
        output = folder / "reader-fixture.json"
        def write(record):
            output.write_text(json.dumps(record), encoding="utf-8")
        write(value)
        require(verify_artifact(output, commit, repository=repo)["cases"] == 216, "Reader fixture failed")
        controls = [lambda v: v.update(schema="unknown"), lambda v: v.update(commit="0" * 40),
                    lambda v: v.update(cases=True), lambda v: v.update(physical_audio=True),
                    lambda v: v.update(native_probe_bytes=True), lambda v: v.update(native_probe_sha256="0" * 64),
                    lambda v: v.update(clr_receipt_sha256="0" * 64), lambda v: v.update(unexpected=True),
                    lambda v: v["cases_data"][0].update(normal_after="2"),
                    lambda v: v["source_manifest"].pop(),
                    lambda v: v["source_manifest"][0].update(sha256="0" * 64)]
        count = 0
        def rejected():
            nonlocal count
            try:
                verify_artifact(output, commit, repository=repo)
            except (ValueError, OSError, UnicodeError, subprocess.CalledProcessError):
                count += 1
            else:
                raise AssertionError("Malformed oracle artifact accepted")
        for change in controls:
            altered = copy.deepcopy(value); change(altered); write(altered); rejected()
        for name in ("legacy-timing-generated.cs", "legacy-timing-native.exe", "legacy-timing-clr.exe",
                     "legacy-timing-native.tsv", "legacy-timing-clr.tsv", manifest[-1]["file"]):
            write(value)
            path = folder / name; original = path.read_bytes(); path.write_bytes(original + b" ")
            rejected(); path.write_bytes(original)
        write(value)
        raw = output.read_bytes(); output.write_bytes(raw[:-1] + b',"cases":216}')
        rejected()
        # Updating a claimed generated-source hash still cannot change the
        # original extracted methods checked against the actual Git object.
        altered = copy.deepcopy(value)
        bad_source = source.replace(b"Math.Round", b"Math.Ceiling", 1)
        (folder / "legacy-timing-generated.cs").write_bytes(bad_source)
        altered["generated_source_sha256"] = sha256(bad_source).hexdigest()
        write(altered); rejected()
        return dict(passed=True, negative_controls=count, source_files=len(SOURCE_FILES),
                    scope="bounded-artifact-reader-only-no-native-claim")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--native", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--repository", type=Path, default=Path(__file__).resolve().parents[3])
    parser.add_argument("--commit", default=os.environ.get("GITHUB_SHA", ""))
    args = parser.parse_args()
    if args.self_test:
        print(json.dumps(self_test(), sort_keys=True))
    elif args.verify is not None:
        print(json.dumps(verify_artifact(args.verify, args.commit, repository=args.repository), sort_keys=True))
    else:
        require(args.native is not None and args.output is not None, "Native probe and output paths required")
        collect(args)


if __name__ == "__main__":
    main()
