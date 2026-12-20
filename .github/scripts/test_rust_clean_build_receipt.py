#!/usr/bin/env python3
"""Small synthetic reader tests; these fixtures provide no native-build evidence."""
import copy
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import rust_clean_build_receipt as reader
import rust_clean_build as collector


def synthetic_pe():
    raw = bytearray(1024)
    raw[:2] = b"MZ"
    struct.pack_into("<I", raw, 60, 128)
    raw[128:132] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", raw, 132, 0x8664, 1, 123456, 0, 0, 240, 0x22)
    optional = 152
    struct.pack_into("<H", raw, optional, 0x20B)
    struct.pack_into("<Q", raw, optional + 24, 0x140000000)
    struct.pack_into("<I", raw, optional + 60, 512)
    struct.pack_into("<H", raw, optional + 68, 2)
    struct.pack_into("<I", raw, optional + 108, 16)
    section = optional + 240
    raw[section:section + 8] = b".text\0\0\0"
    struct.pack_into("<IIII", raw, section + 8, 16, 4096, 512, 512)
    raw[512:528] = bytes(range(16))
    return bytes(raw)


class ReaderTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.a, self.b = self.root / "a", self.root / "b"
        self.run = {"commit": "1" * 40, "id": "12345", "attempt": "1", "repository": "fixture/Pianino"}
        self.source = {"commit": self.run["commit"], "tree": "2" * 40, "files": {"fixture.rs":
                       {**reader.descriptor(b"fixture"), "git_blob": "3" * 40}}}
        self.resources = {"resources/bank.bin": b"PNPIANO1synthetic", "resources/WebView2Loader.dll": b"fixture-loader"}
        self.pins = {name: reader.descriptor(raw) for name, raw in self.resources.items()}
        for replica, folder in (("a", self.a), ("b", self.b)):
            self.make_replica(replica, folder)

    def make_replica(self, replica, folder):
        environment = {
            "image_os": "win22", "image_version": "20261214.1.0", "os_version": "10.0.fixture",
            "architecture": "AMD64", "python_version": "3.fixture", "python_executable": r"C:\Python\python.exe",
            "workspace": r"D:\a\Pianino\Pianino", "runner_temp": r"D:\a\_temp",
            "rustc_verbose": "rustc 1.88.0 (fixture)\nbinary: rustc\nhost: x86_64-pc-windows-msvc\nrelease: 1.88.0\n",
            "cargo_verbose": "cargo 1.88.0 (fixture)\n", "rust_cfg": 'target_arch="x86_64"\n',
            "windows_locale": {"user": "en-US", "system": "en-US", "ansi_code_page": 1252, "oem_code_page": 437},
            "windows_sdk_components": {
                "10.0.10240.0": {"um": False, "ucrt": True, "tools": False},
                "10.0.26100.0": {"um": True, "ucrt": True, "tools": False},
            },
            "variables": {name: "" for name in reader.VARIABLES},
            "rust_toolchain": {name: reader.descriptor(b"tool") for name in
                               ("bin/rustc.exe", "bin/cargo.exe", "lib/rustlib/x86_64-pc-windows-msvc/lib/std.rlib")},
            "msvc_sdk": {name: reader.descriptor(b"tool") for name in
                         ("vs/17/VC/Tools/MSVC/14/bin/Hostx64/x64/link.exe",
                          "vs/17/VC/Tools/MSVC/14/lib/x64/libcmt.lib",
                          "windows-sdk/Lib/10.0.10240.0/ucrt/x64/ucrt.lib",
                          "windows-sdk/Lib/10.0.26100.0/um/x64/kernel32.lib",
                          "windows-sdk/Lib/10.0.26100.0/ucrt/x64/ucrt.lib")},
        }
        files = {**{"bin/" + name: synthetic_pe() for name in reader.BINARIES}, **self.resources}
        commands, logs = {}, {}
        for key, (argv, cwd) in reader.expected_commands(environment).items():
            commands[key] = {"argv": argv, "cwd": cwd, "exit_code": 0,
                             "stdout": f"logs/{key}.stdout.log", "stderr": f"logs/{key}.stderr.log"}
            for stream in ("stdout", "stderr"):
                logs[f"logs/{key}.{stream}.log"] = (key + " " + replica + " " + stream).encode()
        for name, raw in {**files, **logs}.items():
            path = folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        data = {"schema": reader.SCHEMA, "replica": replica, "run": self.run,
                "machine": {"computer_name": "vm-" + replica, "runner_name": "runner-" + replica,
                            "smbios_uuid": "1" * 31 + replica},
                "source": self.source, "environment": environment, "clean": reader.CLEAN,
                "commands": commands, "source_assets": reader.SOURCE_ASSETS,
                "files": {name: reader.descriptor(raw) for name, raw in files.items()},
                "logs": {name: reader.descriptor(raw) for name, raw in logs.items()}, "scope": reader.SCOPE}
        (folder / "collection.json").write_bytes(reader.json_bytes(data))

    def receipt(self, folder=None):
        return reader.parse_json(((folder or self.b) / "collection.json").read_bytes())

    def save(self, data, folder=None):
        ((folder or self.b) / "collection.json").write_bytes(reader.json_bytes(data))

    def result(self):
        return reader.compare(self.a, self.b, self.source, self.run, self.pins)

    def reject(self, fragment=None):
        result = self.result()
        self.assertFalse(result["comparison_passed"])
        self.assertFalse(result["scope"]["full_release_accepted"])
        self.assertFalse(result["normalization_applied"])
        if fragment:
            self.assertIn(fragment, " ".join(result["errors"]))
        return result

    def mutate_binary(self, offset, *, repin=True):
        path = self.b / "bin/pianino-neon.exe"
        raw = bytearray(path.read_bytes())
        raw[offset] ^= 1
        path.write_bytes(raw)
        if repin:
            data = self.receipt()
            data["files"]["bin/pianino-neon.exe"] = reader.descriptor(raw)
            self.save(data)

    def test_equal_raw_payload_passes_only_build_comparison(self):
        result = self.result()
        self.assertTrue(result["comparison_passed"])
        self.assertTrue(result["environment_equal"])
        self.assertTrue(result["raw_equal"])
        self.assertEqual(result["differences"], [])
        self.assertEqual(result["scope"], reader.SCOPE)
        self.assertFalse(result["scope"]["publisher_signature_verified"])
        self.assertFalse(result["scope"]["portable_packaged"])
        # Actual build logs are retained and checked, but their elapsed text is
        # not part of application byte equivalence.
        self.assertNotEqual(result["replicas"]["a"]["files"]["logs/build.stdout.log"],
                            result["replicas"]["b"]["files"]["logs/build.stdout.log"])

    def test_changed_code_byte_recomputed_hash_still_fails(self):
        self.mutate_binary(519)
        result = self.reject()
        difference = result["differences"][0]
        self.assertEqual(difference["path"], "bin/pianino-neon.exe")
        self.assertEqual(difference["different_bytes_in_common_length"], 1)
        self.assertEqual(difference["first_different_bytes"][0]["offset"], 519)

    def test_changed_timestamp_is_reported_not_normalized(self):
        self.mutate_binary(136)
        result = self.reject()
        self.assertIn("/timestamp", result["differences"][0]["pe_difference_fields"])
        self.assertEqual(result["external_signature_or_timestamp_exemptions"], [])

    def test_changed_overlay_byte_is_not_hidden_by_sections(self):
        path = self.b / "bin/pianino-neon.exe"
        path.write_bytes(path.read_bytes() + b"extra-overlay")
        data = self.receipt()
        data["files"]["bin/pianino-neon.exe"] = reader.descriptor(path.read_bytes())
        self.save(data)
        result = self.reject()
        self.assertEqual(result["differences"][0]["length_delta_b_minus_a"], 13)

    def test_mutated_bytes_with_stale_receipt_rejected(self):
        self.mutate_binary(519, repin=False)
        self.reject("actual retained bytes differ")

    def test_environment_difference_blocks_even_equal_exes(self):
        cases = ((None, "image_version", "20261214.changed", "/image_version"),
                 ("windows_locale", "user", "ru-RU", "/windows_locale/user"),
                 ("windows_locale", "system", "ru-RU", "/windows_locale/system"),
                 ("windows_locale", "ansi_code_page", 1251, "/windows_locale/ansi_code_page"),
                 ("windows_locale", "oem_code_page", 866, "/windows_locale/oem_code_page"),
                 ("variables", "LANG", "ru_RU.UTF-8", "/variables/LANG"),
                 ("variables", "LC_ALL", "C", "/variables/LC_ALL"),
                 ("variables", "TZ", "Europe/Moscow", "/variables/TZ"))
        old = self.receipt()
        for section, name, value, field in cases:
            with self.subTest(field=field):
                data = copy.deepcopy(old)
                target = data["environment"] if section is None else data["environment"][section]
                target[name] = value
                self.save(data)
                result = self.reject()
                self.assertTrue(result["raw_equal"])
                self.assertEqual(result["environment_difference_fields"], [field])
        self.save(old)

    def test_locale_snapshot_is_required_and_bounded(self):
        old = self.receipt()
        for field, value in (("user", "x" * 85), ("system", ""),
                             ("ansi_code_page", True), ("oem_code_page", 65536)):
            with self.subTest(field=field):
                data = copy.deepcopy(old)
                data["environment"]["windows_locale"][field] = value
                self.save(data)
                self.reject("invalid Windows")
        data = copy.deepcopy(old)
        del data["environment"]["windows_locale"]
        self.save(data)
        self.reject("environment schema differs")
        self.save(old)

    def test_actual_toolchain_byte_pin_difference_blocks(self):
        data = self.receipt()
        data["environment"]["msvc_sdk"]["windows-sdk/Lib/10.0.26100.0/um/x64/kernel32.lib"]["sha256"] = "a" * 64
        self.save(data)
        result = self.reject()
        self.assertFalse(result["environment_equal"])

    def test_wrong_compiler_version_rejected(self):
        data = self.receipt()
        data["environment"]["rustc_verbose"] = data["environment"]["rustc_verbose"].replace("1.88.0", "1.89.0")
        self.save(data)
        self.reject("exact Rust 1.88.0")

    def test_missing_native_tool_inventory_rejected(self):
        data = self.receipt()
        data["environment"]["msvc_sdk"].pop("windows-sdk/Lib/10.0.26100.0/um/x64/kernel32.lib")
        self.save(data)
        self.reject("incomplete MSVC")

    def test_partial_sdk_catalog_is_explicit_and_does_not_hide_missing_components(self):
        # The positive fixture includes the actual runner's UCRT-only older
        # version alongside a complete SDK; both still participate in equality.
        data = self.receipt()
        data["environment"]["windows_sdk_components"]["10.0.10240.0"]["um"] = True
        self.save(data)
        self.reject("component presence differs")
        data["environment"]["windows_sdk_components"]["10.0.10240.0"]["um"] = False
        data["environment"]["windows_sdk_components"].pop("10.0.10240.0")
        self.save(data)
        self.reject("version omitted from component catalog")

    def test_same_machine_does_not_establish_independence(self):
        data = self.receipt()
        data["machine"]["smbios_uuid"] = "1" * 31 + "a"
        self.save(data)
        self.reject("same VM or runner identity")

    def test_template_hostname_allowed_only_with_distinct_vm_and_runner(self):
        data = self.receipt()
        data["machine"]["computer_name"] = "vm-a"
        self.save(data)
        self.assertTrue(self.result()["comparison_passed"])
        data["machine"]["runner_name"] = "runner-a"
        self.save(data)
        self.reject("same VM or runner identity")

    def test_exact_tracked_cargo_config_does_not_allow_ambient_override(self):
        repo = self.root / "repo"
        config = repo / "rust/.cargo/config.toml"
        config.parent.mkdir(parents=True)
        config.write_bytes(reader.MSVC_CONFIG)
        with patch.dict(os.environ, {"CARGO_HOME": str(self.root / "cargo-home")}, clear=True):
            collector.forbidden_configuration(repo)
            config.write_bytes(reader.MSVC_CONFIG + b'[build]\ntarget="other"\n')
            with self.assertRaisesRegex(ValueError, "reviewed MSVC"):
                collector.forbidden_configuration(repo)
            config.write_bytes(reader.MSVC_CONFIG)
            extra = repo / ".cargo/config.toml"
            extra.parent.mkdir()
            extra.write_bytes(b"[build]\n")
            with self.assertRaisesRegex(ValueError, "ambient Cargo"):
                collector.forbidden_configuration(repo)

    def test_pe_diagnosis_never_exempts_changed_code_or_timestamp(self):
        original = synthetic_pe()
        changed = bytearray(original)
        changed[136] ^= 1
        result = reader.diagnose_pe_difference(original, changed)
        self.assertEqual(result["different_bytes"], 1)
        self.assertEqual(result["outside_metadata_count"], 0)
        self.assertFalse(result["raw_equal"])
        self.assertFalse(result["normalization_applied"])
        changed[519] ^= 1
        result = reader.diagnose_pe_difference(original, changed)
        self.assertEqual(result["outside_metadata_count"], 1)
        self.assertEqual(result["outside_metadata_offset_sample"], [519])

    def test_source_changed_on_both_sides_not_authorized(self):
        for folder in (self.a, self.b):
            data = self.receipt(folder)
            data["source"]["files"]["fixture.rs"]["sha256"] = "a" * 64
            self.save(data, folder)
        self.reject("source or workflow run differs")

    def test_wrong_run_or_commit_rejected(self):
        for key in ("commit", "id", "attempt", "repository"):
            with self.subTest(key=key):
                old = self.receipt()
                data = copy.deepcopy(old)
                data["run"][key] += "x"
                self.save(data)
                self.reject("source or workflow run differs")
                self.save(old)

    def test_extra_argument_or_failed_exit_rejected(self):
        for change in ("argument", "exit", "boolean_exit"):
            with self.subTest(change=change):
                old = self.receipt()
                data = copy.deepcopy(old)
                if change == "argument":
                    data["commands"]["build"]["argv"].append("--features=unreviewed")
                else:
                    data["commands"]["build"]["exit_code"] = 1 if change == "exit" else False
                self.save(data)
                self.reject("build command differs or failed")
                self.save(old)

    def test_cache_existing_target_scope_and_boolean_laundering_rejected(self):
        for section, key, value in (("clean", "target_absent_before", False),
                                    ("clean", "build_cache_restored", True),
                                    ("clean", "forbidden_overrides", ["RUSTFLAGS"]),
                                    ("scope", "full_release_accepted", True),
                                    ("scope", "inference_executed", 0),
                                    ("clean", "git_clean_after", 1)):
            with self.subTest(key=key):
                old = self.receipt()
                data = copy.deepcopy(old)
                data[section][key] = value
                self.save(data)
                self.reject("clean-build conditions or scope differ")
                self.save(old)

    def test_changed_resource_even_on_both_sides_rejected(self):
        for folder in (self.a, self.b):
            path = folder / "resources/bank.bin"
            path.write_bytes(b"replacement")
            data = self.receipt(folder)
            data["files"]["resources/bank.bin"] = reader.descriptor(path.read_bytes())
            self.save(data, folder)
        self.reject("resource pin differs")

    def test_extra_and_missing_files_rejected(self):
        extra = self.b / "unreviewed.exe"
        extra.write_bytes(b"unexpected")
        self.reject("artifact member")
        extra.unlink()
        (self.b / "bin/pianino-probe.exe").unlink()
        self.reject("artifact member")

    def test_extra_empty_directory_rejected(self):
        (self.b / "unreviewed").mkdir()
        self.reject("artifact member")

    def test_duplicate_json_key_rejected(self):
        path = self.b / "collection.json"
        raw = path.read_bytes()
        path.write_bytes(b'{"schema":"duplicate",' + raw[1:])
        self.reject("duplicate JSON key")

    def test_nonfinite_json_rejected(self):
        with self.assertRaisesRegex(ValueError, "non-finite JSON"):
            reader.parse_json(b'{"value":NaN}')

    def test_linked_payload_rejected(self):
        path = self.b / "bin/pianino-neon.exe"
        path.unlink()
        try:
            path.symlink_to(self.a / "bin/pianino-neon.exe")
        except OSError:
            self.skipTest("host does not permit symlink fixtures")
        self.reject("non-regular")

    def test_signed_pe_rejected(self):
        path = self.b / "bin/pianino-neon.exe"
        raw = bytearray(path.read_bytes())
        struct.pack_into("<II", raw, 152 + 112 + 4 * 8, 1016, 8)
        path.write_bytes(raw)
        data = self.receipt()
        data["files"]["bin/pianino-neon.exe"] = reader.descriptor(raw)
        self.save(data)
        self.reject("application is signed")

    def test_section_outside_file_rejected(self):
        raw = bytearray(synthetic_pe())
        struct.pack_into("<I", raw, 392 + 20, 999999)
        with self.assertRaisesRegex(ValueError, "section exceeds"):
            reader.pe_details(raw)

    def test_traversal_inventory_rejected(self):
        data = self.receipt()
        data["files"]["../elsewhere.exe"] = reader.descriptor(b"bad")
        self.save(data)
        self.reject("unsafe relative path")

    def test_oversized_manifest_rejected(self):
        with patch.object(reader, "regular", return_value=(8 << 20) + 1):
            self.reject("oversized file")

    def test_source_asset_identity_is_independently_pinned(self):
        data = self.receipt()
        data["source_assets"]["tree_sha256"] = "a" * 64
        self.save(data)
        self.reject("recovered source asset identity")

    def test_log_bytes_are_read_not_just_asserted(self):
        (self.b / "logs/build.stderr.log").write_bytes(b"Compilation failed")
        self.reject("actual retained bytes differ")


if __name__ == "__main__":
    unittest.main()
