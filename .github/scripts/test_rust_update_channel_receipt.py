"""Small negative controls for the independent update-channel reader.

These synthetic records test refusal boundaries only. They are never a native
proof, a publisher signature, a real package, or an acceptance result.
"""
import copy
from pathlib import Path
import struct
import tempfile
from types import SimpleNamespace
import unittest
import zlib

import rust_update_channel_receipt as proof


def dialog_palette_png(width=720, height=568, missing=None, blank=False):
    """Synthetic parser-only raster; never native evidence or a UI screenshot."""
    colors = [(8, 9, 20), (20, 22, 43), (43, 48, 75), (68, 255, 223)]
    colors.extend((120 + n, 70 + n, 190 + n) for n in range(12))
    size = width * height
    counts = [size * 75 // 100, size * 9 // 100, size // 100, size // 100]
    counts.extend([(size - sum(counts)) // 12] * 12)
    counts[0] += size - sum(counts)
    rgb = b"".join(bytes(colors[0] if blank or index == missing else color) * count
                   for index, (color, count) in enumerate(zip(colors, counts)))
    rows = b"".join(b"\0" + rgb[y * width * 3:(y + 1) * width * 3] for y in range(height))
    def chunk(kind, raw):
        return struct.pack(">I", len(raw)) + kind + raw + struct.pack(">I", zlib.crc32(kind + raw) & 0xffffffff)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


class UpdatePanelPaletteTests(unittest.TestCase):
    def test_native_controls_do_not_require_setup_wizard_surface_area(self):
        value = proof.update_panel_png(dialog_palette_png())
        self.assertLess(value["surface_pixels"], 720 * 568 // 8)
        self.assertGreater(value["surface_pixels"], 1000)

    def test_blank_foreign_or_incomplete_palette_is_refused(self):
        for raw in [dialog_palette_png(blank=True),
                    *(dialog_palette_png(missing=index) for index in (1, 2, 3))]:
            with self.assertRaises(ValueError):
                proof.update_panel_png(raw)

    def test_dimensions_crc_and_extra_bytes_are_refused(self):
        valid = dialog_palette_png()
        broken = bytearray(valid); broken[-1] ^= 1
        for raw in (dialog_palette_png(width=719), bytes(broken), valid + b"hidden"):
            with self.assertRaises(ValueError):
                proof.update_panel_png(raw)


def wire(tag, request=1, epoch=1, **values):
    raw = bytearray(192)
    raw[:8] = b"PNUPCH1\0"
    struct.pack_into("<HHIII", raw, 8, 1, tag, 101, 102, 103)
    raw[24:40], raw[40:56], raw[56:88] = (1).to_bytes(16, "little"), (2).to_bytes(16, "little"), b"a" * 32
    struct.pack_into("<QQ", raw, 88, request, epoch)
    for at, data in values.items():
        at = int(at)
        raw[at:at + len(data)] = data
    return bytes(raw)


def offer():
    return (3).to_bytes(16, "little") + struct.pack("<Q", 22) + b"b" * 20 + struct.pack("<Q", 100)


def stage_bytes(policy=None):
    policy = b"PNUPREF2\0" + struct.pack("<Q", 3) if policy is None else policy
    fields = ["PNUPSTG1", "1" * 32, proof.digest(b"http://127.0.0.1:12345/channel/portable.zip"),
              proof.digest(b"actual identity bytes\n"), "a" * 64, "21", "1", policy.hex(),
              "22", "b" * 40, "100", "c" * 64, "d" * 64, ""]
    return "\n".join(fields).encode("ascii")


STAGE_ARGS = dict(source="http://127.0.0.1:12345/channel/portable.zip", installation=b"actual identity bytes\n",
                  current="a" * 64, high_water=21, target=(22, "b" * 40, 100, "c" * 64, "d" * 64))


def http_row(index, phase, suffix, body):
    return dict(index=index, phase=phase, path="/channel/portable.zip" + suffix,
        method="GET", status=200, content_length=len(body),
        headers=dict(host="127.0.0.1:12345", authorization=None, proxy_authorization=None,
                     cookie=None, range=None, accept_encoding="identity"),
        body_bytes=len(body), body_sha256=proof.digest(body), held=False, released=False, finished=True)


def metadata_requests():
    bodies = {"": b"unaltered zip fixture", ".key": b"key", ".pnup4": b"manifest", ".sig": b"sig"}
    rows = [http_row(i, phase, suffix, bodies[suffix]) for i, (phase, suffix) in
            enumerate((phase, suffix) for phase in ("notify", "manual-off") for suffix in proof.SIDECARS)]
    return bodies, rows


def trace_fixture(name):
    """Parser-only protocol composition; never written into a native artifact."""
    passive, _ = proof.handoff.synthetic_trace()
    returning, expected = proof.returned.synthetic_trace(cancelled=False)
    old = passive.decode().splitlines()
    identity = bytes.fromhex(old[2].split()[1])[12:88]
    lines = [old[0], "CHANNEL_CAPABILITY PNUPCH1", *old[1:3]]
    length, commit = 100, "b" * 40
    pins = {"A": dict(portable_sha256=expected["current"]),
            "B": dict(portable_sha256=expected["target"], sequence=expected["sequence"], commit=commit)}

    def emit(direction, tag, request, epoch, **values):
        raw = bytearray(wire(tag, request, epoch, **values))
        raw[12:88] = identity
        lines.append(direction + " " + raw.hex())

    def target(number):
        return (number.to_bytes(16, "little") + struct.pack("<Q", expected["sequence"]) +
                bytes.fromhex(commit) + struct.pack("<Q", length))

    def check(request, epoch, mode, trigger, terminal=None, handle=0):
        emit("UPRX", 3, request, epoch, **{"104": bytes((mode, trigger))})
        if terminal:
            emit("UPTX", terminal, request, epoch, **{"112": target(handle)})

    def sync(request, epoch, mode):
        emit("UPRX", 2, request, epoch, **{"104": bytes((mode,))})
        emit("UPTX", 102, request, epoch)

    emit("UPRX", 1, 1, 1)
    emit("UPTX", 101, 1, 1, **{"106": b"\1"})
    if name == "next-launch":
        sync(2, 2, 0)
        check(3, 2, 0, 1)
        emit("UPTX", 108, 3, 2, **{"112": struct.pack("<QQ", length, length)})
        emit("UPTX", 105, 3, 2, **{"112": target(0x9abc)})
        lines.extend(old[-3:])
    else:
        check(2, 1, 1, 1, 104, 0x1111)
        sync(3, 2, 2)
        check(4, 2, 2, 2, 104, 0x2222)
        emit("UPRX", 4, 5, 2, **{"104": b"\2", "112": target(0x2222)})
        emit("UPTX", 108, 5, 2, **{"112": struct.pack("<QQ", 50, length)})
        emit("UPRX", 5, 6, 2, **{"112": struct.pack("<Q", 5)})
        emit("UPTX", 106, 6, 2)
        sync(7, 3, 0)
        check(8, 3, 0, 1)
        emit("UPTX", 108, 8, 3, **{"112": struct.pack("<QQ", 50, length)})
        sync(9, 4, 2)
        sync(10, 5, 0)
        check(11, 5, 0, 1)
        emit("UPTX", 108, 11, 5, **{"112": struct.pack("<QQ", length, length)})
        emit("UPTX", 105, 11, 5, **{"112": target(0x9abc)})
        emit("UPRX", 6, 12, 5, **{"112": target(0x9abc)})
        ready = (0x9abc).to_bytes(16, "little") + bytes.fromhex(expected["target"]) + struct.pack("<Q", expected["sequence"])
        emit("UPTX", 109, 12, 5, **{"112": ready})
        for line in returning.decode().splitlines()[2:]:
            if line.startswith(("RX ", "TXQ ")):
                direction, encoded = line.split()
                raw = bytearray.fromhex(encoded)
                raw[:8] = b"PNUPCH1\0"
                struct.pack_into("<H", raw, 10, struct.unpack_from("<H", raw, 10)[0] + 1000)
                lines.append(("UPRX" if direction == "RX" else "UPTX") + " " + raw.hex())
            else:
                lines.append("CHANNEL_" + line if line.startswith("APPLY_") else line)
    arguments = (dict(name=name, setup_hwnd=201), pins, {"B": SimpleNamespace(raw=b"x" * length)},
                 dict(setup=dict(pid=101), helper=dict(pid=102), studio=dict(pid=103)))
    return ("\n".join(lines) + "\n").encode(), arguments


def test_log_fixture(folder):
    """Only a reader unit fixture: the small MZ marker is never executed."""
    def save(name, raw):
        (folder / name).write_bytes(raw)
        return dict(file=name, bytes=len(raw), sha256=proof.digest(raw))

    executable = r"C:\parser-fixture\pianino_channel_tests.exe"
    argv = ["rustc", "--edition=2024", "-Dwarnings", "--test", "--cfg", "current_setup",
            "--cfg", "current_setup_test", "--cfg", "current_native_proof",
            "../Release3187Upgrade/Current/supervisor.rs", "-o", executable]
    names = list(proof.NATIVE_TESTS) + ["unexecuted::catalogue_entry"]
    listing = "".join(name + ": test\n" for name in names) + f"\n{len(names)} tests, 0 benchmarks\n"
    empty = save("empty.log", b"")
    runs = []
    for i, name in enumerate(proof.NATIVE_TESTS):
        text = (f"\nrunning 1 test\ntest {name} ... ok\n\n"
                f"test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; {len(names) - 1} filtered out; finished in 0.01s\n")
        runs.append(dict(name=name, argv=[executable, name, "--exact", "--nocapture", "--test-threads=1"],
                         exit_code=0, stdout=save(f"test-{i}.log", text.encode()), stderr=empty))
    return dict(compile_exit=0, compile_log=empty, binary=save("reader-fixture.bin", b"MZ-parser-only"),
                compile_argv=argv, catalogue=dict(exit_code=0, stdout=save("catalogue.log", listing.encode()), stderr=empty),
                runs=runs)


class ReaderControls(unittest.TestCase):
    def test_legacy_and_versioned_policy_keep_explicit_revision(self):
        self.assertEqual(proof.policy(None), dict(mode=1, revision=0, epoch=1))
        self.assertEqual(proof.policy(b"PNUPREF1\x02"), dict(mode=2, revision=0, epoch=1))
        self.assertEqual(proof.policy(b"PNUPREF2\0" + struct.pack("<Q", 8)), dict(mode=0, revision=8, epoch=9))

    def test_unknown_partial_and_overflow_policy_are_not_defaults(self):
        for raw in (b"", b"PNUPREF1", b"PNUPREF1\x03", b"PNUPREF2\0" + bytes(8),
                    b"PNUPREF2\0" + b"\xff" * 8, b"PNUPREF2\0" + bytes(9), bytes(65)):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                proof.policy(raw)

    def test_marker_binds_all_original_context_and_target_fields(self):
        result = proof.marker(stage_bytes(), **STAGE_ARGS)
        self.assertEqual(result["policy"], dict(mode=0, revision=3, epoch=4))
        self.assertTrue(result["automatic"])

    def test_marker_cannot_cross_channel_installation_current_or_floor(self):
        for key, value in (("source", "http://127.0.0.1:12346/channel/portable.zip"),
                           ("installation", b"different identity\n"), ("current", "e" * 64), ("high_water", 22),
                           ("target", (23, "b" * 40, 100, "c" * 64, "d" * 64))):
            with self.subTest(key=key), self.assertRaises(ValueError):
                proof.marker(stage_bytes(), **dict(STAGE_ARGS, **{key: value}))

    def test_automatic_stage_cannot_reuse_notify_or_off_consent(self):
        for mode in (1, 2):
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                proof.marker(stage_bytes(b"PNUPREF2" + bytes((mode,)) + struct.pack("<Q", 3)), **STAGE_ARGS)

    def test_marker_refuses_partial_noncanonical_and_unknown_fields(self):
        raw = stage_bytes()
        for changed in (raw[:-1], raw + b"extra\n", raw.replace(b"\n21\n", b"\n021\n"),
                        raw.replace(b"1" * 32, b"0" * 32, 1), raw.replace(b"\n", b"\r\n"), b"x" * 1537):
            with self.subTest(changed=changed[:30]), self.assertRaises(ValueError):
                proof.marker(changed, **STAGE_ARGS)

    def test_wire_hello_and_metadata_preserve_identity_epoch_and_offer(self):
        hello = proof.packet(wire(1))
        self.assertEqual((hello["request"], hello["epoch"], hello["identity"]["studio_pid"]), (1, 1, 103))
        available = proof.packet(wire(104, 3, 7, **{"112": offer()}))
        self.assertEqual(available["offer"], dict(id=f"{3:032x}", sequence=22, build=(b"b" * 20).hex(), length=100))

    def test_every_request_and_reply_tag_has_a_closed_shape(self):
        samples = [wire(1), wire(2, **{"104": b"\2"}), wire(3, **{"104": b"\1\1"}),
                   wire(4, **{"104": b"\2", "112": offer()}),
                   wire(5, **{"112": struct.pack("<Q", 1)}), wire(6, **{"112": offer()}),
                   wire(101, **{"106": b"\1"}), wire(102), wire(103),
                   wire(104, **{"112": offer()}), wire(105, **{"112": offer()}), wire(106),
                   wire(107, **{"106": b"\4"}), wire(108, **{"112": struct.pack("<QQ", 33, 100)}),
                   wire(109, **{"112": (3).to_bytes(16, "little") + b"c" * 32 + struct.pack("<Q", 22)})]
        for raw in samples:
            with self.subTest(tag=struct.unpack_from("<H", raw, 10)[0]):
                proof.packet(raw)
                changed = bytearray(raw); changed[191] = 1
                with self.assertRaises(ValueError): proof.packet(bytes(changed))

    def test_wire_rejects_bad_length_version_tag_and_nonzero_reserved_data(self):
        raw = wire(1)
        changed = [raw[:-1], raw + b"\0", b"PNOWNER\0" + raw[8:], wire(7), wire(1, 0), wire(1, epoch=0)]
        for offset, byte in ((8, 2), (104, 1), (106, 1), (112, 1), (191, 1)):
            item = bytearray(raw); item[offset] = byte; changed.append(bytes(item))
        for item in changed:
            with self.subTest(item=item[:12]), self.assertRaises(ValueError): proof.packet(item)

    def test_wire_rejects_invalid_pids_nonces_and_progress(self):
        samples = [wire(108, **{"112": struct.pack("<QQ", 101, 100)}),
                   wire(108, **{"112": bytes(16)}), wire(104, **{"112": bytes(16) + offer()[16:]})]
        for at, value in ((12, bytes(4)), (16, struct.pack("<I", 101)), (24, bytes(16))):
            raw = bytearray(wire(1)); raw[at:at + len(value)] = value; samples.append(bytes(raw))
        for raw in samples:
            with self.subTest(raw=raw[:24]), self.assertRaises(ValueError): proof.packet(raw)

    def test_return_ready_is_not_a_return_grant(self):
        raw = wire(109, **{"112": (3).to_bytes(16, "little") + b"c" * 32 + struct.pack("<Q", 22)})
        value = proof.packet(raw)
        self.assertEqual(value["envelope"], "message")
        self.assertNotIn("begin", value)
        self.assertEqual(value["prepared"]["package"], (b"c" * 32).hex())

    def test_trace_direction_identity_and_frame_bound_are_enforced(self):
        identity = proof.packet(wire(1))["identity"]
        raw = ("PNOWNER-TRACE1 preserved\nUPRX " + wire(1).hex() + "\nUPTX " +
               wire(101, **{"106": b"\1"}).hex() + "\n").encode()
        self.assertEqual(len(proof.channel_frames(raw, identity)), 2)
        for changed, expected in ((raw.replace(b"UPRX", b"UPTX"), identity),
                                  (raw[:-1], identity), (raw, dict(identity, studio_pid=104)),
                                  (b"x" * 65537, identity)):
            with self.subTest(changed=changed[:20]), self.assertRaises(ValueError):
                proof.channel_frames(changed, expected)

    def test_http_notify_and_manual_off_have_only_three_sidecars(self):
        bodies, rows = metadata_requests()
        grouped = proof.http_requests(rows, bodies, 12345)
        self.assertEqual(len(grouped["notify"]), 3)
        self.assertEqual(grouped["off"], [])

    def test_http_extra_zip_off_network_and_credential_return_are_refused(self):
        bodies, rows = metadata_requests()
        mutations = []
        for phase in ("notify", "off", "ordinary", "restart"):
            mutations.append(rows + [http_row(len(rows), phase, "", bodies[""])])
        for field, value in (("cookie", "fixture-cookie"), ("authorization", "secret"),
                             ("host", "other.example"), ("range", "bytes=3-")):
            changed = copy.deepcopy(rows); changed[0]["headers"][field] = value; mutations.append(changed)
        for changed in mutations:
            with self.subTest(changed=changed[0]), self.assertRaises(ValueError):
                proof.http_requests(changed, bodies, 12345)

    def test_http_prefix_digest_and_worker_completion_are_not_boolean_claims(self):
        bodies, rows = metadata_requests()
        for key, value in (("body_sha256", "0" * 64), ("body_bytes", 0), ("finished", False),
                           ("status", 302), ("content_length", 0), ("index", 2)):
            changed = copy.deepcopy(rows); changed[0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                proof.http_requests(changed, bodies, 12345)

    def test_wrapped_return_preserves_actual_original_commit_and_exit_rules(self):
        raw, args = trace_fixture("policy-return")
        result = proof.trace_evidence(raw, *args)
        self.assertTrue(result["explicit_return"])
        self.assertEqual(len(result["requests"]), 12)
        self.assertEqual(set(result["progress"]), {5, 8, 11})

    def test_queued_return_ready_cannot_replace_commit_exit_or_apply_order(self):
        raw, args = trace_fixture("policy-return")
        lines = raw.decode().splitlines()
        commit = next(line for line in lines if line.startswith("UPRX ") and
                      struct.unpack_from("<H", bytes.fromhex(line.split()[1]), 10)[0] == 1004)
        early = lines.copy()
        start = next(line for line in early if line.startswith("CHANNEL_APPLY_START "))
        early.remove(start)
        early.insert(early.index("EXIT 103 0 102 0 1 1 1"), start)
        mutations = (raw.replace((commit + "\n").encode(), b""),
                     raw.replace(b"EXIT 103 0 102 0 1 1 1", b"EXIT 103 0 102 0 1 0 1"),
                     ("\n".join(early) + "\n").encode(),
                     raw.replace(b"CHANNEL_APPLY_START", b"UPRX_LATE"))
        for changed in mutations:
            with self.subTest(changed=changed[-100:]), self.assertRaises(ValueError):
                proof.trace_evidence(changed, *args)

    def test_automatic_stage_and_ordinary_close_do_not_grant_return(self):
        raw, args = trace_fixture("next-launch")
        result = proof.trace_evidence(raw, *args)
        self.assertFalse(result["explicit_return"])
        self.assertEqual(len(result["requests"]), 3)
        changed = raw.replace(b"NO_APPLY\n", b"CHANNEL_APPLY_PERMIT 1 00000000000000000000000000009abc\n")
        with self.assertRaises(ValueError):
            proof.trace_evidence(changed, *args)

    def test_native_test_logs_require_exact_executed_names_and_catalogue_counts(self):
        with tempfile.TemporaryDirectory(prefix="pianino-channel-reader-") as temp:
            folder = Path(temp)
            value = test_log_fixture(folder)
            self.assertEqual(proof.test_evidence(folder, value), 6)
            changed = copy.deepcopy(value)
            changed["runs"][0]["argv"].remove("--exact")
            with self.assertRaises(ValueError):
                proof.test_evidence(folder, changed)
            row = value["runs"][0]["stdout"]
            path = folder / row["file"]
            raw = path.read_bytes().replace(b"1 passed; 0 failed", b"0 passed; 0 failed")
            path.write_bytes(raw)
            row.update(bytes=len(raw), sha256=proof.digest(raw))
            with self.assertRaises(ValueError):
                proof.test_evidence(folder, value)


if __name__ == "__main__":
    unittest.main()
