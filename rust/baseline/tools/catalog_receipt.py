#!/usr/bin/env python3
"""Strict T16 native catalog evidence, isolated from live-network acceptance."""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import tempfile

from notifications_receipt import _fixture_png, _png_dimensions
from catalog_close_receipt import verify_pair


EXPECTED = (
    ("Catalog closed at startup", 0, 0),
    ("Catalog opens explicitly", 0, 1),
    ("Catalog source tab", 1, 0),
    ("Catalog eight sources", 2, 8),
    ("Catalog opening performs no search", 3, 0),
    ("Catalog empty history", 5, 0),
    ("Catalog MIDI format", 17, 1),
    ("Catalog six MIDI sources", 2, 6),
    ("Catalog two text sources", 2, 2),
    ("Catalog one PDF source", 2, 1),
    ("Catalog source Reset restores all formats", 17, 0),
    ("Catalog directory text filter", 2, 1),
    ("Catalog clearing directory filter", 2, 8),
    ("Catalog directory opens native search", 1, 1),
    ("Catalog Online Sequencer source", 6, 0),
    ("Catalog search initially has no page", 16, 0),
    ("Catalog query accepts characters", 11, 7),
    ("Catalog sort changes", 7, 2),
    ("Catalog period changes", 8, 1),
    ("Catalog author filter changes", 9, 1),
    ("Catalog Reset keeps query text", 11, 7),
    ("Catalog Reset restores sort", 7, 1),
    ("Catalog Reset restores period", 8, 4),
    ("Catalog Reset restores author filter", 9, 3),
    ("Catalog OS request finishes", 3, 0),
    ("Catalog OS fixture has two rows", 2, 2),
    ("Catalog OS success is not an error", 4, 0),
    ("Catalog OS creates one history entry", 5, 1),
    ("Catalog OS page is present", 16, 1),
    ("Catalog selects second OS result", 12, 1),
    ("Catalog switches to Virtual Piano", 6, 6),
    ("Catalog source has independent query", 11, 0),
    ("Catalog source switch does not search", 3, 0),
    ("Catalog source has independent result page", 16, 0),
    ("Catalog VP request finishes", 3, 0),
    ("Catalog VP fixture has two rows", 2, 2),
    ("Catalog VP success is not an error", 4, 0),
    ("Catalog two distinct source queries in history", 5, 2),
    ("Catalog restores OS source", 6, 0),
    ("Catalog restores OS query", 11, 7),
    ("Catalog restores OS period", 8, 4),
    ("Catalog restores OS author filter", 9, 3),
    ("Catalog restores selected OS row", 12, 1),
    ("Catalog restores OS results without request", 3, 0),
    ("Catalog Next request finishes", 3, 0),
    ("Catalog Next opens page two", 10, 2),
    ("Catalog pages share one history query", 5, 2),
    ("Catalog last page rejects another Next", 10, 2),
    ("Catalog Previous request finishes", 3, 0),
    ("Catalog Previous restores page one", 10, 1),
    ("Catalog Previous restores two rows without fetch fixture", 2, 2),
    ("Catalog Previous restores selected row without fetch fixture", 12, 1),
    ("Catalog Previous restores top row without fetch fixture", 13, 0),
    ("Catalog Previous succeeds without fetch fixture", 4, 0),
    ("Catalog Cancel leaves no pending request", 3, 0),
    ("Catalog Cancel retains the accepted page", 16, 1),
    ("Catalog Cancel retains accepted rows", 2, 2),
    ("Catalog history tab opens", 1, 2),
    ("Catalog history shows both sources", 2, 2),
    ("Catalog history opens its exact query", 1, 1),
    ("Catalog history restores Virtual Piano source", 6, 6),
    ("Catalog history request finishes", 3, 0),
    ("Catalog history query remains deduplicated", 5, 2),
    ("Catalog malformed response finishes", 3, 0),
    ("Catalog malformed response is visible error", 4, 1),
    ("Catalog malformed response has typed failure", 18, 1),
    ("Catalog malformed response is not an empty success", 16, 0),
    ("Catalog explicit retry finishes", 3, 0),
    ("Catalog explicit retry clears error", 4, 0),
    ("Catalog explicit retry restores rows", 2, 2),
    ("Catalog search history records three queries", 5, 3),
    ("Catalog empty queue read finishes", 14, 0),
    ("Catalog queue starts empty", 2, 0),
    ("Catalog explicit queue copy finishes", 14, 0),
    ("Catalog explicit queue copy succeeds", 4, 0),
    ("Catalog queue imports five legacy jobs", 2, 5),
    ("Catalog interrupted job recovers to Waiting", 15, 0),
    ("Catalog queue Cancel commits before publish", 14, 0),
    ("Catalog queue selected job is Canceled", 15, 4),
    ("Catalog queue Retry commits before publish", 14, 0),
    ("Catalog queue Retry returns to Waiting", 15, 0),
    ("Catalog queue Clear commits before publish", 14, 0),
    ("Catalog queue Clear preserves active and failed jobs", 2, 3),
    ("Catalog queue Clear preserves failed state", 15, 3),
    ("Catalog queue never starts the waiting download", 15, 0),
    ("Catalog duplicate queue copy finishes", 14, 0),
    ("Catalog duplicate queue copy is refused", 4, 1),
    ("Catalog duplicate queue copy preserves snapshot", 2, 3),
    ("Catalog Back closes the panel", 0, 0),
    ("Catalog restart restores three history entries", 5, 3),
    ("Catalog restart performs no search", 3, 0),
    ("Catalog restart restores OS query text", 11, 7),
    ("Catalog restart restores OS period", 8, 4),
    ("Catalog restart restores OS author filter", 9, 3),
    ("Catalog restart has no fabricated result page", 16, 0),
    ("Catalog restart restores independent VP query", 11, 7),
    ("Catalog restart source change does not search", 3, 0),
    ("Catalog restart queue read finishes", 14, 0),
    ("Catalog restart restores saved jobs", 2, 3),
    ("Catalog restart does not start a download", 15, 0),
    ("Catalog stale queue action finishes", 14, 0),
    ("Catalog stale queue action is refused", 4, 1),
    ("Catalog stale queue keeps published Waiting state", 15, 0),
    ("Catalog corrupt queue read finishes", 14, 0),
    ("Catalog corrupt queue is visible error", 4, 1),
    ("Catalog corrupt queue publishes no fabricated jobs", 2, 0),
    ("Catalog corrupt queue has no selected state", 15, -1),
)

FRAMES = {
    "catalog-sources.png": (880, 520),
    "catalog-search.png": (880, 520),
    "catalog-virtual-piano.png": (880, 520),
    "catalog-history-wide.png": (1040, 640),
    "catalog-search-refused.png": (880, 520),
    "catalog-queue.png": (880, 520),
    "catalog-close-duplicate-import.png": (880, 520),
    "catalog-queue-refused.png": (880, 520),
    "catalog-close-stale-write.png": (880, 520),
    "catalog-queue-corrupt.png": (880, 520),
}
CAPTURE = "WM_PRINTCLIENT/owned-client; submitted RGB verified"
FILE_NAMES = (
    "catalog-source-queue.json", "catalog-source-backup.json",
    "catalog-online-sequencer.html", "catalog-virtual-piano.json",
    "catalog-recovered-queue.json", "catalog-saved-queue.json",
    "catalog-stale-queue.json", "catalog-corrupt-queue.json",
    "catalog-target-backup.json", "catalog-cache-restored.html",
)
FIXTURE_HASHES = {
    "catalog-source-queue.json": "68c0882a07b1ad76fcd30afc7b0a38265d92718e958df9af3237abbca7abea04",
    "catalog-source-backup.json": "a98c9a725797e61eee21d0f81ef35d394d94139a85be92bf82335dbcd8118e4f",
    "catalog-online-sequencer.html": "049ef356ceec3fbf5b6a35b6ca888e7c616dbb3ed9ede96eab7ca09c9abb688e",
    "catalog-virtual-piano.json": "19a8b638d68e69f243ced8f5ce7e4a0a9f3436964c558a47f4a5cb31ad86d1a9",
    "catalog-cache-restored.html": "049ef356ceec3fbf5b6a35b6ca888e7c616dbb3ed9ede96eab7ca09c9abb688e",
}
FOREIGN_JOB = b'{ "ratio":1.20e+2 }'
FOREIGN_QUEUE = b'{ "nested" : [ 1, true, {"label":"\\u0041"} ] }'
CORRUPT = b'{"Version":1,"Jobs":'
MAX_BYTES = 2 * 1024 * 1024


def fixed_evidence():
    return {
        "schema": "pianino.catalog.native.v1", "fixture_search": True,
        "physical_input": False, "physical_sound": False,
        "physical_game": False, "physical_audio": False,
        "live_network_verified": False, "download_execution_verified": False,
        "source_and_backup_preserved": True, "queue_no_autostart": True,
        "queue_copy_recovered": True, "queue_cancel_retry_clear": True,
        "duplicate_import_refused": True, "stale_write_refused": True,
        "corrupt_primary_preserved": True, "search_history_restarted": True,
        "source_views_restored": True, "document_preserved": True,
        "fresh_cache_navigation": True, "cache_fixture_restored": True,
        "clean_exits": 3, "passed": True,
    }


def _strict_json(data):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("duplicate catalog JSON key")
            result[key] = value
        return result

    def constant(_):
        raise ValueError("non-finite catalog JSON number")

    return json.loads(data.decode("utf-8"), object_pairs_hook=unique,
                      parse_constant=constant)


def _equal(value, expected):
    """JSON booleans must never stand in for integer legacy states or ticks."""
    if type(value) is not type(expected):
        return False
    if isinstance(value, dict):
        return value.keys() == expected.keys() and all(
            _equal(value[key], expected[key]) for key in value)
    if isinstance(value, list):
        return len(value) == len(expected) and all(
            _equal(a, b) for a, b in zip(value, expected))
    return value == expected


def _read_files(catalog, frame_root):
    rows = catalog["files"]
    if not isinstance(rows, list) or len(rows) != len(FILE_NAMES):
        raise ValueError("catalog file manifest is incomplete")
    files = {}
    for row, name in zip(rows, FILE_NAMES):
        if (not isinstance(row, dict) or set(row) != {"file", "sha256"}
                or row["file"] != name):
            raise ValueError("catalog file manifest differs")
        data = (frame_root / name).read_bytes()
        if not 1 <= len(data) <= MAX_BYTES or sha256(data).hexdigest() != row["sha256"]:
            raise ValueError(f"catalog file bytes differ: {name}")
        files[name] = data
    for name, expected in FIXTURE_HASHES.items():
        if sha256(files[name]).hexdigest() != expected:
            raise ValueError(f"catalog fixture identity differs: {name}")
    source = _strict_json(files["catalog-source-queue.json"])
    recovered = _strict_json(files["catalog-recovered-queue.json"])
    expected = copy.deepcopy(source)
    expected["Jobs"][0]["State"] = 0
    expected["Jobs"][0]["Message"] = "Продолжение после перезапуска"
    if not _equal(recovered, expected):
        raise ValueError("catalog queue recovery changed unrelated legacy fields")
    saved = _strict_json(files["catalog-saved-queue.json"])
    expected["Jobs"] = [expected["Jobs"][i] for i in (0, 1, 4)]
    # The only nondeterministic persisted value is the actual explicit Retry
    # timestamp. Require a valid .NET tick after the fixture, then compare
    # every other state, attempt, destination, nullable field and extension.
    try:
        stamp = saved["Jobs"][0]["UpdatedUtcTicks"]
    except (KeyError, IndexError, TypeError) as error:
        raise ValueError("missing catalog queue Retry timestamp") from error
    if type(stamp) is not int or not 638700000000000001 < stamp <= 3155378975999999999:
        raise ValueError("invalid catalog queue Retry timestamp")
    expected["Jobs"][0]["Message"] = "Ожидает повторной загрузки"
    expected["Jobs"][0]["UpdatedUtcTicks"] = stamp
    if not _equal(saved, expected):
        raise ValueError("catalog queue actions changed attempts, destinations or foreign fields")
    for name in ("catalog-recovered-queue.json", "catalog-saved-queue.json"):
        if FOREIGN_JOB not in files[name] or FOREIGN_QUEUE not in files[name]:
            raise ValueError("catalog queue re-encoded a foreign JSON token")
    if files["catalog-stale-queue.json"] != files["catalog-saved-queue.json"] + b"\n ":
        raise ValueError("catalog stale source was changed by the refused action")
    if (files["catalog-corrupt-queue.json"] != CORRUPT
            or files["catalog-target-backup.json"] != files["catalog-source-backup.json"]):
        raise ValueError("catalog damaged primary or explicit backup was replaced")


def verify_native_receipt(proof, frame_root, *, allow_scoped=False):
    """The optional scoped schema is accepted for readback, never packaging."""
    frame_root = Path(frame_root)
    schemas = {"pianino.m1.window.v1"}
    if allow_scoped:
        schemas.add("pianino.catalog.window.v1")
    if (not isinstance(proof, dict) or proof.get("schema") not in schemas
            or proof.get("passed") is not True or proof.get("closed_cleanly") is not True
            or proof.get("physical_input") is not False or proof.get("physical_sound") is not False
            or re.fullmatch(r"[0-9a-f]{40}", str(proof.get("commit", ""))) is None
            or re.fullmatch(r"[0-9a-f]{64}", str(proof.get("exe_sha256", ""))) is None
            or re.fullmatch(r"[0-9a-f]{64}", str(proof.get("midi_sha256", ""))) is None):
        raise ValueError("missing successful exact-source catalog window receipt")
    catalog = proof.get("catalog")
    fixed = fixed_evidence()
    if (not isinstance(catalog, dict)
            or set(catalog) != set(fixed) | {"checks", "captures", "files", "document", "close_refusals"}
            or any(type(catalog[key]) is not type(value) or catalog[key] != value
                   for key, value in fixed.items())):
        raise ValueError("catalog evidence is incomplete or overclaims acceptance")
    document = catalog["document"]
    if (not isinstance(document, dict)
            or set(document) != {"initial_notes", "final_notes", "initial_position",
                                 "final_position", "initial_audio", "final_audio"}
            or any(type(value) is not int for value in document.values())
            or not 1 <= document["initial_notes"] <= 100000
            or document["final_notes"] != document["initial_notes"]
            or any(document[key] != 0 for key in
                   ("initial_position", "final_position", "initial_audio", "final_audio"))):
        raise ValueError("catalog changed the musical document or started playback")
    checks = catalog["checks"]
    if not isinstance(checks, list) or len(checks) != len(EXPECTED):
        raise ValueError("incomplete catalog native checks")
    for row, (step, metric, value) in zip(checks, EXPECTED):
        if (not isinstance(row, dict) or set(row) != {"step", "metric", "value"}
                or row["step"] != step or type(row["metric"]) is not int
                or row["metric"] != metric or type(row["value"]) is not int
                or row["value"] != value):
            raise ValueError(f"catalog native check differs: {step}")
    _read_files(catalog, frame_root)
    verify_pair(proof, frame_root)
    captures = catalog["captures"]
    fields = {"file", "width", "height", "dpi", "state", "capture", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    if not isinstance(captures, list) or len(captures) != len(FRAMES):
        raise ValueError("incomplete catalog captures")
    surfaces = proof.get("client_surfaces")
    if not isinstance(surfaces, list):
        raise ValueError("missing catalog submitted-client comparisons")
    for row, (name, dimensions) in zip(captures, FRAMES.items()):
        if not isinstance(row, dict) or set(row) != fields:
            raise ValueError("catalog capture schema differs")
        if (row["file"] != name or row["state"] != "Ready" or row["capture"] != CAPTURE
                or any(type(row[key]) is not int for key in
                       ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                or (row["width"], row["height"]) != dimensions or row["dpi"] != 96
                or row["colors"] < 8 or row["nonblack"] < 100 or row["bright"] < 10
                or row["colors"] > row["sampled"]
                or not row["bright"] <= row["nonblack"] <= row["sampled"]):
            raise ValueError(f"catalog capture differs: {name}")
        data = (frame_root / name).read_bytes()
        if sha256(data).hexdigest() != row["sha256"] or _png_dimensions(data) != dimensions:
            raise ValueError(f"catalog PNG bytes differ: {name}")
        found = [s for s in surfaces if isinstance(s, dict) and s.get("name") == name[:-4]]
        if (len(found) != 1
                or set(found[0]) != {"name", "width", "height", "matched", "recovered",
                                     "direct", "same_owner_capture"}
                or found[0].get("direct") is not True
                or found[0].get("same_owner_capture") is not True
                or found[0].get("recovered") is not False
                or type(found[0].get("matched")) is not int
                or found[0]["matched"] != dimensions[0] * dimensions[1]
                or any(type(found[0].get(key)) is not int for key in ("width", "height"))
                or (found[0]["width"], found[0]["height"]) != dimensions):
            raise ValueError(f"catalog frame has no exact owner-client comparison: {name}")
    return {
        "native_ui_verified": True, "native_checks": len(EXPECTED),
        "rendered_windows": len(FRAMES), "fixture_search_verified": True,
        "query_history_restart_verified": True, "legacy_queue_copy_verified": True,
        "fresh_cache_navigation_verified": True, "cache_fixture_restored_verified": True,
        "queue_cancel_retry_clear_verified": True, "queue_stale_corrupt_refusal_verified": True,
        "live_network_verified": False, "download_execution_verified": False,
        "physical_input_verified": False, "physical_sound_verified": False,
    }


def _test_files():
    tools = Path(__file__).resolve().parent
    fixtures = tools.parents[1] / "crates/neon/src/catalog_fetch/fixtures"
    source = (tools / "catalog_fixture.json").read_bytes()
    backup = (tools / "catalog_fixture_backup.json").read_bytes()
    recovered = source.replace(b'"State":1,"Message":"Downloading fixture"',
                               '"State":0,"Message":"Продолжение после перезапуска"'.encode())
    saved = _strict_json(recovered)
    saved["Jobs"] = [saved["Jobs"][i] for i in (0, 1, 4)]
    saved["Jobs"][0]["Message"] = "Ожидает повторной загрузки"
    saved["Jobs"][0]["UpdatedUtcTicks"] = 638700000000000010
    data = (json.dumps(saved, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    data = data.replace(b'{"ratio":120.0}', FOREIGN_JOB)
    data = data.replace(b'{"nested":[1,true,{"label":"A"}]}', FOREIGN_QUEUE)
    return {
        "catalog-source-queue.json": source, "catalog-source-backup.json": backup,
        "catalog-online-sequencer.html": (fixtures / "online-sequencer.html").read_bytes(),
        "catalog-virtual-piano.json": (fixtures / "virtual-piano.json").read_bytes(),
        "catalog-recovered-queue.json": recovered, "catalog-saved-queue.json": data,
        "catalog-stale-queue.json": data + b"\n ", "catalog-corrupt-queue.json": CORRUPT,
        "catalog-target-backup.json": backup,
        "catalog-cache-restored.html": (fixtures / "online-sequencer.html").read_bytes(),
    }


def self_test():
    # These fixtures exercise the validator only. They are never claimed to
    # be Windows captures or evidence that the application actually ran.
    controller = Path(__file__).with_name("catalog_window.ps1").read_text(encoding="utf-8")
    calls = re.findall(r"^\s*Wait-CatalogMetric '([^']+)' (\d+) (-?\d+)\s*$",
                       controller, re.MULTILINE)
    assert tuple((step, int(metric), int(value)) for step, metric, value in calls) == EXPECTED
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        catalog = fixed_evidence()
        catalog["checks"] = [dict(step=s, metric=m, value=v) for s, m, v in EXPECTED]
        catalog["captures"], catalog["files"] = [], []
        catalog["document"] = dict(initial_notes=83, final_notes=83, initial_position=0,
                                   final_position=0, initial_audio=0, final_audio=0)
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     commit="a" * 40, exe_sha256="b" * 64, midi_sha256="c" * 64,
                     physical_input=False, physical_sound=False,
                     catalog=catalog, client_surfaces=[])
        for name, data in _test_files().items():
            (root / name).write_bytes(data)
            catalog["files"].append(dict(file=name, sha256=sha256(data).hexdigest()))
        from test_catalog_close_receipt import fixture_pair
        catalog["close_refusals"] = fixture_pair(root, proof)
        for name, (width, height) in FRAMES.items():
            data = _fixture_png(width, height)
            (root / name).write_bytes(data)
            catalog["captures"].append(dict(
                file=name, width=width, height=height, dpi=96, state="Ready", capture=CAPTURE,
                sha256=sha256(data).hexdigest(), colors=9, nonblack=101, bright=11, sampled=200,
            ))
            proof["client_surfaces"].append(dict(name=name[:-4], width=width, height=height,
                                                 matched=width * height, recovered=False,
                                                 direct=True, same_owner_capture=True))
        result = verify_native_receipt(proof, root)
        assert result["native_checks"] == 107 and result["rendered_windows"] == 10
        assert len(catalog["files"]) == 10
        assert result["fresh_cache_navigation_verified"] is True
        assert result["cache_fixture_restored_verified"] is True
        assert result["live_network_verified"] is False
        scoped = copy.deepcopy(proof)
        scoped["schema"] = "pianino.catalog.window.v1"
        assert verify_native_receipt(scoped, root, allow_scoped=True) == result
        mutations = (
            lambda p: p.update(schema="pianino.catalog.window.v1"),
            lambda p: p.update(schema="pianino.p09.window.v1"),
            lambda p: p.update(commit=""),
            lambda p: p.update(midi_sha256=""),
            lambda p: p.update(physical_input=True),
            lambda p: p["catalog"].update(fixture_search=False),
            lambda p: p["catalog"].update(live_network_verified=True),
            lambda p: p["catalog"].update(download_execution_verified=True),
            lambda p: p["catalog"].update(clean_exits=2),
            lambda p: p["catalog"].update(queue_no_autostart=1),
            lambda p: p["catalog"].update(fresh_cache_navigation=False),
            lambda p: p["catalog"].update(cache_fixture_restored=False),
            lambda p: p["catalog"].update(fresh_cache_navigation=1),
            lambda p: p["catalog"].update(extra="untrusted"),
            lambda p: p["catalog"]["checks"].pop(),
            lambda p: p["catalog"]["checks"][0].update(value=False),
            lambda p: p["catalog"]["checks"][1].update(value=0),
            lambda p: p["catalog"]["files"].pop(),
            lambda p: p["catalog"]["files"][0].update(file="../catalog-source-queue.json"),
            lambda p: p["catalog"]["files"][0].update(sha256="0" * 64),
            lambda p: p["catalog"]["document"].update(final_notes=84),
            lambda p: p["catalog"]["document"].update(final_audio=1),
            lambda p: p["catalog"]["document"].update(initial_position=False),
            lambda p: p["catalog"]["close_refusals"].pop(),
            lambda p: p["catalog"]["close_refusals"][0].update(second_close_exit_code=101),
            lambda p: p["catalog"]["close_refusals"][1].update(second_close_pid=1),
            lambda p: p["catalog"]["captures"].pop(),
            lambda p: p["catalog"]["captures"][0].update(sha256="0" * 64),
            lambda p: p["catalog"]["captures"][0].update(capture="desktop"),
            lambda p: p["catalog"]["captures"][0].update(dpi=120),
            lambda p: p["catalog"]["captures"][1].update(file="catalog-sources.png"),
            lambda p: p["client_surfaces"].pop(),
            lambda p: p["client_surfaces"][0].update(matched=1),
            lambda p: p["client_surfaces"][0].update(direct=False),
        )

        def rejected(p):
            try:
                verify_native_receipt(p, root)
            except ValueError:
                return
            raise AssertionError("accepted altered catalog proof")

        for mutate in mutations:
            wrong = copy.deepcopy(proof)
            mutate(wrong)
            rejected(wrong)
        for index, (step, metric, value) in enumerate(EXPECTED):
            if "without fetch fixture" not in step:
                continue
            for field, observed in (("metric", metric), ("value", value)):
                for changed in (observed + 1, False):
                    wrong = copy.deepcopy(proof)
                    wrong["catalog"]["checks"][index][field] = changed
                    rejected(wrong)
        for name, data in _test_files().items():
            (root / name).write_bytes(data + b" ")
            rejected(proof)
            (root / name).write_bytes(data)
        # A matching manifest digest cannot conceal a modified restored
        # fixture: its exact known input identity remains independently pinned.
        wrong = copy.deepcopy(proof)
        path = root / "catalog-cache-restored.html"
        before = path.read_bytes()
        path.write_bytes(before + b" ")
        wrong["catalog"]["files"][-1]["sha256"] = sha256(path.read_bytes()).hexdigest()
        rejected(wrong)
        path.write_bytes(before)
        # Keep manifest hashes consistent while attempting to conceal state,
        # attempt, foreign-token and original-destination changes.
        for old, new in (
            (b'"State":0', b'"State":1'),
            (b'"State":0', b'"State":false'),
            (b'"Attempts":2', b'"Attempts":3'),
            (b"Legacy collection", b"Current collection"),
            (FOREIGN_JOB, b'{"ratio":120.0}'),
            (b'"UpdatedUtcTicks":638700000000000010', b'"UpdatedUtcTicks":0'),
        ):
            wrong = copy.deepcopy(proof)
            path = root / "catalog-saved-queue.json"
            before = path.read_bytes()
            changed = before.replace(old, new, 1)
            assert changed != before
            path.write_bytes(changed)
            wrong["catalog"]["files"][5]["sha256"] = sha256(changed).hexdigest()
            rejected(wrong)
            path.write_bytes(before)
        image = root / next(iter(FRAMES))
        before = image.read_bytes()
        image.write_bytes(before[:-1])
        rejected(proof)
        image.write_bytes(before)
    print("CATALOG_RECEIPT_SELF_TEST_PASS 107 observations, 10 frames, 10 files, 2 observed close warnings; rejects missing cache/close proof, scoped packaging and altered evidence")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipt", type=Path)
    parser.add_argument("--allow-scoped", action="store_true")
    args = parser.parse_args()
    if args.receipt:
        observed = json.loads(args.receipt.read_text(encoding="utf-8-sig"))
        print(json.dumps(verify_native_receipt(observed, args.receipt.parent,
                                              allow_scoped=args.allow_scoped), indent=2))
    else:
        self_test()
