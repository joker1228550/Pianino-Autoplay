"""Transport-only v2 regressions; the semantic Windows process is mocked.

These synthetic envelopes are not proof of musical migration. The native Full
scenario independently creates and opens the real companion's music package.
"""
import copy
import json
from pathlib import Path
import subprocess
import unittest

from . import current_delivery as current
from . import full_distribution as full
from . import test_current_delivery as delivery_fixture
from . import test_full_distribution as full_fixture
from . import test_rust_candidate as fixture

contract = current.contract


def personal_bytes():
    active = delivery_fixture.resource_files()
    midi = active[f"songs/{delivery_fixture.ID}.mid"]
    key = contract.digest(b"synthetic retained metadata")
    source = {
        "library.pianino.zip": fixture.zip_bytes(active),
        "legacy-preservation.v1.zip": fixture.zip_bytes({"trash/fixture.autoplay": b"transport fixture"}),
        "music-transfer.txt": b"synthetic transport receipt, not native semantic acceptance\n",
        "source/library.json": b'{"Version":1,"Entries":[],"RemovedEntries":[]}\n',
        f"source/original-midi/{contract.digest(midi)}.mid": midi,
        f"source/metadata/{key}.json": b'{"Title":"retained current"}\n',
        f"source/metadata/{key}.json.bak": b'{"Title":"retained backup"}\n',
    }
    raw = "PIANINO-MUSIC-TRANSFER-1\nscope=music-only\ntracks=1\ntrash=1\noptional_auto_missing=0\n"
    raw += f"files={len(source)}\n"
    raw += "".join(f"file={name};bytes={len(data)};sha256={contract.digest(data)}\n"
                   for name, data in sorted(source.items()))
    raw += "END-PIANINO-MUSIC-TRANSFER-1\n"
    source[current.MUSIC_MANIFEST] = raw.encode("ascii")
    return repack(source)


def repack(files):
    archive = fixture.zip_bytes(files)
    value = {"schema": current.PERSONAL_SCHEMA, "archive": current.ARCHIVE,
             "archive_bytes": len(archive), "archive_sha256": contract.digest(archive),
             "tracks": 1, "trash": 1, "optional_auto_missing": 0,
             "package_manifest_sha256": contract.digest(files[current.MUSIC_MANIFEST]),
             "files": [{"path": name, "bytes": len(data), "sha256": contract.digest(data)}
                       for name, data in sorted(files.items())]}
    manifest = current._json(value)
    pin = {"schema": current.PERSONAL_SCHEMA, "manifest_bytes": len(manifest),
           "manifest_sha256": contract.digest(manifest)}
    return manifest, archive, pin, files


class PersonalFullTests(unittest.TestCase):
    def setUp(self):
        self.base = full_fixture.FullTests(methodName="runTest")
        self.addCleanup(self.base.doCleanups)
        self.base.setUp()
        self.delivery = self.base.delivery
        d = self.delivery
        d.manifest, d.archive, d.pin, self.retained = personal_bytes()
        (d.resources / current.MANIFEST).write_bytes(d.manifest)
        (d.resources / current.ARCHIVE).write_bytes(d.archive)
        d.portable_current = d.portable(fixture.B, b"personal-music-capable", d.pin)
        self.base.source, self.base.sha = d.software()
        d.run.side_effect = self.semantic_process

    def semantic_process(self, command, **options):
        self.assertEqual(command[1], "--verify-current-bundle")
        self.assertEqual(options["timeout"], 60)
        build, manifest, archive = (Path(path).read_bytes() for path in command[2:])
        self.assertEqual(contract.digest(Path(command[0]).read_bytes()),
                         contract.read_json(build)["recognition_worker_sha256"])
        summary = current.inspect_resources(build, manifest, archive)
        report = "PNCURRENT2\n" + "".join(f"{key}={value}\n" for key, value in summary.items())
        report += "published=false\nEND PNCURRENT2\n"
        return subprocess.CompletedProcess(command, 0, report.encode("ascii"), b"")

    def test_personal_full_retains_exact_origin_and_has_independent_v2_selector(self):
        before = fixture.tree_files(self.delivery.resources)
        a, receipt = self.base.create("personal-a.zip")
        b, _ = self.base.create("personal-b.zip")
        self.assertEqual(a.read_bytes(), b.read_bytes())
        result, files = self.base.inspect(a.read_bytes())
        self.assertEqual(result, receipt)
        self.assertEqual(receipt["schema"], "pianino-native-full-v2")
        self.assertEqual(files[full.PORTABLE], self.delivery.portable_current.raw)
        summary = receipt["initial_music"]
        self.assertEqual((summary["tracks"], summary["trash"], summary["metadata_files"]), (1, 1, 2))
        expected = ("PNFULL2\n" + self.delivery.portable_current.sha256 + "\n"
            + str(len(self.delivery.manifest)) + "\n" + contract.digest(self.delivery.manifest) + "\n"
            + str(len(self.delivery.archive)) + "\n" + contract.digest(self.delivery.archive) + "\n"
            + "".join(f"{summary[key]}\n" for key in ("tracks", "originals", "covers", "bytes",
                "trash", "optional_auto_missing", "metadata_files", "package_manifest_sha256"))
            + "END PNFULL2\n").encode("ascii")
        self.assertEqual(files[full.SELECTOR], expected)
        self.assertIn("MusicTransferOrigin", files["README_RU.txt"].decode())
        self.assertEqual(fixture.tree_files(self.delivery.resources), before)
        self.assertFalse(receipt["full_release_accepted"])
        self.assertFalse(receipt["installed"])

    def test_outer_rehash_cannot_hide_lost_retained_metadata_or_inventory_change(self):
        metadata = next(name for name in self.retained if name.endswith(".json.bak"))
        variants = []
        missing = dict(self.retained)
        del missing[metadata]
        variants.append(missing)
        changed = dict(self.retained)
        changed[metadata] += b"changed"
        variants.append(changed)
        extra = dict(self.retained)
        extra[metadata.replace(".json.bak", ".json")] = b"different current metadata"
        variants.append(extra)
        for files in variants:
            manifest, archive, pin, _ = repack(files)
            with self.assertRaises(contract.CandidateError):
                current.inspect_resources(current._json({"current_bundle": pin}), manifest, archive)

    def test_v1_downgrade_and_cross_scope_paths_cannot_authorize_v2(self):
        manifest, archive, pin, _ = personal_bytes()
        with self.assertRaises(contract.CandidateError):
            current.inspect_resources(current._json({"current_bundle": {**pin, "schema": current.SCHEMA}}),
                                      manifest, archive)
        original = json.loads(manifest)
        for path in ("../library.json", "source/settings.json", "pianino-profile.exe",
                     "source/metadata/../../settings.json", "MusicTransferOrigin/native.manifest"):
            value = copy.deepcopy(original)
            value["files"][0]["path"] = path
            with self.subTest(path=path), self.assertRaises(contract.CandidateError):
                current.resource_manifest(current._json(value))
        for key, value in (("tracks", 0), ("tracks", 1025), ("trash", True), ("trash", 10001),
                           ("optional_auto_missing", 2), ("package_manifest_sha256", "0" * 64)):
            altered = copy.deepcopy(original)
            altered[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(contract.CandidateError):
                current.resource_manifest(current._json(altered))

    def test_rehashed_full_cannot_replace_origin_without_its_exact_portable_pin(self):
        path, _ = self.base.create()
        _, files = self.base.inspect(path.read_bytes())
        for name in (current.MANIFEST, current.ARCHIVE):
            altered = dict(files)
            altered[f"{current.RESOURCE_DIRECTORY}/{name}"] += b"changed"
            altered["SHA256SUMS.txt"] = full._sum_bytes({n: b for n, b in altered.items() if n != "SHA256SUMS.txt"})
            with self.assertRaises(contract.CandidateError):
                self.base.inspect(full.archive_bytes(altered))

    def test_wrong_version_semantic_receipt_never_publishes_personal_full(self):
        def wrong(command, **options):
            result = self.semantic_process(command, **options)
            return subprocess.CompletedProcess(command, 0, result.stdout.replace(b"PNCURRENT2", b"PNCURRENT1"), b"")
        self.delivery.run.side_effect = wrong
        with self.assertRaises(contract.CandidateError):
            self.base.create()
        self.assertFalse((self.base.root / "Full.zip").exists())


if __name__ == "__main__":
    unittest.main()
