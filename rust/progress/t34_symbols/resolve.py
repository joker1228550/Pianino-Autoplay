"""Bounded post-capture public PDB lookup in a private single-thread DbgHelp child.

No target process is opened and no captured DLL/EXE is loaded. Direct PDB loads
use the captured base/size. Only sanitized lookup receipts leave the temp cache.

API/ABI references (Microsoft):
https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symfindfileinpathw
https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symloadmoduleexw
https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/ns-dbghelp-imagehlp_modulew64
https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/ns-dbghelp-symsrv_index_infow
https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/ns-dbghelp-symbol_infow
"""
import argparse
import ctypes as C
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import time
import uuid

import symbol_receipt as receipt

from symbol_receipt import (MAX_CACHE_BYTES, MAX_CACHE_FILES, MAX_OUTPUT_BYTES, MAX_PDB_BYTES,
                            MAX_SECONDS, SERVER, Unavailable, accept_module, accept_symbol,
                            canonical, digest, image_basename, need, read, record, rejection_observation,
                            requests, unavailable, write)

U16, U32, U64, BOOL = C.c_uint16, C.c_uint32, C.c_uint64, C.c_int32
OPTIONS = 0x400 | 0x200 | 0x80000 | 0x1000 | 0x20000 | 0x40000
MSF7 = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\x00\x00\x00"


class GUID(C.Structure):
    _fields_ = [("Data1", U32), ("Data2", U16), ("Data3", U16), ("Data4", C.c_uint8 * 8)]


class FileIndex(C.Structure):
    _fields_ = [("sizeofstruct", U32), ("file", U16 * 261), ("stripped", BOOL),
                ("timestamp", U32), ("size", U32), ("dbgfile", U16 * 261), ("pdbfile", U16 * 261),
                ("guid", GUID), ("sig", U32), ("age", U32)]


class ModuleInfo(C.Structure):
    _fields_ = [("SizeOfStruct", U32), ("BaseOfImage", U64), ("ImageSize", U32),
                ("TimeDateStamp", U32), ("CheckSum", U32), ("NumSyms", U32), ("SymType", U32),
                ("ModuleName", U16 * 32), ("ImageName", U16 * 256), ("LoadedImageName", U16 * 256),
                ("LoadedPdbName", U16 * 256), ("CVSig", U32), ("CVData", U16 * 780),
                ("PdbSig", U32), ("PdbSig70", GUID), ("PdbAge", U32), ("PdbUnmatched", BOOL),
                ("DbgUnmatched", BOOL), ("LineNumbers", BOOL), ("GlobalSymbols", BOOL),
                ("TypeInfo", BOOL), ("SourceIndexed", BOOL), ("Publics", BOOL), ("MachineType", U32),
                ("Reserved", U32)]


class SymbolInfo(C.Structure):
    _fields_ = [("SizeOfStruct", U32), ("TypeIndex", U32), ("Reserved", U64 * 2), ("Index", U32),
                ("Size", U32), ("ModBase", U64), ("Flags", U32), ("Value", U64), ("Address", U64),
                ("Register", U32), ("Scope", U32), ("Tag", U32), ("NameLen", U32), ("MaxNameLen", U32),
                ("Name", U16 * 1)]


class ModloadData(C.Structure):
    _fields_ = [("ssize", U32), ("ssig", U32), ("data", C.c_void_p), ("size", U32), ("flags", U32)]


class ModloadIdentity(C.Structure):
    _fields_ = [("PdbGuid", GUID), ("PdbAge", U32)]


def sdk_layouts():
    """Compare actual installed-SDK C output with fixed-width ctypes fields."""
    result = {"DBHHEADER_PDBGUID.constant": 3, "pointer.sizeof": C.sizeof(C.c_void_p),
              "GUID.sizeof": C.sizeof(GUID), "DWORD.sizeof": C.sizeof(U32),
              "BOOL.sizeof": C.sizeof(BOOL), "WCHAR.sizeof": C.sizeof(U16)}
    module_fields = ("SizeOfStruct", "BaseOfImage", "ImageSize", "SymType", "ModuleName", "ImageName",
        "LoadedImageName", "LoadedPdbName", "CVSig", "CVData", "PdbSig", "PdbSig70", "PdbAge", "PdbUnmatched",
        "DbgUnmatched", "LineNumbers", "GlobalSymbols", "TypeInfo", "SourceIndexed", "Publics", "MachineType", "Reserved")
    for name, structure, fields in (("IMAGEHLP_MODULEW64", ModuleInfo, module_fields),
            ("SYMSRV_INDEX_INFOW", FileIndex, None), ("SYMBOL_INFOW", SymbolInfo, None),
            ("MODLOAD_DATA", ModloadData, None), ("MODLOAD_PDBGUID_PDBAGE", ModloadIdentity, None)):
        result[name + ".sizeof"] = C.sizeof(structure)
        for field, kind in structure._fields_:
            if fields is None or field in fields:
                result[name + "." + field + ".offset"] = getattr(structure, field).offset
                result[name + "." + field + ".sizeof"] = C.sizeof(kind)
    result["end"] = 0
    need(C.sizeof(ModloadData) == 24 and C.sizeof(ModloadIdentity) == 20 and C.sizeof(C.c_void_p) == 8,
         "Unexpected MODLOAD x64 layout")
    return result


def build_sdk_abi(output):
    """Compile/run a metadata-only C emitter against the installed Windows SDK."""
    need(sys.platform == "win32", "Installed Windows SDK required")
    source = receipt.ROOT / "rust/progress/t34_symbols/abi_native_sdk.c"
    vswhere = Path(os.environ.get("ProgramFiles(x86)", "")) / "Microsoft Visual Studio/Installer/vswhere.exe"
    need(vswhere.is_absolute() and vswhere.is_file(), "Installed MSVC discovery unavailable")
    found = subprocess.run([str(vswhere), "-latest", "-products", "*", "-requires",
        "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"],
        check=True, capture_output=True, timeout=30).stdout.decode("utf-8-sig").strip().splitlines()
    need(len(found) == 1 and Path(found[0]).is_absolute(), "Exact installed MSVC instance unavailable")
    setup = Path(found[0]) / "Common7/Tools/VsDevCmd.bat"
    need(setup.is_file(), "Installed MSVC environment unavailable")
    with tempfile.TemporaryDirectory(prefix="pianino-sdk-abi-") as name:
        temp = Path(name)
        executable, obj = temp / "abi_native_sdk.exe", temp / "abi_native_sdk.obj"
        batch = temp / "build.cmd"
        # Paths come from the owned temp tree and installed Microsoft toolchain.
        need(not any(any(c in str(path) for c in '"%\r\n') for path in (source, setup, temp)),
             "Unsupported installed SDK path spelling")
        batch.write_bytes("\r\n".join(("@echo off", f'call "{setup}" -no_logo -arch=amd64 -host_arch=amd64',
            "if errorlevel 1 exit /b 1", f'where cl.exe > "{temp / "compiler.txt"}"',
            "if errorlevel 1 exit /b 1", f'echo %WindowsSdkDir%\\Include\\%WindowsSDKVersion%\\um\\DbgHelp.h>"{temp / "header.txt"}"',
            f'cl.exe /nologo /W4 /WX /TC /Fe:"{executable}" /Fo:"{obj}" "{source}"',
            "if errorlevel 1 exit /b 1", f'"{executable}" > "{temp / "values.json"}"',
            "exit /b %errorlevel%", "")).encode("utf-8"))
        process = subprocess.run(["cmd.exe", "/d", "/c", str(batch)], cwd=temp,
                                 capture_output=True, timeout=120, env=sanitized_environment())
        need(process.returncode == 0, "Installed SDK ABI compiler/probe failed: " +
             process.stdout[-2000:].decode("utf-8", "replace") + process.stderr[-2000:].decode("utf-8", "replace"))
        compiler_lines = (temp / "compiler.txt").read_text(encoding="utf-8-sig").strip().splitlines()
        need(len(compiler_lines) == 1, "Ambiguous installed cl.exe")
        compiler = Path(compiler_lines[0]).resolve(strict=True)
        header = Path((temp / "header.txt").read_text(encoding="utf-8-sig").strip()).resolve(strict=True)
        need(compiler.is_relative_to(Path(found[0]).resolve(strict=True)) and compiler.name.casefold() == "cl.exe",
             "ABI compiler outside selected MSVC")
        kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/Include"
        need(header.is_relative_to(kits.resolve(strict=True)) and header.name.casefold() == "dbghelp.h",
             "ABI header outside installed Windows SDK")
        value = dict(schema="pianino.t34-installed-sdk-abi.v1", target="x64", source=record(source, 64 << 10),
            compiler=dict(name="cl.exe", **record(compiler, 128 << 20)),
            header=dict(name="dbghelp.h", **record(header, 8 << 20)),
            probe=dict(name="abi_native_sdk.exe", **record(executable, 8 << 20)),
            values=read(temp / "values.json", 64 << 10), process_exit=process.returncode,
            native_probe_executed=True, dbghelp_api_called=False, target_app_executed=False)
        receipt.sdk_abi(value)
    need(not temp.exists(), "Installed SDK probe temp cleanup failed")
    write(output, value)


def guid(value):
    return str(uuid.UUID(bytes_le=bytes(value))).upper()


def wide(value):
    return bytes(value).decode("utf-16-le", "strict").split("\0", 1)[0]


def image_names(info):
    result = {}
    for name, field in (("module", "ModuleName"), ("image", "ImageName"),
                        ("loaded_image", "LoadedImageName"), ("loaded_pdb", "LoadedPdbName")):
        try:
            result[name] = image_basename(wide(getattr(info, field)))
        except UnicodeError:
            result[name] = None
    return result


def module_failure(request, error):
    result = unavailable(error.reason, error.error, id=request["id"])
    if hasattr(error, "observation"):
        result["observation"] = error.observation
    return result


def layouts():
    result = dict(guid=C.sizeof(GUID), file_index=C.sizeof(FileIndex), module_info=C.sizeof(ModuleInfo),
                  symbol_info=C.sizeof(SymbolInfo), symbol_name=SymbolInfo.Name.offset,
                  module_guid=ModuleInfo.PdbSig70.offset, module_age=ModuleInfo.PdbAge.offset)
    need(result == dict(guid=16, file_index=1608, module_info=3264, symbol_info=88,
                        symbol_name=84, module_guid=3204, module_age=3220), "Unexpected fixed-width Windows ABI")
    return result


def cache_usage(cache):
    size = count = entries = 0
    for path in cache.rglob("*"):
        entries += 1
        if entries > MAX_CACHE_FILES * 4:
            raise Unavailable("cache-bound")
        try:
            info = path.lstat()
        except FileNotFoundError:  # A symbol server may atomically rename a temporary download.
            continue
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise Unavailable("cache-bound")
        if stat.S_ISREG(info.st_mode):
            size += info.st_size
            count += 1
        elif not stat.S_ISDIR(info.st_mode):
            raise Unavailable("cache-bound")
        if size > MAX_CACHE_BYTES or count > MAX_CACHE_FILES:
            raise Unavailable("cache-bound")
    return dict(bytes=size, files=count)


def cached_file(path, cache, pdb_name):
    path, cache = Path(path).absolute(), Path(cache).absolute()
    root_info = cache.lstat()
    if (not stat.S_ISDIR(root_info.st_mode) or cache.is_symlink()
            or getattr(root_info, "st_file_attributes", 0) & 0x400 or ".." in path.parts):
        raise Unavailable("file-outside-cache")
    canonical_root, canonical_file = cache.resolve(strict=True), path.resolve(strict=True)
    if not canonical_file.is_relative_to(canonical_root) or canonical_file.name.casefold() != pdb_name.casefold():
        raise Unavailable("file-outside-cache")
    # Windows may normalize a short or extended temp prefix. Compare canonical
    # identities, but inspect every original component inside the owned cache.
    # A redirect inside the cache is refused even if it resolves back into it.
    owned_root_found = False
    for item in (path, *path.parents):
        info = item.lstat()
        if item.is_symlink() or getattr(info, "st_file_attributes", 0) & 0x400:
            raise Unavailable("file-outside-cache")
        if item.resolve(strict=True) == canonical_root:
            owned_root_found = True
            break
    if not owned_root_found:
        raise Unavailable("file-outside-cache")
    info = canonical_file.lstat()
    if not stat.S_ISREG(info.st_mode) or not 32 <= info.st_size <= MAX_PDB_BYTES:
        raise Unavailable("file-size-bound")
    with canonical_file.open("rb") as source:
        if source.read(32) != MSF7:
            raise Unavailable("file-format-unavailable")
    return record(canonical_file, MAX_PDB_BYTES)


class Native:
    def __init__(self, cache):
        if sys.platform != "win32" or C.sizeof(C.c_void_p) != 8 or C.sizeof(C.c_wchar) != 2:
            raise Unavailable("platform-unavailable")
        self.abi = layouts()
        self.cache = cache.resolve(strict=True)
        if any(c in str(self.cache) for c in "*;\r\n"):
            raise Unavailable("file-outside-cache")
        sdk = Path(os.environ.get("ProgramFiles(x86)", "")) / "Windows Kits/10/Debuggers/x64"
        if not sdk.is_absolute():
            raise Unavailable("sdk-unavailable")
        self.sdk = {}
        try:
            for name in ("dbghelp.dll", "symsrv.dll"):
                self.sdk[name] = record(sdk / name, 32 << 20)
            # No system DbgHelp fallback or arbitrary DLL search directory.
            self.symsrv = C.WinDLL(str(sdk / "symsrv.dll"), use_last_error=True, winmode=0x100 | 0x800)
            self.dll = C.WinDLL(str(sdk / "dbghelp.dll"), use_last_error=True, winmode=0x100 | 0x800)
            kernel = C.WinDLL("kernel32", use_last_error=True)
            kernel.GetModuleFileNameW.argtypes = [C.c_void_p, C.c_wchar_p, U32]
            kernel.GetModuleFileNameW.restype = U32
            for name, dll in (("dbghelp.dll", self.dll), ("symsrv.dll", self.symsrv)):
                path = C.create_unicode_buffer(32768)
                length = kernel.GetModuleFileNameW(dll._handle, path, len(path))
                if not 0 < length < len(path) or Path(path.value).resolve() != (sdk / name).resolve():
                    raise Unavailable("sdk-unavailable")
            self._bind()
        except (OSError, AttributeError, ValueError):
            raise Unavailable("sdk-unavailable") from None
        self.handle = C.c_void_p(0x54333401)  # A private nonzero symbol-session key; not a target process.
        self.search = "srv*" + str(self.cache) + "*" + SERVER
        self.started = False
        if self.dll.SymSetOptions(OPTIONS) != OPTIONS:
            raise Unavailable("session-unavailable")
        if not self.dll.SymInitializeW(self.handle, self.search, False):
            raise Unavailable("session-unavailable", C.get_last_error())
        self.started = True

    def _bind(self):
        signatures = {
            "SymSetOptions": ([U32], U32),
            "SymInitializeW": ([C.c_void_p, C.c_wchar_p, BOOL], BOOL),
            "SymCleanup": ([C.c_void_p], BOOL),
            "SymFindFileInPathW": ([C.c_void_p, C.c_wchar_p, C.c_wchar_p, C.c_void_p, U32, U32, U32,
                                    C.c_wchar_p, C.c_void_p, C.c_void_p], BOOL),
            "SymSrvGetFileIndexInfoW": ([C.c_wchar_p, C.POINTER(FileIndex), U32], BOOL),
            "SymLoadModuleExW": ([C.c_void_p, C.c_void_p, C.c_wchar_p, C.c_wchar_p, U64, U32,
                                   C.c_void_p, U32], U64),
            "SymGetModuleInfoW64": ([C.c_void_p, U64, C.POINTER(ModuleInfo)], BOOL),
            "SymFromAddrW": ([C.c_void_p, U64, C.POINTER(U64), C.POINTER(SymbolInfo)], BOOL),
            "SymUnloadModule64": ([C.c_void_p, U64], BOOL),
        }
        for name, (args, result) in signatures.items():
            function = getattr(self.dll, name)
            function.argtypes, function.restype = args, result

    def close(self):
        if self.started:
            self.started = False
            if not self.dll.SymCleanup(self.handle):
                raise Unavailable("cleanup-unavailable", C.get_last_error())

    def find(self, request):
        key = GUID.from_buffer_copy(uuid.UUID(request["pdb"]["guid"]).bytes_le)
        found = C.create_unicode_buffer(32768)
        if not self.dll.SymFindFileInPathW(self.handle, self.search, request["pdb"]["pdb_name"],
                                          C.byref(key), request["pdb"]["age"], 0, 8, found, None, None):
            raise Unavailable("file-unavailable", C.get_last_error())
        path = Path(found.value)
        file = cached_file(path, self.cache, request["pdb"]["pdb_name"])
        index = FileIndex()
        index.sizeofstruct = C.sizeof(index)
        if not self.dll.SymSrvGetFileIndexInfoW(str(path), C.byref(index), 0):
            raise Unavailable("file-index-unavailable", C.get_last_error())
        if guid(index.guid) != request["pdb"]["guid"] or index.age != request["pdb"]["age"]:
            raise Unavailable("file-index-mismatch")
        if record(path, MAX_PDB_BYTES) != file:
            raise Unavailable("file-index-mismatch")
        return path, dict(**file, guid=guid(index.guid), age=index.age, format="MSF7")

    def load(self, path, request, file):
        loaded = self.dll.SymLoadModuleExW(self.handle, None, str(path), None,
                                          request["base"], request["size"], None, 0)
        if loaded != request["base"]:
            if loaded and not self.dll.SymUnloadModule64(self.handle, loaded):
                raise Unavailable("cleanup-unavailable", C.get_last_error())
            raise Unavailable("module-load-unavailable", C.get_last_error())
        try:
            info = ModuleInfo()
            info.SizeOfStruct = C.sizeof(info)
            if not self.dll.SymGetModuleInfoW64(self.handle, request["base"], C.byref(info)):
                raise Unavailable("module-info-unavailable", C.get_last_error())
            if info.SymType != 3:
                raise Unavailable("symbol-type-unavailable")
            actual_path = Path(wide(info.LoadedPdbName))
            if actual_path.resolve(strict=True) != path.resolve(strict=True):
                raise Unavailable("module-identity-mismatch")
            actual = cached_file(actual_path, self.cache, request["pdb"]["pdb_name"])
            value = dict(base=info.BaseOfImage, size=info.ImageSize, guid=guid(info.PdbSig70), age=info.PdbAge,
                         sym_type=info.SymType, pdb_unmatched=bool(info.PdbUnmatched),
                         dbg_unmatched=bool(info.DbgUnmatched), pdb_sha256=actual["sha256"])
            try:
                accept_module(request, file, value)
            except Unavailable as error:
                if error.reason == "unmatched-symbols":
                    error.observation = rejection_observation(request, file, value, image_names(info),
                        dict(pdb_unmatched=info.PdbUnmatched, dbg_unmatched=info.DbgUnmatched))
                raise
            return value
        except BaseException:
            self.unload(request)
            raise

    def unload(self, request):
        if not self.dll.SymUnloadModule64(self.handle, request["base"]):
            raise Unavailable("cleanup-unavailable", C.get_last_error())

    def symbol(self, request, pc):
        buffer = C.create_string_buffer(C.sizeof(SymbolInfo) + 2 * 1023)
        info = C.cast(buffer, C.POINTER(SymbolInfo))
        info.contents.SizeOfStruct, info.contents.MaxNameLen = C.sizeof(SymbolInfo), 1024
        delta = U64()
        if not self.dll.SymFromAddrW(self.handle, pc, C.byref(delta), info):
            raise Unavailable("symbol-unavailable", C.get_last_error())
        item = info.contents
        if not 0 < item.NameLen < 1024:
            raise Unavailable("symbol-invalid")
        raw = C.string_at(C.addressof(buffer) + SymbolInfo.Name.offset, item.NameLen * 2)
        try:
            name = raw.decode("utf-16-le", "strict")
        except UnicodeError:
            raise Unavailable("symbol-invalid") from None
        value = dict(name=name, address=item.Address, mod_base=item.ModBase, size=item.Size,
                     tag=item.Tag, flags=item.Flags, displacement=delta.value)
        return accept_symbol(request, pc, value)


class ExpectedNative(Native):
    """Explicit-identity experiment; the original NULL-Data implementation stays intact."""
    def __init__(self, cache):
        super().__init__(cache)
        try:
            for name, args in (("SymSetSearchPathW", [C.c_void_p, C.c_wchar_p]),
                               ("SymGetSearchPathW", [C.c_void_p, C.c_wchar_p, U32])):
                function = getattr(self.dll, name)
                function.argtypes, function.restype = args, BOOL
            if not self.dll.SymSetSearchPathW(self.handle, str(self.cache)):
                raise Unavailable("session-unavailable", C.get_last_error())
            found = C.create_unicode_buffer(32768)
            if (not self.dll.SymGetSearchPathW(self.handle, found, len(found))
                    or any(c in found.value for c in "*;\r\n")
                    or Path(found.value).resolve(strict=True) != self.cache):
                raise Unavailable("session-unavailable", C.get_last_error())
            # find() still receives its explicit official srv path. Direct loads,
            # especially wrong-GUID/age controls, can search only this owned cache.
        except BaseException:
            self.close()
            raise

    def probe(self, path, request, file, case, allow_symbols=False):
        expected = receipt.supplied_identity(request, case)
        payload = ModloadIdentity(GUID.from_buffer_copy(uuid.UUID(expected["guid"]).bytes_le), expected["age"])
        data = ModloadData(C.sizeof(ModloadData), 3, C.cast(C.pointer(payload), C.c_void_p), C.sizeof(payload), 0)
        need(record(path, MAX_PDB_BYTES) == {key: file[key] for key in ("bytes", "sha256")},
             "PDB changed before native identity trial")
        trial = dict(case=case, supplied_identity=expected, data=dict(ssize=data.ssize, ssig=data.ssig,
            size=data.size, flags=data.flags), native_load_called=True, load_return=0, load_error=0,
            info_error=0, observation=None, admission=None, unload="not-needed", symbol_lookup_performed=False)
        loaded = 0
        try:
            C.set_last_error(0)
            loaded = self.dll.SymLoadModuleExW(self.handle, None, str(path), None,
                                              request["base"], request["size"], C.byref(data), 0)
            trial["load_return"], trial["load_error"] = loaded, C.get_last_error()
            if loaded == request["base"]:
                info = ModuleInfo()
                info.SizeOfStruct = C.sizeof(info)
                C.set_last_error(0)
                got_info = self.dll.SymGetModuleInfoW64(self.handle, request["base"], C.byref(info))
                if not got_info:
                    trial["info_error"] = C.get_last_error()
                else:
                    module = dict(base=info.BaseOfImage, size=info.ImageSize, guid=guid(info.PdbSig70),
                        age=info.PdbAge, sym_type=info.SymType, pdb_unmatched=bool(info.PdbUnmatched),
                        dbg_unmatched=bool(info.DbgUnmatched), pdb_sha256=None)
                    binding = None
                    if info.SymType == 3:
                        try:
                            actual_path = Path(wide(info.LoadedPdbName))
                            if actual_path.resolve(strict=True) != path.resolve(strict=True):
                                raise Unavailable("module-identity-mismatch")
                            actual = cached_file(actual_path, self.cache, request["pdb"]["pdb_name"])
                            if actual != {key: file[key] for key in ("bytes", "sha256")}:
                                raise Unavailable("module-identity-mismatch")
                            module["pdb_sha256"] = actual["sha256"]
                            binding = dict(status="bound", file=file)
                        except Unavailable as error:
                            binding = unavailable(error.reason, error.error)
                        except (OSError, UnicodeError, ValueError) as error:
                            binding = unavailable("file-unavailable", getattr(error, "winerror", 0) or 0)
                    trial["observation"] = receipt.trial_observation(request, file, expected, module,
                        image_names(info), dict(pdb_unmatched=info.PdbUnmatched, dbg_unmatched=info.DbgUnmatched), binding)
            trial["admission"] = receipt.trial_admission(request, file, trial)
            if trial["admission"]["status"] == "accepted":
                if case == "correct" and allow_symbols:
                    trial["symbol_lookup_performed"] = True
                    symbols = []
                    for pc in request["pcs"]:
                        try:
                            symbols.append(self.symbol(request, pc))
                        except Unavailable as error:
                            symbols.append(unavailable(error.reason, error.error, pc=pc))
                    result = dict(id=request["id"], status="matching-PDB", file=file,
                                  module=trial["observation"]["loaded_module"], symbols=symbols)
                else:
                    result = receipt.trial_refusal(request, file, trial)
            else:
                result = receipt.trial_refusal(request, file, trial)
        finally:
            if loaded:
                if not self.dll.SymUnloadModule64(self.handle, loaded):
                    raise Unavailable("cleanup-unavailable", C.get_last_error())
                trial["unload"] = "completed"
        need(record(path, MAX_PDB_BYTES) == {key: file[key] for key in ("bytes", "sha256")},
             "PDB changed during native identity trial")
        receipt.validate_trial(request, file, trial, case)
        return trial, result


def expected_module(native, request, reference):
    path, file = native.find(request)
    if canonical(file) != canonical(reference["file"]):
        raise Unavailable("baseline-pdb-drift")
    trials = []
    for case in ("wrong-guid", "wrong-age"):
        trial, _ = native.probe(path, request, file, case)
        trials.append(trial)
    safe = all(trial["admission"]["status"] != "accepted" for trial in trials)
    positive, result = native.probe(path, request, file, "correct", allow_symbols=safe)
    trials.append(positive)
    return result, dict(id=request["id"], status="complete", file=file, trials=trials)


def expected_child(wanted, reference, cache, output):
    rows = requests(wanted["requests"])
    receipt.baseline(reference, rows)
    native, observed_sdk = None, None
    try:
        native = ExpectedNative(cache)
        observed_sdk = native.sdk
        if canonical(native.sdk) != canonical(reference["sdk"]):
            raise Unavailable("baseline-sdk-drift")
        modules, controls = [], []
        for request, item in zip(rows, reference["modules"], strict=True):
            cache_usage(cache)
            try:
                result, control = expected_module(native, request, item)
            except Unavailable as error:
                if error.reason == "cleanup-unavailable":
                    raise
                result = control = module_failure(request, error)
            except OSError as error:
                result = control = unavailable("file-unavailable", getattr(error, "winerror", 0) or 0,
                                               id=request["id"])
            modules.append(result)
            controls.append(control)
        cache_usage(cache)
        native.close()
        engine = dict(status="completed", sdk=native.sdk, abi=native.abi, options=OPTIONS,
                      session_cleanup=True, single_thread=True)
    except Unavailable as error:
        modules = [unavailable(error.reason, error.error, id=r["id"]) for r in rows]
        controls = modules.copy()
        engine = unavailable(error.reason, error.error)
    finally:
        if native is not None:
            native.close()
    write(output, dict(schema="pianino.t34-symbol-child.v3", requests_sha256=digest(canonical(wanted)),
        baseline_sha256=digest(canonical(reference)), engine=engine, modules=modules, controls=controls,
        observed_sdk=observed_sdk))


def resolve_module(native, request):
    path, file = native.find(request)
    loaded = native.load(path, request, file)
    try:
        symbols = []
        for pc in request["pcs"]:
            try:
                symbols.append(native.symbol(request, pc))
            except Unavailable as error:
                symbols.append(unavailable(error.reason, error.error, pc=pc))
        return dict(id=request["id"], status="matching-PDB", file=file, module=loaded, symbols=symbols)
    finally:
        native.unload(request)


def child(wanted, cache, output):
    rows = requests(wanted["requests"])
    native = None
    try:
        native = Native(cache)
        modules = []
        for request in rows:
            cache_usage(cache)
            try:
                modules.append(resolve_module(native, request))
            except Unavailable as error:
                if error.reason == "cleanup-unavailable":
                    raise
                modules.append(module_failure(request, error))
            except OSError as error:
                modules.append(unavailable("file-unavailable", getattr(error, "winerror", 0) or 0,
                                           id=request["id"]))
        cache_usage(cache)
        native.close()
        engine = dict(status="completed", sdk=native.sdk, abi=native.abi, options=OPTIONS,
                      session_cleanup=True, single_thread=True)
    except Unavailable as error:
        modules = [unavailable(error.reason, error.error, id=r["id"]) for r in rows]
        engine = unavailable(error.reason, error.error)
    finally:
        if native is not None:
            native.close()
    write(output, dict(schema="pianino.t34-symbol-child.v2", requests_sha256=digest(canonical(wanted)),
                       engine=engine, modules=modules))


def sanitized_environment():
    result = {key: value for key, value in os.environ.items()
              if not key.upper().startswith(("_NT_", "DBGHELP", "SYMSRV", "PYTHON"))
              and key.upper() not in {"GH_TOKEN", "GITHUB_TOKEN"}}
    result.update(PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1")
    return result


def supervise(command, cwd, cache, timeout=MAX_SECONDS):
    start, peak = time.monotonic(), dict(bytes=0, files=0)
    process = subprocess.Popen(command, cwd=cwd, env=sanitized_environment(),
                               stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    reason = None
    try:
        while process.poll() is None:
            try:
                usage = cache_usage(cache)
                peak = {key: max(peak[key], usage[key]) for key in peak}
            except Unavailable:
                reason = "cache-bound"
                break
            if time.monotonic() - start >= timeout:
                reason = "time-bound"
                break
            time.sleep(0.1)
        if reason is not None:
            process.kill()
        code = process.wait(timeout=10)
        if reason is None and code != 0:
            reason = "child-unavailable"
        try:
            usage = cache_usage(cache)
            peak = {key: max(peak[key], usage[key]) for key in peak}
        except Unavailable:
            reason = "cache-bound"
        return dict(reason=reason, exit_code=code, elapsed_ms=int((time.monotonic() - start) * 1000),
                    cache_peak_observed=peak)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=10)


def run(request_path, output):
    wanted = read(request_path)
    rows = requests(wanted["requests"])
    before = record(request_path, MAX_OUTPUT_BYTES)
    with tempfile.TemporaryDirectory(prefix="pianino-symbols-") as name:
        temp = Path(name)
        cache = temp / "cache"
        cache.mkdir()
        input_path, child_path = temp / "requests.json", temp / "child.json"
        write(input_path, wanted)
        monitor = supervise([sys.executable, "-B", str(Path(__file__).resolve()), "child",
                             str(input_path), str(child_path), "--cache", str(cache)], temp, cache)
        if monitor["reason"] is None:
            try:
                value = read(child_path)
                need(value["schema"] == "pianino.t34-symbol-child.v2"
                     and value["requests_sha256"] == digest(canonical(wanted)), "Child request binding differs")
                modules, engine = value["modules"], value["engine"]
            except (OSError, ValueError, KeyError):
                monitor["reason"] = "child-unavailable"
        if monitor["reason"] is not None:
            modules = [unavailable(monitor["reason"], id=r["id"]) for r in rows]
            engine = unavailable(monitor["reason"])
    need(not temp.exists() and before == record(request_path), "Cache cleanup or request identity failed")
    result = dict(schema="pianino.t34-symbol-lookup.v2", requests_sha256=digest(canonical(wanted)),
                  server=SERVER, invade_process=False, load_anything=False, app_executed=False,
                  cache_deleted=True, limits=dict(seconds=MAX_SECONDS, cache_bytes=MAX_CACHE_BYTES,
                      cache_files=MAX_CACHE_FILES, pdb_bytes=MAX_PDB_BYTES),
                  engine=engine, monitor=monitor, modules=modules)
    from symbol_receipt import validate_lookup
    validate_lookup(wanted, result)
    write(output, result)


def expected_run(request_path, output, abi_path):
    wanted, abi = read(request_path), read(abi_path, 64 << 10)
    rows = requests(wanted["requests"])
    pin = receipt.pins(read(receipt.ROOT / receipt.PIN_FILE))
    reference = receipt.baseline(pin["null_data_baseline"], rows)
    receipt.sdk_abi(abi)
    before, abi_before = record(request_path, MAX_OUTPUT_BYTES), record(abi_path, 64 << 10)
    with tempfile.TemporaryDirectory(prefix="pianino-symbols-") as name:
        temp = Path(name)
        cache = temp / "cache"
        cache.mkdir()
        input_path, child_path, baseline_path = temp / "requests.json", temp / "child.json", temp / "baseline.json"
        write(input_path, wanted)
        write(baseline_path, reference)
        monitor = supervise([sys.executable, "-B", str(Path(__file__).resolve()), "experiment-child",
            str(input_path), str(child_path), "--cache", str(cache), "--baseline", str(baseline_path)], temp, cache)
        observed_sdk = None
        if monitor["reason"] is None:
            try:
                value = read(child_path)
                need(value["schema"] == "pianino.t34-symbol-child.v3"
                     and value["requests_sha256"] == digest(canonical(wanted))
                     and value["baseline_sha256"] == digest(canonical(reference)), "Child experiment binding differs")
                modules, engine, controls = value["modules"], value["engine"], value["controls"]
                observed_sdk = value["observed_sdk"]
            except (OSError, ValueError, KeyError):
                monitor["reason"] = "child-unavailable"
        if monitor["reason"] is not None:
            modules = [unavailable(monitor["reason"], id=r["id"]) for r in rows]
            controls = modules.copy()
            engine = unavailable(monitor["reason"])
    need(not temp.exists() and before == record(request_path) and abi_before == record(abi_path),
         "Cache cleanup or experiment input changed")
    result = dict(schema="pianino.t34-symbol-lookup.v3", requests_sha256=digest(canonical(wanted)),
        server=SERVER, invade_process=False, load_anything=False, app_executed=False, cache_deleted=True,
        limits=dict(seconds=MAX_SECONDS, cache_bytes=MAX_CACHE_BYTES, cache_files=MAX_CACHE_FILES, pdb_bytes=MAX_PDB_BYTES),
        engine=engine, monitor=monitor, modules=modules,
        experiment=dict(schema="pianino.t34-modload-identity-experiment.v1",
            baseline_sha256=digest(canonical(reference)), sdk_abi_sha256=digest(canonical(abi)),
            module_search_scope="owned-local-cache", controls=controls, observed_sdk=observed_sdk))
    receipt.validate_experiment(wanted, result, pin, abi)
    write(output, result)


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "sdk-abi":
        abi_parser = argparse.ArgumentParser(description="Compile metadata-only installed SDK ABI probe")
        abi_parser.add_argument("output", type=Path)
        build_sdk_abi(abi_parser.parse_args(sys.argv[2:]).output)
        raise SystemExit(0)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("run", "child", "experiment", "experiment-child"))
    parser.add_argument("requests", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--sdk-abi", type=Path)
    args = parser.parse_args()
    if args.mode == "child":
        need(args.cache is not None, "Private child cache missing")
        child(read(args.requests), args.cache, args.output)
    elif args.mode == "run":
        run(args.requests, args.output)
    elif args.mode == "experiment-child":
        need(args.cache is not None and args.baseline is not None, "Private experiment input missing")
        expected_child(read(args.requests), read(args.baseline), args.cache, args.output)
    else:
        need(args.sdk_abi is not None, "Installed native SDK ABI receipt required")
        expected_run(args.requests, args.output, args.sdk_abi)
