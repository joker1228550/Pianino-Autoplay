"""Bounded identity metadata from modules of one owned, stopped x64 process.

No image file, memory dump, PDB, symbol download or process enumeration is made.
Only PE headers, the debug directory and its bounded CodeView record are read.
"""
import ctypes as C
import hashlib
import ntpath
import os
import re
import struct
import time
import uuid

from binding import require

MAX_MODULES = 256
MAX_IMAGE_BYTES = 1 << 31
MAX_HEADER_OFFSET = 65536
MAX_OPTIONAL_BYTES = 4096
MAX_DEBUG_BYTES = 28 * 32
MAX_CODEVIEW_BYTES = 1024
MAX_READ_BYTES = 4096
MAX_TOTAL_READ_BYTES = 4 * 1024 * 1024
MAX_READ_CALLS = 4096
MAX_SECONDS = 10
MAX_PATH_CHARS = 4096
SCHEMA = "pianino.loaded-module-identity.v1"
PDB_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]{0,119}\.pdb", re.I)
HEX_SHA = re.compile(r"[0-9a-f]{64}")


class Unavailable(Exception):
    """The requested mapped metadata is absent or cannot be read exactly."""


def integer(value, low, high, label):
    require(type(value) is int and low <= value <= high, label)
    return value


def module_range(module):
    require(set(module) == {"base", "size", "path"}, "module descriptor fields differ")
    base = integer(module["base"], 1, (1 << 63) - 1, "invalid module base")
    size = integer(module["size"], 64, MAX_IMAGE_BYTES, "invalid module span")
    require(base + size < 1 << 63, "module range overflow")
    path = module["path"]
    require(isinstance(path, str) and 0 < len(path) <= MAX_PATH_CHARS
            and "\0" not in path and ntpath.isabs(path), "invalid loaded module path")
    return base, size


def ordered_modules(modules):
    require(isinstance(modules, list) and 0 < len(modules) <= MAX_MODULES,
            "module enumeration count bound")
    previous_end = 0
    result = sorted(modules, key=lambda item: item["base"])
    for module in result:
        base, size = module_range(module)
        require(base >= previous_end, "duplicate or overlapping module range")
        previous_end = base + size
    return result


def rsds(raw):
    require(isinstance(raw, bytes) and 25 <= len(raw) <= MAX_CODEVIEW_BYTES,
            "CodeView record size bound")
    if raw[:4] != b"RSDS":
        raise Unavailable("CodeView is not RSDS")
    signature = uuid.UUID(bytes_le=raw[4:20])
    age = struct.unpack_from("<I", raw, 20)[0]
    require(signature.int != 0 and age > 0, "empty RSDS signature or age")
    path, separator, trailing = raw[24:].partition(b"\0")
    require(separator == b"\0" and not any(trailing), "unterminated or ambiguous PDB path")
    require(path and all(byte >= 32 and byte != 127 for byte in path), "invalid PDB path bytes")
    try:
        name = ntpath.basename(path.decode("utf-8", errors="strict"))
    except UnicodeDecodeError as error:
        raise ValueError("PDB path is not valid UTF-8") from error
    require(PDB_NAME.fullmatch(name) is not None and ".." not in name,
            "unsafe or unsupported PDB basename")
    return {"status": "rsds", "guid": str(signature).upper(), "age": age,
            "pdb_name": name, "record_sha256": hashlib.sha256(raw).hexdigest()}


def parse_mapped(read, image_size):
    """read takes an RVA and count, never a file offset or arbitrary pointer."""
    integer(image_size, 64, MAX_IMAGE_BYTES, "invalid mapped image size")
    fragments = []

    def get(rva, size):
        integer(rva, 0, image_size, "invalid metadata RVA")
        integer(size, 1, MAX_READ_BYTES, "metadata read size bound")
        require(rva + size <= image_size, "metadata read outside loaded image")
        raw = read(rva, size)
        require(isinstance(raw, bytes) and len(raw) == size, "short metadata read")
        fragments.append((rva, raw))
        return raw

    dos = get(0, 64)
    require(dos[:2] == b"MZ", "mapped DOS signature differs")
    offset = struct.unpack_from("<I", dos, 60)[0]
    require(64 <= offset <= MAX_HEADER_OFFSET, "PE header offset bound")
    nt = get(offset, 24)
    require(nt[:4] == b"PE\0\0", "mapped PE signature differs")
    machine, sections, timestamp = struct.unpack_from("<HHI", nt, 4)
    optional_size = struct.unpack_from("<H", nt, 20)[0]
    require(machine == 0x8664 and 1 <= sections <= 96, "mapped image is not bounded x64 PE")
    require(112 <= optional_size <= MAX_OPTIONAL_BYTES, "optional header size bound")
    optional = get(offset + 24, optional_size)
    require(struct.unpack_from("<H", optional)[0] == 0x20B, "mapped optional header is not PE32+")
    size, headers, checksum = struct.unpack_from("<III", optional, 56)
    require(size == image_size and offset + 24 + optional_size <= headers <= image_size,
            "PE size differs from loaded module span")
    count = struct.unpack_from("<I", optional, 108)[0]
    require(count <= 16 and 112 + count * 8 <= len(optional), "data directory count bound")
    pe = {"machine": machine, "size_of_image": size, "size_of_headers": headers,
          "timestamp": timestamp, "checksum": checksum}
    codeview = {"status": "unavailable", "reason": "no mapped debug directory"}
    directory = {"rva": 0, "bytes": 0, "entries": 0}
    if count > 6:
        rva, length = struct.unpack_from("<II", optional, 112 + 6 * 8)
        require((rva == 0) == (length == 0), "inconsistent debug directory range")
        if length:
            require(length <= MAX_DEBUG_BYTES and length % 28 == 0, "debug directory size bound")
            debug = get(rva, length)
            directory = {"rva": rva, "bytes": length, "entries": length // 28}
            entries = [struct.unpack_from("<IIHHIIII", debug, pos) for pos in range(0, length, 28)]
            candidates = [entry for entry in entries if entry[4] == 2]
            require(len(candidates) <= 1, "multiple CodeView records are ambiguous")
            if candidates:
                entry = candidates[0]
                cv_size, cv_rva = entry[5], entry[6]
                require(25 <= cv_size <= MAX_CODEVIEW_BYTES, "CodeView record size bound")
                if entry[2] != 0 or entry[3] != 0:
                    # Portable PDB uses MinorVersion 0x504d and GUID+timestamp,
                    # not native PDB GUID+age. Do not reinterpret that RSDS.
                    codeview = {"status": "unavailable", "reason":
                                f"unsupported CodeView directory version {entry[2]:04x}/{entry[3]:04x}"}
                elif cv_rva == 0:
                    codeview = {"status": "unavailable", "reason": "CodeView has no mapped RVA"}
                else:
                    try:
                        codeview = dict(rsds(get(cv_rva, cv_size)), rva=cv_rva, bytes=cv_size)
                    except Unavailable as error:
                        codeview = {"status": "unavailable", "reason": str(error)}
    digest = hashlib.sha256()
    for rva, raw in fragments:
        digest.update(struct.pack("<II", rva, len(raw)) + raw)
    return {"pe": pe, "debug_directory": directory, "codeview": codeview,
            "metadata_sha256": digest.hexdigest(), "metadata_bytes": sum(len(raw) for _, raw in fragments)}


def collect(source, verify, *, monotonic=time.monotonic):
    """Source is restricted to an already-owned paused process by its caller."""
    start = monotonic()
    total = calls = 0

    def guard():
        require(0 <= monotonic() - start <= MAX_SECONDS, "module identity deadline exceeded")
        verify()

    guard()
    before = ordered_modules(source.modules())
    records = []
    for module in before:
        base, size = module_range(module)

        def read(rva, count):
            nonlocal total, calls
            guard()
            calls += 1
            total += count
            require(calls <= MAX_READ_CALLS and total <= MAX_TOTAL_READ_BYTES,
                    "total metadata read bound")
            return source.read(base + rva, count)

        record = dict(module, origin="owned-paused-process-memory", disk_file_sha256=None,
                      disk_file_correspondence="not-proven")
        try:
            first = parse_mapped(read, size)
            second = parse_mapped(read, size)
            require(first == second, "mapped module identity changed during capture")
            record.update(status="observed", **first)
        except Unavailable as error:
            record.update(status="unavailable", reason=str(error)[:240])
        records.append(record)
    guard()
    after = ordered_modules(source.modules())
    require(before == after, "loaded module enumeration changed during capture")
    guard()
    return {"schema": SCHEMA, "status": "complete", "origin": "owned-paused-process-memory",
            "module_list_stable": True, "module_count": len(records), "modules": records,
            "read_calls": calls, "read_bytes": total,
            "elapsed_ms": round((monotonic() - start) * 1000),
            "limits": {"modules": MAX_MODULES, "read_bytes": MAX_TOTAL_READ_BYTES,
                       "read_calls": MAX_READ_CALLS, "seconds": MAX_SECONDS},
            "image_files_saved": False, "pdb_files_saved": False, "memory_dump_saved": False,
            "symbols_loaded": False, "root_cause_proven": False, "full_T34_accepted": False}


class NativeModules:
    """Uses only the retained handle of Controller. Never calls OpenProcess."""
    def __init__(self, owned):
        require(os.name == "nt" and C.sizeof(C.c_void_p) == 8, "native x64 module reader unavailable")
        self.owned = owned
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.psapi = C.WinDLL("psapi", use_last_error=True)
        self.enum = self._api(self.psapi, "EnumProcessModulesEx",
                             [C.c_void_p, C.POINTER(C.c_void_p), C.c_uint32, C.POINTER(C.c_uint32), C.c_uint32], C.c_int)
        self.info = self._api(self.psapi, "GetModuleInformation",
                             [C.c_void_p, C.c_void_p, C.c_void_p, C.c_uint32], C.c_int)
        self.path = self._api(self.psapi, "GetModuleFileNameExW",
                             [C.c_void_p, C.c_void_p, C.c_wchar_p, C.c_uint32], C.c_uint32)
        self.rpm = self._api(self.kernel, "ReadProcessMemory",
                            [C.c_void_p, C.c_void_p, C.c_void_p, C.c_size_t, C.POINTER(C.c_size_t)], C.c_int)

    @staticmethod
    def _api(dll, name, args, result):
        function = getattr(dll, name)
        function.argtypes, function.restype = args, result
        return function

    def modules(self):
        self.owned.live()
        handles = (C.c_void_p * MAX_MODULES)()
        needed = C.c_uint32()
        require(bool(self.enum(self.owned.handle, handles, C.sizeof(handles), C.byref(needed), 3)),
                "owned module enumeration unavailable")
        require(0 < needed.value <= C.sizeof(handles) and needed.value % C.sizeof(C.c_void_p) == 0,
                "owned module enumeration truncated")

        class Info(C.Structure):
            _fields_ = [("base", C.c_void_p), ("size", C.c_uint32), ("entry", C.c_void_p)]

        require(C.sizeof(Info) == 24, "native MODULEINFO layout differs")
        rows = []
        for handle in handles[:needed.value // C.sizeof(C.c_void_p)]:
            value = Info()
            text = C.create_unicode_buffer(32768)
            require(bool(self.info(self.owned.handle, handle, C.byref(value), C.sizeof(value))),
                    "owned module information unavailable")
            length = self.path(self.owned.handle, handle, text, len(text))
            require(0 < length < len(text) and value.base == handle,
                    "owned module path truncated or base differs")
            rows.append({"base": int(value.base), "size": int(value.size), "path": text.value})
        self.owned.live()
        return ordered_modules(rows)

    def read(self, address, count):
        self.owned.live()
        buffer = (C.c_ubyte * count)()
        transferred = C.c_size_t()
        if not self.rpm(self.owned.handle, address, buffer, count, C.byref(transferred)):
            raise Unavailable("mapped metadata read unavailable (Win32 " + str(C.get_last_error()) + ")")
        if transferred.value != count:
            raise Unavailable("mapped metadata read was partial")
        self.owned.live()
        return bytes(buffer)
