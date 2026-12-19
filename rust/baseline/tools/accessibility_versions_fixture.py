"""Small real PNRCOV01/PNPROJ01 versions, isolated from the user's history."""
from hashlib import sha256
import struct

COUNT = 24
STAMP = 1_700_000_000_000
CANCEL_NAME = "Отменённая 🎹 café 日本"
SAVED_NAME = "Сохранённая 🎹 café 日本"
REFRESHED_NAME = "Обновлённая версия 🎹"


def project_bytes(midi, name="owned-input.mid"):
    name = name.encode("utf-8")
    payload = (b"PNPROJ01MIDI" + struct.pack("<4I", 1, len(name), len(midi), 0)
               + sha256(midi).digest() + name + midi)
    return payload + sha256(payload).digest()


def restored_bytes():
    # Two sequential playable notes, a materially different party from the
    # bundled etude. The project stores its original SMF without any edits.
    track = (b"\x00\x90\x3c\x5a\x60\x80\x3c\x00"
             b"\x00\x90\x40\x50\x60\x80\x40\x00\x00\xff\x2f\x00")
    midi = (b"MThd" + struct.pack(">IHHH", 6, 0, 1, 96)
            + b"MTrk" + struct.pack(">I", len(track)) + track)
    return project_bytes(midi, "history-two-notes.mid")


def filename(serial):
    return f"pn-{serial:016x}.pnversion"


def item_id(serial):
    return "versions.item." + filename(serial)


def title(serial):
    return f"Версия {serial:03} · " + ("двойник 🎹" if serial % 2 == 0 else "двойник café")


def version_bytes(serial, name=None, payload=None, reason=4):
    payload = restored_bytes() if payload is None else payload
    label = (title(serial) if name is None else name).encode("utf-8")
    header = (b"PNRCOV01" + struct.pack("<QQIB", serial, STAMP + serial,
                                        len(payload), reason)
              + sha256(payload).digest() + struct.pack("<H", len(label)) + label)
    return header + sha256(header).digest() + payload


def fixture_files():
    return {filename(serial): version_bytes(serial) for serial in range(1, COUNT + 1)}


def decode_version(data):
    if len(data) < 96 or data[:8] != b"PNRCOV01":
        raise ValueError("version header differs")
    serial, stamp, size, reason = struct.unpack_from("<QQIB", data, 8)
    length = struct.unpack_from("<H", data, 61)[0]
    end = 63 + length
    if not 1 <= length <= 4096 or not 1 <= size <= 8 * 1024 * 1024:
        raise ValueError("version bounds differ")
    if len(data) != end + 32 + size or data[end:end + 32] != sha256(data[:end]).digest():
        raise ValueError("version header checksum or size differs")
    name = data[63:end].decode("utf-8")
    payload = data[end + 32:]
    if (any(ord(char) < 32 or 127 <= ord(char) <= 159 for char in name)
            or reason not in range(1, 6) or sha256(payload).digest() != data[29:61]):
        raise ValueError("version label, reason or payload checksum differs")
    return dict(serial=serial, timestamp_ms=stamp, title=name, reason=reason,
                payload=payload, digest=sha256(payload).hexdigest())
