#!/usr/bin/env python3
"""Exact tiny-fixture Virtual Piano queue proof; no live HTTP or playlist acceptance."""
import argparse
import base64
import copy
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import tempfile

from catalog_material_receipt import Reader
from catalog_virtual_receipt import SOURCE_ONE_SHA, SOURCE_TWO_SHA, SEARCH, source_document
from catalog_receipt import _equal, _strict_json
from notifications_receipt import _fixture_png, _png_dimensions


# The ordered native transcript is pinned independently of the receipt input.
EXPECTED = (
    ('VP queue opens private My Music', 'studio', 190, 1),
    ('VP queue opens collection picker', 'studio', 240, 1),
    ('VP queue names collection', 'studio', 241, 1),
    ('VP queue collection name accepted', 'studio', 241, 0),
    ('VP queue has one existing collection', 'studio', 242, 1),
    ('VP queue collection starts empty', 'studio', 244, 0),
    ('VP queue closes collection picker', 'studio', 240, 0),
    ('VP queue returns to Studio', 'studio', 190, 0),
    ('VP queue catalog opens explicitly', 'catalog', 0, 1),
    ('VP queue initial read finishes', 'catalog', 63, 0),
    ('VP queue initial commands settle', 'catalog', 74, 0),
    ('VP queue initial profile is available', 'catalog', 64, 1),
    ('VP queue initial library is available', 'catalog', 67, 1),
    ('VP queue initial owner is stopped', 'catalog', 60, 0),
    ('VP queue initial owner has no active job', 'catalog', 61, 0),
    ('VP queue initial profile has no jobs', 'catalog', 65, 0),
    ('VP queue initial Studio has 83 notes', 'catalog', 34, 83),
    ('VP queue initial Studio is clean', 'catalog', 36, 0),
    ('VP queue initial Studio is Ready', 'catalog', 37, 0),
    ('VP queue initial private preview is absent', 'catalog', 26, -1),
    ('VP queue OS sentinel search finishes', 'catalog', 3, 0),
    ('VP queue OS sentinel search has two cards', 'catalog', 2, 2),
    ('VP queue OS sentinel selection is visible', 'catalog', 12, 0),
    ('VP queue OS sentinel source is OS', 'catalog', 78, 1),
    ('VP queue OS sentinel draft opens', 'catalog', 68, 1),
    ('VP queue OS sentinel draft provider is OS', 'catalog', 85, 1),
    ('VP queue OS sentinel enqueue settles', 'catalog', 74, 0),
    ('VP queue OS sentinel adds one job', 'catalog', 65, 1),
    ('VP queue OS sentinel draft closes', 'catalog', 68, 0),
    ('VP queue OS sentinel appears in panel', 'catalog', 2, 1),
    ('VP queue OS sentinel remains selected', 'catalog', 12, 0),
    ('VP queue OS sentinel job provider is OS', 'catalog', 83, 1),
    ('VP queue OS sentinel is Waiting', 'catalog', 15, 0),
    ('VP queue OS sentinel cancellation settles', 'catalog', 74, 0),
    ('VP queue OS sentinel becomes Canceled', 'catalog', 15, 4),
    ('VP queue OS sentinel never starts a fetch', 'catalog', 70, 0),
    ('VP queue OS sentinel never publishes music', 'catalog', 73, 0),
    ('VP queue switches to VP search source', 'catalog', 6, 6),
    ('VP queue search finishes', 'catalog', 3, 0),
    ('VP queue search has two cards', 'catalog', 2, 2),
    ('VP queue source A row selection is visible', 'catalog', 12, 0),
    ('VP queue selects source A provider', 'catalog', 78, 2),
    ('VP queue draft opens explicitly', 'catalog', 68, 1),
    ('VP queue draft captures provider A', 'catalog', 85, 2),
    ('VP queue draft starts at All', 'catalog', 69, 0),
    ('VP queue draft selects existing collection', 'catalog', 69, 1),
    ('VP queue canceled draft closes', 'catalog', 68, 0),
    ('VP queue canceled draft adds no job', 'catalog', 65, 1),
    ('VP queue confirmed A captures collection one', 'catalog', 69, 1),
    ('VP queue first enqueue settles', 'catalog', 74, 0),
    ('VP queue first enqueue publishes one job', 'catalog', 65, 2),
    ('VP queue first enqueue closes its draft', 'catalog', 68, 0),
    ('VP queue first enqueue reaches panel rows', 'catalog', 2, 2),
    ('VP queue first enqueue opens queue tab', 'catalog', 1, 3),
    ('VP queue first VP job is visibly selected', 'catalog', 12, 1),
    ('VP queue first selected job has VP provider', 'catalog', 83, 2),
    ('VP queue first job waits', 'catalog', 15, 0),
    ('VP queue first job has no attempt', 'catalog', 70, 0),
    ('VP queue source B row selection is visible', 'catalog', 12, 1),
    ('VP queue selects source B provider', 'catalog', 78, 2),
    ('VP queue B draft captures provider', 'catalog', 85, 2),
    ('VP queue B destination is explicitly All', 'catalog', 69, 0),
    ('VP queue second enqueue settles', 'catalog', 74, 0),
    ('VP queue second enqueue publishes two jobs', 'catalog', 65, 3),
    ('VP queue second enqueue closes its draft', 'catalog', 68, 0),
    ('VP queue second enqueue reaches panel rows', 'catalog', 2, 3),
    ('VP queue enqueuing does not start owner', 'catalog', 60, 0),
    ('VP queue enqueuing does not start worker', 'catalog', 61, 0),
    ('VP queue enqueuing publishes no song', 'catalog', 73, 0),
    ('VP queue active duplicate selects A row', 'catalog', 12, 1),
    ('VP queue active duplicate selects A row belongs to VP', 'catalog', 83, 2),
    ('VP queue active duplicate enqueue settles', 'catalog', 74, 0),
    ('VP queue active duplicate keeps two jobs', 'catalog', 65, 3),
    ('VP queue active duplicate closes its draft', 'catalog', 68, 0),
    ('VP queue active duplicate reaches panel rows', 'catalog', 2, 3),
    ('VP queue first Start selects A row', 'catalog', 12, 1),
    ('VP queue first Start selects A row belongs to VP', 'catalog', 83, 2),
    ('VP queue explicit Start begins A fetch', 'catalog', 62, 1),
    ('VP queue worker owns VP provider A', 'catalog', 84, 2),
    ('VP queue A first fetch increments attempt', 'catalog', 70, 1),
    ('VP queue A Downloading reaches Pause controls', 'catalog', 15, 1),
    ('VP queue Pause stops taking new jobs', 'catalog', 60, 0),
    ('VP queue closes panel during acquisition', 'catalog', 0, 0),
    ('VP queue closed panel still owns active work', 'catalog', 61, 1),
    ('VP queue closed panel retains VP worker provider', 'catalog', 84, 2),
    ('VP queue A completes with panel closed', 'catalog', 72, 1),
    ('VP queue paused worker finishes', 'catalog', 61, 0),
    ('VP queue closed owner remains paused', 'catalog', 60, 0),
    ('VP queue A publishes first library result', 'catalog', 73, 1),
    ('VP queue reopen has two VP jobs and the OS sentinel', 'catalog', 65, 3),
    ('VP queue reopen selects completed A row', 'catalog', 12, 1),
    ('VP queue reopen selects completed A row belongs to VP', 'catalog', 83, 2),
    ('VP queue A has durable Complete state', 'catalog', 15, 2),
    ('VP queue A exposes result song one', 'catalog', 75, 1),
    ('VP queue paused list selects Waiting B row', 'catalog', 12, 2),
    ('VP queue paused list selects Waiting B row belongs to VP', 'catalog', 83, 2),
    ('VP queue Pause leaves B Waiting', 'catalog', 15, 0),
    ('VP queue Pause leaves B unattempted', 'catalog', 70, 0),
    ('VP queue A leaves Studio notes intact', 'catalog', 34, 83),
    ('VP queue A never starts Studio audio', 'catalog', 37, 0),
    ('VP queue Waiting cancel settles', 'catalog', 74, 0),
    ('VP queue Waiting cancellation is durable', 'catalog', 15, 4),
    ('VP queue Waiting cancel preserves zero attempts', 'catalog', 70, 0),
    ('VP queue Waiting retry settles', 'catalog', 74, 0),
    ('VP queue Waiting retry returns to Waiting', 'catalog', 15, 0),
    ('VP queue Waiting retry does not fetch', 'catalog', 61, 0),
    ('VP queue Waiting retry preserves attempts', 'catalog', 70, 0),
    ('VP queue B starts first fetch explicitly', 'catalog', 62, 1),
    ('VP queue second worker provider is VP', 'catalog', 84, 2),
    ('VP queue B first attempt is durable', 'catalog', 70, 1),
    ('VP queue B first Downloading reaches Pause controls', 'catalog', 15, 1),
    ('VP queue active cancel commands settle', 'catalog', 74, 0),
    ('VP queue active cancellation reaches Canceled', 'catalog', 15, 4),
    ('VP queue active canceled worker retires', 'catalog', 61, 0),
    ('VP queue active cancellation keeps one completion', 'catalog', 72, 1),
    ('VP queue active cancellation has no result ID', 'catalog', 75, 0),
    ('VP queue active cancellation publishes no song', 'catalog', 73, 1),
    ('VP queue canceled Fetch retry settles', 'catalog', 74, 0),
    ('VP queue canceled Fetch retry returns Waiting', 'catalog', 15, 0),
    ('VP queue B explicit retry starts second fetch', 'catalog', 62, 1),
    ('VP queue B retry has second durable attempt', 'catalog', 70, 2),
    ('VP queue B retry Downloading reaches Pause controls', 'catalog', 15, 1),
    ('VP queue published result waits for receipt', 'catalog', 62, 5),
    ('VP queue receipt refusal is visible', 'catalog', 66, 1),
    ('VP queue receipt failure reaches panel controls', 'catalog', 4, 1),
    ('VP queue receipt refusal stops owner', 'catalog', 60, 0),
    ('VP queue receipt has published second result', 'catalog', 73, 2),
    ('VP queue receipt keeps job Downloading', 'catalog', 15, 1),
    ('VP queue receipt keeps same attempt', 'catalog', 70, 2),
    ('VP queue receipt does not invent completion', 'catalog', 72, 1),
    ('VP queue receipt does not invent EntryId', 'catalog', 75, 0),
    ('VP queue published result rejects late Cancel', 'catalog', 76, 0),
    ('VP queue rejected Cancel preserves Downloading', 'catalog', 15, 1),
    ('VP queue receipt retry commands settle', 'catalog', 74, 0),
    ('VP queue receipt retry reaches Complete', 'catalog', 15, 2),
    ('VP queue receipt retry has no active work', 'catalog', 61, 0),
    ('VP queue receipt retry exposes song two', 'catalog', 75, 2),
    ('VP queue receipt retry never adds an attempt', 'catalog', 70, 2),
    ('VP queue receipt retry keeps publication count', 'catalog', 73, 2),
    ('VP queue receipt retry has two completions', 'catalog', 72, 2),
    ('VP queue receipt retry clears error', 'catalog', 66, 0),
    ('VP queue completed duplicate selects original A row', 'catalog', 12, 1),
    ('VP queue completed duplicate selects original A row belongs to VP', 'catalog', 83, 2),
    ('VP queue duplicate draft retains target Set1', 'catalog', 69, 1),
    ('VP queue completed source enqueue settles', 'catalog', 74, 0),
    ('VP queue completed source creates third job', 'catalog', 65, 4),
    ('VP queue completed source closes its draft', 'catalog', 68, 0),
    ('VP queue completed source reaches panel rows', 'catalog', 2, 4),
    ('VP queue duplicate End selects the fourth row', 'catalog', 12, 3),
    ('VP queue duplicate End scrolls to the fourth row', 'catalog', 13, 1),
    ('VP queue duplicate row belongs to VP', 'catalog', 83, 2),
    ('VP queue new duplicate job starts Waiting', 'catalog', 15, 0),
    ('VP queue duplicate explicitly fetches', 'catalog', 62, 1),
    ('VP queue duplicate publishes Downloading to panel', 'catalog', 15, 1),
    ('VP queue duplicate completes successfully', 'catalog', 15, 2),
    ('VP queue duplicate worker retires', 'catalog', 61, 0),
    ('VP queue duplicate resolves existing song one', 'catalog', 75, 1),
    ('VP queue duplicate uses one attempt', 'catalog', 70, 1),
    ('VP queue duplicate records one save call', 'catalog', 73, 3),
    ('VP queue duplicate has three completed jobs', 'catalog', 72, 3),
    ('VP queue damaged-source draft selects original B row', 'catalog', 12, 2),
    ('VP queue damaged-source draft selects original B row belongs to VP', 'catalog', 83, 2),
    ('VP queue damaged-source draft captures provider B', 'catalog', 85, 2),
    ('VP queue damaged-source destination stays All', 'catalog', 69, 0),
    ('VP queue damaged-source enqueue settles', 'catalog', 74, 0),
    ('VP queue damaged-source creates fourth job', 'catalog', 65, 5),
    ('VP queue damaged-source closes its draft', 'catalog', 68, 0),
    ('VP queue damaged-source reaches five panel rows', 'catalog', 2, 5),
    ('VP queue End selects the new fifth row', 'catalog', 12, 4),
    ('VP queue End scrolls the fifth row into view', 'catalog', 13, 2),
    ('VP queue final VP row has VP provider', 'catalog', 83, 2),
    ('VP queue new fourth VP job is Waiting before corruption', 'catalog', 15, 0),
    ('VP queue new fourth VP job is unattempted before corruption', 'catalog', 70, 0),
    ('VP queue new fourth VP job has no prior result', 'catalog', 75, 0),
    ('VP queue damaged-source starts bounded HTML fetch', 'catalog', 62, 1),
    ('VP queue damaged-source has durable first attempt', 'catalog', 70, 1),
    ('VP queue damaged-source Downloading reaches Pause controls', 'catalog', 15, 1),
    ('VP queue damaged-source becomes Failed', 'catalog', 15, 3),
    ('VP queue damaged-source worker retires', 'catalog', 61, 0),
    ('VP queue damaged-source failure is visible', 'catalog', 66, 1),
    ('VP queue damaged-source records one attempt', 'catalog', 70, 1),
    ('VP queue damaged-source has no result', 'catalog', 75, 0),
    ('VP queue damaged-source never saves Library', 'catalog', 73, 3),
    ('VP queue failed-source retry settles', 'catalog', 74, 0),
    ('VP queue failed-source retry waits explicitly', 'catalog', 15, 0),
    ('VP queue shutdown scenario reaches Fetch', 'catalog', 62, 1),
    ('VP queue shutdown scenario persists second attempt', 'catalog', 70, 2),
    ('VP queue recovery read finishes', 'catalog', 63, 0),
    ('VP queue recovery commands settle', 'catalog', 74, 0),
    ('VP queue recovery retains four VP jobs and the OS sentinel', 'catalog', 65, 5),
    ('VP queue recovery reaches five panel rows', 'catalog', 2, 5),
    ('VP queue recovery does not start owner', 'catalog', 60, 0),
    ('VP queue recovery does not acquire worker', 'catalog', 61, 0),
    ('VP queue restart has no active provider', 'catalog', 84, 0),
    ('VP queue recovery has three completed jobs', 'catalog', 72, 3),
    ('VP queue recovery has no new save call', 'catalog', 73, 0),
    ('VP queue recovery End selects fifth row', 'catalog', 12, 4),
    ('VP queue recovery End restores visible last row', 'catalog', 13, 2),
    ('VP queue recovered row has VP provider', 'catalog', 83, 2),
    ('VP queue recovery turns Downloading into Waiting', 'catalog', 15, 0),
    ('VP queue recovery retains second attempt', 'catalog', 70, 2),
    ('VP queue recovery has no fabricated result', 'catalog', 75, 0),
    ('VP queue recovery preserves Studio notes', 'catalog', 34, 83),
    ('VP queue recovery preserves clean Studio', 'catalog', 36, 0),
    ('VP queue recovery keeps Studio silent', 'catalog', 37, 0),
    ('VP queue recovery creates no private preview', 'catalog', 26, -1),
    ('VP queue recovered job starts only explicitly', 'catalog', 62, 1),
    ('VP queue resumed Fetch increments third attempt', 'catalog', 70, 3),
    ('VP queue recovered job completes', 'catalog', 15, 2),
    ('VP queue recovered worker retires', 'catalog', 61, 0),
    ('VP queue drained owner stops automatically', 'catalog', 60, 0),
    ('VP queue recovered result retains song two', 'catalog', 75, 2),
    ('VP queue recovered run has four completions', 'catalog', 72, 4),
    ('VP queue recovery records one verified save', 'catalog', 73, 1),
    ('VP queue recovery finishes without error', 'catalog', 66, 0),
    ('VP queue final Studio still has 83 notes', 'catalog', 34, 83),
    ('VP queue final Studio stays clean', 'catalog', 36, 0),
    ('VP queue final Studio stays Ready', 'catalog', 37, 0),
)


CAPTURE = "WM_PRINTCLIENT/owned-client; submitted RGB verified"
FRAMES = {
    "catalog-virtual-download-draft.png": (880, 520),
    "catalog-virtual-download-waiting.png": (880, 520),
    "catalog-virtual-download-paused.png": (1040, 640),
    "catalog-virtual-download-canceled.png": (880, 520),
    "catalog-virtual-download-receipt.png": (1040, 640),
    "catalog-virtual-download-failed.png": (880, 520),
    "catalog-virtual-download-recovered.png": (880, 520),
}
FILE_NAMES = (
    'catalog-virtual-download-search.html',
    'catalog-virtual-download-source-one.html',
    'catalog-virtual-download-source-two.html',
    'catalog-virtual-download-search.json',
    'catalog-virtual-download-library-empty.pnlib',
    'catalog-virtual-download-os-baseline.json',
    'catalog-virtual-download-waiting.json',
    'catalog-virtual-download-after-a.json',
    'catalog-virtual-download-library-a.pnlib',
    'catalog-virtual-download-song-a.pianino',
    'catalog-virtual-download-waiting-canceled.json',
    'catalog-virtual-download-waiting-retried.json',
    'catalog-virtual-download-fetch-canceled.json',
    'catalog-virtual-download-receipt-pending.json',
    'catalog-virtual-download-published-intent.bin',
    'catalog-virtual-download-library-b.pnlib',
    'catalog-virtual-download-song-b.pianino',
    'catalog-virtual-download-receipt-complete.json',
    'catalog-virtual-download-duplicate-complete.json',
    'catalog-virtual-download-rejected.html',
    'catalog-virtual-download-failed.json',
    'catalog-virtual-download-before-close.json',
    'catalog-virtual-download-after-close.json',
    'catalog-virtual-download-recovered.json',
    'catalog-virtual-download-final.json',
    'catalog-virtual-download-library-final.pnlib',
    'catalog-virtual-download-os-final.json',
)
FIXTURE_HASHES = {
    "catalog-virtual-download-search.html": "049ef356ceec3fbf5b6a35b6ca888e7c616dbb3ed9ede96eab7ca09c9abb688e",
    "catalog-virtual-download-source-one.html": SOURCE_ONE_SHA,
    "catalog-virtual-download-source-two.html": SOURCE_TWO_SHA,
}
BROKEN = b'<div id="sheet-content"><p class="wp-block-paragraph">[a</p></div>'
OS_STAMP_STEPS = ("baseline", "after-publication", "after-recovery", "final")

HASH_STEPS = ("initial", "after-panel-close", "after-recovery", "final")
GATE_MODE = "owned-per-attempt-release-v1"
GATE_MAGIC = "pianino-catalog-download-release-v1"
GATE_HOLDS = (
    ("panel-close", 0, 1), ("fetch-cancel", 1, 1), ("receipt-pending", 1, 2),
    ("duplicate", 2, 1), ("corrupt-source", 3, 1), ("process-close", 3, 2),
    ("recovery", 3, 3),
)
GATE_RELEASES = tuple(row for row in GATE_HOLDS if row[0] not in {"fetch-cancel", "process-close"})
STAMP_STEPS = (
    ("empty", "empty"), ("enqueued", "empty"), ("after-a", "a"),
    ("fetch-canceled", "a"), ("published-before-receipt", "b"),
    ("after-receipt-retry", "b"), ("after-duplicate", "b"),
    ("after-corrupt-source", "b"), ("after-process-close", "b"),
    ("after-recovery", "b"), ("final", "b"),
)
TITLE_A, TITLE_B = "Virtual Fixture One", "Virtual Fixture Two"
WAIT, RETRY, FETCH, DONE, CANCEL = (
    "Ожидает загрузки", "Ожидает повторной загрузки", "Загрузка композиции",
    "Готово", "Отменено",
)
RECOVER = "Продолжение после перезапуска"
FAIL = "В нотах не закрыта квадратная скобка."
A_WAIT = (0, 0, None, WAIT)
A_DONE = (2, 1, "neon:1", DONE)
B_WAIT = (0, 0, None, WAIT)
B_DONE = (2, 2, "neon:2", DONE)
QUEUE_STAGES = {
    "waiting": (A_WAIT, B_WAIT),
    "after-a": (A_DONE, B_WAIT),
    "waiting-canceled": (A_DONE, (4, 0, None, CANCEL)),
    "waiting-retried": (A_DONE, (0, 0, None, RETRY)),
    "fetch-canceled": (A_DONE, (4, 1, None, CANCEL)),
    "receipt-pending": (A_DONE, (1, 2, None, FETCH)),
    "receipt-complete": (A_DONE, B_DONE),
    "duplicate-complete": (A_DONE, B_DONE, A_DONE),
    "failed": (A_DONE, B_DONE, A_DONE, (3, 1, None, FAIL)),
    "before-close": (A_DONE, B_DONE, A_DONE, (1, 2, None, FETCH)),
    "after-close": (A_DONE, B_DONE, A_DONE, (1, 2, None, FETCH)),
    "recovered": (A_DONE, B_DONE, A_DONE, (0, 2, None, RECOVER)),
    "final": (A_DONE, B_DONE, A_DONE, (2, 3, "neon:2", DONE)),
}
JOB_KEYS = {"Id", "Url", "Title", "CollectionId", "CollectionName", "State",
            "Message", "EntryId", "Attempts", "CreatedUtcTicks", "UpdatedUtcTicks"}
TICK_MIN, TICK_MAX = 621_355_968_000_000_000, 3_155_378_975_999_999_999


def fixed_evidence():
    return {
        "schema": "pianino.catalog-virtual-download.native.v1", "fixture_download_queue": True,
        "gate_mode": GATE_MODE,
        "physical_input": False, "physical_sound": False, "physical_game": False,
        "physical_audio": False, "live_network_verified": False,
        "current_user_playlist_verified": False, "browser_session_verified": False,
        "timing_is_estimated": True, "os_store_unchanged": True,
        "receipt_retry_without_html": True, "enqueue_no_autostart": True, "pause_finishes_current": True,
        "panel_close_keeps_owner": True, "waiting_cancel_retry": True,
        "fetch_cancel_no_publication": True, "receipt_retry_without_refetch": True,
        "destination_pinned": True, "duplicate_library_unchanged": True,
        "corrupt_source_failed": True, "restart_waiting_no_autostart": True,
        "studio_preserved": True, "clean_exits": 2, "passed": True,
    }


def _read_files(queue, root):
    rows = queue["files"]
    if not isinstance(rows, list) or len(rows) != len(FILE_NAMES):
        raise ValueError("queue file manifest is incomplete")
    files = {}
    for row, name in zip(rows, FILE_NAMES):
        if not isinstance(row, dict) or set(row) != {"file", "sha256"} or row["file"] != name:
            raise ValueError("queue file manifest differs")
        data = (root / name).read_bytes()
        if not 1 <= len(data) <= 65536 or sha256(data).hexdigest() != row["sha256"]:
            raise ValueError(f"queue file bytes differ: {name}")
        files[name] = data
    for name, expected in FIXTURE_HASHES.items():
        if sha256(files[name]).hexdigest() != expected:
            raise ValueError(f"queue fixture identity differs: {name}")
    if files["catalog-virtual-download-search.json"] != SEARCH or files["catalog-virtual-download-rejected.html"] != BROKEN:
        raise ValueError("queue source fixtures differ")
    return files


def _document(identity, original):
    if identity not in (1, 2):
        raise ValueError("unknown VP fixture identity")
    document = source_document(original)
    if identity == 1:
        document.update(Notes="[asdf]{abc},d\n{you}{for}\n", NormalDelayMs=1263,
                        FastDelayMs=631, TimingReferenceNormalMs=1263,
                        Delays=[dict(Character=c, Milliseconds=t) for c, t in ((";", 947), (":", 2210), (",", 3789))])
        document["MidiImportWarnings"][1] = "оценка по времени прохождения этой песни · обычный шаг 1263 мс, быстрый 631 мс; паузы 947/2210/3789 мс."
        document["PianinoVirtualPiano"].update(
            RequestedUrl="https://virtualpiano.net/music-sheet/fixture-vp-one/",
            Title="Synthetic VP One & Test", Artist="Fixture Author", Difficulty="Intermediate",
            RawNotation="[asdf] abc |  d\nyou for")
        document["PianinoCatalogSource"].update(
            Url="https://virtualpiano.net/music-sheet/fixture-vp-one/", Sha256=SOURCE_ONE_SHA)
    return document


def _project(data, identity, original):
    if (not 92 <= len(data) <= 32768 or data[:12] != b"PNPROJ01NOTE"
            or sha256(data[:-32]).digest() != data[-32:]):
        raise ValueError("VP queue project envelope or checksum differs")
    version, name_len, source_len, edits = struct.unpack_from("<4I", data, 12)
    slug = "one" if identity == 1 else "two"
    name = f"virtual-piano-fixture-vp-{slug}.autoplay".encode()
    if ((version, name_len, edits) != (1, len(name), 0)
            or 60 + name_len + source_len + 32 != len(data) or data[60:60 + name_len] != name):
        raise ValueError("VP queue project captured identity or edits differ")
    source = data[60 + name_len:-32]
    if sha256(source).digest() != data[28:60] or not source.startswith(b"Version: 3.2\n"):
        raise ValueError("VP queue source envelope differs")
    if not _equal(_strict_json(source[len(b"Version: 3.2\n"):]), _document(identity, original)):
        raise ValueError("VP queue notation, estimated timing or exact HTML attachment differ")


def _library(data, projects, count):
    if not 64 <= len(data) <= 16384 or sha256(data[:-32]).digest() != data[-32:]:
        raise ValueError("queue Library index checksum differs")
    r = Reader(data[:-32])
    expected_magic = b"PNMUSIC5PNMUSIC3" if count else b"PNMUSIC3"
    if r.take(len(expected_magic)) != expected_magic:
        raise ValueError("queue Library schema or portability differs")
    if (r.number("Q"), r.number("I"), r.number("I")) != (count + 1, count, 0):
        raise ValueError("queue Library contains extra, removed or duplicated songs")
    paths = {}
    for identity in range(1, count + 1):
        if (r.number("Q"), r.number("B")) != (identity, 0) or r.take(32) != sha256(projects[identity]).digest():
            raise ValueError("queue Library song identity differs")
        if r.text() != (TITLE_A if identity == 1 else TITLE_B):
            raise ValueError("queue Library title differs from captured job")
        path = r.text()
        if re.fullmatch(rf"pn-song-{identity}-[0-9a-f]+-[0-9]+\.pianino", path) is None:
            raise ValueError("queue Library path is not a managed portable project")
        paths[identity] = path
    if (r.number("I"), r.number("Q"), r.number("I"), r.number("Q"), r.text()) != (0, 2, 1, 1, "Соло"):
        raise ValueError("queue Library collection identity or metadata differs")
    members = [1] if count else []
    if r.number("I") != len(members) or [r.number("Q") for _ in members] != members:
        raise ValueError("queue destination changed or All leaked into Set1")
    if r.number("Q") != 0 or r.pos != len(r.data):
        raise ValueError("queue Library exclusions or trailing data differ")
    return paths


def _queues(files):
    identities, previous, result = {}, {}, {}
    for stage, specs in QUEUE_STAGES.items():
        doc = _strict_json(files[f"catalog-virtual-download-{stage}.json"])
        if not isinstance(doc, dict) or set(doc) != {"Version", "Provider", "Jobs"} or type(doc["Version"]) is not int or doc["Version"] != 2 or doc["Provider"] != "virtual-piano":
            raise ValueError("VP queue provider document schema differs")
        if not isinstance(doc["Jobs"], list) or len(doc["Jobs"]) != len(specs):
            raise ValueError(f"queue job count differs at {stage}")
        for position, (job, spec) in enumerate(zip(doc["Jobs"], specs)):
            if not isinstance(job, dict) or set(job) != JOB_KEYS:
                raise ValueError("queue job fields differ")
            if (not isinstance(job["Id"], str) or re.fullmatch(r"[0-9a-f]{64}", job["Id"]) is None
                    or any(type(job[key]) is not int or not TICK_MIN < job[key] <= TICK_MAX
                           for key in ("CreatedUtcTicks", "UpdatedUtcTicks"))
                    or job["UpdatedUtcTicks"] < job["CreatedUtcTicks"]):
                raise ValueError("queue job identity or timestamp differs")
            expected_immutable = dict(
                Id=job["Id"], Url="https://virtualpiano.net/music-sheet/fixture-vp-" + ("two" if position % 2 else "one") + "/",
                Title=TITLE_B if position % 2 else TITLE_A,
                CollectionId="neon:all" if position % 2 else "neon:1",
                CollectionName="Вся музыка" if position % 2 else "Соло",
                CreatedUtcTicks=job["CreatedUtcTicks"],
            )
            if position in identities and not _equal(identities[position], expected_immutable):
                raise ValueError("queue changed a captured job identity or destination")
            identities[position] = expected_immutable
            expected = dict(expected_immutable, State=spec[0], Attempts=spec[1],
                            EntryId=spec[2], Message=spec[3], UpdatedUtcTicks=job["UpdatedUtcTicks"])
            if not _equal(job, expected):
                raise ValueError(f"queue state, attempt, result or source differs at {stage}/{position}")
            prior = previous.get(position)
            if prior is not None:
                state_changed = any(prior[k] != job[k] for k in ("State", "Attempts", "EntryId", "Message"))
                if not state_changed and not _equal(prior, job):
                    raise ValueError("queue rewrote an unrelated job")
                if state_changed:
                    if stage == "recovered":
                        if job["UpdatedUtcTicks"] != prior["UpdatedUtcTicks"]:
                            raise ValueError("queue recovery changed the attempt timestamp")
                    elif job["UpdatedUtcTicks"] <= prior["UpdatedUtcTicks"]:
                        raise ValueError("queue explicit change did not advance its timestamp")
            previous[position] = job
        result[stage] = doc
    if len({j["Id"] for j in identities.values()}) != 4:
        raise ValueError("queue reused a job identity")
    if files["catalog-virtual-download-before-close.json"] != files["catalog-virtual-download-after-close.json"]:
        raise ValueError("process shutdown relabeled or finished an interrupted Fetch")
    return result


def _os_store(queue, files, jobs):
    baseline = files["catalog-virtual-download-os-baseline.json"]
    if files["catalog-virtual-download-os-final.json"] != baseline:
        raise ValueError("VP work changed the separate OS queue bytes")
    doc = _strict_json(baseline)
    if (not isinstance(doc, dict) or set(doc) != {"Version", "Jobs"}
            or type(doc["Version"]) is not int or doc["Version"] != 1
            or not isinstance(doc["Jobs"], list) or len(doc["Jobs"]) != 1):
        raise ValueError("OS sentinel does not retain the legacy queue schema")
    job = doc["Jobs"][0]
    if (not isinstance(job, dict) or set(job) != JOB_KEYS
            or not isinstance(job["Id"], str) or re.fullmatch(r"[0-9a-f]{64}", job["Id"]) is None
            or job["Id"] in {item["Id"] for item in jobs}
            or any(type(job[key]) is not int or not TICK_MIN < job[key] <= TICK_MAX
                   for key in ("CreatedUtcTicks", "UpdatedUtcTicks"))
            or job["UpdatedUtcTicks"] <= job["CreatedUtcTicks"]
            or job["CreatedUtcTicks"] > min(item["CreatedUtcTicks"] for item in jobs)):
        raise ValueError("OS sentinel identity or timestamps differ")
    expected = dict(Id=job["Id"], Url="https://onlinesequencer.net/318701",
                    Title="Fixture Etude & Echo", CollectionId="neon:all",
                    CollectionName="Вся музыка", State=4, Message=CANCEL,
                    EntryId=None, Attempts=0, CreatedUtcTicks=job["CreatedUtcTicks"],
                    UpdatedUtcTicks=job["UpdatedUtcTicks"])
    if not _equal(job, expected):
        raise ValueError("VP work changed or attempted the canceled OS sentinel")
    stamps = queue["os_stamps"]
    if not isinstance(stamps, list) or len(stamps) != len(OS_STAMP_STEPS):
        raise ValueError("OS isolation observations are incomplete")
    first = None
    for row, step in zip(stamps, OS_STAMP_STEPS):
        if not isinstance(row, dict) or set(row) != {"step", "file"} or row["step"] != step:
            raise ValueError("OS isolation observation order differs")
        item = row["file"]
        if (not isinstance(item, dict) or set(item) != {"file", "bytes", "ticks", "sha256"}
                or item["file"] != "catalog-download-queue.json"
                or type(item["bytes"]) is not int or item["bytes"] != len(baseline)
                or type(item["ticks"]) is not int or not TICK_MIN < item["ticks"] <= TICK_MAX
                or item["sha256"] != sha256(baseline).hexdigest()):
            raise ValueError("OS isolation bytes or timestamp differ")
        if first is not None and not _equal(item, first):
            raise ValueError("VP work rewrote the separate OS queue")
        first = item


def _intent(data, job, project):
    if not 128 <= len(data) <= 65536 or data[:8] != b"PNCDL002" or sha256(data[:-32]).digest() != data[-32:]:
        raise ValueError("queue prepared publication journal checksum differs")
    r = Reader(data[:-32])
    r.take(8)
    if r.number("B") != 2:
        raise ValueError("VP queue journal provider tag differs")

    def text(limit):
        size = r.number("I")
        if size > limit * 4:
            raise ValueError("queue journal string exceeds its bound")
        value = r.take(size).decode("utf-8")
        if len(value.encode("utf-16-le")) // 2 > limit:
            raise ValueError("queue journal UTF-16 limit differs")
        return value

    def optional(limit):
        flag = r.number("B")
        if flag == 0:
            return None
        if flag != 1:
            raise ValueError("queue journal optional flag differs")
        return text(limit)

    values = dict(Id=text(64), Url=text(1024), Title=optional(8192),
                  CollectionId=optional(128), CollectionName=optional(512))
    if not _equal(values, {key: job[key] for key in values}):
        raise ValueError("queue journal belongs to another job or destination")
    music = text(32768)
    if (not PureWindowsPath(music).is_absolute() or music != music.lower()
            or PureWindowsPath(music).name != "music" or ".." in PureWindowsPath(music).parts):
        raise ValueError("queue journal Library identity is not canonical")
    if (r.number("i"), r.number("q"), r.number("Q"), r.number("Q"), r.number("B")) != (2, job["CreatedUtcTicks"], 0, 2, 0):
        raise ValueError("queue journal attempt, destination, publication or cancellation differs")
    size = r.number("I")
    if size != len(project) or r.take(32) != sha256(project).digest() or r.take(size) != project or r.pos != len(r.data):
        raise ValueError("queue journal snapshot differs from the already published project")


def _gate_record(stage, row, attempt, job):
    key = sha256((GATE_MAGIC + "\0" + job["Id"] + "\0" + str(attempt)).encode("utf-8")).hexdigest()
    marker = (GATE_MAGIC + "\n" + key + "\n").encode("utf-8")
    return dict(stage=stage, row=row, job_id=job["Id"], attempt=attempt,
                marker=key + ".release", key_sha256=key, marker_sha256=sha256(marker).hexdigest())


def _gates(queue, jobs):
    holds = [_gate_record(stage, row, attempt, jobs[row]) for stage, row, attempt in GATE_HOLDS]
    releases = [_gate_record(stage, row, attempt, jobs[row]) for stage, row, attempt in GATE_RELEASES]
    if not _equal(queue["gate_holds"], holds) or not _equal(queue["gate_releases"], releases):
        raise ValueError("queue fixture handoff job, attempt, order or exact release bytes differ")
    if len({row["key_sha256"] for row in holds}) != 7:
        raise ValueError("queue fixture release key was reused for another attempt")


def _stamps(queue, files, projects, paths):
    rows = queue["stamps"]
    if not isinstance(rows, list) or len(rows) != len(STAMP_STEPS):
        raise ValueError("queue Library no-op stamps are incomplete")
    originals = {}
    for row, (step, stage) in zip(rows, STAMP_STEPS):
        if not isinstance(row, dict) or set(row) != {"step", "files"} or row["step"] != step:
            raise ValueError("queue Library stamp order differs")
        expected = {"music.pnlib": files[f"catalog-virtual-download-library-{stage}.pnlib"]}
        for identity, path in paths[stage].items():
            expected[path] = projects[identity]
        items = row["files"]
        if not isinstance(items, list) or len(items) != len(expected):
            raise ValueError("queue Library acquired an extra managed file")
        for item, name in zip(items, sorted(expected)):
            data = expected[name]
            if (not isinstance(item, dict) or set(item) != {"file", "bytes", "ticks", "sha256"}
                    or item["file"] != name or type(item["bytes"]) is not int or item["bytes"] != len(data)
                    or type(item["ticks"]) is not int or not TICK_MIN < item["ticks"] <= TICK_MAX
                    or item["sha256"] != sha256(data).hexdigest()):
                raise ValueError("queue Library stamp bytes or timestamp differ")
        if stage in originals and not _equal(items, originals[stage]):
            raise ValueError("queue canceled, duplicate, receipt or recovery action rewrote Library")
        originals[stage] = items
    if files["catalog-virtual-download-library-final.pnlib"] != files["catalog-virtual-download-library-b.pnlib"]:
        raise ValueError("queue final Library differs after duplicate/recovery")
    if paths["a"].get(1) != paths["b"].get(1):
        raise ValueError("queue B replaced the already saved A path")


def _captures(queue, proof, root):
    rows = queue["captures"]
    fields = {"file", "width", "height", "dpi", "state", "capture", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    surfaces = proof.get("client_surfaces")
    if not isinstance(rows, list) or len(rows) != len(FRAMES) or not isinstance(surfaces, list):
        raise ValueError("queue rendered windows or submitted surfaces are incomplete")
    for row, (name, dimensions) in zip(rows, FRAMES.items()):
        if (not isinstance(row, dict) or set(row) != fields or row["file"] != name
                or row["state"] != "Ready" or row["capture"] != CAPTURE
                or any(type(row[k]) is not int for k in ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                or (row["width"], row["height"]) != dimensions or row["dpi"] != 96
                or row["colors"] < 8 or row["nonblack"] < 100 or row["bright"] < 10
                or row["colors"] > row["sampled"] or not row["bright"] <= row["nonblack"] <= row["sampled"]):
            raise ValueError("queue rendered window observation differs")
        data = (root / name).read_bytes()
        if sha256(data).hexdigest() != row["sha256"] or _png_dimensions(data) != dimensions:
            raise ValueError("queue PNG checksum or geometry differs")
        selected = [s for s in surfaces if isinstance(s, dict) and s.get("name") == name[:-4]]
        expected = dict(name=name[:-4], width=dimensions[0], height=dimensions[1],
                        matched=dimensions[0] * dimensions[1], recovered=False,
                        direct=True, same_owner_capture=True)
        if len(selected) != 1 or not _equal(selected[0], expected):
            raise ValueError("queue image lacks exact owned-client RGB comparison")


def verify_native_receipt(proof, frame_root, *, allow_scoped=False):
    schemas = {"pianino.m1.window.v1"}
    if allow_scoped:
        schemas.add("pianino.catalog-virtual-download.window.v1")
    if (not isinstance(proof, dict) or proof.get("schema") not in schemas
            or proof.get("passed") is not True or proof.get("closed_cleanly") is not True
            or proof.get("physical_input") is not False or proof.get("physical_sound") is not False
            or re.fullmatch(r"[0-9a-f]{40}", str(proof.get("commit", ""))) is None
            or any(re.fullmatch(r"[0-9a-f]{64}", str(proof.get(k, ""))) is None for k in ("exe_sha256", "midi_sha256"))):
        raise ValueError("missing successful exact-source queue window receipt")
    queue = proof.get("catalog_virtual_download")
    fixed = fixed_evidence()
    if (not isinstance(queue, dict) or set(queue) != set(fixed) | {"checks", "captures", "files", "hashes", "stamps", "os_stamps", "launches", "gate_holds", "gate_releases"}
            or any(type(queue[k]) is not type(v) or queue[k] != v for k, v in fixed.items())):
        raise ValueError("queue evidence is incomplete or overclaims acceptance")
    if not _equal(queue["checks"], [dict(step=s, surface=f, metric=m, value=v) for s, f, m, v in EXPECTED]):
        raise ValueError("queue native controller transcript differs")
    if not _equal(queue["hashes"], [dict(step=s, sha256=proof["midi_sha256"]) for s in HASH_STEPS]):
        raise ValueError("queue changed Studio source identity")
    if not _equal(queue["launches"], [dict(stage=s, ci=True, shortcut_profile="extended", fixture_gate=GATE_MODE,
                                          material_delay_ms=0, input_sha256=proof["midi_sha256"])
                                     for s in ("initial", "recovery")]):
        raise ValueError("queue process identity or explicit shortcut profile differs")
    # This mandatory block runs first; its two actual WM_CLOSE receipts must
    # agree with the local counter, including in the focused controller mode.
    exits = proof.get("closed_runs")
    if (not isinstance(exits, list) or len(exits) < 2
            or (proof["schema"] == "pianino.catalog-virtual-download.window.v1" and len(exits) != 2)):
        raise ValueError("queue owned-process exits are missing")
    prior_ms = 0
    for row in exits[:2]:
        if (not isinstance(row, dict) or set(row) != {"ms", "keys", "state", "exit_code"}
                or row["keys"] != "F2,F3,F4" or row["state"] != "Ready"
                or type(row["exit_code"]) is not int or row["exit_code"] != 0
                or type(row["ms"]) is not int or row["ms"] <= prior_ms):
            raise ValueError("queue owned-process exit was not clean")
        prior_ms = row["ms"]
    root = Path(frame_root)
    files = _read_files(queue, root)
    projects = {1: files["catalog-virtual-download-song-a.pianino"], 2: files["catalog-virtual-download-song-b.pianino"]}
    _project(projects[1], 1, files["catalog-virtual-download-source-one.html"])
    _project(projects[2], 2, files["catalog-virtual-download-source-two.html"])
    if projects[1] == projects[2]:
        raise ValueError("two queue source identities collapsed into one project")
    paths = {stage: _library(files[f"catalog-virtual-download-library-{stage}.pnlib"], projects, count)
             for stage, count in (("empty", 0), ("a", 1), ("b", 2), ("final", 2))}
    queues = _queues(files)
    _os_store(queue, files, queues["final"]["Jobs"])
    _gates(queue, queues["final"]["Jobs"])
    _intent(files["catalog-virtual-download-published-intent.bin"], queues["receipt-pending"]["Jobs"][1], projects[2])
    _stamps(queue, files, projects, paths)
    _captures(queue, proof, root)
    return {
        "native_ui_verified": True, "native_checks": len(EXPECTED), "rendered_windows": len(FRAMES),
        "exact_identity_observations": len(HASH_STEPS), "clean_exits": 2,
        "fixture_queue_execution_verified": True, "no_autostart_verified": True,
        "provider_isolation_verified": True, "os_store_unchanged_verified": True,
        "receipt_retry_without_html_verified": True, "timing_is_estimated": True,
        "browser_session_verified": False,
        "fixture_gate_mode": GATE_MODE, "held_attempts": 7, "released_attempts": 5,
        "canceled_attempt_not_released": True, "interrupted_attempt_not_released": True,
        "pause_and_panel_close_verified": True, "cancel_retry_verified": True,
        "receipt_retry_without_refetch_verified": True, "pinned_destination_verified": True,
        "deduplicated_library_verified": True, "corrupt_source_refused": True,
        "restart_waiting_verified": True, "exact_original_attachment_verified": True,
        "studio_preserved": True, "live_network_verified": False,
        "current_user_playlist_verified": False, "physical_input_verified": False,
        "physical_sound_verified": False,
    }


def _text(value):
    data = value.encode("utf-8")
    return struct.pack("<I", len(data)) + data


def _project_fixture(identity, original, document=None):
    source = b"Version: 3.2\n" + (json.dumps(document or _document(identity, original), ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    slug = "one" if identity == 1 else "two"
    name = f"virtual-piano-fixture-vp-{slug}.autoplay".encode()
    data = b"PNPROJ01NOTE" + struct.pack("<4I", 1, len(name), len(source), 0) + sha256(source).digest() + name + source
    return data + sha256(data).digest()


def _library_fixture(projects, count, *, wrong_destination=False):
    data = (b"PNMUSIC5PNMUSIC3" if count else b"PNMUSIC3") + struct.pack("<QII", count + 1, count, 0)
    for identity in range(1, count + 1):
        data += (struct.pack("<QB", identity, 0) + sha256(projects[identity]).digest()
                 + _text(TITLE_A if identity == 1 else TITLE_B) + _text(f"pn-song-{identity}-a1-0.pianino"))
    data += struct.pack("<IQIQ", 0, 2, 1, 1) + _text("Соло")
    members = [2 if wrong_destination else 1] if count else []
    data += struct.pack("<I", len(members)) + b"".join(struct.pack("<Q", member) for member in members) + struct.pack("<Q", 0)
    return data + sha256(data).digest()


def _queue_fixtures():
    result, previous = {}, {}
    for at, (stage, specs) in enumerate(QUEUE_STAGES.items()):
        jobs = []
        for position, (state, attempts, entry, message) in enumerate(specs):
            job = dict(Id=f"{position + 1:064x}", Url="https://virtualpiano.net/music-sheet/fixture-vp-" + ("two" if position % 2 else "one") + "/",
                       Title=TITLE_B if position % 2 else TITLE_A,
                       CollectionId="neon:all" if position % 2 else "neon:1",
                       CollectionName="Вся музыка" if position % 2 else "Соло",
                       State=state, Message=message, EntryId=entry, Attempts=attempts,
                       CreatedUtcTicks=TICK_MIN + 1000 + position,
                       UpdatedUtcTicks=TICK_MIN + 10000 + at)
            old = previous.get(position)
            if old and (stage == "recovered" or all(old[k] == job[k] for k in ("State", "Attempts", "EntryId", "Message"))):
                job["UpdatedUtcTicks"] = old["UpdatedUtcTicks"]
            jobs.append(job)
            previous[position] = job
        result[stage] = dict(Version=2, Provider="virtual-piano", Jobs=jobs)
    return result


def _intent_fixture(job, project, *, published=2, canceled=0):
    data = b"PNCDL002\x02" + _text(job["Id"]) + _text(job["Url"])
    for key in ("Title", "CollectionId", "CollectionName"):
        data += b"\1" + _text(job[key])
    data += _text(r"\\?\c:\queue-probe\music")
    data += struct.pack("<iqQQBI", 2, job["CreatedUtcTicks"], 0, published, canceled, len(project))
    data += sha256(project).digest() + project
    return data + sha256(data).digest()


def _controller_navigation(controller):
    """The canceled OS row is visible first; later VP jobs require scrolling."""
    if re.search(r"^\s*Invoke-VirtualDownload 10[3-9]\s*$", controller, re.MULTILINE):
        raise ValueError("offscreen queue action bypasses owned End navigation")
    ends = list(re.finditer(r"^\s*Send-PianinoKey 0x23\s*$", controller, re.MULTILINE))
    if len(ends) != 3:
        raise ValueError("queue controller must navigate three offscreen VP rows with End")
    previous = 0
    for end, (count, selected, scroll) in zip(ends, ((4, 3, 1), (5, 4, 2), (5, 4, 2))):
        if not re.search(rf"^\s*Wait-VirtualDownloadMetric '[^']+' 2 {count}\s*$", controller[previous:end.start()], re.MULTILINE):
            raise ValueError("End has no actual merged panel row acknowledgement")
        if not re.match(rf"\s*Wait-VirtualDownloadMetric '[^']+' 12 {selected}\s*\n\s*Wait-VirtualDownloadMetric '[^']+' 13 {scroll}\s*\n", controller[end.end():]):
            raise ValueError("End selection and viewport are not acknowledged")
        previous = end.end()
    direct = list(re.finditer(r"^\s*Invoke-VirtualDownload (10[012])\s*$", controller, re.MULTILINE))
    if len(direct) != 10:
        raise ValueError("queue direct row actions differ")
    for selected in direct:
        row = int(selected.group(1)) - 100
        if not re.match(rf"\s*Wait-VirtualDownloadMetric '[^']+' 12 {row}\s*\n", controller[selected.end():]):
            raise ValueError("direct row action has no explicit selection acknowledgement")
    confirmed = re.split(r"^\s*Invoke-VirtualDownload 41\s*$", controller, flags=re.MULTILINE)[1:]
    if len(confirmed) != 6:
        raise ValueError("queue enqueue count differs")
    for block, count in zip(confirmed, (1, 2, 3, 3, 4, 5)):
        first = re.split(r"^\s*(?:Invoke-VirtualDownload|Send-PianinoKey) ", block, maxsplit=1, flags=re.MULTILINE)[0]
        for metric, value in ((74, 0), (65, count), (68, 0), (2, count)):
            if not re.search(rf"^\s*Wait-VirtualDownloadMetric '[^']+' {metric} {value}\s*$", first, re.MULTILINE):
                raise ValueError("enqueue lacks actual settled state, closed draft or merged row acknowledgement")


def self_test():
    # These synthetic envelopes test only the validator. They are never native
    # evidence and are never handed to the Portable package gate.
    controller = Path(__file__).with_name("catalog_virtual_download_window.ps1").read_text(encoding="utf-8")
    calls = re.findall(r"^\s*Wait-VirtualDownload(Metric|Studio) '([^']+)' (\d+) (-?\d+)\s*$", controller, re.MULTILINE)
    assert tuple((s, "catalog" if f == "Metric" else "studio", int(m), int(v)) for f, s, m, v in calls) == EXPECTED
    assert "@('--ci','--extended-keys',$Bank,$Midi)" in controller
    assert controller.count("$child=Start-VirtualDownloadChild '") == 2
    assert "[IO.FileMode]::CreateNew" in controller
    assert "[IO.File]::Move($stagePath,$gate.path)" in controller
    assert "$launch.Environment['PIANINO_CATALOG_MATERIAL_DELAY_MS']='0'" in controller
    assert "$launch.Environment['PIANINO_CATALOG_DOWNLOAD_GATE']=$gates" in controller
    assert re.findall(r"Read-VirtualDownloadOsStamp '([^']+)'", controller) == list(OS_STAMP_STEPS)
    assert "if([IO.File]::Exists($queue)){throw 'VP store was written before the first VP enqueue'}" in controller
    missing_html = controller.split("[IO.File]::Delete($sourceB)", 1)[1].split("[IO.File]::WriteAllBytes($sourceB,$validB)", 1)[0]
    assert "if([IO.File]::Exists($sourceB)){throw 'VP source remains before receipt-only Retry'}" in missing_html
    assert "Invoke-VirtualDownload 16" in missing_html
    assert "Wait-VirtualDownloadMetric 'VP queue receipt retry reaches Complete' 15 2" in missing_html
    assert "if([IO.File]::Exists($sourceB)){throw 'Receipt-only Retry recreated its missing HTML page'}" in missing_html
    releases = re.findall(r"^\s*Release-VirtualDownloadGate '([^']+)' (\d+) (\d+)\s*$", controller, re.MULTILINE)
    assert tuple((s, int(r), int(a)) for s, r, a in releases) == GATE_RELEASES
    held = re.findall(r"^\s*\[void\]\(Assert-VirtualDownloadHeld '([^']+)' (\d+) (\d+)\)\s*$", controller, re.MULTILINE)
    assert tuple((s, int(r), int(a)) for s, r, a in held) == tuple(row for row in GATE_HOLDS if row not in GATE_RELEASES)
    paused = 0
    for started in re.split(r"^\s*Invoke-VirtualDownload 37\s*$", controller, flags=re.MULTILINE)[1:]:
        if "Invoke-VirtualDownload 38" in started:
            before_pause = started.split("Invoke-VirtualDownload 38", 1)[0]
            assert re.search(r"^\s*Wait-VirtualDownloadMetric '[^']+' 15 1\s*$", before_pause, re.MULTILINE)
            paused += 1
    assert paused == 5
    _controller_navigation(controller)
    navigation_failures = 0
    for original, replacement in (
            ("Send-PianinoKey 0x23", ""),
            ("Send-PianinoKey 0x23", "Invoke-VirtualDownload 103"),
            ("Wait-VirtualDownloadMetric 'VP queue recovery reaches five panel rows' 2 5", ""),
            ("Wait-VirtualDownloadMetric 'VP queue first VP job is visibly selected' 12 1", ""),
            ("Wait-VirtualDownloadMetric 'VP queue active duplicate closes its draft' 68 0", "")):
        assert original in controller
        try:
            _controller_navigation(controller.replace(original, replacement, 1))
        except ValueError:
            navigation_failures += 1
        else:
            raise AssertionError("changed queue controller navigation was accepted")
    assert navigation_failures == 5
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        queue = fixed_evidence()
        queue.update(checks=[dict(step=s, surface=f, metric=m, value=v) for s, f, m, v in EXPECTED],
                     captures=[], files=[], hashes=[], stamps=[], os_stamps=[], launches=[], gate_holds=[], gate_releases=[])
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     physical_input=False, physical_sound=False, commit="a" * 40,
                     exe_sha256="b" * 64, midi_sha256="c" * 64,
                     catalog_virtual_download=queue, client_surfaces=[],
                     closed_runs=[dict(ms=ms, keys="F2,F3,F4", state="Ready", exit_code=0)
                                  for ms in (10000, 15000)])
        queue["hashes"] = [dict(step=s, sha256=proof["midi_sha256"]) for s in HASH_STEPS]
        queue["launches"] = [dict(stage=s, ci=True, shortcut_profile="extended", fixture_gate=GATE_MODE,
                                  material_delay_ms=0, input_sha256=proof["midi_sha256"])
                             for s in ("initial", "recovery")]
        crate = Path(__file__).resolve().parents[2] / "crates/neon/src"
        originals = {identity: (crate / f"catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-{slug}.html").read_bytes()
                     for identity, slug in ((1, "one"), (2, "two"))}
        projects = {identity: _project_fixture(identity, original) for identity, original in originals.items()}
        documents = _queue_fixtures()
        os_document = dict(Version=1, Jobs=[dict(
            Id="f" * 64, Url="https://onlinesequencer.net/318701", Title="Fixture Etude & Echo",
            CollectionId="neon:all", CollectionName="Вся музыка", State=4, Message=CANCEL,
            EntryId=None, Attempts=0, CreatedUtcTicks=TICK_MIN + 100, UpdatedUtcTicks=TICK_MIN + 200)])
        os_bytes = (json.dumps(os_document, ensure_ascii=False) + "\n").encode()
        queue["gate_holds"] = [_gate_record(s, r, a, documents["final"]["Jobs"][r]) for s, r, a in GATE_HOLDS]
        queue["gate_releases"] = [_gate_record(s, r, a, documents["final"]["Jobs"][r]) for s, r, a in GATE_RELEASES]
        files = {
            "catalog-virtual-download-search.html": (crate / "catalog_fetch/fixtures/online-sequencer.html").read_bytes(),
            "catalog-virtual-download-source-one.html": originals[1],
            "catalog-virtual-download-source-two.html": originals[2],
            "catalog-virtual-download-search.json": SEARCH,
            "catalog-virtual-download-rejected.html": BROKEN,
            "catalog-virtual-download-song-a.pianino": projects[1],
            "catalog-virtual-download-song-b.pianino": projects[2],
            "catalog-virtual-download-os-baseline.json": os_bytes,
            "catalog-virtual-download-os-final.json": os_bytes,
            "catalog-virtual-download-published-intent.bin": _intent_fixture(documents["receipt-pending"]["Jobs"][1], projects[2]),
        }
        for stage, count in (("empty", 0), ("a", 1), ("b", 2), ("final", 2)):
            files[f"catalog-virtual-download-library-{stage}.pnlib"] = _library_fixture(projects, count)
        for stage, doc in documents.items():
            files[f"catalog-virtual-download-{stage}.json"] = (json.dumps(doc, ensure_ascii=False) + "\n").encode()
        for name in FILE_NAMES:
            (root / name).write_bytes(files[name])
            queue["files"].append(dict(file=name, sha256=sha256(files[name]).hexdigest()))
        for step in OS_STAMP_STEPS:
            queue["os_stamps"].append(dict(step=step, file=dict(
                file="catalog-download-queue.json", bytes=len(os_bytes), ticks=TICK_MIN + 9999,
                sha256=sha256(os_bytes).hexdigest())))
        for step, stage in STAMP_STEPS:
            stamped = {"music.pnlib": files[f"catalog-virtual-download-library-{stage}.pnlib"]}
            for identity in range(1, {"empty": 0, "a": 1, "b": 2}[stage] + 1):
                stamped[f"pn-song-{identity}-a1-0.pianino"] = projects[identity]
            queue["stamps"].append(dict(step=step, files=[dict(file=n, bytes=len(stamped[n]), ticks=TICK_MIN + 9999,
                                                              sha256=sha256(stamped[n]).hexdigest()) for n in sorted(stamped)]))
        for name, (width, height) in FRAMES.items():
            data = _fixture_png(width, height)
            (root / name).write_bytes(data)
            queue["captures"].append(dict(file=name, width=width, height=height, dpi=96, state="Ready", capture=CAPTURE,
                                           sha256=sha256(data).hexdigest(), colors=9, nonblack=101, bright=11, sampled=200))
            proof["client_surfaces"].append(dict(name=name[:-4], width=width, height=height, matched=width * height,
                                                 recovered=False, direct=True, same_owner_capture=True))
        assert verify_native_receipt(proof, root)["native_checks"] == len(EXPECTED)
        failures = navigation_failures

        def rejected(changed, *, scoped=False):
            nonlocal failures
            try:
                verify_native_receipt(changed, root, allow_scoped=scoped)
            except (ValueError, OSError, UnicodeError):
                failures += 1
            else:
                raise AssertionError("changed VP queue evidence was accepted")

        for key in ("physical_audio", "live_network_verified", "current_user_playlist_verified", "browser_session_verified"):
            changed = copy.deepcopy(proof); changed["catalog_virtual_download"][key] = True; rejected(changed)
        for key in ("enqueue_no_autostart", "receipt_retry_without_refetch", "receipt_retry_without_html",
                    "os_store_unchanged", "timing_is_estimated", "restart_waiting_no_autostart", "destination_pinned"):
            changed = copy.deepcopy(proof); changed["catalog_virtual_download"][key] = False; rejected(changed)
        for key in ("checks", "captures", "files", "hashes", "stamps", "os_stamps", "launches", "gate_holds", "gate_releases"):
            changed = copy.deepcopy(proof); changed["catalog_virtual_download"][key].pop(); rejected(changed)
        for field, value in (("metric", True), ("value", True), ("surface", "invented")):
            changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["checks"][0][field] = value; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["launches"][0]["shortcut_profile"] = "default"; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["launches"][0]["fixture_gate"] = "off"; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["launches"][0]["material_delay_ms"] = 1500; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["gate_mode"] = "uncontrolled-delay"; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["gate_releases"].append(queue["gate_holds"][1]); rejected(changed)
        for field, value in (("attempt", 1), ("key_sha256", queue["gate_holds"][1]["key_sha256"]),
                             ("marker_sha256", "0" * 64), ("job_id", "0" * 64)):
            changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["gate_releases"][1][field] = value; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["gate_releases"].reverse(); rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["failure_diagnostics"] = {}; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["stamps"][-1]["files"][0]["ticks"] += 1; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual_download"]["os_stamps"][-1]["file"]["ticks"] += 1; rejected(changed)
        changed = copy.deepcopy(proof); changed["closed_runs"][0]["exit_code"] = 1; rejected(changed)
        changed = copy.deepcopy(proof); changed["closed_runs"].pop(); rejected(changed)
        for field, value in (("matched", 1), ("same_owner_capture", False), ("recovered", True)):
            changed = copy.deepcopy(proof); changed["client_surfaces"][0][field] = value; rejected(changed)
        for schema in ("pianino.catalog.window.v1", "pianino.catalog-material.window.v1", "pianino.catalog-virtual.window.v1",
                       "pianino.catalog-download.window.v1", "pianino.p09.window.v1"):
            changed = copy.deepcopy(proof); changed["schema"] = schema; rejected(changed, scoped=True)
        changed = copy.deepcopy(proof); changed["schema"] = "pianino.catalog-virtual-download.window.v1"; rejected(changed)
        assert verify_native_receipt(changed, root, allow_scoped=True)["fixture_queue_execution_verified"]

        def replaced_many(updates, *, restamp_os=False):
            altered = copy.deepcopy(proof)
            saved = {name: (root / name).read_bytes() for name in updates}
            for name, replacement in updates.items():
                (root / name).write_bytes(replacement)
                for row in altered["catalog_virtual_download"]["files"]:
                    if row["file"] == name:
                        row["sha256"] = sha256(replacement).hexdigest()
            if restamp_os:
                data = updates["catalog-virtual-download-os-baseline.json"]
                for row in altered["catalog_virtual_download"]["os_stamps"]:
                    row["file"].update(bytes=len(data), sha256=sha256(data).hexdigest())
            try:
                rejected(altered)
            finally:
                for name, original in saved.items():
                    (root / name).write_bytes(original)

        def replaced(name, replacement):
            replaced_many({name: replacement})

        for name in ("catalog-virtual-download-source-two.html", "catalog-virtual-download-song-a.pianino",
                     "catalog-virtual-download-published-intent.bin", "catalog-virtual-download-draft.png"):
            path = root / name; original = path.read_bytes(); path.write_bytes(original + b"\0"); rejected(proof); path.write_bytes(original)
        # Valid outer SHA values cannot bless changed providers, destinations,
        # attempts, estimated notation, attached HTML or publication intent.
        for stage, position, field, value in (
                ("receipt-complete", 1, "Attempts", 3), ("receipt-pending", 1, "State", 2),
                ("final", 3, "EntryId", "neon:1"), ("recovered", 3, "Attempts", 3),
                ("failed", 3, "State", 2), ("after-a", 0, "CollectionId", "neon:all"),
                ("waiting", 0, "State", False), ("final", 2, "Id", "1" * 64),
                ("waiting", 0, "Url", "https://onlinesequencer.net/318701")):
            doc = copy.deepcopy(documents[stage]); doc["Jobs"][position][field] = value
            replaced(f"catalog-virtual-download-{stage}.json", json.dumps(doc, ensure_ascii=False).encode())
        for field, value in (("Provider", "online-sequencer"), ("Version", 1), ("Version", True)):
            doc = copy.deepcopy(documents["waiting"]); doc[field] = value
            replaced("catalog-virtual-download-waiting.json", json.dumps(doc, ensure_ascii=False).encode())
        for field, value in (("State", 0), ("Attempts", 1), ("EntryId", "neon:1"),
                             ("Url", "https://virtualpiano.net/music-sheet/fixture-vp-one/"),
                             ("Id", documents["waiting"]["Jobs"][0]["Id"])):
            doc = copy.deepcopy(os_document); doc["Jobs"][0][field] = value
            data = json.dumps(doc, ensure_ascii=False).encode()
            replaced_many({f"catalog-virtual-download-os-{stage}.json": data for stage in ("baseline", "final")}, restamp_os=True)
        replaced("catalog-virtual-download-library-b.pnlib", _library_fixture(projects, 2, wrong_destination=True))
        for kwargs in (dict(published=1), dict(canceled=1)):
            replaced("catalog-virtual-download-published-intent.bin", _intent_fixture(documents["receipt-pending"]["Jobs"][1], projects[2], **kwargs))
        intent = bytearray(files["catalog-virtual-download-published-intent.bin"])
        intent[8] = 1
        intent[-32:] = sha256(intent[:-32]).digest()
        replaced("catalog-virtual-download-published-intent.bin", bytes(intent))
        job = copy.deepcopy(documents["receipt-pending"]["Jobs"][1]); job["Url"] = "https://virtualpiano.net/music-sheet/fixture-vp-one/"
        replaced("catalog-virtual-download-published-intent.bin", _intent_fixture(job, projects[2]))
        for key, value in (("Url", "https://virtualpiano.net/music-sheet/fixture-vp-two/"), ("Sha256", "0" * 64),
                           ("Version", True), ("Provider", "online-sequencer"), ("Data", base64.b64encode(originals[2]).decode())):
            doc = _document(1, originals[1]); doc["PianinoCatalogSource"][key] = value
            replaced("catalog-virtual-download-song-a.pianino", _project_fixture(1, originals[1], doc))
        for key, value in (("Notes", "a"), ("NormalDelayMs", 500), ("DurationMs", 12000), ("TimedNotes", [{}]),
                           ("MidiEvents", [{}])):
            doc = _document(1, originals[1]); doc[key] = value
            replaced("catalog-virtual-download-song-a.pianino", _project_fixture(1, originals[1], doc))
        for key, value in (("Timing", "exact"), ("RawNotation", "a"), ("RequestedUrl", "https://virtualpiano.net/music-sheet/fixture-vp-two/")):
            doc = _document(1, originals[1]); doc["PianinoVirtualPiano"][key] = value
            replaced("catalog-virtual-download-song-a.pianino", _project_fixture(1, originals[1], doc))
        assert verify_native_receipt(proof, root)["native_ui_verified"]
        print(f"CATALOG_VIRTUAL_DOWNLOAD_RECEIPT_SELFTEST_PASS {len(EXPECTED)} checks, {len(FRAMES)} frames, {failures} rejected mutations; validator fixtures only")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", nargs="?", type=Path)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--allow-scoped", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
    elif args.receipt:
        proof = _strict_json(args.receipt.read_bytes().removeprefix(b"\xef\xbb\xbf"))
        print(json.dumps(verify_native_receipt(proof, args.receipt.parent, allow_scoped=args.allow_scoped), ensure_ascii=False, indent=2))
    else:
        parser.error("supply a receipt or --self-test")


if __name__ == "__main__":
    main()
