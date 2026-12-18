#!/usr/bin/env python3
"""Exact tiny-fixture queue UI proof; never live HTTP or playlist acceptance."""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import tempfile

from catalog_material_receipt import ORIGINAL, BROKEN, SOURCE_SHA, source_document, Reader
from catalog_receipt import _equal, _strict_json
from notifications_receipt import _fixture_png, _png_dimensions


# The ordered native transcript is pinned independently of the receipt input.
EXPECTED = (
    ('Queue opens private My Music', 'studio', 190, 1),
    ('Queue opens collection picker', 'studio', 240, 1),
    ('Queue names collection', 'studio', 241, 1),
    ('Queue collection name accepted', 'studio', 241, 0),
    ('Queue has one existing collection', 'studio', 242, 1),
    ('Queue collection starts empty', 'studio', 244, 0),
    ('Queue closes collection picker', 'studio', 240, 0),
    ('Queue returns to Studio', 'studio', 190, 0),
    ('Queue catalog opens explicitly', 'catalog', 0, 1),
    ('Queue initial read finishes', 'catalog', 63, 0),
    ('Queue initial commands settle', 'catalog', 74, 0),
    ('Queue initial profile is available', 'catalog', 64, 1),
    ('Queue initial library is available', 'catalog', 67, 1),
    ('Queue initial owner is stopped', 'catalog', 60, 0),
    ('Queue initial owner has no active job', 'catalog', 61, 0),
    ('Queue initial profile has no jobs', 'catalog', 65, 0),
    ('Queue initial Studio has 83 notes', 'catalog', 34, 83),
    ('Queue initial Studio is clean', 'catalog', 36, 0),
    ('Queue initial Studio is Ready', 'catalog', 37, 0),
    ('Queue initial private preview is absent', 'catalog', 26, -1),
    ('Queue search finishes', 'catalog', 3, 0),
    ('Queue search has two cards', 'catalog', 2, 2),
    ('Queue source A row selection is visible', 'catalog', 12, 0),
    ('Queue selects source A', 'catalog', 39, 318701),
    ('Queue draft opens explicitly', 'catalog', 68, 1),
    ('Queue draft captures source A', 'catalog', 77, 318701),
    ('Queue draft starts at All', 'catalog', 69, 0),
    ('Queue draft selects existing collection', 'catalog', 69, 1),
    ('Queue canceled draft closes', 'catalog', 68, 0),
    ('Queue canceled draft adds no job', 'catalog', 65, 0),
    ('Queue confirmed A captures collection one', 'catalog', 69, 1),
    ('Queue first enqueue settles', 'catalog', 74, 0),
    ('Queue first enqueue publishes one job', 'catalog', 65, 1),
    ('Queue first enqueue closes its draft', 'catalog', 68, 0),
    ('Queue first enqueue reaches panel rows', 'catalog', 2, 1),
    ('Queue first enqueue opens queue tab', 'catalog', 1, 3),
    ('Queue first job waits', 'catalog', 15, 0),
    ('Queue first job has no attempt', 'catalog', 70, 0),
    ('Queue source B row selection is visible', 'catalog', 12, 1),
    ('Queue selects source B', 'catalog', 39, 318702),
    ('Queue B draft captures second source', 'catalog', 77, 318702),
    ('Queue B destination is explicitly All', 'catalog', 69, 0),
    ('Queue second enqueue settles', 'catalog', 74, 0),
    ('Queue second enqueue publishes two jobs', 'catalog', 65, 2),
    ('Queue second enqueue closes its draft', 'catalog', 68, 0),
    ('Queue second enqueue reaches panel rows', 'catalog', 2, 2),
    ('Queue enqueuing does not start owner', 'catalog', 60, 0),
    ('Queue enqueuing does not start worker', 'catalog', 61, 0),
    ('Queue enqueuing publishes no song', 'catalog', 73, 0),
    ('Queue active duplicate selects A row', 'catalog', 12, 0),
    ('Queue active duplicate enqueue settles', 'catalog', 74, 0),
    ('Queue active duplicate keeps two jobs', 'catalog', 65, 2),
    ('Queue active duplicate closes its draft', 'catalog', 68, 0),
    ('Queue active duplicate reaches panel rows', 'catalog', 2, 2),
    ('Queue first Start selects A row', 'catalog', 12, 0),
    ('Queue explicit Start begins A fetch', 'catalog', 62, 1),
    ('Queue A first fetch increments attempt', 'catalog', 70, 1),
    ('Queue A Downloading reaches Pause controls', 'catalog', 15, 1),
    ('Queue Pause stops taking new jobs', 'catalog', 60, 0),
    ('Queue closes panel during acquisition', 'catalog', 0, 0),
    ('Queue closed panel still owns active work', 'catalog', 61, 1),
    ('Queue A completes with panel closed', 'catalog', 72, 1),
    ('Queue paused worker finishes', 'catalog', 61, 0),
    ('Queue closed owner remains paused', 'catalog', 60, 0),
    ('Queue A publishes first library result', 'catalog', 73, 1),
    ('Queue reopen has exact two jobs', 'catalog', 65, 2),
    ('Queue reopen selects completed A row', 'catalog', 12, 0),
    ('Queue A has durable Complete state', 'catalog', 15, 2),
    ('Queue A exposes result song one', 'catalog', 75, 1),
    ('Queue paused list selects Waiting B row', 'catalog', 12, 1),
    ('Queue Pause leaves B Waiting', 'catalog', 15, 0),
    ('Queue Pause leaves B unattempted', 'catalog', 70, 0),
    ('Queue A leaves Studio notes intact', 'catalog', 34, 83),
    ('Queue A never starts Studio audio', 'catalog', 37, 0),
    ('Queue Waiting cancel settles', 'catalog', 74, 0),
    ('Queue Waiting cancellation is durable', 'catalog', 15, 4),
    ('Queue Waiting cancel preserves zero attempts', 'catalog', 70, 0),
    ('Queue Waiting retry settles', 'catalog', 74, 0),
    ('Queue Waiting retry returns to Waiting', 'catalog', 15, 0),
    ('Queue Waiting retry does not fetch', 'catalog', 61, 0),
    ('Queue Waiting retry preserves attempts', 'catalog', 70, 0),
    ('Queue B starts first fetch explicitly', 'catalog', 62, 1),
    ('Queue B first attempt is durable', 'catalog', 70, 1),
    ('Queue B first Downloading reaches Pause controls', 'catalog', 15, 1),
    ('Queue active cancel commands settle', 'catalog', 74, 0),
    ('Queue active cancellation reaches Canceled', 'catalog', 15, 4),
    ('Queue active canceled worker retires', 'catalog', 61, 0),
    ('Queue active cancellation keeps one completion', 'catalog', 72, 1),
    ('Queue active cancellation has no result ID', 'catalog', 75, 0),
    ('Queue active cancellation publishes no song', 'catalog', 73, 1),
    ('Queue canceled Fetch retry settles', 'catalog', 74, 0),
    ('Queue canceled Fetch retry returns Waiting', 'catalog', 15, 0),
    ('Queue B explicit retry starts second fetch', 'catalog', 62, 1),
    ('Queue B retry has second durable attempt', 'catalog', 70, 2),
    ('Queue B retry Downloading reaches Pause controls', 'catalog', 15, 1),
    ('Queue published result waits for receipt', 'catalog', 62, 5),
    ('Queue receipt refusal is visible', 'catalog', 66, 1),
    ('Queue receipt failure reaches panel controls', 'catalog', 4, 1),
    ('Queue receipt refusal stops owner', 'catalog', 60, 0),
    ('Queue receipt has published second result', 'catalog', 73, 2),
    ('Queue receipt keeps job Downloading', 'catalog', 15, 1),
    ('Queue receipt keeps same attempt', 'catalog', 70, 2),
    ('Queue receipt does not invent completion', 'catalog', 72, 1),
    ('Queue receipt does not invent EntryId', 'catalog', 75, 0),
    ('Queue published result rejects late Cancel', 'catalog', 76, 0),
    ('Queue rejected Cancel preserves Downloading', 'catalog', 15, 1),
    ('Queue receipt retry commands settle', 'catalog', 74, 0),
    ('Queue receipt retry reaches Complete', 'catalog', 15, 2),
    ('Queue receipt retry has no active work', 'catalog', 61, 0),
    ('Queue receipt retry exposes song two', 'catalog', 75, 2),
    ('Queue receipt retry never adds an attempt', 'catalog', 70, 2),
    ('Queue receipt retry keeps publication count', 'catalog', 73, 2),
    ('Queue receipt retry has two completions', 'catalog', 72, 2),
    ('Queue receipt retry clears error', 'catalog', 66, 0),
    ('Queue completed duplicate selects original A row', 'catalog', 12, 0),
    ('Queue duplicate draft retains target Set1', 'catalog', 69, 1),
    ('Queue completed source enqueue settles', 'catalog', 74, 0),
    ('Queue completed source creates third job', 'catalog', 65, 3),
    ('Queue completed source closes its draft', 'catalog', 68, 0),
    ('Queue completed source reaches panel rows', 'catalog', 2, 3),
    ('Queue duplicate selects the new third row', 'catalog', 12, 2),
    ('Queue new duplicate job starts Waiting', 'catalog', 15, 0),
    ('Queue duplicate explicitly fetches', 'catalog', 62, 1),
    ('Queue duplicate publishes Downloading to panel', 'catalog', 15, 1),
    ('Queue duplicate completes successfully', 'catalog', 15, 2),
    ('Queue duplicate worker retires', 'catalog', 61, 0),
    ('Queue duplicate resolves existing song one', 'catalog', 75, 1),
    ('Queue duplicate uses one attempt', 'catalog', 70, 1),
    ('Queue duplicate records one save call', 'catalog', 73, 3),
    ('Queue duplicate has three completed jobs', 'catalog', 72, 3),
    ('Queue damaged-source draft selects original B row', 'catalog', 12, 1),
    ('Queue damaged-source draft captures B', 'catalog', 77, 318702),
    ('Queue damaged-source destination stays All', 'catalog', 69, 0),
    ('Queue damaged-source enqueue settles', 'catalog', 74, 0),
    ('Queue damaged-source creates fourth job', 'catalog', 65, 4),
    ('Queue damaged-source closes its draft', 'catalog', 68, 0),
    ('Queue damaged-source reaches four panel rows', 'catalog', 2, 4),
    ('Queue End selects the new fourth row', 'catalog', 12, 3),
    ('Queue End scrolls the fourth row into view', 'catalog', 13, 1),
    ('Queue new fourth row is Waiting before corruption', 'catalog', 15, 0),
    ('Queue new fourth row is unattempted before corruption', 'catalog', 70, 0),
    ('Queue new fourth row has no prior result', 'catalog', 75, 0),
    ('Queue damaged-source starts bounded fetch', 'catalog', 62, 1),
    ('Queue damaged-source has durable first attempt', 'catalog', 70, 1),
    ('Queue damaged-source Downloading reaches Pause controls', 'catalog', 15, 1),
    ('Queue damaged-source becomes Failed', 'catalog', 15, 3),
    ('Queue damaged-source worker retires', 'catalog', 61, 0),
    ('Queue damaged-source failure is visible', 'catalog', 66, 1),
    ('Queue damaged-source records one attempt', 'catalog', 70, 1),
    ('Queue damaged-source has no result', 'catalog', 75, 0),
    ('Queue damaged-source never saves Library', 'catalog', 73, 3),
    ('Queue failed-source retry settles', 'catalog', 74, 0),
    ('Queue failed-source retry waits explicitly', 'catalog', 15, 0),
    ('Queue shutdown scenario reaches Fetch', 'catalog', 62, 1),
    ('Queue shutdown scenario persists second attempt', 'catalog', 70, 2),
    ('Queue recovery read finishes', 'catalog', 63, 0),
    ('Queue recovery commands settle', 'catalog', 74, 0),
    ('Queue recovery retains all four jobs', 'catalog', 65, 4),
    ('Queue recovery reaches four panel rows', 'catalog', 2, 4),
    ('Queue recovery does not start owner', 'catalog', 60, 0),
    ('Queue recovery does not acquire worker', 'catalog', 61, 0),
    ('Queue recovery has three completed jobs', 'catalog', 72, 3),
    ('Queue recovery has no new save call', 'catalog', 73, 0),
    ('Queue recovery End selects fourth row', 'catalog', 12, 3),
    ('Queue recovery End restores visible last row', 'catalog', 13, 1),
    ('Queue recovery turns Downloading into Waiting', 'catalog', 15, 0),
    ('Queue recovery retains second attempt', 'catalog', 70, 2),
    ('Queue recovery has no fabricated result', 'catalog', 75, 0),
    ('Queue recovery preserves Studio notes', 'catalog', 34, 83),
    ('Queue recovery preserves clean Studio', 'catalog', 36, 0),
    ('Queue recovery keeps Studio silent', 'catalog', 37, 0),
    ('Queue recovery creates no private preview', 'catalog', 26, -1),
    ('Queue recovered job starts only explicitly', 'catalog', 62, 1),
    ('Queue resumed Fetch increments third attempt', 'catalog', 70, 3),
    ('Queue recovered job completes', 'catalog', 15, 2),
    ('Queue recovered worker retires', 'catalog', 61, 0),
    ('Queue drained owner stops automatically', 'catalog', 60, 0),
    ('Queue recovered result retains song two', 'catalog', 75, 2),
    ('Queue recovered run has four completions', 'catalog', 72, 4),
    ('Queue recovery records one verified save', 'catalog', 73, 1),
    ('Queue recovery finishes without error', 'catalog', 66, 0),
    ('Queue final Studio still has 83 notes', 'catalog', 34, 83),
    ('Queue final Studio stays clean', 'catalog', 36, 0),
    ('Queue final Studio stays Ready', 'catalog', 37, 0),
)


CAPTURE = "WM_PRINTCLIENT/owned-client; submitted RGB verified"
FRAMES = {
    "catalog-download-draft.png": (880, 520),
    "catalog-download-waiting.png": (880, 520),
    "catalog-download-paused.png": (1040, 640),
    "catalog-download-canceled.png": (880, 520),
    "catalog-download-receipt.png": (1040, 640),
    "catalog-download-failed.png": (880, 520),
    "catalog-download-recovered.png": (880, 520),
}
FILE_NAMES = (
    "catalog-download-search.html", "catalog-download-source-318701.html",
    "catalog-download-source-318702.html", "catalog-download-original.sequence",
    "catalog-download-library-empty.pnlib", "catalog-download-waiting.json",
    "catalog-download-after-a.json", "catalog-download-library-a.pnlib",
    "catalog-download-song-a.pianino", "catalog-download-waiting-canceled.json",
    "catalog-download-waiting-retried.json", "catalog-download-fetch-canceled.json",
    "catalog-download-receipt-pending.json", "catalog-download-published-intent.bin",
    "catalog-download-library-b.pnlib", "catalog-download-song-b.pianino",
    "catalog-download-receipt-complete.json", "catalog-download-duplicate-complete.json",
    "catalog-download-rejected.sequence", "catalog-download-failed.json",
    "catalog-download-before-close.json", "catalog-download-after-close.json",
    "catalog-download-recovered.json", "catalog-download-final.json",
    "catalog-download-library-final.pnlib",
)
FIXTURE_HASHES = {
    "catalog-download-search.html": "049ef356ceec3fbf5b6a35b6ca888e7c616dbb3ed9ede96eab7ca09c9abb688e",
    "catalog-download-source-318701.html": "da58fb5d95461952f6a61723243d2ecc11cbcae4e7b0808821b9d4c69211e386",
    "catalog-download-source-318702.html": "0f0351484e7111740d3ee42c9c3284597c4b507804dd4eea7200986ce6d645df",
}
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
TITLE_A, TITLE_B = "Fixture Etude & Echo", "Fixture No Metrics"
WAIT, RETRY, FETCH, DONE, CANCEL = (
    "Ожидает загрузки", "Ожидает повторной загрузки", "Загрузка композиции",
    "Готово", "Отменено",
)
RECOVER = "Продолжение после перезапуска"
FAIL = "Оборванный файл .sequence. Байт 2."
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
        "schema": "pianino.catalog-download.native.v1", "fixture_download_queue": True,
        "gate_mode": GATE_MODE,
        "physical_input": False, "physical_sound": False, "physical_game": False,
        "physical_audio": False, "live_network_verified": False,
        "current_user_playlist_verified": False,
        "enqueue_no_autostart": True, "pause_finishes_current": True,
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
    if files["catalog-download-original.sequence"] != ORIGINAL or files["catalog-download-rejected.sequence"] != BROKEN:
        raise ValueError("queue source fixtures differ")
    return files


def _document(identity):
    result = source_document()
    result["MidiSourceName"] = f"online-sequencer-{identity}.sequence"
    result["PianinoCatalogSource"]["Url"] = f"https://onlinesequencer.net/{identity}"
    return result


def _project(data, identity):
    if (not 92 <= len(data) <= 16384 or data[:12] != b"PNPROJ01NOTE"
            or sha256(data[:-32]).digest() != data[-32:]):
        raise ValueError("queue project envelope or checksum differs")
    version, name_len, source_len, edits = struct.unpack_from("<4I", data, 12)
    name = f"online-sequencer-{identity}.autoplay".encode()
    if ((version, name_len, edits) != (1, len(name), 0)
            or 60 + name_len + source_len + 32 != len(data) or data[60:60 + name_len] != name):
        raise ValueError("queue project captured identity or edits differ")
    source = data[60 + name_len:-32]
    if sha256(source).digest() != data[28:60] or not source.startswith(b"Version: 3.2\n"):
        raise ValueError("queue source envelope differs")
    if not _equal(_strict_json(source[len(b"Version: 3.2\n"):]), _document(identity)):
        raise ValueError("queue native events, keyboard projection or original attachment differ")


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
        doc = _strict_json(files[f"catalog-download-{stage}.json"])
        if not isinstance(doc, dict) or set(doc) != {"Version", "Jobs"} or type(doc["Version"]) is not int or doc["Version"] != 1:
            raise ValueError("queue legacy document schema differs")
        if not isinstance(doc["Jobs"], list) or len(doc["Jobs"]) != len(specs):
            raise ValueError(f"queue job count differs at {stage}")
        for position, (job, spec) in enumerate(zip(doc["Jobs"], specs)):
            if not isinstance(job, dict) or set(job) != JOB_KEYS:
                raise ValueError("queue job fields differ")
            if (re.fullmatch(r"[0-9a-f]{64}", str(job["Id"])) is None
                    or any(type(job[key]) is not int or not TICK_MIN < job[key] <= TICK_MAX
                           for key in ("CreatedUtcTicks", "UpdatedUtcTicks"))
                    or job["UpdatedUtcTicks"] < job["CreatedUtcTicks"]):
                raise ValueError("queue job identity or timestamp differs")
            expected_immutable = dict(
                Id=job["Id"], Url=f"https://onlinesequencer.net/{318701 + position % 2}",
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
    if files["catalog-download-before-close.json"] != files["catalog-download-after-close.json"]:
        raise ValueError("process shutdown relabeled or finished an interrupted Fetch")
    return result


def _intent(data, job, project):
    if not 128 <= len(data) <= 65536 or data[:8] != b"PNCDL001" or sha256(data[:-32]).digest() != data[-32:]:
        raise ValueError("queue prepared publication journal checksum differs")
    r = Reader(data[:-32])
    r.take(8)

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

    values = dict(Id=text(64), Url=text(128), Title=optional(8192),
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
        expected = {"music.pnlib": files[f"catalog-download-library-{stage}.pnlib"]}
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
    if files["catalog-download-library-final.pnlib"] != files["catalog-download-library-b.pnlib"]:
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
        schemas.add("pianino.catalog-download.window.v1")
    if (not isinstance(proof, dict) or proof.get("schema") not in schemas
            or proof.get("passed") is not True or proof.get("closed_cleanly") is not True
            or proof.get("physical_input") is not False or proof.get("physical_sound") is not False
            or re.fullmatch(r"[0-9a-f]{40}", str(proof.get("commit", ""))) is None
            or any(re.fullmatch(r"[0-9a-f]{64}", str(proof.get(k, ""))) is None for k in ("exe_sha256", "midi_sha256"))):
        raise ValueError("missing successful exact-source queue window receipt")
    queue = proof.get("catalog_download")
    fixed = fixed_evidence()
    if (not isinstance(queue, dict) or set(queue) != set(fixed) | {"checks", "captures", "files", "hashes", "stamps", "launches", "gate_holds", "gate_releases"}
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
            or (proof["schema"] == "pianino.catalog-download.window.v1" and len(exits) != 2)):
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
    projects = {1: files["catalog-download-song-a.pianino"], 2: files["catalog-download-song-b.pianino"]}
    _project(projects[1], 318701)
    _project(projects[2], 318702)
    if projects[1] == projects[2]:
        raise ValueError("two queue source identities collapsed into one project")
    paths = {stage: _library(files[f"catalog-download-library-{stage}.pnlib"], projects, count)
             for stage, count in (("empty", 0), ("a", 1), ("b", 2), ("final", 2))}
    queues = _queues(files)
    _gates(queue, queues["final"]["Jobs"])
    _intent(files["catalog-download-published-intent.bin"], queues["receipt-pending"]["Jobs"][1], projects[2])
    _stamps(queue, files, projects, paths)
    _captures(queue, proof, root)
    return {
        "native_ui_verified": True, "native_checks": len(EXPECTED), "rendered_windows": len(FRAMES),
        "exact_identity_observations": len(HASH_STEPS), "clean_exits": 2,
        "fixture_queue_execution_verified": True, "no_autostart_verified": True,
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


def _project_fixture(identity, document=None):
    source = b"Version: 3.2\n" + (json.dumps(document or _document(identity), ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    name = f"online-sequencer-{identity}.autoplay".encode()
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
            job = dict(Id=f"{position + 1:064x}", Url=f"https://onlinesequencer.net/{318701 + position % 2}",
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
        result[stage] = dict(Version=1, Jobs=jobs)
    return result


def _intent_fixture(job, project, *, published=2, canceled=0):
    data = b"PNCDL001" + _text(job["Id"]) + _text(job["Url"])
    for key in ("Title", "CollectionId", "CollectionName"):
        data += b"\1" + _text(job[key])
    data += _text(r"\\?\c:\queue-probe\music")
    data += struct.pack("<iqQQBI", 2, job["CreatedUtcTicks"], 0, published, canceled, len(project))
    data += sha256(project).digest() + project
    return data + sha256(data).digest()


def _controller_navigation(controller):
    """Keep the fourth-row proof on the actual viewport/keyboard path."""
    if re.search(r"^\s*Invoke-Download 103\s*$", controller, re.MULTILINE):
        raise ValueError("offscreen fourth-row action bypasses owned End navigation")
    ends = list(re.finditer(r"^\s*Send-PianinoKey 0x23\s*$", controller, re.MULTILINE))
    if len(ends) != 2:
        raise ValueError("queue controller must navigate both fourth rows with End")
    previous = 0
    for end in ends:
        if not re.search(r"^\s*Wait-DownloadMetric '[^']+' 2 4\s*$", controller[previous:end.start()], re.MULTILINE):
            raise ValueError("End has no actual four-row panel acknowledgement")
        if not re.match(r"\s*Wait-DownloadMetric '[^']+' 12 3\s*\n\s*Wait-DownloadMetric '[^']+' 13 1\s*\n", controller[end.end():]):
            raise ValueError("End selection and viewport are not acknowledged")
        previous = end.end()
    direct = list(re.finditer(r"^\s*Invoke-Download (10[012])\s*$", controller, re.MULTILINE))
    if len(direct) != 9:
        raise ValueError("queue direct row actions differ")
    for selected in direct:
        row = int(selected.group(1)) - 100
        if not re.match(rf"\s*Wait-DownloadMetric '[^']+' 12 {row}\s*\n", controller[selected.end():]):
            raise ValueError("direct row action has no explicit selection acknowledgement")
    confirmed = re.split(r"^\s*Invoke-Download 41\s*$", controller, flags=re.MULTILINE)[1:]
    if len(confirmed) != 5 or any(not re.search(r"^\s*Wait-DownloadMetric '[^']+' 68 0\s*$", block, re.MULTILINE)
                                   for block in confirmed):
        raise ValueError("queue enqueue acknowledgement does not close its draft")


def self_test():
    # Synthetic envelopes and PNGs below exercise only this validator. They
    # are never emitted as native evidence or fed to the Portable packager.
    controller = Path(__file__).with_name("catalog_download_window.ps1").read_text(encoding="utf-8")
    calls = re.findall(r"^\s*Wait-Download(Metric|Studio) '([^']+)' (\d+) (-?\d+)\s*$", controller, re.MULTILINE)
    assert tuple((s, "catalog" if f == "Metric" else "studio", int(m), int(v)) for f, s, m, v in calls) == EXPECTED
    assert "@('--ci','--extended-keys',$Bank,$Midi)" in controller
    assert controller.count("$child=Start-DownloadChild '") == 2
    assert "[IO.FileMode]::CreateNew" in controller
    assert "[IO.File]::Move($stagePath,$gate.path)" in controller
    assert "$launch.Environment['PIANINO_CATALOG_MATERIAL_DELAY_MS']='0'" in controller
    releases = re.findall(r"^\s*Release-DownloadGate '([^']+)' (\d+) (\d+)\s*$", controller, re.MULTILINE)
    assert tuple((s, int(r), int(a)) for s, r, a in releases) == GATE_RELEASES
    held = re.findall(r"^\s*\[void\]\(Assert-DownloadHeld '([^']+)' (\d+) (\d+)\)\s*$", controller, re.MULTILINE)
    assert tuple((s, int(r), int(a)) for s, r, a in held) == tuple(row for row in GATE_HOLDS if row not in GATE_RELEASES)
    paused = 0
    for started in re.split(r"^\s*Invoke-Download 37\s*$", controller, flags=re.MULTILINE)[1:]:
        if "Invoke-Download 38" in started:
            before_pause = started.split("Invoke-Download 38", 1)[0]
            assert re.search(r"^\s*Wait-DownloadMetric '[^']+' 15 1\s*$", before_pause, re.MULTILINE)
            paused += 1
    assert paused == 5
    _controller_navigation(controller)
    navigation_failures = 0
    for original, replacement in (
            ("Send-PianinoKey 0x23", ""),
            ("Send-PianinoKey 0x23", "Invoke-Download 103"),
            ("Wait-DownloadMetric 'Queue recovery reaches four panel rows' 2 4", ""),
            ("Wait-DownloadMetric 'Queue duplicate selects the new third row' 12 2", ""),
            ("Wait-DownloadMetric 'Queue active duplicate closes its draft' 68 0", "")):
        try:
            _controller_navigation(controller.replace(original, replacement, 1))
        except ValueError:
            navigation_failures += 1
        else:
            raise AssertionError("changed queue controller navigation was accepted")
    assert navigation_failures == 5
    assert sha256(ORIGINAL).hexdigest() == SOURCE_SHA
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        queue = fixed_evidence()
        queue.update(checks=[dict(step=s, surface=f, metric=m, value=v) for s, f, m, v in EXPECTED],
                     captures=[], files=[], hashes=[], stamps=[], launches=[], gate_holds=[], gate_releases=[])
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     physical_input=False, physical_sound=False, commit="a" * 40,
                     exe_sha256="b" * 64, midi_sha256="c" * 64,
                     catalog_download=queue, client_surfaces=[],
                     closed_runs=[dict(ms=ms, keys="F2,F3,F4", state="Ready", exit_code=0)
                                  for ms in (10000, 15000)])
        queue["hashes"] = [dict(step=s, sha256=proof["midi_sha256"]) for s in HASH_STEPS]
        queue["launches"] = [dict(stage=s, ci=True, shortcut_profile="extended", fixture_gate=GATE_MODE,
                                  material_delay_ms=0, input_sha256=proof["midi_sha256"])
                             for s in ("initial", "recovery")]
        projects = {1: _project_fixture(318701), 2: _project_fixture(318702)}
        documents = _queue_fixtures()
        queue["gate_holds"] = [_gate_record(s, r, a, documents["final"]["Jobs"][r]) for s, r, a in GATE_HOLDS]
        queue["gate_releases"] = [_gate_record(s, r, a, documents["final"]["Jobs"][r]) for s, r, a in GATE_RELEASES]
        crate = Path(__file__).resolve().parents[2] / "crates/neon/src"
        files = {
            "catalog-download-search.html": (crate / "catalog_fetch/fixtures/online-sequencer.html").read_bytes(),
            "catalog-download-source-318701.html": (crate / "catalog_material/fixtures/online-sequencer-318701.html").read_bytes(),
            "catalog-download-source-318702.html": (crate / "catalog_material/fixtures/online-sequencer-318702.html").read_bytes(),
            "catalog-download-original.sequence": ORIGINAL,
            "catalog-download-rejected.sequence": BROKEN,
            "catalog-download-song-a.pianino": projects[1],
            "catalog-download-song-b.pianino": projects[2],
            "catalog-download-published-intent.bin": _intent_fixture(documents["receipt-pending"]["Jobs"][1], projects[2]),
        }
        for stage, count in (("empty", 0), ("a", 1), ("b", 2), ("final", 2)):
            files[f"catalog-download-library-{stage}.pnlib"] = _library_fixture(projects, count)
        for stage, doc in documents.items():
            files[f"catalog-download-{stage}.json"] = (json.dumps(doc, ensure_ascii=False) + "\n").encode()
        for name in FILE_NAMES:
            (root / name).write_bytes(files[name])
            queue["files"].append(dict(file=name, sha256=sha256(files[name]).hexdigest()))
        for step, stage in STAMP_STEPS:
            stamped = {"music.pnlib": files[f"catalog-download-library-{stage}.pnlib"]}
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
                raise AssertionError("changed queue evidence was accepted")

        for key in ("physical_audio", "live_network_verified", "current_user_playlist_verified"):
            changed = copy.deepcopy(proof); changed["catalog_download"][key] = True; rejected(changed)
        for key in ("enqueue_no_autostart", "receipt_retry_without_refetch", "restart_waiting_no_autostart", "destination_pinned"):
            changed = copy.deepcopy(proof); changed["catalog_download"][key] = False; rejected(changed)
        for key in ("checks", "captures", "files", "hashes", "stamps", "launches", "gate_holds", "gate_releases"):
            changed = copy.deepcopy(proof); changed["catalog_download"][key].pop(); rejected(changed)
        for field, value in (("metric", True), ("value", True), ("surface", "invented")):
            changed = copy.deepcopy(proof); changed["catalog_download"]["checks"][0][field] = value; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["launches"][0]["shortcut_profile"] = "default"; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["launches"][0]["fixture_gate"] = "off"; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["launches"][0]["material_delay_ms"] = 1500; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["gate_mode"] = "uncontrolled-delay"; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["gate_releases"].append(queue["gate_holds"][1]); rejected(changed)
        for field, value in (("attempt", 1), ("key_sha256", queue["gate_holds"][1]["key_sha256"]),
                             ("marker_sha256", "0" * 64), ("job_id", "0" * 64)):
            changed = copy.deepcopy(proof); changed["catalog_download"]["gate_releases"][1][field] = value; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["gate_releases"].reverse(); rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["failure_diagnostics"] = {}; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_download"]["stamps"][-1]["files"][0]["ticks"] += 1; rejected(changed)
        changed = copy.deepcopy(proof); changed["closed_runs"][0]["exit_code"] = 1; rejected(changed)
        changed = copy.deepcopy(proof); changed["closed_runs"].pop(); rejected(changed)
        for field, value in (("matched", 1), ("same_owner_capture", False), ("recovered", True)):
            changed = copy.deepcopy(proof); changed["client_surfaces"][0][field] = value; rejected(changed)
        for schema in ("pianino.catalog.window.v1", "pianino.catalog-material.window.v1", "pianino.p09.window.v1"):
            changed = copy.deepcopy(proof); changed["schema"] = schema; rejected(changed, scoped=True)
        changed = copy.deepcopy(proof); changed["schema"] = "pianino.catalog-download.window.v1"; rejected(changed)
        assert verify_native_receipt(changed, root, allow_scoped=True)["fixture_queue_execution_verified"]

        def replaced(name, replacement):
            altered = copy.deepcopy(proof)
            path = root / name
            original = path.read_bytes()
            path.write_bytes(replacement)
            for row in altered["catalog_download"]["files"]:
                if row["file"] == name:
                    row["sha256"] = sha256(replacement).hexdigest()
            try:
                rejected(altered)
            finally:
                path.write_bytes(original)

        for name in ("catalog-download-original.sequence", "catalog-download-song-a.pianino",
                     "catalog-download-published-intent.bin", "catalog-download-draft.png"):
            path = root / name; original = path.read_bytes(); path.write_bytes(original + b"\0"); rejected(proof); path.write_bytes(original)
        # Recomputing outer hashes never blesses a changed semantic transaction.
        for stage, position, field, value in (
                ("receipt-complete", 1, "Attempts", 3), ("receipt-pending", 1, "State", 2),
                ("final", 3, "EntryId", "neon:1"), ("recovered", 3, "Attempts", 3),
                ("failed", 3, "State", 2), ("after-a", 0, "CollectionId", "neon:all"),
                ("waiting", 0, "State", False), ("final", 2, "Id", "1" * 64)):
            doc = copy.deepcopy(documents[stage]); doc["Jobs"][position][field] = value
            replaced(f"catalog-download-{stage}.json", json.dumps(doc, ensure_ascii=False).encode())
        replaced("catalog-download-library-b.pnlib", _library_fixture(projects, 2, wrong_destination=True))
        replaced("catalog-download-published-intent.bin", _intent_fixture(documents["receipt-pending"]["Jobs"][1], projects[2], published=1))
        replaced("catalog-download-published-intent.bin", _intent_fixture(documents["receipt-pending"]["Jobs"][1], projects[2], canceled=1))
        for key, value in (("Url", "https://onlinesequencer.net/318702"), ("Sha256", "0" * 64), ("Version", True)):
            doc = _document(318701); doc["PianinoCatalogSource"][key] = value
            replaced("catalog-download-song-a.pianino", _project_fixture(318701, doc))
        doc = _document(318701); doc["MidiEvents"][0]["Data1"] = 60
        replaced("catalog-download-song-a.pianino", _project_fixture(318701, doc))
        assert verify_native_receipt(proof, root)["native_ui_verified"]
        print(f"CATALOG_DOWNLOAD_RECEIPT_SELFTEST_PASS {len(EXPECTED)} checks, {len(FRAMES)} frames, {failures} rejected mutations; validator fixtures only")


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
