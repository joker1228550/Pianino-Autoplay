"""Synthetic acceptance and failure controls; never an application release."""
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from zipfile import ZipFile
import json
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'baseline/tools'))
import package_portable as p

COMMIT = 'a' * 40
BANK = b'PNPIANO1 synthetic packaging fixture'


def fake_exe():
    data = bytearray(128)
    data[:2] = b'MZ'
    struct.pack_into('<I', data, 60, 64)
    data[64:68] = b'PE\0\0'
    struct.pack_into('<H', data, 68, 0x8664)
    struct.pack_into('<H', data, 88, 0x20B)
    return bytes(data)


def fixture(exe):
    observations = []
    for name, notes in [('Default', 0), ('New', 0), ('BankOnly', 0), ('Explicit', 6), ('Demo', 83)]:
        observations.append(dict(step=f'Portable {name} notes', metric=70, value=notes))
        observations.append(dict(step=f'Portable {name} silent', metric=43, value=0))
        observations.append(dict(step=f'Portable {name} home', metric=315, value=int(notes == 0)))
    observations += [dict(step=name, metric=metric, value=value) for name, metric, value in [
        ('Portable independent draft', 175, 1),
        ('Portable blank draft', 162, 0),
        ('Portable cancelled blank draft', 30, 0),
        ('Portable cancelled draft notes', 70, 0),
        ('Portable empty duration', 316, 0),
        ('Portable empty position', 0, 0),
        ('Portable new from home', 175, 1),
        ('Portable home after cancel', 315, 1),
        ('Portable library from home', 190, 1),
        ('Portable library imported', 191, 1),
        ('Portable library idle', 198, 0),
        ('Portable back from library', 315, 1),
        ('Portable closed library', 190, 0),
        ('Portable reopened library', 190, 1),
        ('Portable real document', 315, 0),
        ('Portable opened six notes', 70, 6),
        ('Portable opened silent', 0, 0),
    ]]
    hashes = dict(exe_sha256=p.digest(exe), bank_sha256=p.digest(BANK))
    return dict(commit=COMMIT, passed=True, closed_cleanly=True, **hashes,
                portable_startup=dict(ordinary_launch=True, external_midi=False,
                                      clean_ci_exits=5, checks=len(observations), **hashes,
                                      observations=observations,
                                      rejected=['MissingScore', 'WrongBank', 'MissingBank', 'NewWithScore']))


class PackageTest(unittest.TestCase):
    def setUp(self):
        self.exe = fake_exe()
        self.proof = fixture(self.exe)
        override = patch.object(p, 'BANK', p.digest(BANK))
        override.start()
        self.addCleanup(override.stop)

    def test_acceptance_gate_rejects_incomplete_or_unrelated_receipts(self):
        p.validate(self.exe, BANK, self.proof, COMMIT)
        cases = [
            ('passed', False), ('closed_cleanly', False), ('commit', 'b'*40),
            ('exe_sha256', '0'*64), ('bank_sha256', '0'*64), ('portable_startup', {}),
        ]
        for name, value in cases:
            proof = deepcopy(self.proof)
            proof[name] = value
            with self.subTest(name=name), self.assertRaises(ValueError):
                p.validate(self.exe, BANK, proof, COMMIT)
        for name, value in [('ordinary_launch', False), ('external_midi', True),
                            ('clean_ci_exits', 4), ('checks', 10), ('rejected', []),
                            ('exe_sha256', '0'*64), ('bank_sha256', '0'*64)]:
            proof = deepcopy(self.proof)
            proof['portable_startup'][name] = value
            with self.subTest(name=name), self.assertRaises(ValueError):
                p.validate(self.exe, BANK, proof, COMMIT)
        for alteration in ('missing', 'duplicate', 'wrong-value'):
            proof = deepcopy(self.proof)
            rows = proof['portable_startup']['observations']
            if alteration == 'missing':
                rows.pop()
            elif alteration == 'duplicate':
                rows[-1] = rows[0]
            else:
                rows[0]['value'] = 0
            with self.subTest(alteration=alteration), self.assertRaises(ValueError):
                p.validate(self.exe, BANK, proof, COMMIT)

    def test_bad_machine_magic_and_resource(self):
        for offset, value in [(0, b'ZZ'), (64, b'XX'), (68, b'\x4c\x01'), (88, b'\x0b\x01')]:
            damaged = self.exe[:offset] + value + self.exe[offset+len(value):]
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                p.validate(damaged, BANK, fixture(damaged), COMMIT)
        with self.assertRaises(ValueError):
            p.validate(self.exe, BANK + b'x', self.proof, COMMIT)

    def test_archive_verification_and_no_overwrite(self):
        with TemporaryDirectory(prefix='synthetic-pn-package-') as folder:
            root = Path(folder)
            exe, bank, receipt, output = [root / name for name in ('fake.exe', 'bank.bin', 'proof.json', 'test.zip')]
            exe.write_bytes(self.exe)
            bank.write_bytes(BANK)
            receipt.write_text(json.dumps(self.proof), encoding='utf-8')
            p.package(exe, bank, receipt, COMMIT, output)
            original = output.read_bytes()
            with ZipFile(output) as archive:
                self.assertEqual(archive.namelist(), ['Pianino_Studio.exe', 'bank.bin', 'README_RU.txt', 'build.json', 'THIRD_PARTY_NOTICES.txt', 'SHA256SUMS.txt'])
                self.assertEqual(archive.read('Pianino_Studio.exe'), self.exe)
                self.assertEqual(archive.read('bank.bin'), BANK)
                for line in archive.read('SHA256SUMS.txt').decode('ascii').splitlines():
                    digest, name = line.split('  ', 1)
                    self.assertEqual(p.digest(archive.read(name)), digest)
            with self.assertRaises(FileExistsError):
                p.package(exe, bank, receipt, COMMIT, output)
            self.assertEqual(output.read_bytes(), original)
            output.unlink()
            self.proof['passed'] = False
            receipt.write_text(json.dumps(self.proof), encoding='utf-8')
            with self.assertRaises(ValueError):
                p.package(exe, bank, receipt, COMMIT, output)
            self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
