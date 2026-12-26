"""Negative controls for the independent transfer reader; not a native run."""
import copy
import io
import json
import struct
import unittest
import zipfile

from transfer_operation_receipt import (ACTIONS, BOUNDARIES, VARIANT_TITLE, archive,
    command_contract, digest, fixture_bytes, index_rows, sha256, variant_bytes)


def commands():
    result = []
    reverse = {v: k for k, v in BOUNDARIES.items()}
    for label, expected in ACTIONS.items():
        request = copy.deepcopy(expected)
        if request["op"] == "bind": request.update(pid=100, hwnd=200)
        result.append(dict(label=label, request=request))
        if label in reverse:
            result.append(dict(label=reverse[label]+"-snapshot-0", request=dict(op="snapshot")))
    return result


def index(*, title="Original nine-note exercise", identities=(43, 44)):
    raw = bytearray(b"PNMUSIC1"+struct.pack("<QII", max(identities)+1, 2, 0))
    for ident, name, data in zip(identities, (title, VARIANT_TITLE), (fixture_bytes(), variant_bytes())):
        raw.extend(struct.pack("<QB", ident, 0)+sha256(data).digest())
        for value in (name, "D:\\private\\"+digest(data)+".mid"):
            encoded = value.encode(); raw.extend(struct.pack("<I", len(encoded))+encoded)
    return bytes(raw+sha256(raw).digest())


def zipped(count=2, *, extra=False, wrong_title=False):
    out, songs = io.BytesIO(), []
    with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_STORED) as z:
        for i, (title, data) in enumerate((("Original nine-note exercise", fixture_bytes()), (VARIANT_TITLE, variant_bytes()))[:count], 1):
            ident = f"{i:032x}"
            z.writestr("songs/"+ident+".mid", data)
            songs.append(dict(Entry=dict(Id=ident, FileName=ident+".mid", Title="Changed" if wrong_title else title,
                ContentHash=digest(data), Tags=[], IsFavourite=False, CheckedInStudio=False), FileHash=digest(data)))
        z.writestr("library.json", json.dumps(dict(Version=1, Songs=songs, Collections=[])))
        if extra: z.writestr("private.txt", "must refuse")
    return out.getvalue()


class TransferControls(unittest.TestCase):
    def test_exact_action_sequence_and_snapshot_boundaries(self):
        command_contract(commands())
        for change in ("remove", "repeat", "payload", "boundary"):
            rows = commands()
            if change == "remove": rows = [r for r in rows if r["label"] != "stale-apply"]
            elif change == "repeat": rows.insert(3, copy.deepcopy(rows[2]))
            elif change == "payload": next(r for r in rows if r["label"] == "save-shown")["request"]["id"] = "library.transfer.import"
            else: next(r for r in rows if r["label"] == "shown-preview-snapshot-0")["label"] = "import-preview-snapshot-0"
            with self.assertRaises(ValueError, msg=change): command_contract(rows)

    def test_index_preserves_identity_source_and_title(self):
        self.assertEqual(len(index_rows(index(), (43, 44))), 2)
        self.assertEqual(len(index_rows(index(identities=(1, 2)), (1, 2))), 2)
        for data in (index(title="Unrequested rename"), index()[:-1], index(identities=(1, 2))):
            with self.assertRaises(ValueError): index_rows(data, (43, 44))

    def test_archive_scope_does_not_silently_reduce_full_export(self):
        archive(zipped(1), 1); archive(zipped(2), 2)
        with self.assertRaises(ValueError): archive(zipped(1), 2)
        with self.assertRaises(ValueError): archive(zipped(2), 1)

    def test_archive_rejects_extra_data_and_changed_manifest(self):
        for data in (zipped(extra=True), zipped(wrong_title=True)):
            with self.assertRaises(ValueError): archive(data, 2)

    def test_archive_damage_is_not_success(self):
        with self.assertRaises((ValueError, zipfile.BadZipFile)): archive(zipped()[:-22], 2)


if __name__ == "__main__": unittest.main()
