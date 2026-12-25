"""Synthetic metadata and real pure-parser controls; no Win32/native PASS."""
import copy
from hashlib import sha256
from pathlib import Path
import struct
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
for folder in ("t34_htrace", "t34_symbols"):
    sys.path.insert(0, str(ROOT / "rust/progress" / folder))

import disk_identity as disk
import observation_receipt as receipt
from module_identity import parse_mapped
from symbol_receipt import canonical
from test_disk_identity import BASE, SIZE, PATH, TARGET_PATH, Files, disk_fixture, imagebase_fixture


def descriptors(buffers):
    return [{"rva": rva, "bytes": len(raw), "sha256": sha256(raw).hexdigest()} for rva, raw in buffers]


def parsed_fragments(read, size):
    buffers = []
    def get(rva, count):
        raw = read(rva, count)
        buffers.append((rva, raw))
        return raw
    return parse_mapped(get, size), buffers


def comparison_fixture():
    raw, module = imagebase_fixture()
    module["path"] = PATH
    pe = disk.FilePe(lambda offset, count: bytes(raw[offset:offset + count]), len(raw))
    before, disk_buffers = parsed_fragments(pe.rva, pe.image_size)
    memory = bytearray(SIZE)
    memory[:0x400], memory[0x1000:0x2000] = raw[:0x400], raw[0x400:0x1400]
    struct.pack_into("<Q", memory, pe.imagebase_rva, module["base"])
    after, mapped_buffers = parsed_fragments(lambda rva, count: bytes(memory[rva:rva + count]), SIZE)
    assert after == {k: module[k] for k in disk.METADATA_KEYS}
    pairs, total_bytes, total_spans = [], 0, 0
    for (rva, left), (other, right) in zip(disk_buffers, mapped_buffers):
        assert rva == other and len(left) == len(right)
        positions = [i for i, (a, b) in enumerate(zip(left, right)) if a != b]
        spans = []
        for pos in positions:
            if spans and spans[-1][0] + spans[-1][1] == pos:
                spans[-1] = (spans[-1][0], spans[-1][1] + 1)
            else:
                spans.append((pos, 1))
        pairs.append(dict(rva=rva, bytes=len(left), disk_sha256=sha256(left).hexdigest(),
                          mapped_sha256=sha256(right).hexdigest(), differing_bytes=len(positions),
                          spans=[dict(offset=start, bytes=count, disk_hex=left[start:start + count].hex(),
                                      mapped_hex=right[start:start + count].hex()) for start, count in spans]))
        total_bytes += len(positions)
        total_spans += len(spans)
    transformed = pe.imagebase_comparison(module["base"])
    value = dict(status="complete", reason=None, disk_fragments=descriptors(disk_buffers),
                 mapped_fragments=descriptors(mapped_buffers), fresh_mapped_metadata=after,
                 pairs=pairs, diff_bytes=total_bytes, diff_spans=total_spans, diff_exhaustive=True,
                 mapped_read_passes=2, metadata_read_calls=len(disk_buffers) + 2 * len(mapped_buffers) + 2,
                 metadata_read_bytes=sum(len(raw) for _, raw in disk_buffers) + 2 * sum(len(raw) for _, raw in mapped_buffers) + 16,
                 imagebase=dict(disk_field_rva=pe.imagebase_rva, mapped_field_rva=pe.imagebase_rva,
                     field_bytes=8, disk_preferred_base=pe.preferred_base, disk_bytes_le=pe.imagebase_bytes.hex(),
                     mapped_address=module["base"] + pe.imagebase_rva,
                     mapped_bytes_le=[struct.pack("<Q", module["base"]).hex()] * 2,
                     mapped_values=[module["base"]] * 2, equal_values=True, equals_module_base=True,
                     same_field_rva=True, comparison_metadata=transformed,
                     comparison_matches_mapped=transformed == after, comparison_error=None))
    return raw, module, before, value


def held_attempt(index):
    raw, module = disk_fixture()
    module["base"] += index * SIZE * 2
    api = Files(raw)
    held = disk.hold_image(api, module, lambda: None, disk.Budget())
    record = copy.deepcopy(held.record)
    held.close()
    assert api.closed == [77]
    return dict(index=index, request_id=disk.request_id(module), module=module, status="held", stage="stable-file",
                error=None, probe_error=None, handle_open=True, file_before=copy.deepcopy(record["file"]),
                file_after=copy.deepcopy(record["file"]), file_sha256=record["file_sha256"],
                file_sha256_after=record["file_sha256"], disk_metadata=record["disk_metadata"],
                mapped_metadata={k: module[k] for k in disk.METADATA_KEYS}, held_record=record, comparison=None)


def refused_attempt(index=0):
    raw, module, before, comparison = comparison_fixture()
    module["base"] += index * SIZE * 2
    # This fixture's direct read values and ImageBase comparison describe BASE.
    # Keep the refusal fixture first; later held/fatal modules use other bases.
    assert index == 0
    snapshot = Files(raw).snapshot(77)
    digest = sha256(raw).hexdigest()
    return dict(index=index, request_id=disk.request_id(module), module=module, status="refused", stage="correspondence",
                error=copy.deepcopy(receipt.REFUSAL), probe_error=None, handle_open=True,
                file_before=copy.deepcopy(snapshot), file_after=copy.deepcopy(snapshot),
                file_sha256=digest, file_sha256_after=digest, disk_metadata=before,
                mapped_metadata={k: module[k] for k in disk.METADATA_KEYS}, held_record=None, comparison=comparison)


def abort_attempt(index=0, *, opened=False):
    module = held_attempt(index)["module"]
    return dict(index=index, request_id=disk.request_id(module), module=module, status="aborted", stage="open",
                error={"type": "ValueError", "message": "synthetic owned guard failed"}, probe_error=None,
                handle_open=opened, file_before=None, file_after=None, file_sha256=None, file_sha256_after=None,
                disk_metadata=None, mapped_metadata={k: module[k] for k in disk.METADATA_KEYS},
                held_record=None, comparison=None)


def journal_fixture(attempts=None, *, remaining=0):
    attempts = [held_attempt(0)] if attempts is None else copy.deepcopy(attempts)
    modules = [a["module"] for a in attempts]
    modules.extend(held_attempt(i)["module"] for i in range(len(attempts), len(attempts) + remaining))
    wanted, refs = [], []
    for module in modules:
        key = disk.request_id(module)
        wanted.append(dict(id=key, base=module["base"], size=module["size"],
                           pdb={k: module["codeview"][k] for k in ("guid", "age", "pdb_name")},
                           pcs=[module["base"] + 16, module["base"] + 20]))
        refs.extend({"request_id": key, "pc": pc} for pc in wanted[-1]["pcs"])
    target = {"path": TARGET_PATH, "sha256": disk.EXE_SHA}
    terminal = dict(ordinal=12, phase="detach", file="12-detach.raw", bytes=374, sha256="1" * 64)
    sidecar = dict(bytes=4096, sha256="2" * 64)
    plan = dict(pid=30, capture_nonce="3" * 32, exe_sha256=disk.EXE_SHA, owned_target_image=target,
                requests=wanted, references=refs, modules=modules, terminal_frame=terminal, terminal_sidecar=sidecar)
    header = dict(proof_commit="4" * 40, product_commit=receipt.PRODUCT, run_id=50001, run_attempt=1,
                  worker_pid=20, supervisor_pid=10, pid=30, capture_nonce=plan["capture_nonce"],
                  exe_sha256=disk.EXE_SHA, owned_target_image=target, source_sha256="5" * 64,
                  resources_completed_ns=1000, resource_anchor_sha256="6" * 64,
                  terminal_frame=terminal, terminal_sidecar=sidecar)
    held = [a["held_record"] for a in attempts if a["status"] == "held"]
    context = dict(header=header, terminal_identity_ns=60000, qd_completed_ns=70000, target_exit_ns=80000,
                   held_records_sha256=sha256(canonical(held)).hexdigest())
    rows = []
    def emit(event, timestamp, **values):
        rows.append(dict(event=event, ordinal=len(rows) + 1, monotonic_ns=timestamp, **copy.deepcopy(values)))
    emit("start", 1000, schema=receipt.SCHEMA, context=header, limits=receipt.LIMITS)
    instant = 2000
    for attempt in attempts:
        emit("attempt", instant, **attempt)
        instant += 1000
        if attempt["status"] != "held" and attempt["handle_open"]:
            emit("release", instant, index=attempt["index"], request_id=attempt["request_id"],
                 success=True, error=None, phase="refusal-cleanup")
            instant += 1000
    fatals = [a for a in attempts if a["status"] == "aborted"]
    emit("collection-finished", 50000, attempted=len(attempts), held=len(held),
         refused=sum(a["status"] == "refused" for a in attempts),
         aborted=sum(a["status"] == "aborted" for a in attempts), remaining=remaining,
         error=(fatals[0]["probe_error"] or fatals[0]["error"]) if fatals else None)
    for attempt in reversed(attempts):
        if attempt["status"] == "held":
            emit("release", 90000, index=attempt["index"], request_id=attempt["request_id"],
                 success=True, error=None, phase="held-cleanup")
    emit("end", 100000, handles_closed=True, release_count=sum(a["handle_open"] for a in attempts))
    return rows, plan, context


def renumber(rows):
    for ordinal, row in enumerate(rows, 1):
        row["ordinal"] = ordinal


def producer_fixture(mode="refused"):
    """Run the actual collector functions over an independently stored image."""
    raw, module = imagebase_fixture()
    module["path"] = PATH
    if mode == "diff-bound":
        record = raw[0x500:0x500 + 24] + b"C:\\" + b"A" * 300 + b"\\system.pdb\0"
        raw[0x500:0x500 + len(record)] = record
        struct.pack_into("<I", raw, 0x400 + 16, len(record))
    memory = bytearray(SIZE)
    memory[:0x400], memory[0x1000:0x2000] = raw[:0x400], raw[0x400:0x1400]
    struct.pack_into("<Q", memory, 0x98 + 24, BASE)
    # The refusal contract now exercises an additional raw optional-header
    # difference, which the separately named system ImageBase variant forbids.
    memory[0x98 + 40] ^= 1
    if mode == "layout":
        size = struct.unpack_from("<I", memory, 0x1000 + 16)[0]
        memory[0x1200:0x1200 + size] = memory[0x1100:0x1100 + size]
        struct.pack_into("<I", memory, 0x1000 + 20, 0x1200)
    elif mode == "diff-bound":
        memory[0x1100 + 27:0x1100 + 327] = b"B" * 300
    module.update(parse_mapped(lambda rva, count: bytes(memory[rva:rva + count]), SIZE))
    if mode == "fresh-drift":
        struct.pack_into("<I", memory, 0x98 + 64, module["pe"]["checksum"] + 1)

    class ObservedFiles(Files):
        def __init__(self):
            super().__init__(raw)
            self.fail_disk_at = None
            self.mapped_calls = 0

        def read(self, handle, offset, count):
            if self.fail_disk_at == len(self.reads) + 1:
                raise ValueError("synthetic fresh disk read failed")
            return super().read(handle, offset, count)

        def read_metadata(self, base, size, rva, count):
            assert base == BASE and size == SIZE
            self.mapped_calls += 1
            if mode == "second-pass" and self.mapped_calls == 6:
                raise ValueError("synthetic second mapped read failed")
            return bytes(memory[rva:rva + count])

        def read_imagebase(self, base, rva):
            self.memory_reads.append((base + rva, 8))
            return bytes(memory[rva:rva + 8])

    api = ObservedFiles()
    events = []
    def observe(event, fields):
        if event == "attempt":
            assert not api.closed, "attempt must be retained before closing the handle"
        elif event == "release":
            assert api.closed == [77], "release must be retained after the actual close"
        value = dict(index=0, request_id=disk.request_id(module), **copy.deepcopy(fields))
        if event == "attempt":
            value["module"] = copy.deepcopy(module)
        events.append((event, value))
    original = disk.observe_difference
    def start(*args, **kwargs):
        if mode in ("disk-zero", "disk-prefix"):
            api.fail_disk_at = len(api.reads) + (1 if mode == "disk-zero" else 3)
        return original(*args, **kwargs)
    with patch.object(disk, "observe_difference", start):
        try:
            disk.hold_image(api, module, lambda: None, disk.Budget(), observe=observe,
                            metadata_budget=disk.MetadataBudget())
        except ValueError:
            pass
        else:
            raise AssertionError("the mismatched system image must never be held")
    assert [event for event, _ in events] == ["attempt", "release"]
    assert events[1][1]["success"] is True and api.closed == [77]
    return events[0][1], events[1][1], api


class JournalContract(unittest.TestCase):
    def test_actual_pure_held_record_and_later_release_are_validated(self):
        rows, plan, context = journal_fixture()
        value = receipt.validate_journal(rows, plan, context)
        self.assertEqual((value["attempted"], value["held"], value["release_count"]), (1, 1, 1))
        self.assertIs(value["all_image_leases_observed"], True)
        self.assertIs(value["native_symbol_result_proven"], False)
        self.assertIs(value["full_mapped_image_byte_match"], False)

    def test_system_imagebase_match_remains_refused_and_never_admits_symbols(self):
        rows, plan, context = journal_fixture([refused_attempt()])
        self.assertIs(rows[1]["comparison"]["imagebase"]["comparison_matches_mapped"], True)
        value = receipt.validate_journal(rows, plan, context)
        self.assertEqual((value["attempted"], value["held"], value["refused"], value["remaining"]), (1, 0, 1, 0))
        for key in ("all_image_leases_observed", "native_symbol_result_proven", "ownership_proven",
                    "full_T34_accepted", "fragment_hash_byte_replay_proven"):
            self.assertIs(value[key], False)

    def test_refusal_does_not_hide_later_modules_or_release_held_handle_early(self):
        rows, plan, context = journal_fixture([refused_attempt(), held_attempt(1), held_attempt(2)])
        value = receipt.validate_journal(rows, plan, context)
        self.assertEqual((value["attempted"], value["held"], value["refused"], value["release_count"]), (3, 2, 1, 3))
        self.assertEqual(value["requested_pcs"], 6)
        self.assertEqual(value["unattempted_request_ids"], [])

    def test_fatal_open_failure_keeps_exact_unattempted_tail(self):
        rows, plan, context = journal_fixture([abort_attempt()], remaining=2)
        value = receipt.validate_journal(rows, plan, context)
        self.assertEqual((value["attempted"], value["aborted"], value["remaining"], value["release_count"]), (1, 1, 2, 0))
        self.assertEqual(value["unattempted_request_ids"], [r["id"] for r in plan["requests"][1:]])

    def test_equal_real_ticks_are_preserved_and_backwards_ticks_refused(self):
        rows, plan, context = journal_fixture()
        rows[1]["monotonic_ns"] = rows[0]["monotonic_ns"]
        receipt.validate_journal(rows, plan, context)
        rows[1]["monotonic_ns"] -= 1
        with self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_missing_duplicate_and_reordered_events_cannot_validate(self):
        for kind in ("missing-end", "missing-attempt", "duplicate-attempt", "release-first", "missing-start"):
            rows, plan, context = journal_fixture()
            if kind == "missing-end": rows.pop()
            elif kind == "missing-attempt": rows.pop(1)
            elif kind == "duplicate-attempt": rows.insert(2, copy.deepcopy(rows[1]))
            elif kind == "release-first": rows[1], rows[-2] = rows[-2], rows[1]
            else: rows.pop(0)
            renumber(rows)
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_context_source_run_nonce_and_boolean_aliases_are_refused(self):
        for key, bad in (("run_id", True), ("worker_pid", 20.0), ("pid", False), ("source_sha256", "7" * 64),
                         ("capture_nonce", "8" * 32), ("proof_commit", "9" * 40)):
            rows, plan, context = journal_fixture()
            rows[0]["context"][key] = bad
            with self.subTest(key=key), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_forged_expected_context_cannot_break_current_plan_binding(self):
        for key, bad in (("pid", 31), ("capture_nonce", "8" * 32), ("exe_sha256", "9" * 64)):
            rows, plan, context = journal_fixture()
            context["header"][key] = rows[0]["context"][key] = bad
            with self.subTest(key=key), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_limit_counter_and_ordinal_numeric_aliases_are_refused(self):
        for field in ("limits", "ordinal", "held", "release_count", "handle_open"):
            rows, plan, context = journal_fixture()
            if field == "limits": rows[0][field]["images"] = 32.0
            elif field == "ordinal": rows[0][field] = True
            elif field == "held": rows[2][field] = True
            elif field == "release_count": rows[-1][field] = True
            else: rows[1][field] = 1
            with self.subTest(field=field), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_missing_failed_duplicate_or_wrong_handle_release_is_refused(self):
        for kind in ("missing", "failed", "duplicate", "wrong-id", "wrong-index", "before-exit"):
            rows, plan, context = journal_fixture()
            if kind == "missing": rows.pop(-2)
            elif kind == "failed": rows[-2].update(success=False, error={"type": "OSError", "message": "close failed"})
            elif kind == "duplicate": rows.insert(-1, copy.deepcopy(rows[-2]))
            elif kind == "wrong-id": rows[-2]["request_id"] = "0" * 64
            elif kind == "wrong-index": rows[-2]["index"] = True
            else: rows[-2]["monotonic_ns"] = 75000
            renumber(rows)
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_held_record_content_and_lifecycle_hash_cannot_be_substituted(self):
        for kind in ("snapshot", "hash", "record", "role"):
            rows, plan, context = journal_fixture()
            if kind == "snapshot": rows[1]["file_after"]["file_id"] = "03" * 16
            elif kind == "hash": context["held_records_sha256"] = "0" * 64
            elif kind == "record": rows[1]["held_record"]["full_mapped_image_byte_match"] = True
            else: rows[1]["held_record"]["image_role"] = "pinned-target-exe"
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_unattempted_tail_requires_fatal_stop_and_abort_cannot_continue(self):
        rows, plan, context = journal_fixture([held_attempt(0)], remaining=1)
        with self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)
        rows, plan, context = journal_fixture([abort_attempt(0), held_attempt(1)])
        with self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_final_collection_guard_failure_does_not_invent_an_image_abort(self):
        rows, plan, context = journal_fixture()
        error = {"type": "ValueError", "message": "synthetic final owned guard failed"}
        rows[2]["error"] = error
        value = receipt.validate_journal(rows, plan, context)
        self.assertEqual(value["collection_fatal_error"], error)
        self.assertEqual(value["aborted"], 0)
        self.assertIsNone(value["original_refusal"])
        self.assertIs(value["native_symbol_result_proven"], False)

    def test_global_metadata_budget_is_not_reset_for_later_aborted_image(self):
        first = refused_attempt()
        second = abort_attempt(1, opened=True)
        second.update(error=copy.deepcopy(receipt.REFUSAL), stage="observation",
                      disk_metadata=copy.deepcopy(first["disk_metadata"]),
                      probe_error={"type": "ValueError", "message": "synthetic metadata read failed"})
        second["comparison"] = dict(status="incomplete", reason="comparison-aborted", disk_fragments=[],
            mapped_fragments=[], fresh_mapped_metadata=None, pairs=[], diff_bytes=0, diff_spans=0,
            diff_exhaustive=False, mapped_read_passes=0, imagebase=None, metadata_read_calls=0, metadata_read_bytes=0)
        for field in ("metadata_read_calls", "metadata_read_bytes"):
            rows, plan, context = journal_fixture([first, second])
            rows[3]["comparison"][field] = receipt.LIMITS[field]
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "global metadata"):
                receipt.validate_journal(rows, plan, context)


class RefusalObservations(unittest.TestCase):
    def test_correspondence_refusal_requires_stable_exact_file_and_original_reason(self):
        for kind in ("error", "after-sha", "after-stat", "probe-error", "mapped", "comparison-missing", "target-role"):
            rows, plan, context = journal_fixture([refused_attempt()])
            attempt = rows[1]
            if kind == "error": attempt["error"]["message"] = "some other failure"
            elif kind == "after-sha": attempt["file_sha256_after"] = "0" * 64
            elif kind == "after-stat": attempt["file_after"]["change_time"] += 1
            elif kind == "probe-error": attempt["probe_error"] = {"type": "ValueError", "message": "read failed"}
            elif kind == "mapped": attempt["mapped_metadata"]["metadata_sha256"] = "0" * 64
            elif kind == "comparison-missing": attempt["comparison"] = None
            else:
                attempt["module"]["path"] = TARGET_PATH
                plan["modules"][0]["path"] = TARGET_PATH
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_nested_probe_failure_preserves_original_refusal_and_stops_tail(self):
        attempt = refused_attempt()
        attempt.update(status="aborted", stage="observation", probe_error={"type": "ValueError", "message": "owned guard failed"})
        comparison = attempt["comparison"]
        comparison.update(status="incomplete", reason="comparison-aborted", diff_exhaustive=False,
                          fresh_mapped_metadata=None, mapped_read_passes=0, mapped_fragments=[], pairs=[],
                          diff_bytes=0, diff_spans=0, imagebase=None, metadata_read_calls=0, metadata_read_bytes=0)
        rows, plan, context = journal_fixture([attempt], remaining=1)
        value = receipt.validate_journal(rows, plan, context)
        self.assertEqual(value["original_refusal"], receipt.REFUSAL)
        self.assertEqual((value["aborted"], value["remaining"]), (1, 1))
        rows[1]["error"] = copy.deepcopy(rows[1]["probe_error"])
        rows[3]["error"] = copy.deepcopy(rows[1]["probe_error"])
        with self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_span_payload_bounds_overlaps_unchanged_bytes_and_bad_hashes_refused(self):
        for kind in ("same-byte", "outside", "duplicate", "bad-hash", "too-large", "numeric"):
            rows, plan, context = journal_fixture([refused_attempt()])
            pair = next(p for p in rows[1]["comparison"]["pairs"] if p["spans"])
            span = pair["spans"][0]
            if kind == "same-byte": span["mapped_hex"] = span["disk_hex"]
            elif kind == "outside": span["offset"] = pair["bytes"]
            elif kind == "duplicate": pair["spans"].append(copy.deepcopy(span))
            elif kind == "bad-hash": pair["disk_sha256"] = "0" * 64
            elif kind == "too-large": span.update(bytes=257, disk_hex="00" * 257, mapped_hex="01" * 257)
            else: span["offset"] = float(span["offset"])
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_missing_or_reordered_fragment_pairs_and_invented_truncation_refused(self):
        for kind in ("missing-pair", "reorder", "duplicate-range", "false-bound", "lost-difference"):
            rows, plan, context = journal_fixture([refused_attempt()])
            comp = rows[1]["comparison"]
            if kind == "missing-pair": comp["pairs"].pop()
            elif kind == "reorder": comp["pairs"].reverse()
            elif kind == "duplicate-range": comp["disk_fragments"][1] = copy.deepcopy(comp["disk_fragments"][0])
            elif kind == "false-bound": comp.update(status="bounded-refusal", reason="diff-bounds-exceeded", diff_exhaustive=False)
            else: comp["diff_bytes"] += 1
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_boolean_integer_derived_flags_are_not_interchangeable(self):
        for key in ("equal_values", "equals_module_base", "same_field_rva", "comparison_matches_mapped"):
            rows, plan, context = journal_fixture([refused_attempt()])
            value = rows[1]["comparison"]["imagebase"]
            value[key] = int(value[key])
            with self.subTest(key=key), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_direct_read_addresses_values_and_counters_are_bound(self):
        for kind in ("address", "rva", "bytes", "values", "calls", "count", "passes"):
            rows, plan, context = journal_fixture([refused_attempt()])
            comp = rows[1]["comparison"]
            base = comp["imagebase"]
            if kind == "address": base["mapped_address"] += 8
            elif kind == "rva": base["disk_field_rva"] += 8
            elif kind == "bytes": base["mapped_bytes_le"][1] = "00" * 8
            elif kind == "values": base["mapped_values"][1] = BASE + 1
            elif kind == "calls": comp["metadata_read_calls"] -= 1
            elif kind == "count": comp["metadata_read_bytes"] -= 1
            else: comp["mapped_read_passes"] = 2.0
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_comparison_cannot_change_other_metadata_or_invent_match(self):
        for kind in ("checksum", "false-match", "missing-candidate", "extra-payload"):
            rows, plan, context = journal_fixture([refused_attempt()])
            base = rows[1]["comparison"]["imagebase"]
            if kind == "checksum": base["comparison_metadata"]["pe"]["checksum"] += 1
            elif kind == "false-match": base["comparison_matches_mapped"] = False
            elif kind == "missing-candidate": base["comparison_metadata"] = None
            else: rows[1]["comparison"]["full_image_hex"] = "4d5a"
            with self.subTest(kind=kind), self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_unopened_handle_cannot_invent_file_or_metadata_observations(self):
        rows, plan, context = journal_fixture([abort_attempt()], remaining=1)
        rows[1]["file_before"] = Files().snapshot(77)
        with self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)


class ProducerReaderContract(unittest.TestCase):
    def test_real_observer_refusal_and_release_feed_the_reader(self):
        attempt, release, api = producer_fixture()
        rows, plan, context = journal_fixture([attempt])
        self.assertEqual({key: rows[2][key] for key in release}, release)
        result = receipt.validate_journal(rows, plan, context)
        self.assertEqual(result["refused"], 1)
        self.assertEqual(len(api.memory_reads), 2)
        self.assertIs(attempt["comparison"]["imagebase"]["comparison_matches_mapped"], False)
        self.assertIs(result["all_image_leases_observed"], False)

    def test_real_observer_partial_disk_read_abort_retains_empty_or_partial_prefix(self):
        for mode, count in (("disk-zero", 0), ("disk-prefix", 2)):
            attempt, _, api = producer_fixture(mode)
            self.assertEqual(attempt["status"], "aborted")
            self.assertEqual(len(attempt["comparison"]["disk_fragments"]), count)
            rows, plan, context = journal_fixture([attempt], remaining=1)
            result = receipt.validate_journal(rows, plan, context)
            self.assertEqual((result["aborted"], result["remaining"]), (1, 1))
            self.assertEqual(api.memory_reads, [])

    def test_real_second_mapped_pass_failure_retains_first_successful_parse(self):
        attempt, _, _ = producer_fixture("second-pass")
        self.assertEqual(attempt["comparison"]["mapped_read_passes"], 1)
        self.assertIsNotNone(attempt["comparison"]["fresh_mapped_metadata"])
        rows, plan, context = journal_fixture([attempt], remaining=1)
        result = receipt.validate_journal(rows, plan, context)
        self.assertEqual(result["aborted"], 1)
        self.assertEqual(result["original_refusal"], receipt.REFUSAL)

    def test_real_fresh_metadata_drift_is_kept_only_as_fatal_observation(self):
        attempt, _, _ = producer_fixture("fresh-drift")
        self.assertEqual(attempt["comparison"]["mapped_read_passes"], 2)
        self.assertNotEqual(attempt["comparison"]["fresh_mapped_metadata"], attempt["mapped_metadata"])
        rows, plan, context = journal_fixture([attempt], remaining=1)
        self.assertEqual(receipt.validate_journal(rows, plan, context)["aborted"], 1)
        rows[1].update(status="refused", stage="correspondence", probe_error=None)
        with self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)

    def test_real_different_fragment_layout_keeps_nonexhaustive_refusal(self):
        attempt, _, _ = producer_fixture("layout")
        self.assertEqual(attempt["status"], "refused")
        self.assertEqual(attempt["comparison"]["reason"], "fragment-layout-differs")
        rows, plan, context = journal_fixture([attempt])
        value = receipt.validate_journal(rows, plan, context)
        self.assertEqual(value["refused"], 1)
        self.assertIs(attempt["comparison"]["diff_exhaustive"], False)
        self.assertIs(value["fragment_hash_byte_replay_proven"], False)

    def test_real_difference_budget_abort_stops_before_direct_reads(self):
        attempt, _, api = producer_fixture("diff-bound")
        comp = attempt["comparison"]
        self.assertEqual(attempt["status"], "aborted")
        self.assertEqual(comp["reason"], "diff-bounds-exceeded")
        self.assertGreater(comp["diff_bytes"], 256)
        self.assertLessEqual(sum(span["bytes"] for pair in comp["pairs"] for span in pair["spans"]), 256)
        self.assertEqual(api.memory_reads, [])
        rows, plan, context = journal_fixture([attempt], remaining=1)
        self.assertEqual(receipt.validate_journal(rows, plan, context)["aborted"], 1)
        rows[1].update(status="refused", stage="correspondence", probe_error=None)
        with self.assertRaises(ValueError): receipt.validate_journal(rows, plan, context)


if __name__ == "__main__":
    unittest.main()
