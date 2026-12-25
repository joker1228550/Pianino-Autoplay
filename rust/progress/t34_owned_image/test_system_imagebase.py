"""Synthetic PE/owned-API controls; no Windows symbol or resource acceptance."""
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
import disk_receipt
import image_resolver
import observation_receipt
import system_imagebase as system
from module_identity import parse_mapped
from test_disk_identity import Files, SIZE, PATH, TARGET_PATH, imagebase_fixture, run_observation_pool_fixture
from test_observation_receipt import journal_fixture, refused_attempt

LOADED = 0x7ff9b1620000


class SystemFiles(Files):
    """Independent disk and mapped buffers; the production parser reads both."""
    def __init__(self, *, base=LOADED, extra=None, mapped_base=None):
        raw, module = imagebase_fixture()
        struct.pack_into("<Q", raw, 0xb0, 0x180000000)
        super().__init__(raw)
        self.memory = bytearray(SIZE)
        self.memory[:0x400], self.memory[0x1000:0x2000] = raw[:0x400], raw[0x400:0x1400]
        struct.pack_into("<Q", self.memory, 0xb0, base if mapped_base is None else mapped_base)
        if extra is not None:
            self.memory[extra] ^= 1
        module.update(parse_mapped(lambda r, n: bytes(self.memory[r:r + n]), SIZE), path=PATH, base=base)
        self.module = module
        self.events = []
        self.guard_calls = []
        self.mode = None
        self.mapped_calls = 0
        self.rewinds = 0

    def read_metadata(self, base, size, rva, count):
        assert (base, size) == (self.module["base"], SIZE)
        self.mapped_calls += 1
        self.memory_reads.append((base + rva, count))
        if self.mode == "short-pass" and self.mapped_calls == 6:
            return b""
        if self.mode == "drift" and self.mapped_calls == 6:
            self.memory[0x98 + 40] ^= 1
        return bytes(self.memory[rva:rva + count])

    def read_imagebase(self, base, rva):
        self.guard_calls.append("direct")
        self.memory_reads.append((base + rva, 8))
        raw = bytes(self.memory[rva:rva + 8])
        if self.mode == "short-direct":
            return raw[:7]
        if self.mode == "changed-direct" and self.guard_calls.count("direct") == 2:
            return struct.pack("<Q", base + 65536)
        return raw

    def rewind(self, handle):
        self.rewinds += 1
        if self.mode == "content" and self.rewinds == 1:
            self.raw[0x900] ^= 1

    def snapshot(self, handle):
        value = super().snapshot(handle)
        if self.mode == "identity" and self.rewinds >= 2:
            value["file_id"] = "02" * 16
        return value

    def verify(self):
        self.guard_calls.append("paused")
        if self.mode == "ownership" and self.rewinds >= 2:
            raise ValueError("synthetic final owned paused guard lost")

    def observe(self, event, fields):
        if event == "attempt":
            assert self.closed == []
        self.events.append((event, dict(index=0, request_id=disk.request_id(self.module),
                                      **copy.deepcopy(fields))))

    def hold(self, budget=None):
        return disk.hold_image(self, self.module, self.verify, disk.Budget(), observe=self.observe,
                               metadata_budget=disk.MetadataBudget() if budget is None else budget)

    def attempt(self, index=0):
        row = copy.deepcopy(next(fields for event, fields in self.events if event == "attempt"))
        row.update(index=index, module=copy.deepcopy(self.module))
        return row


def held_fixture(*, base=LOADED, index=0):
    api = SystemFiles(base=base)
    held = api.hold()
    row = api.attempt(index)
    held.close()
    return api, held, row


class SystemImageBaseControls(unittest.TestCase):
    def test_real_collector_holds_only_explicit_system_variant_and_preserves_bytes(self):
        api = SystemFiles()
        before = bytes(api.raw)
        held = api.hold()
        self.assertEqual(api.closed, [])
        record = held.record
        self.assertEqual(record["correspondence"], system.VARIANT)
        self.assertEqual(record["image_role"], "system-dll")
        self.assertEqual(bytes(api.raw), before)
        self.assertEqual(record["file_sha256"], sha256(before).hexdigest())
        comp = record["imagebase_observation"]["comparison"]
        self.assertEqual((comp["diff_bytes"], comp["diff_spans"], comp["metadata_read_calls"]), (4, 1, 17))
        self.assertEqual(comp["pairs"][2]["spans"][0]["offset"], 26)
        self.assertNotEqual(record["disk_metadata"]["metadata_sha256"], api.module["metadata_sha256"])
        self.assertEqual(api.attempt()["file_sha256_after"], record["file_sha256"])
        self.assertIsNone(api.attempt()["error"])
        self.assertIsNone(api.attempt()["comparison"])
        for pos, call in enumerate(api.guard_calls):
            if call == "direct":
                self.assertEqual(api.guard_calls[pos - 1:pos + 2], ["paused", "direct", "paused"])
        held.close()
        self.assertEqual(api.closed, [77])

    def test_same_lease_rechecks_full_hash_and_closes_exactly_once(self):
        api = SystemFiles(); held = api.hold()
        self.assertEqual(held.recheck()["file_sha256"], sha256(api.raw).hexdigest())
        api.raw[0x900] ^= 1
        with self.assertRaisesRegex(ValueError, "bytes changed"):
            held.recheck()
        held.close(); held.close()
        self.assertEqual(api.closed, [77])
        self.assertEqual([event for event, _ in api.events], ["attempt", "release"])

    def test_new_record_passes_existing_file_and_resolver_validators(self):
        api, held, row = held_fixture()
        target = {"path": TARGET_PATH, "sha256": disk.EXE_SHA}
        disk_receipt.validate_file(held.record, api.module, target)
        request = dict(id=disk.request_id(api.module), base=api.module["base"], size=SIZE,
                       pdb={k: api.module["codeview"][k] for k in ("guid", "age", "pdb_name")})
        image_resolver.validate_image_record(request, held.record, target)
        rows, plan, context = journal_fixture([row])
        value = observation_receipt.validate_journal(rows, plan, context)
        self.assertEqual((value["held"], value["refused"], value["release_count"]), (1, 0, 1))
        self.assertEqual(value["metadata_read_calls"], 17)
        self.assertEqual(value["metadata_read_bytes"], 3 * api.module["metadata_bytes"] + 16)
        self.assertIsNone(value["original_refusal"])
        for key in ("fragment_hash_byte_replay_proven", "native_symbol_result_proven", "ownership_proven",
                    "full_mapped_image_byte_match", "root_cause_proven", "full_T34_accepted"):
            self.assertIs(value[key], False)

    def test_actual_pool_continues_with_two_held_leases_and_no_refusal(self):
        value = run_observation_pool_fixture("system-imagebase")
        self.assertEqual(value["held_count"], 2)
        self.assertEqual(value["errors"], [])
        self.assertEqual(value["closed"], [78, 77])
        result = observation_receipt.validate_journal(value["rows"], value["plan"], value["context"])
        self.assertEqual((result["held"], result["refused"], result["metadata_read_calls"]), (2, 0, 17))

    def test_new_base_needs_its_own_fresh_observations(self):
        _, first, _ = held_fixture()
        other, second, _ = held_fixture(base=LOADED + 65536)
        self.assertNotEqual(first.record["module"]["metadata_sha256"], other.module["metadata_sha256"])
        bad = copy.deepcopy(second.record)
        bad["imagebase_observation"] = copy.deepcopy(first.record["imagebase_observation"])
        with self.assertRaises(ValueError):
            disk.validate_correspondence(bad, other.module)

    def test_exact_exe_and_system_variants_cannot_be_relabeled(self):
        api, held, _ = held_fixture()
        for key, value in (("correspondence", "exact-sampled-rva-bytes"),
                           ("correspondence", "sampled-rva-except-observed-exe-imagebase"),
                           ("image_role", "pinned-target-exe")):
            bad = copy.deepcopy(held.record); bad[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                disk.validate_correspondence(bad, api.module)

    def test_foreign_or_nonordinary_paths_cannot_reuse_system_observations(self):
        _, held, _ = held_fixture()
        for path in (TARGET_PATH, "D:\\retained\\System32\\system.dll", "C:\\other\\system.dll",
                     "C:\\Windows\\System32\\..\\system.dll", "C:\\Windows\\System32\\system.dll:stream",
                     "C:\\Windows\\System32\\system.dll ", "\\\\server\\Windows\\System32\\system.dll"):
            bad = copy.deepcopy(held.record); bad["module"]["path"] = path
            with self.subTest(path=path), self.assertRaises(ValueError):
                disk.validate_correspondence(bad, bad["module"])

    def test_additional_raw_byte_or_changed_semantic_field_remains_refused(self):
        for offset in (0xb0 - 1, 0xb0 + 8, 0x98 + 40, 0x98 + 64):
            api = SystemFiles(extra=offset)
            with self.subTest(offset=offset), self.assertRaises(disk.CorrespondenceRefusal):
                api.hold()
            self.assertEqual(api.closed, [77])
            attempt = api.attempt()
            self.assertEqual(attempt["status"], "refused")
            self.assertIsNone(attempt["held_record"])
            rows, plan, context = journal_fixture([attempt])
            self.assertEqual(observation_receipt.validate_journal(rows, plan, context)["refused"], 1)

    def test_stable_foreign_base_cannot_be_admitted_as_actual_module_base(self):
        api = SystemFiles(mapped_base=LOADED + 65536)
        with self.assertRaises(disk.CorrespondenceRefusal):
            api.hold()
        comp = api.attempt()["comparison"]
        self.assertIs(comp["imagebase"]["comparison_matches_mapped"], True)
        self.assertIs(comp["imagebase"]["equals_module_base"], False)
        self.assertEqual(api.closed, [77])

    def test_partial_unstable_or_changed_fresh_read_aborts_and_closes(self):
        for mode in ("short-pass", "short-direct", "changed-direct", "drift"):
            api = SystemFiles(); api.mode = mode
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                api.hold()
            self.assertEqual(api.closed, [77])
            attempt = api.attempt()
            self.assertEqual(attempt["status"], "aborted")
            self.assertIsNotNone(attempt["probe_error"])
            rows, plan, context = journal_fixture([attempt], remaining=1)
            self.assertEqual(observation_receipt.validate_journal(rows, plan, context)["aborted"], 1)

    def test_qualified_comparison_does_not_skip_final_file_and_ownership_guards(self):
        for mode in ("content", "identity", "ownership"):
            api = SystemFiles(); api.mode = mode
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                api.hold()
            self.assertEqual(api.closed, [77])
            attempt = api.attempt()
            self.assertEqual(attempt["status"], "aborted")
            self.assertIsNone(attempt["held_record"])
            self.assertEqual(attempt["comparison"]["status"], "complete")
            rows, plan, context = journal_fixture([attempt], remaining=1)
            self.assertEqual(observation_receipt.validate_journal(rows, plan, context)["aborted"], 1)

    def test_exhausted_global_metadata_budget_cannot_produce_a_held_record(self):
        api = SystemFiles(); budget = disk.MetadataBudget()
        budget.calls = disk.OBSERVATION_LIMITS["metadata_read_calls"] - 1
        with self.assertRaisesRegex(ValueError, "global metadata budget"):
            api.hold(budget)
        self.assertEqual(api.closed, [77])
        self.assertEqual(api.attempt()["status"], "aborted")
        self.assertIsNone(api.attempt()["held_record"])

    def test_typed_complete_schema_refuses_partial_boolean_and_extra_claims(self):
        api, held, _ = held_fixture()
        mutations = [lambda o: o.update(schema="other"), lambda o: o.update(field="Checksum"),
                     lambda o: o.update(full_image_hex="4d5a"),
                     lambda o: o["comparison"].update(status="incomplete"),
                     lambda o: o["comparison"].update(reason="comparison-aborted"),
                     lambda o: o["comparison"].update(diff_exhaustive=1),
                     lambda o: o["comparison"].update(mapped_read_passes=True),
                     lambda o: o["comparison"].update(metadata_read_calls=16),
                     lambda o: o["comparison"]["imagebase"].update(equal_values=1),
                     lambda o: o["comparison"]["imagebase"].update(comparison_matches_mapped=False),
                     lambda o: o["comparison"]["imagebase"].update(comparison_error={"type": "ValueError", "message": "x"})]
        for index, mutate in enumerate(mutations):
            bad = copy.deepcopy(held.record); mutate(bad["imagebase_observation"])
            with self.subTest(mutation=index), self.assertRaises(ValueError):
                disk.validate_correspondence(bad, api.module)

    def test_direct_field_bounds_values_and_addresses_are_independently_bound(self):
        api, held, _ = held_fixture()
        for key, value in (("disk_field_rva", 0xb1), ("mapped_field_rva", 0xb1), ("field_bytes", 7),
                           ("mapped_address", LOADED + 0xb1), ("mapped_values", [LOADED, LOADED + 65536]),
                           ("mapped_bytes_le", ["00" * 8] * 2), ("disk_bytes_le", "00" * 8),
                           ("disk_preferred_base", LOADED), ("disk_preferred_base", 0x180000001)):
            bad = copy.deepcopy(held.record); bad["imagebase_observation"]["comparison"]["imagebase"][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                disk.validate_correspondence(bad, api.module)

    def test_complete_fragment_and_span_descriptions_cannot_omit_or_invent_changes(self):
        api, held, _ = held_fixture()
        mutations = [lambda c: c["pairs"][2]["spans"].clear(),
                     lambda c: c["pairs"][2]["spans"][0].update(offset=27),
                     lambda c: c["pairs"][2]["spans"][0].update(mapped_hex="00000000"),
                     lambda c: c["pairs"][2]["spans"].append(copy.deepcopy(c["pairs"][2]["spans"][0])),
                     lambda c: c["pairs"][0].update(differing_bytes=1),
                     lambda c: c["disk_fragments"][0].update(sha256="f" * 64),
                     lambda c: c["mapped_fragments"][2].update(rva=0x99),
                     lambda c: c["mapped_fragments"].pop(),
                     lambda c: c["imagebase"]["comparison_metadata"]["pe"].update(checksum=9),
                     lambda c: c.update(diff_bytes=True), lambda c: c.update(diff_spans=2)]
        for index, mutate in enumerate(mutations):
            bad = copy.deepcopy(held.record); mutate(bad["imagebase_observation"]["comparison"])
            with self.subTest(mutation=index), self.assertRaises(ValueError):
                disk.validate_correspondence(bad, api.module)

    def test_rehashed_journal_does_not_hide_bad_held_comparison(self):
        _, _, attempt = held_fixture()
        attempt["held_record"]["imagebase_observation"]["comparison"]["imagebase"]["mapped_values"][1] += 65536
        rows, plan, context = journal_fixture([attempt])
        with self.assertRaises(ValueError):
            observation_receipt.validate_journal(rows, plan, context)

    def test_held_and_refused_comparisons_share_the_same_global_accounting(self):
        _, _, held = held_fixture(index=1)
        refused = refused_attempt()
        for field in ("metadata_read_calls", "metadata_read_bytes"):
            one = refused["comparison"][field]
            two = held["held_record"]["imagebase_observation"]["comparison"][field]
            with self.subTest(field=field), patch.dict(observation_receipt.LIMITS, {field: one + two}):
                rows, plan, context = journal_fixture([refused, held])
                result = observation_receipt.validate_journal(rows, plan, context)
                self.assertEqual(result[field], one + two)
            with patch.dict(observation_receipt.LIMITS, {field: one + two - 1}):
                rows, plan, context = journal_fixture([refused, held])
                with self.assertRaisesRegex(ValueError, "global metadata observation budget"):
                    observation_receipt.validate_journal(rows, plan, context)


if __name__ == "__main__":
    unittest.main()
