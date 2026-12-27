"""Bind scoped catalog observations to this run's exact local inputs.

The material and download readers still validate their own complete protocols.
This companion checks their source/input headers and independently reads the
retained prefetch observations, fixture pages and submitted client rasters.
It never downloads a source, opens an endpoint or executes a Windows binary.
"""
from __future__ import annotations

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ROOT / "rust/baseline/tools"
sys.path.insert(0, str(TOOLS))

from browser_receipt import png_pixels  # noqa: E402
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE  # noqa: E402

SCHEMA = "pianino.c15-catalog.inputs.v1"
REPORT_SCHEMA = "pianino.c15-catalog.inputs-readback.v1"
MIDI_SOURCE = "rust/fixtures/neon-etude.mid"
BINDING_FILE = "catalog-inputs.json"
MIDI_FILE = "catalog-input.mid"
SOURCE_FILES = (
    ".github/scripts/c15_catalog_inputs.py",
    ".github/scripts/test_c15_catalog_inputs.py",
    "rust/baseline/tools/r2_personal_assist_inputs.py",
    "rust/baseline/tools/check_window.ps1",
    "rust/baseline/tools/catalog_material_window.ps1",
    "rust/baseline/tools/catalog_source_export.py",
    "rust/baseline/tools/test_catalog_source_export.py",
    "rust/baseline/tools/midi_output_receipt.py",
    "rust/baseline/tools/accessibility_window.py",
    "rust/baseline/tools/accessibility_client.ps1",
    "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/accessibility_receipt.py",
    "rust/baseline/tools/document_export_receipt.py",
    "rust/baseline/tools/score_fragment_receipt.py",
    "rust/baseline/tools/search_rehearsal_receipt.py",
    "rust/baseline/tools/catalog_download_window.ps1",
    "rust/baseline/tools/document_loading_window.ps1",
    "rust/baseline/tools/catalog_material_receipt.py",
    "rust/baseline/tools/catalog_download_receipt.py",
    "rust/baseline/tools/document_loading_receipt.py",
    "rust/baseline/tools/catalog_receipt.py",
    "rust/baseline/tools/notifications_receipt.py",
    "rust/baseline/tools/catalog_prefetch_window.py",
    "rust/baseline/tools/desktop_settings_window.py",
    "rust/baseline/tools/desktop_settings_receipt.py",
    "rust/baseline/tools/browser_window.py",
    "rust/baseline/tools/browser_receipt.py",
    "rust/crates/neon/src/bank_input.rs",
    "rust/crates/neon/src/runtime.rs",
    "rust/crates/neon/src/win.rs",
    "rust/crates/neon/src/win/catalog.rs",
    "rust/crates/neon/src/win/catalog/worker.rs",
    "rust/crates/neon/src/win/catalog/material.rs",
    "rust/crates/neon/src/catalog/browse.rs",
    "rust/crates/neon/src/catalog/history.rs",
    "rust/crates/neon/src/canvas/catalog.rs",
    "rust/crates/neon/src/win/accessibility/catalog.rs",
    "rust/crates/neon/src/catalog_fetch/fixtures/virtual-piano.json",
    "rust/crates/neon/src/canvas/workspace.rs",
    "rust/crates/neon/src/win/workspace.rs",
    MIDI_SOURCE,
)
KEYS = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16, 18, 20, 39, 88, 89, 90, 91, 92, 93, 94, 95, 96)
PREFETCH_STAGES = (
    ("first", {92: 1, 39: 318701, 2: 2, 3: 0, 93: 1, 5: 1, 4: 0}),
    ("selected", {39: 318702, 92: 1, 3: 0}),
    ("passive-admitted", {88: 0, 89: 2, 94: 1, 95: 1, 39: 318702, 92: 1, 3: 0, 5: 1}),
    ("no-chain", {94: 1, 89: 2, 95: 1, 92: 1, 39: 318702, 93: 1}),
    ("cached-page2", {92: 2, 39: 318703, 3: 0, 91: 1, 93: 1, 5: 1}),
    ("passive-third-running", {88: 1, 94: 2, 92: 2, 3: 0}),
    ("promoted-page3", {92: 3, 39: 318704, 3: 0, 93: 1, 94: 2, 95: 1, 96: 1, 5: 1}),
    ("cached-return", {92: 2, 39: 318703, 91: 1, 93: 1, 5: 1}),
    ("new-query", {92: 1, 39: 318701, 93: 2, 3: 0, 5: 2, 89: 4}),
    ("passive-new-running", {88: 1, 94: 3, 92: 1, 3: 0}),
    ("cancelled-joined", {88: 0, 90: 0, 89: 4, 94: 3, 95: 1, 93: 2, 96: 1, 5: 2, 92: 1, 39: 318701, 3: 0}),
    ("restored-os", {1: 1, 6: 0, 7: 1, 8: 4, 9: 3, 10: 2, 11: 7, 92: 2,
        16: 0, 2: 0, 39: 0, 3: 0, 93: 2, 94: 3, 89: 4, 5: 2, 88: 0, 90: 0, 91: 0}),
    ("restored-os-idle", {1: 1, 16: 0, 2: 0, 93: 2, 94: 3, 89: 4, 5: 2, 88: 0, 90: 0}),
    ("restored-os-searched", {6: 0, 10: 2, 16: 1, 2: 1, 39: 318703, 3: 0, 93: 3, 5: 2}),
    ("vp-searched", {6: 6, 10: 1, 11: 7, 16: 1, 2: 2, 3: 0, 93: 4, 94: 3, 89: 5, 5: 3}),
    ("restored-vp", {1: 1, 6: 6, 7: 1, 8: 1, 9: 1, 10: 1, 11: 7, 16: 0, 2: 0,
        3: 0, 93: 4, 94: 3, 89: 5, 5: 3, 88: 0, 90: 0, 91: 0}),
    ("restored-vp-idle", {1: 1, 16: 0, 2: 0, 93: 4, 94: 3, 89: 5, 5: 3, 88: 0, 90: 0}),
    ("history-vp-searched", {6: 6, 10: 1, 11: 7, 16: 1, 2: 2, 3: 0, 93: 5, 94: 3, 89: 5, 5: 3}),
)
PREFETCH_FRAMES = ("catalog-page1.png", "catalog-page2.png", "catalog-page3.png", "catalog-history-restore.png")
MAX_BYTES = 256 * 1024 * 1024


def need(condition, message):
    if not condition:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n").encode()


def parse(raw):
    def unique(pairs):
        out = {}
        for key, value in pairs:
            need(key not in out, "duplicate catalog JSON key")
            out[key] = value
        return out

    return json.loads(raw.removeprefix(b"\xef\xbb\xbf"), object_pairs_hook=unique,
                      parse_constant=lambda _: (_ for _ in ()).throw(ValueError("nonfinite catalog JSON")))


def read(path, limit=MAX_BYTES):
    path = Path(path).absolute()
    need(not any(parent.is_symlink() for parent in (path, *path.parents)),
         "linked catalog input or evidence")
    need(path.is_file() and 0 < path.stat().st_size <= limit, "missing or oversized catalog input: " + path.name)
    return path.read_bytes()


def write_new(path, raw):
    with Path(path).open("xb") as stream:
        stream.write(raw)


def source_binding(commit):
    need(type(commit) is str and re.fullmatch(r"[0-9a-f]{40}", commit), "exact catalog source commit required")
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT).decode().strip()
    need(head == commit, "catalog checkout is not the requested commit")
    tree = subprocess.check_output(["git", "rev-parse", commit + "^{tree}"], cwd=ROOT).decode().strip()
    need(re.fullmatch(r"[0-9a-f]{40}", tree), "catalog source tree required")
    files = []
    for name in SOURCE_FILES:
        raw = read(ROOT / name)
        pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
        need(raw == pinned, "catalog source differs from commit: " + name)
        files.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return dict(tree=tree, source_files=files)


def fixture_environment(bank, requested):
    """A named, exact synthetic fixture opt-in; no inherited PIANINO flags."""
    if requested is None:
        return {}
    need(requested == CI_BANK_FIXTURE, "unknown catalog bank fixture opt-in")
    raw = read(bank, 3984)
    need(len(raw) == 3984 and digest(raw) == BANK_SHA256, "catalog bank fixture bytes differ")
    return {"PIANINO_CI_BANK_FIXTURE": CI_BANK_FIXTURE}


def expected(proof, commit):
    proof = Path(proof)
    source = source_binding(commit)
    common_raw = read(proof / "inputs.json", 128 * 1024)
    common = parse(common_raw)
    need(type(common) is dict and common.get("schema") == "pianino.r2-personal-assist.inputs.v1"
         and common.get("commit") == commit and common.get("tree") == source["tree"],
         "common native inputs belong to another commit/tree")
    need(type(common.get("midi_sha256")) is str
         and re.fullmatch(r"[0-9a-f]{64}", common["midi_sha256"]), "common native exercise identity is missing")
    need(common.get("synthetic_bank") is True and common.get("ci_bank_fixture") == CI_BANK_FIXTURE
         and all(common.get(key) is False for key in (
             "network_inputs", "model_weights", "full_corpus", "user_playlist", "physical_input",
             "physical_sound", "physical_game", "production_acceptance", "portable_built")),
         "common native input scope differs")
    exe = read(proof / "bin/pianino-neon.exe")
    bank = read(proof / "bin/piano.bin", 3984)
    need(exe.startswith(b"MZ") and len(exe) >= 64, "retained catalog executable is not a bounded PE")
    for name, raw in (("exe", exe), ("bank", bank)):
        need(type(common.get(name + "_bytes")) is int and common[name + "_bytes"] == len(raw)
             and common.get(name + "_sha256") == digest(raw), "retained catalog " + name + " differs from common input")
    fixture_environment(proof / "bin/piano.bin", CI_BANK_FIXTURE)
    midi = read(ROOT / MIDI_SOURCE, 4 * 1024 * 1024)
    record = dict(schema=SCHEMA, commit=commit, **source,
        common_inputs_sha256=digest(common_raw), exe_sha256=digest(exe), exe_bytes=len(exe),
        bank_sha256=digest(bank), bank_bytes=len(bank), ci_bank_fixture=CI_BANK_FIXTURE,
        midi_sha256=digest(midi), midi_bytes=len(midi), midi_source=MIDI_SOURCE,
        retained_midi=MIDI_FILE, common_exercise_sha256=common.get("midi_sha256"),
        synthetic_bank=True, local_repository_midi=True, native_execution_verified=False,
        live_network_verified=False, physical_input=False, physical_sound=False,
        physical_game=False, full_T16_accepted=False, production_acceptance=False)
    return record, {"exe": exe, "bank": bank, "midi": midi}


def prepare(proof, commit, exe, bank, midi):
    proof = Path(proof)
    need(proof.is_dir() and not proof.is_symlink(), "existing native proof root required")
    need(not (proof / BINDING_FILE).exists() and not (proof / MIDI_FILE).exists(),
         "preserve existing catalog input binding")
    record, raw = expected(proof, commit)
    for name, path in (("exe", exe), ("bank", bank), ("midi", midi)):
        need(read(path) == raw[name], "native catalog " + name + " differs from its retained/source bytes")
    write_new(proof / MIDI_FILE, raw["midi"])
    write_new(proof / BINDING_FILE, json_bytes(record))
    return record


def verify_headers(proof, record):
    rows = []
    for directory, schema in (("catalog-material", "pianino.catalog-material.window.v1"),
                              ("catalog-download", "pianino.catalog-download.window.v1")):
        name = directory + "/window-check.json"
        raw = read(proof / name, 4 * 1024 * 1024)
        receipt = parse(raw)
        need(type(receipt) is dict and receipt.get("schema") == schema, "wrong scoped catalog receipt")
        need(receipt.get("passed") is True and receipt.get("closed_cleanly") is True
             and receipt.get("physical_input") is False and receipt.get("physical_sound") is False,
             "catalog receipt is not a clean scoped native completion")
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            need(receipt.get(key) == record[key], "catalog receipt " + key + " differs from bound inputs")
        need(not any(receipt.get(key) is True for key in ("production_acceptance", "full_tz_accepted",
                                                        "full_T16_accepted", "live_network_verified")),
             "catalog receipt exceeds scoped input binding")
        rows.append(dict(file=name, sha256=digest(raw)))
    return rows


def prefetch_fixture_pages():
    files = {}
    for index, ids, next_page in ((1, (318701, 318702), 2), (2, (318703,), 3), (3, (318704,), None)):
        body = '<div class="sequences-list">' + "".join(
            f'<div class="sequence-card"><a href="/{identity}">Fixture composition {identity}</a></div>'
            for identity in ids) + "</div>"
        if next_page is not None:
            body += f'<a rel="next" href="/sequences?page={next_page}">Next</a>'
        files[f"online-sequencer-page-{index}.html"] = body.encode()
    return files


def history_entries(raw):
    need(42 <= len(raw) <= 192 * 1024 and raw[:8] == b"PNCAT001"
         and sha256(raw[:-32]).digest() == raw[-32:], "restored history envelope differs")
    body, offset = raw[:-32], 8
    def take(size):
        nonlocal offset
        need(size >= 0 and offset + size <= len(body), "restored history is truncated")
        result = body[offset:offset+size]
        offset += size
        return result
    def byte():
        return take(1)[0]
    def word():
        return int.from_bytes(take(2), "little")
    def text():
        try:
            return take(word()).decode("utf-8")
        except UnicodeDecodeError as error:
            raise ValueError("restored history text is invalid") from error
    def query():
        source, sort, period, author, page, search = byte(), byte(), byte(), byte(), word(), text()
        need(source in range(8) and 1 <= sort <= 5 and 1 <= period <= 4
             and 1 <= author <= 3 and 1 <= page <= 10000 and search == search.strip()
             and len(search.encode("utf-16-le")) <= 400
             and not any(ord(ch) < 32 or 127 <= ord(ch) <= 159 for ch in search),
             "restored history query is invalid")
        need(source == 0 or (sort, period, author, page) == (1, 1, 1, 1),
             "restored history has unsupported provider filters")
        return source, sort, period, author, page, search
    count = byte()
    need(count <= 10, "restored history has too many queries")
    entries = [query() for _ in range(count)]
    need(len({row[:4] + row[5:] for row in entries}) == len(entries), "restored history contains duplicate queries")
    count = byte()
    need(count <= 8, "restored history has too many source views")
    sources = set()
    for _ in range(count):
        saved = query()
        need(saved[0] not in sources, "restored history contains duplicate source views")
        sources.add(saved[0])
        for _ in range(2):
            present = byte()
            need(present in (0, 1), "restored history position flag differs")
            if present:
                need(len(text().encode("utf-8")) <= 4096, "restored history position is oversized")
    need(offset == len(body), "restored history contains trailing bytes")
    return entries, sources


def restore_histories(root):
    os_new = (0, 1, 4, 3, 1, "fixturex")
    os_old = (0, 1, 4, 3, 2, "fixture")
    vp = (6, 1, 1, 1, 1, "fixture")
    for source, expected_entries, expected_sources in (
            ("os", [os_new, os_old], {0}), ("vp", [vp, os_old, os_new], {0, 6})):
        before = read(root / f"history-{source}-before.bin", 192 * 1024)
        need(read(root / f"history-{source}-after.bin", 192 * 1024) == before,
             "restore-only changed the saved " + source + " history")
        entries, sources = history_entries(before)
        need(entries == expected_entries and sources == expected_sources,
             "restore-only history queries or independent source views differ")


def verify_prefetch(proof, record):
    root = proof / "prefetch"
    raw = read(root / "check.json", 1024 * 1024)
    receipt = parse(raw)
    fields = {"schema", "commit", "exe_sha256", "bank_sha256", "midi_sha256", "ci_bank_fixture",
              "captures", "observations", "clean_exits", "physical_audio", "live_network", "passed",
              "document_preserved", "studio_sha256"}
    need(type(receipt) is dict and set(receipt) == fields
         and receipt["schema"] == "pianino.catalog.prefetch.native.v2", "prefetch receipt schema differs")
    for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256", "ci_bank_fixture"):
        need(receipt[key] == record[key], "prefetch " + key + " differs from bound inputs")
    need(receipt["passed"] is True and receipt["document_preserved"] is True
         and type(receipt["clean_exits"]) is int and receipt["clean_exits"] == 1
         and receipt["physical_audio"] is False and receipt["live_network"] is False,
         "prefetch completion or execution scope differs")
    need(receipt["studio_sha256"] == record["midi_sha256"], "prefetch Studio identity differs from retained MIDI")
    rows = receipt["observations"]
    need(type(rows) is list and len(rows) == len(PREFETCH_STAGES), "prefetch observation count differs")
    for row, (step, expected_values) in zip(rows, PREFETCH_STAGES):
        need(type(row) is dict and set(row) == {"step", "values"} and row["step"] == step,
             "prefetch observation order differs")
        values = row["values"]
        need(type(values) is dict and set(values) == {str(key) for key in KEYS}
             and all(type(value) is int and -1 <= value <= (1 << 63) - 1 for value in values.values()),
             "prefetch metric schema differs")
        need(all(values[str(key)] == value for key, value in expected_values.items()),
             "prefetch required native metrics differ at " + step)
        need(values["1"] == 1 and values["4"] == values["18"] == values["20"] == 0,
             "prefetch navigation contains an error or a material handoff")
    for name, body in prefetch_fixture_pages().items():
        need(read(root / name, 16 * 1024) == body, "prefetch fixture page differs")
    need(read(root / "virtual-piano.json", 16 * 1024)
         == read(ROOT / "rust/crates/neon/src/catalog_fetch/fixtures/virtual-piano.json", 16 * 1024),
         "restored Virtual Piano search used a different fixture")
    restore_histories(root)
    captures = receipt["captures"]
    need(type(captures) is list and len(captures) == len(PREFETCH_FRAMES), "prefetch capture count differs")
    for capture, name in zip(captures, PREFETCH_FRAMES):
        need(type(capture) is dict and set(capture) == {"file", "width", "height", "dpi", "sha256", "colors", "capture"}
             and capture["file"] == name and type(capture["width"]) is int and capture["width"] == 880
             and type(capture["height"]) is int and capture["height"] == 520
             and type(capture["dpi"]) is int and capture["dpi"] == 96
             and capture["capture"] == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
             "prefetch capture identity differs")
        png = read(root / name, 8 * 1024 * 1024)
        need(capture["sha256"] == digest(png), "prefetch capture digest differs")
        _, _, rgb = png_pixels(png, (880, 520))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        need(type(capture["colors"]) is int and capture["colors"] == len(colors) and len(colors) >= 8
             and sum(count for color, count in colors.items() if max(color) > 150) >= 100,
             "prefetch client raster is blank or its measured colors differ")
    return dict(file="prefetch/check.json", sha256=digest(raw), observations=len(rows),
                client_rasters=len(captures), fixture_pages=3, scoped_protocol_verified=True,
                both_history_forms_restored_without_search=True,
                physical_audio_verified=False, live_network_verified=False,
                private_preview_verified=False, production_acceptance=False)


def verify(proof, commit):
    proof = Path(proof)
    expected_record, raw = expected(proof, commit)
    record_raw = read(proof / BINDING_FILE, 256 * 1024)
    record = parse(record_raw)
    need(json_bytes(record) == json_bytes(expected_record), "catalog input binding differs from current source/run")
    need(read(proof / MIDI_FILE, 4 * 1024 * 1024) == raw["midi"], "retained catalog MIDI differs")
    receipts = verify_headers(proof, record)
    prefetch = verify_prefetch(proof, record)
    return dict(schema=REPORT_SCHEMA, commit=commit, tree=record["tree"], passed=True,
                binding_sha256=digest(record_raw), common_inputs_sha256=record["common_inputs_sha256"],
                exe_sha256=record["exe_sha256"], bank_sha256=record["bank_sha256"],
                midi_sha256=record["midi_sha256"], catalog_headers=receipts, prefetch=prefetch,
                material_protocol_verified_by_this_reader=False,
                download_protocol_verified_by_this_reader=False,
                live_network_verified=False, physical_input=False, physical_sound=False,
                full_T16_accepted=False, production_acceptance=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "verify"))
    parser.add_argument("--proof", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--exe", type=Path)
    parser.add_argument("--bank", type=Path)
    parser.add_argument("--midi", type=Path)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    if args.action == "prepare":
        if any(value is None for value in (args.exe, args.bank, args.midi)):
            parser.error("prepare requires --exe, --bank and --midi")
        result = prepare(args.proof, args.commit, args.exe, args.bank, args.midi)
    else:
        if any(value is not None for value in (args.exe, args.bank, args.midi)):
            parser.error("verify reads only retained, bound inputs")
        result = verify(args.proof, args.commit)
    if args.report:
        write_new(args.report, json_bytes(result))
    print(json_bytes(result).decode(), end="")


if __name__ == "__main__":
    main()
