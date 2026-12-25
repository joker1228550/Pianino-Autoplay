"""Held same-run image files and exact sampled mapped-PE correspondence.

Only the collector owns these non-inheritable handles. No DLL is copied,
executed, mapped into this process, or accepted from a basename search.
"""
import ctypes as C
from dataclasses import dataclass
import hashlib
import json
import ntpath
import os
import re
import struct
import time

from binding import require
from module_identity import integer, parse_mapped, MAX_HEADER_OFFSET, MAX_OPTIONAL_BYTES

MAX_FILES = 32
MAX_FILE_BYTES = 64 << 20
MAX_TOTAL_FILE_BYTES = 256 << 20
MAX_HASH_BYTES = 1 << 30
BLOCK_BYTES = 1 << 20
MAX_SECONDS = 30
SCHEMA = "pianino.t34-owned-image.file.v1"


def request_id(module):
    value = {"base": module["base"], "size": module["size"],
             "pdb": {key: module["codeview"][key] for key in ("guid", "age", "pdb_name")}}
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":"),
                                    ensure_ascii=True, allow_nan=False).encode()).hexdigest()


def same(a, b):
    """JSON equality including integer/bool distinctions."""
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
    if isinstance(a, list):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    return a == b


def system_path(path, windows):
    require(isinstance(path, str) and 0 < len(path) <= 4096 and "\0" not in path
            and "/" not in path and not any(ord(c) < 32 for c in path), "invalid owned module path")
    drive, tail = ntpath.splitdrive(path)
    require(re.fullmatch(r"[A-Za-z]:", drive) is not None and tail.startswith("\\")
            and ":" not in tail and all(p not in ("", ".", "..") and p.rstrip(" .") == p
                                        for p in tail[1:].split("\\")), "nonordinary local module path")
    require(path.casefold().endswith(".dll") and any(path.casefold().startswith(
        ntpath.join(windows, part).rstrip("\\").casefold() + "\\") for part in ("System32", "WinSxS")),
        "owned module is outside Windows System32/WinSxS")
    return path


def snapshot_valid(value):
    require(set(value) == {"volume_serial", "file_id", "file_bytes", "allocation_bytes", "links",
                          "creation_time", "last_write_time", "change_time", "attributes",
                          "reparse_tag", "directory", "delete_pending", "file_type", "inheritable",
                          "final_path_nt"}, "file snapshot fields")
    require(re.fullmatch(r"[0-9a-f]{16}", value["volume_serial"]) is not None
            and re.fullmatch(r"[0-9a-f]{32}", value["file_id"]) is not None
            and int(value["file_id"], 16) != 0, "file identity unavailable")
    integer(value["file_bytes"], 64, MAX_FILE_BYTES, "file size bound")
    integer(value["allocation_bytes"], 0, 1 << 40, "file allocation bound")
    integer(value["links"], 1, 0xffffffff, "file link count")
    for name in ("creation_time", "last_write_time", "change_time"):
        integer(value[name], 0, (1 << 63) - 1, "file time bound")
    integer(value["attributes"], 0, 0xffffffff, "file attributes")
    require(value["reparse_tag"] == 0 and type(value["reparse_tag"]) is int
            and not value["attributes"] & (0x10 | 0x40 | 0x400)
            and value["directory"] is False and value["delete_pending"] is False
            and value["file_type"] == 1 and type(value["file_type"]) is int
            and value["inheritable"] is False, "nonordinary or inheritable image file")
    final = value["final_path_nt"]
    require(isinstance(final, str) and 0 < len(final) <= 4096 and final.startswith("\\Device\\")
            and not any(ord(c) < 32 for c in final), "final file path unavailable")
    return value


class FilePe:
    """Translate bounded RVA reads to one unambiguous on-disk section."""
    def __init__(self, read, size):
        self.read = read
        self.file_size = integer(size, 64, MAX_FILE_BYTES, "disk PE size bound")
        dos = self.get(0, 64)
        require(dos[:2] == b"MZ", "disk DOS signature")
        nt = struct.unpack_from("<I", dos, 60)[0]
        require(64 <= nt <= MAX_HEADER_OFFSET, "disk PE header offset")
        head = self.get(nt, 24)
        require(head[:4] == b"PE\0\0", "disk PE signature")
        machine, count = struct.unpack_from("<HH", head, 4)
        optional_size = struct.unpack_from("<H", head, 20)[0]
        require(machine == 0x8664 and 1 <= count <= 96 and 112 <= optional_size <= MAX_OPTIONAL_BYTES,
                "disk PE machine/sections/optional bound")
        optional = self.get(nt + 24, optional_size)
        require(struct.unpack_from("<H", optional)[0] == 0x20b, "disk PE32+ required")
        self.image_size, self.headers = struct.unpack_from("<II", optional, 56)
        require(64 <= self.image_size <= 1 << 31 and nt + 24 + optional_size + count * 40 <= self.headers
                <= self.file_size, "disk PE header span")
        table = self.get(nt + 24 + optional_size, count * 40)
        self.sections = []
        raw_ranges = []
        for index in range(count):
            virtual, rva, raw_size, pointer = struct.unpack_from("<IIII", table, index * 40 + 8)
            span = max(virtual, raw_size)
            require(span > 0 and self.headers <= rva and rva + span <= self.image_size,
                    "disk virtual section span")
            if raw_size:
                require(self.headers <= pointer and pointer + raw_size <= self.file_size,
                        "disk raw section span")
                raw_ranges.append((pointer, pointer + raw_size))
            self.sections.append((rva, rva + span, pointer, raw_size))
        for ranges in (sorted((a, b) for a, b, _, _ in self.sections), sorted(raw_ranges)):
            require(all(left[1] <= right[0] for left, right in zip(ranges, ranges[1:])),
                    "overlapping disk sections")
        self.sections_sha256 = hashlib.sha256(table).hexdigest()

    def get(self, offset, count):
        integer(offset, 0, self.file_size, "disk offset")
        integer(count, 1, 4096, "disk metadata read bound")
        require(offset + count <= self.file_size, "disk read outside file")
        raw = self.read(offset, count)
        require(isinstance(raw, bytes) and len(raw) == count, "short disk metadata read")
        return raw

    def offset(self, rva, count):
        integer(rva, 0, self.image_size, "disk RVA")
        integer(count, 1, 4096, "disk RVA length")
        require(rva + count <= self.image_size, "disk RVA outside image")
        if rva < self.headers:
            require(rva + count <= self.headers, "RVA straddles headers")
            return rva
        matches = [(a, pointer, raw_size) for a, b, pointer, raw_size in self.sections
                   if a <= rva and rva + count <= b]
        require(len(matches) == 1, "RVA absent or ambiguous in disk sections")
        start, pointer, raw_size = matches[0]
        require(rva - start + count <= raw_size, "RVA lies in zero-filled section tail")
        return pointer + rva - start

    def rva(self, rva, count):
        return self.get(self.offset(rva, count), count)

    def metadata(self):
        value = parse_mapped(self.rva, self.image_size)
        debug = value["debug_directory"]
        if debug["bytes"]:
            raw = self.rva(debug["rva"], debug["bytes"])
            for offset in range(0, len(raw), 28):
                entry = struct.unpack_from("<IIHHIIII", raw, offset)
                if entry[4] == 2 and entry[6]:
                    require(entry[7] == self.offset(entry[6], entry[5]), "CodeView file pointer/RVA differ")
        return value


class Budget:
    def __init__(self, monotonic=time.monotonic):
        self.monotonic = monotonic
        self.bytes = 0
        self.reset()

    def reset(self):
        self.start = self.monotonic()

    def guard(self, count=0):
        require(0 <= self.monotonic() - self.start <= MAX_SECONDS, "image file operation time bound")
        self.bytes += count
        require(self.bytes <= MAX_HASH_BYTES, "image file total read bound")


def hash_file(api, handle, size, budget):
    value = hashlib.sha256()
    for offset in range(0, size, BLOCK_BYTES):
        count = min(size - offset, BLOCK_BYTES)
        budget.guard(count)
        raw = api.read(handle, offset, count)
        require(isinstance(raw, bytes) and len(raw) == count, "short image hash read")
        value.update(raw)
    budget.guard()
    api.rewind(handle)
    return value.hexdigest()


@dataclass
class HeldImage:
    handle: int
    path: str
    record: dict
    api: object
    budget: Budget
    closed: bool = False

    def recheck(self):
        require(not self.closed, "held image already closed")
        self.budget.reset()
        before = snapshot_valid(self.api.snapshot(self.handle))
        require(same(before, self.record["file"]), "held image identity/stats changed")
        digest = hash_file(self.api, self.handle, before["file_bytes"], self.budget)
        after = snapshot_valid(self.api.snapshot(self.handle))
        require(same(before, after) and digest == self.record["file_sha256"], "held image bytes changed")
        return {"file": after, "file_sha256": digest, "same_held_handle": True}

    def close(self):
        if not self.closed:
            self.api.close(self.handle)
            self.closed = True


def hold_image(api, module, verify, budget):
    """verify is the fresh owned paused guard; hFile never changes owner."""
    verify()
    path = system_path(module["path"], api.windows)
    require(module["status"] == "observed" and module["codeview"]["status"] == "rsds",
            "mapped native RSDS unavailable")
    mapped_path = api.mapped(module["base"])
    handle = api.open(path)
    try:
        verify()
        before = snapshot_valid(api.snapshot(handle))
        require(before["final_path_nt"].casefold() == mapped_path.casefold(), "mapped path and opened file differ")
        def read(offset, count):
            verify(); budget.guard(count)
            return api.read(handle, offset, count)
        pe = FilePe(read, before["file_bytes"])
        first, second = pe.metadata(), pe.metadata()
        expected = {key: module[key] for key in
                    ("pe", "debug_directory", "codeview", "metadata_sha256", "metadata_bytes")}
        require(same(first, second) and same(first, expected), "disk and mapped metadata differ")
        digest = hash_file(api, handle, before["file_bytes"], budget)
        after = snapshot_valid(api.snapshot(handle))
        verify()
        require(same(before, after) and api.mapped(module["base"]) == mapped_path,
                "file or mapped path changed during capture")
        record = {"schema": SCHEMA, "status": "observed", "request_id": request_id(module), "module": module,
                  "file": after, "file_sha256": digest, "mapped_path_nt": mapped_path,
                  "disk_metadata": first, "section_table_sha256": pe.sections_sha256,
                  "correspondence": "exact-sampled-rva-bytes", "read_only": True,
                  "share_write": False, "share_delete": False, "handle_inheritable": False,
                  "same_held_handle_required": True, "leaf_reparse_refused": True,
                  "all_ancestor_reparse_absence_proven": False, "full_mapped_image_byte_match": False,
                  "mapped_backing_file_id_proven": False, "allocation_time_module_generation_proven": False,
                  "image_file_copied": False}
        return HeldImage(handle, path, record, api, budget)
    except BaseException:
        api.close(handle)
        raise


class NativeFiles:
    def __init__(self, owned):
        require(os.name == "nt" and C.sizeof(C.c_void_p) == 8 and C.sizeof(C.c_wchar) == 2,
                "native x64 file identity unavailable")
        self.owned = owned
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.psapi = C.WinDLL("psapi", use_last_error=True)
        self.create = self.api(self.kernel, "CreateFileW", [C.c_wchar_p, C.c_uint32, C.c_uint32, C.c_void_p,
            C.c_uint32, C.c_uint32, C.c_void_p], C.c_void_p)
        self.close_api = self.api(self.kernel, "CloseHandle", [C.c_void_p], C.c_int)
        self.information = self.api(self.kernel, "GetFileInformationByHandleEx",
                                   [C.c_void_p, C.c_int, C.c_void_p, C.c_uint32], C.c_int)
        self.final = self.api(self.kernel, "GetFinalPathNameByHandleW",
                             [C.c_void_p, C.c_wchar_p, C.c_uint32, C.c_uint32], C.c_uint32)
        self.map_name = self.api(self.psapi, "GetMappedFileNameW",
                                [C.c_void_p, C.c_void_p, C.c_wchar_p, C.c_uint32], C.c_uint32)
        self.seek = self.api(self.kernel, "SetFilePointerEx", [C.c_void_p, C.c_int64, C.c_void_p, C.c_uint32], C.c_int)
        self.read_api = self.api(self.kernel, "ReadFile",
                                [C.c_void_p, C.c_void_p, C.c_uint32, C.POINTER(C.c_uint32), C.c_void_p], C.c_int)
        self.file_type = self.api(self.kernel, "GetFileType", [C.c_void_p], C.c_uint32)
        self.handle_info = self.api(self.kernel, "GetHandleInformation",
                                    [C.c_void_p, C.POINTER(C.c_uint32)], C.c_int)
        windows = self.api(self.kernel, "GetSystemWindowsDirectoryW", [C.c_wchar_p, C.c_uint32], C.c_uint32)
        text = C.create_unicode_buffer(4096)
        size = windows(text, len(text))
        require(0 < size < len(text), "Windows directory unavailable")
        self.windows = text.value

    @staticmethod
    def api(dll, name, args, result):
        function = getattr(dll, name)
        function.argtypes, function.restype = args, result
        return function

    def open(self, path):
        handle = self.create(path, 0x80000000, 1, None, 3, 0x00200000, None)
        require(handle not in (None, 0, C.c_void_p(-1).value),
                "read-only held image open unavailable (Win32 " + str(C.get_last_error()) + ")")
        return int(handle)

    def close(self, handle):
        require(bool(self.close_api(handle)), "held image CloseHandle failed")

    def mapped(self, base):
        self.owned.live()
        text = C.create_unicode_buffer(4096)
        size = self.map_name(self.owned.handle, base, text, len(text))
        require(0 < size < len(text), "mapped file path unavailable")
        self.owned.live()
        return text.value

    def rewind(self, handle):
        require(bool(self.seek(handle, 0, None, 0)), "image file rewind failed")

    def read(self, handle, offset, count):
        integer(offset, 0, MAX_FILE_BYTES, "native file offset")
        integer(count, 1, BLOCK_BYTES, "native file read bound")
        require(bool(self.seek(handle, offset, None, 0)), "image file seek failed")
        buffer = (C.c_ubyte * count)()
        received = C.c_uint32()
        require(bool(self.read_api(handle, buffer, count, C.byref(received), None)) and received.value == count,
                "image file native read failed/short")
        return bytes(buffer)

    def snapshot(self, handle):
        class Basic(C.Structure):
            _fields_ = [("created", C.c_int64), ("access", C.c_int64), ("written", C.c_int64),
                        ("changed", C.c_int64), ("attributes", C.c_uint32)]
        class Standard(C.Structure):
            _fields_ = [("allocated", C.c_int64), ("size", C.c_int64), ("links", C.c_uint32),
                        ("deleted", C.c_ubyte), ("directory", C.c_ubyte)]
        class Tag(C.Structure):
            _fields_ = [("attributes", C.c_uint32), ("tag", C.c_uint32)]
        class Identity(C.Structure):
            _fields_ = [("volume", C.c_uint64), ("file", C.c_ubyte * 16)]
        require([C.sizeof(t) for t in (Basic, Standard, Tag, Identity)] == [40, 24, 8, 24],
                "native file identity ABI differs")
        basic, standard, tag, identity = Basic(), Standard(), Tag(), Identity()
        for kind, value in ((0, basic), (1, standard), (9, tag), (18, identity)):
            require(bool(self.information(handle, kind, C.byref(value), C.sizeof(value))),
                    "native file identity unavailable")
        text = C.create_unicode_buffer(4096)
        size = self.final(handle, text, len(text), 2)
        require(0 < size < len(text), "final NT file path unavailable")
        flags = C.c_uint32()
        require(bool(self.handle_info(handle, C.byref(flags))) and basic.attributes == tag.attributes,
                "file handle flags or attributes differ")
        return dict(volume_serial=f"{identity.volume:016x}", file_id=bytes(identity.file).hex(),
            file_bytes=standard.size, allocation_bytes=standard.allocated, links=standard.links,
            creation_time=basic.created, last_write_time=basic.written, change_time=basic.changed,
            attributes=basic.attributes, reparse_tag=tag.tag, directory=bool(standard.directory),
            delete_pending=bool(standard.deleted), file_type=self.file_type(handle),
            inheritable=bool(flags.value & 1), final_path_nt=text.value)
