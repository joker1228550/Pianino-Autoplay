"""Pure metadata/parser and negative ownership controls; no Windows emulation claim."""
import copy
import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch
import uuid

import module_capture
import module_identity as identity
import module_receipt
from binding import EXE_SHA
from protocol import markers, parse_frame
from receipt import PHASES

BASE = 0x7FFB00000000
SIZE = 0x5000
GUID = "12345678-9ABC-4DEF-8123-010203040506"


def fixture(path=b"C:\\build\\private-folder\\system.pdb", age=3):
    memory = bytearray(SIZE)
    memory[:2] = b"MZ"
    struct.pack_into("<I", memory, 60, 0x80)
    memory[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HHI", memory, 0x84, 0x8664, 3, 0x11223344)
    struct.pack_into("<H", memory, 0x94, 240)
    optional = 0x98
    struct.pack_into("<H", memory, optional, 0x20B)
    struct.pack_into("<III", memory, optional + 56, SIZE, 0x400, 0x1234)
    struct.pack_into("<I", memory, optional + 108, 16)
    struct.pack_into("<II", memory, optional + 160, 0x1000, 28)
    cv = b"RSDS" + uuid.UUID(GUID).bytes_le + struct.pack("<I", age) + path + b"\0"
    # A deliberately unrelated file offset must never be used for a loaded image.
    struct.pack_into("<IIHHIIII", memory, 0x1000, 0, 0x55667788, 0, 0, 2, len(cv), 0x1100, 0x333)
    memory[0x1100:0x1100 + len(cv)] = cv
    return memory


class Source:
    def __init__(self, memory=None):
        self.memory = fixture() if memory is None else memory
        self.reads = []
        self.enumerations = 0

    def modules(self):
        self.enumerations += 1
        return [{"base": BASE, "size": SIZE, "path": "C:\\Windows\\System32\\system.dll"}]

    def read(self, address, count):
        self.reads.append((address, count))
        offset = address - BASE
        if not (0 <= offset <= offset + count <= len(self.memory)):
            raise AssertionError("reader escaped owned module")
        return bytes(self.memory[offset:offset + count])


def parsed(memory):
    return identity.parse_mapped(lambda rva, count: bytes(memory[rva:rva + count]), SIZE)


def observed():
    return identity.collect(Source(), lambda: None)


def event_fixture(pid=77, *, missing=False):
    record = {"handle": 16, "operation": "OPEN", "stack": [{"address": BASE + 0x2000,
                                                              "text": "system!NearestExport+0x1234"}]}
    frame = {"records": [record], "handle_types": {"16": "Event"}}
    raw = b"Handle = 0x10 - OPEN\n"
    if not missing:
        raw += f"Thread ID = 0x5, Process ID = 0x{pid:x}\n".encode()
    raw += f"0x{BASE + 0x2000:x}: system!NearestExport+0x1234\n".encode()
    return frame, raw


def write_json(path, data):
    raw = (json.dumps(data, indent=2) + "\n").encode()
    path.write_bytes(raw)
    return raw


def sidecar_fixture(folder, events=None):
    """A complete framed synthetic receipt; no native execution is implied."""
    sidecars = folder / "module-identities"
    sidecars.mkdir()
    nonce = "a" * 32
    frames, entries = [], []
    total = 0
    for ordinal, phase in enumerate(("attached",) + PHASES + ("detach",), 1):
        begin, pid, end = markers(nonce, ordinal, phase)
        body = f"{begin}\n{pid} 4d\n"
        if phase == "settled_50":
            for handle, pc, process in events or [(16, BASE + 0x2000, 77)]:
                body += (f"Handle = 0x{handle:x} - OPEN\nThread ID = 0x5, Process ID = 0x{process:x}\n"
                         f"0x{pc:x}: system!NearestExport+0x1234\nHandle {handle:x}\nType Event\n")
        raw = (body + end + "\n").encode()
        name = f"{ordinal:02d}-{phase}.raw"
        (folder / name).write_bytes(raw)
        frame = dict(parse_frame(raw, nonce, ordinal, phase, 77), file=name)
        frames.append(frame)
        data = {"pid": 77, "image_sha256": EXE_SHA, "nonce": nonce, "status": "complete",
                "frame": {key: frame[key] for key in ("ordinal", "phase", "file", "bytes", "sha256")},
                "identity": observed()}
        sidecar_name = f"{ordinal:02d}-{phase}.json"
        raw = write_json(sidecars / sidecar_name, data)
        total += len(raw)
        entries.append({"file": sidecar_name, "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest(),
                        "status": "complete", "ordinal": ordinal, "phase": phase, "frame_sha256": frame["sha256"]})
    write_json(folder / "frames.json", {"pid": 77, "image_sha256": EXE_SHA, "nonce": nonce, "frames": frames})
    write_json(sidecars / "index.json", {"schema": "pianino.t34-module-sidecars.v1", "pid": 77,
        "image_sha256": EXE_SHA, "nonce": nonce, "detached": True, "entries": entries, "bytes": total,
        "root_cause_proven": False, "full_T34_accepted": False})


def rewrite_sidecar(folder, mutate, *, update_hash=True):
    sidecars = folder / "module-identities"
    index = json.loads((sidecars / "index.json").read_text())
    entry = next(row for row in index["entries"] if row["phase"] == "settled_50")
    path = sidecars / entry["file"]
    value = json.loads(path.read_text())
    mutate(value)
    raw = write_json(path, value)
    if update_hash:
        index["bytes"] += len(raw) - entry["bytes"]
        entry.update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
        write_json(sidecars / "index.json", index)


class PeControls(unittest.TestCase):
    def test_actual_rsds_byte_order_and_loaded_rva(self):
        value = parsed(fixture())
        self.assertEqual(value["codeview"]["guid"], GUID)
        self.assertEqual(value["codeview"]["age"], 3)
        self.assertEqual(value["codeview"]["pdb_name"], "system.pdb")
        self.assertEqual(value["codeview"]["rva"], 0x1100)
        self.assertEqual(value["pe"]["timestamp"], 0x11223344)
        self.assertEqual(value["pe"]["checksum"], 0x1234)
        self.assertNotIn("private-folder", json.dumps(value))

    def test_bad_dos_and_pe_signatures_refused(self):
        for offset in (0, 0x80):
            with self.subTest(offset=offset):
                memory = fixture(); memory[offset] = 0
                with self.assertRaises(ValueError):
                    parsed(memory)

    def test_pe_offset_is_bounded_before_read(self):
        memory = fixture(); struct.pack_into("<I", memory, 60, 0xffffffff)
        reads = []
        def read(rva, count):
            reads.append((rva, count))
            return bytes(memory[rva:rva + count])
        with self.assertRaisesRegex(ValueError, "offset bound"):
            identity.parse_mapped(read, SIZE)
        self.assertEqual(reads, [(0, 64)])

    def test_wrong_machine_optional_magic_and_image_size_refused(self):
        for offset, format_, value in ((0x84, "<H", 0x14c), (0x98, "<H", 0x10b),
                                      (0x98 + 56, "<I", SIZE + 1), (0x98 + 108, "<I", 17)):
            with self.subTest(offset=offset):
                memory = fixture(); struct.pack_into(format_, memory, offset, value)
                with self.assertRaises(ValueError): parsed(memory)

    def test_optional_header_and_directory_bounds_refused(self):
        for offset, format_, value in ((0x94, "<H", 111), (0x94, "<H", 4097),
                                      (0x98 + 164, "<I", 29), (0x98 + 164, "<I", 28 * 33),
                                      (0x98 + 160, "<I", SIZE - 1)):
            with self.subTest(offset=offset, value=value):
                memory = fixture(); struct.pack_into(format_, memory, offset, value)
                with self.assertRaises(ValueError): parsed(memory)

    def test_short_read_never_yields_identity(self):
        memory = fixture()
        with self.assertRaisesRegex(ValueError, "short metadata read"):
            identity.parse_mapped(lambda rva, count: bytes(memory[rva:rva + count - 1]), SIZE)

    def test_no_debug_directory_remains_unavailable(self):
        memory = fixture(); struct.pack_into("<II", memory, 0x98 + 160, 0, 0)
        value = parsed(memory)
        self.assertEqual(value["codeview"]["status"], "unavailable")
        self.assertNotIn("guid", value["codeview"])

    def test_unmapped_codeview_does_not_fall_back_to_file_offset(self):
        memory = fixture(); struct.pack_into("<I", memory, 0x1000 + 20, 0)
        self.assertEqual(parsed(memory)["codeview"],
                         {"status": "unavailable", "reason": "CodeView has no mapped RVA"})

    def test_unreadable_codeview_is_not_an_exact_identity(self):
        memory = fixture()
        def read(rva, count):
            if rva == 0x1100: raise identity.Unavailable("not mapped")
            return bytes(memory[rva:rva + count])
        self.assertEqual(identity.parse_mapped(read, SIZE)["codeview"],
                         {"status": "unavailable", "reason": "not mapped"})

    def test_legacy_signature_is_explicitly_unavailable(self):
        memory = fixture(); memory[0x1100:0x1104] = b"NB10"
        self.assertEqual(parsed(memory)["codeview"]["status"], "unavailable")

    def test_portable_or_unknown_codeview_versions_do_not_claim_native_guid_age(self):
        for major, minor in ((0x100, 0x504d), (0, 0x504d), (1, 0), (0, 1)):
            with self.subTest(major=major, minor=minor):
                memory = fixture(); struct.pack_into("<HH", memory, 0x1008, major, minor)
                value = parsed(memory)["codeview"]
                self.assertEqual(value["status"], "unavailable")
                self.assertIn("unsupported CodeView directory version", value["reason"])
                self.assertNotIn("guid", value)

    def test_multiple_codeview_records_refused_even_if_equal(self):
        memory = fixture(); struct.pack_into("<I", memory, 0x98 + 164, 56)
        memory[0x101c:0x1038] = memory[0x1000:0x101c]
        with self.assertRaisesRegex(ValueError, "multiple CodeView"):
            parsed(memory)

    def test_codeview_size_and_rva_bounds(self):
        for offset, value in ((0x1010, 24), (0x1010, 1025), (0x1014, SIZE - 2)):
            with self.subTest(offset=offset, value=value):
                memory = fixture(); struct.pack_into("<I", memory, offset, value)
                with self.assertRaises(ValueError): parsed(memory)

    def test_zero_guid_age_and_unsafe_pdb_names_refused(self):
        for path in (b"../evil.pdb", b"a..b.pdb", b"x;command.pdb", b"no-extension", b"x\n.pdb", b"x\xff.pdb"):
            with self.subTest(path=path):
                # A parent directory is stripped, but the retained basename must be safe.
                if path == b"../evil.pdb":
                    self.assertEqual(parsed(fixture(path))["codeview"]["pdb_name"], "evil.pdb")
                else:
                    with self.assertRaises(ValueError): parsed(fixture(path))
        memory = fixture(); memory[0x1104:0x1114] = bytes(16)
        with self.assertRaises(ValueError): parsed(memory)
        with self.assertRaises(ValueError): parsed(fixture(age=0))

    def test_nonterminated_or_multiple_pdb_path_payload_refused(self):
        value = b"RSDS" + uuid.UUID(GUID).bytes_le + struct.pack("<I", 1)
        for tail in (b"x.pdb", b"x.pdb\0second.pdb\0"):
            with self.subTest(tail=tail):
                with self.assertRaises(ValueError): identity.rsds(value + tail)


class CollectionControls(unittest.TestCase):
    def test_two_reads_and_stable_enumeration(self):
        source = Source()
        value = identity.collect(source, lambda: None)
        self.assertEqual(source.enumerations, 2)
        self.assertEqual(len(source.reads), 10)
        self.assertEqual(source.reads[:5], source.reads[5:])
        self.assertEqual(module_receipt.validate_identity(value), value["modules"])
        self.assertIsNone(value["modules"][0]["disk_file_sha256"])

    def test_no_memory_read_before_ownership_and_pause_check(self):
        source = Source()
        def refuse(): raise ValueError("foreign or running target")
        with self.assertRaisesRegex(ValueError, "foreign or running"):
            identity.collect(source, refuse)
        self.assertEqual((source.enumerations, source.reads), (0, []))

    def test_changing_mapped_metadata_refused(self):
        source = Source()
        read = source.read
        def changing(address, count):
            raw = read(address, count)
            if address == BASE + 0x1100 and len(source.reads) > 5:
                raw = raw[:20] + struct.pack("<I", 4) + raw[24:]
            return raw
        source.read = changing
        with self.assertRaisesRegex(ValueError, "identity changed"):
            identity.collect(source, lambda: None)

    def test_changing_module_enumeration_refused(self):
        source = Source()
        modules = source.modules
        def changing():
            value = modules()
            if source.enumerations > 1: value[0]["path"] = "C:\\different.dll"
            return value
        source.modules = changing
        with self.assertRaisesRegex(ValueError, "enumeration changed"):
            identity.collect(source, lambda: None)

    def test_deadline_and_total_read_bounds(self):
        with self.assertRaisesRegex(ValueError, "deadline"):
            identity.collect(Source(), lambda: None, monotonic=iter((0, 11)).__next__)
        with patch.object(identity, "MAX_TOTAL_READ_BYTES", 100):
            with self.assertRaisesRegex(ValueError, "total metadata"):
                identity.collect(Source(), lambda: None)

    def test_missing_mapped_headers_are_unavailable_not_guessed(self):
        source = Source()
        source.read = lambda *_: (_ for _ in ()).throw(identity.Unavailable("unmapped"))
        value = identity.collect(source, lambda: None)
        self.assertEqual(value["modules"][0]["status"], "unavailable")
        self.assertNotIn("pe", value["modules"][0])
        module_receipt.validate_identity(value)

    def test_overlapping_duplicate_boolean_and_excess_module_descriptors(self):
        original = Source().modules()[0]
        bad = [[original, original], [dict(original, base=True)], [dict(original, size=True)],
               [dict(original, path="relative.dll")], [dict(original, base=(1 << 63) - 1)],
               [original] * (identity.MAX_MODULES + 1)]
        for rows in bad:
            with self.subTest(rows=len(rows)):
                with self.assertRaises(ValueError): identity.ordered_modules(rows)

    def test_no_disk_hash_or_acceptance_promotion(self):
        value = observed()
        for key, mutation in (("disk_file_sha256", "0" * 64), ("disk_file_correspondence", "exact")):
            bad = copy.deepcopy(value); bad["modules"][0][key] = mutation
            with self.assertRaises(ValueError): module_receipt.validate_identity(bad)
        for key in ("symbols_loaded", "root_cause_proven", "full_T34_accepted", "memory_dump_saved"):
            bad = copy.deepcopy(value); bad[key] = True
            with self.assertRaises(ValueError): module_receipt.validate_identity(bad)

    def test_reader_rejects_bool_counters_wrong_rsds_and_out_of_range(self):
        value = observed()
        mutations = [lambda d: d.update(read_calls=True),
            lambda d: d.update(read_calls=1),
            lambda d: d.update(limits={key: float(value) for key, value in d["limits"].items()}),
            lambda d: d["modules"][0]["codeview"].update(age=True),
            lambda d: d["modules"][0]["codeview"].update(guid="0" * 32),
            lambda d: d["modules"][0]["codeview"].update(pdb_name="../fake.pdb"),
            lambda d: d["modules"][0]["codeview"].update(rva=SIZE),
            lambda d: d.update(read_bytes=1)]
        for mutation in mutations:
            bad = copy.deepcopy(value); mutation(bad)
            with self.assertRaises(ValueError): module_receipt.validate_identity(bad)


class TraceControls(unittest.TestCase):
    def test_context_and_rva_are_bound_without_exact_symbol_claim(self):
        frame, raw = event_fixture()
        events = module_receipt.map_event_records(frame, raw, observed()["modules"], 77)
        self.assertEqual(events[0]["status"], "metadata-bound")
        self.assertEqual(events[0]["stack"][0]["rva"], 0x2000)
        self.assertEqual(events[0]["stack"][0]["pdb"]["guid"], GUID)
        self.assertFalse(events[0]["ownership_proven"])
        self.assertNotIn("exact_symbol", events[0]["stack"][0])

    def test_foreign_or_missing_allocation_context_does_not_use_current_pid(self):
        for kwargs in ({"pid": 78}, {"missing": True}):
            frame, raw = event_fixture(**kwargs)
            events = module_receipt.map_event_records(frame, raw, observed()["modules"], 77)
            self.assertEqual(events[0]["status"], "unavailable")
            self.assertEqual(events[0]["stack"], [])

    def test_duplicate_context_or_different_trace_handle_refused(self):
        frame, raw = event_fixture()
        for bad in (raw + b"Thread ID = 0x5, Process ID = 0x4d\n", raw.replace(b"0x10 - OPEN", b"0x11 - OPEN")):
            with self.assertRaises(ValueError):
                module_receipt.trace_contexts(bad, frame["records"])

    def test_missing_codeview_or_unmapped_pc_is_not_exact(self):
        frame, raw = event_fixture()
        rows = observed()["modules"]
        rows[0]["codeview"] = {"status": "unavailable", "reason": "not mapped"}
        self.assertEqual(module_receipt.map_event_records(frame, raw, rows, 77)[0]["status"], "unavailable")
        frame["records"][0]["stack"][0]["address"] = BASE + SIZE
        self.assertEqual(module_receipt.map_event_records(frame, raw, observed()["modules"], 77)[0]["status"],
                         "unavailable")

    def test_old_artifact_without_sidecars_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)
            (path / "frames.json").write_text("{}")
            with self.assertRaisesRegex(ValueError, "missing or unbounded diagnostic file"):
                module_receipt.verify_modules(path)

    def test_wrapper_does_not_replace_any_existing_uia_workload_method(self):
        class BaseWorkload:
            def run(self): return "original-run"
            def reopen(self): return "original-reopen"
            def transition(self): return "original-transition"
            def checkpoint(self): return "original-checkpoint"
        with patch.object(module_capture, "make_workload", return_value=BaseWorkload):
            wrapped = module_capture.workload(Path("unused"))
        for name in ("run", "reopen", "transition", "checkpoint"):
            self.assertIs(getattr(wrapped, name), getattr(BaseWorkload, name))


class SidecarControls(unittest.TestCase):
    def test_complete_frame_bound_sidecars_do_not_claim_symbols_or_acceptance(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary); sidecar_fixture(path)
            result = module_receipt.verify_modules(path)
            self.assertEqual((result["status"], result["sidecars"], result["settled_50_metadata_bound_events"]),
                             ("complete", 12, 1))
            self.assertFalse(result["exact_symbol_resolution"])
            self.assertFalse(result["allocation_time_module_generation_proven"])
            self.assertFalse(result["full_T34_accepted"])

    def test_one_bound_event_cannot_hide_another_unmapped_event(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)
            sidecar_fixture(path, [(16, BASE + 0x2000, 77), (20, BASE + SIZE, 77)])
            result = module_receipt.verify_modules(path)
            self.assertEqual((result["status"], result["settled_50_event_records"],
                              result["settled_50_metadata_bound_events"]), ("unavailable", 2, 1))

    def test_missing_codeview_is_recorded_as_unavailable(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary); sidecar_fixture(path)
            rewrite_sidecar(path, lambda data: data["identity"]["modules"][0].update(
                codeview={"status": "unavailable", "reason": "CodeView has no mapped RVA"}))
            result = module_receipt.verify_modules(path)
            self.assertEqual(result["status"], "unavailable")
            self.assertEqual(result["settled_50_metadata_bound_events"], 0)

    def test_sidecar_raw_hash_and_semantic_source_binding_are_both_required(self):
        mutations = [lambda d: d.update(nonce="b" * 32), lambda d: d.update(pid=78),
                     lambda d: d.update(image_sha256="0" * 64), lambda d: d.update(status="failed"),
                     lambda d: d["frame"].update(sha256="0" * 64),
                     lambda d: d["frame"].update(phase="settled_26")]
        for mutation in mutations:
            with self.subTest(mutation=mutations.index(mutation)), tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary); sidecar_fixture(path)
                rewrite_sidecar(path, mutation)
                with self.assertRaises(ValueError): module_receipt.verify_modules(path)
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary); sidecar_fixture(path)
            rewrite_sidecar(path, lambda d: d.update(pid=78), update_hash=False)
            with self.assertRaisesRegex(ValueError, "raw bytes differ"):
                module_receipt.verify_modules(path)

    def test_extra_file_or_hidden_memory_payload_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary); sidecar_fixture(path)
            (path / "module-identities/unexpected.bin").write_bytes(b"synthetic")
            with self.assertRaisesRegex(ValueError, "inventory"):
                module_receipt.verify_modules(path)
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary); sidecar_fixture(path)
            rewrite_sidecar(path, lambda d: d["identity"]["modules"][0].update(memory_bytes="not allowed"))
            with self.assertRaisesRegex(ValueError, "fields differ"):
                module_receipt.verify_modules(path)

    def test_wrong_index_frame_count_or_unfinished_detach_refused(self):
        for mutation in (lambda d: d["entries"].pop(), lambda d: d.update(detached=False),
                         lambda d: d.update(pid=78), lambda d: d.update(nonce="b" * 32)):
            with tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary); sidecar_fixture(path)
                index_path = path / "module-identities/index.json"
                value = json.loads(index_path.read_text()); mutation(value); write_json(index_path, value)
                with self.assertRaises(ValueError): module_receipt.verify_modules(path)

    def test_original_workload_and_legacy_readers_remain_byte_identical(self):
        root = Path(__file__).parent
        expected = {
            "capture.py": "75da113df2cfb58fbcb74a8be591224eb401593eaf4f612c006da0b7e50fb035",
            "controller.py": "e79f9fffe76f7a31ba69b0d7a64591972ce5d20a8ecf920019d7fba5c6b05ef5",
            "receipt.py": "6c847a0eb8245847f232bd173bf0636a929ab4d25af1deb70e854e43d89e29ee",
            "protocol.py": "b427ca7b25011009baca1ea1017be47011731c7d9aba7d8f92ba2a9ec2ad0d86",
            "idle_capture.py": "7825b750296886eb5656a9c21a007229f4b4c67cf8abb2a6f057cce465b704f2",
            "idle_receipt.py": "53108aeefb3550f3a3d491967fd05525060411e4f7c1b54894fc8f5de6956cf8",
            "stage_client.py": "f0b149525f6f105e1adf3a83853160271c0567bd2db637df3c59da8d5c73ac6c",
            "failure.py": "6a7628d849958df4e72781a5dba25ac41076854356a82976223932fb110ae065"}
        for name, digest in expected.items():
            self.assertEqual(hashlib.sha256((root / name).read_bytes()).hexdigest(), digest, name)


if __name__ == "__main__":
    unittest.main()
