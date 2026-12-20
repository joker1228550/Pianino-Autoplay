"""Bounded readers for unsigned Rust software candidates, never an installer.

The expected archive SHA comes from the caller, outside the archive. PNUP4
test signatures cover the exact inner Portable, not this unsigned envelope.
"""
from __future__ import annotations

from dataclasses import dataclass
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import struct
import zipfile
import zlib


CURRENT_SCHEMA = "pianino-rust-portable-15-v1"
LEGACY_SCHEMA = "pianino-rust-portable-8-v1"
HISTORICAL_SCHEMA = "pianino-rust-portable-6-v1"
FORMAT = "pianino-rust-software-candidate"
BANK_SHA256 = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
LOADER_SHA256 = "aab9cedc175f7c4173a864e4d8b5708ccde7a2bd5fd07ea7365e85944e6aaff3"
MAX_ZIP = 256 << 20
MAX_EXPANDED = 256 << 20
LEGACY_LIMITS = {
    "Pianino_Studio.exe": 64 << 20,
    "pianino-profile.exe": 64 << 20,
    "bank.bin": 128 << 20,
    "WebView2Loader.dll": 2 << 20,
    "README_RU.txt": 64 << 10,
    "build.json": 64 << 10,
    "THIRD_PARTY_NOTICES.txt": 256 << 10,
    "SHA256SUMS.txt": 4 << 10,
}
# Exact released font bytes, independently pinned by Release3180/Overlay/manifest.json.
# The provenance document itself is pinned; it cannot authorize replacement fonts.
FONT_ASSETS = {
    "fonts/Manrope-Bold.ttf": {"bytes": 146104, "sha256": "484d10f0683e9e9f588de978f70cd3ad17cb3522bc0ca6efc4491c83429d323c"},
    "fonts/Manrope-OFL.txt": {"bytes": 4387, "sha256": "58172e0c0fac2cda8a37b348164bb55e44b0e69051e557e92b1d3f6910141f7b"},
    "fonts/Manrope-Regular.ttf": {"bytes": 143112, "sha256": "d23d6eedf51dd495138aa1a83588027d4a63549cdfcc2fa5e0d8e84e09cf4cb1"},
    "fonts/Manrope-SemiBold.ttf": {"bytes": 145104, "sha256": "f43edb46a08e1538413ea2383ef01ed93cdab191a2c57d2489d9590985858cf7"},
    "fonts/Unbounded-Medium.ttf": {"bytes": 344508, "sha256": "8ace04d59ab94e4dee1013a7ff336c1fc50bf14eaa0dac6dc4517ff591a56831"},
    "fonts/Unbounded-OFL.txt": {"bytes": 4383, "sha256": "37a475d6c62e6a536d5bd1f617f975368e47a1469da28a13f069f9774fa2cb23"},
    "fonts/font-provenance.json": {"bytes": 2750, "sha256": "6951f45b67c4566bb9fbdd24facdb90d6ba8dde50bfa2f017af497b520b3840a"},
}
PAYLOAD_LIMITS = {
    **{name: limit for name, limit in LEGACY_LIMITS.items() if name != "SHA256SUMS.txt"},
    **{name: (1 << 20 if name.endswith(".ttf") else 16 << 10) for name in sorted(FONT_ASSETS)},
    "SHA256SUMS.txt": 4 << 10,
}
HISTORICAL_LIMITS = {
    "Pianino_Studio.exe": 64 << 20,
    "pianino-profile.exe": 64 << 20,
    "bank.bin": 128 << 20,
    "README_RU.txt": 64 << 10,
    "build.json": 8 << 10,
    "SHA256SUMS.txt": 2 << 10,
}
OUTER_LIMITS = {"manifest.json": 64 << 10, "portable.zip": MAX_ZIP,
                "README_RU.txt": 64 << 10}
METADATA = {
    "schema": 1, "format": FORMAT, "product_id": "PianinoStudio.Rust",
    "platform": "windows", "arch": "x86_64", "channel": "unsigned-candidate",
    "display_version": "3.18.7", "minimum_reader": 1, "data_schema": 1,
}
EXECUTION = {
    "entrypoint": "Pianino_Studio.exe", "companion": "pianino-profile.exe",
    "operation": "verify-and-stage-new-directory-only", "install": False,
    "activate": False, "autoplay": False, "data_migration": False,
    "data_schema_scope": "existing-NeonPreview-profile-preserved",
    "launcher_updater_helper_included": False,
}
ACCEPTANCE = {
    "software_candidate_only": True, "full_release_accepted": False,
    "signed": False, "official_release": False, "user_data_included": False,
    "private_playlist_included": False, "runtime_included": False,
    "models_included": False, "test_keys_included": False,
}


class CandidateError(ValueError):
    pass


def require(ok, message):
    if not ok:
        raise CandidateError(message)


def payload_limits(schema):
    require(schema in (CURRENT_SCHEMA, LEGACY_SCHEMA, HISTORICAL_SCHEMA), "unsupported Portable schema")
    return {CURRENT_SCHEMA: PAYLOAD_LIMITS, LEGACY_SCHEMA: LEGACY_LIMITS,
            HISTORICAL_SCHEMA: HISTORICAL_LIMITS}[schema]


def inventory_header(schema):
    payload_limits(schema)
    return {CURRENT_SCHEMA: "PNFILES3\n", LEGACY_SCHEMA: "PNFILES2\n",
            HISTORICAL_SCHEMA: "PNFILES1\n"}[schema]


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def hex_value(value, length, label):
    require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{%d}" % length, value), label)
    return value


def sequence(value):
    require(type(value) is int and 0 < value <= (1 << 64) - 1, "invalid release sequence")
    return value


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True,
                       separators=(",", ":")) + "\n").encode("utf-8")


def _pairs(items):
    result = {}
    for name, value in items:
        require(name not in result, "duplicate JSON field")
        result[name] = value
    return result


def read_json(raw):
    # Bound nesting before the decoder; the host's Python recursion limit is
    # not a package contract. Quotes/escapes keep braces in text inert.
    depth, quoted, escaped = 0, False, False
    for byte in raw:
        if quoted:
            if escaped:
                escaped = False
            elif byte == 92:
                escaped = True
            elif byte == 34:
                quoted = False
        elif byte == 34:
            quoted = True
        elif byte in (91, 123):
            depth += 1
            require(depth <= 64, "JSON nesting limit")
        elif byte in (93, 125):
            depth -= 1
            require(depth >= 0, "invalid JSON nesting")
    require(not quoted and depth == 0, "incomplete JSON")
    try:
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=_pairs,
                           parse_constant=lambda _: (_ for _ in ()).throw(CandidateError("non-finite JSON")))
    except (UnicodeError, json.JSONDecodeError, RecursionError) as error:
        raise CandidateError("invalid UTF-8 JSON") from error
    require(type(value) is dict, "expected JSON object")
    return value


def bounded_file(path, limit=MAX_ZIP):
    path = Path(path)
    before = path.lstat()
    require(stat.S_ISREG(before.st_mode) and not getattr(before, "st_file_attributes", 0) & 0x400
            and 0 < before.st_size <= limit, "expected bounded regular file")
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as file:
        opened = os.fstat(file.fileno())
        require(stat.S_ISREG(opened.st_mode) and not getattr(opened, "st_file_attributes", 0) & 0x400
                and (before.st_dev, before.st_ino, before.st_size)
                == (opened.st_dev, opened.st_ino, opened.st_size), "input identity changed")
        raw = file.read(limit + 1)
    after = path.lstat()
    require(len(raw) == before.st_size and (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns)
            == (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns), "input changed while reading")
    return raw


def archive_files(raw, limits, expanded_limit=MAX_EXPANDED):
    require(0 < len(raw) <= MAX_ZIP + (256 << 10), "oversized ZIP")
    try:
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            items = archive.infolist()
            require(len(items) == len(limits) and set(archive.namelist()) == set(limits),
                    "wrong ZIP member set")
            require(len({i.filename.casefold() for i in items}) == len(items), "duplicate ZIP member")
            require(sum(i.file_size for i in items) <= expanded_limit, "ZIP expansion limit")
            files = {}
            for item in items:
                require(item.orig_filename == item.filename and not item.flag_bits & 1
                        and 0 < item.file_size <= limits[item.filename]
                        and item.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                        and stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG),
                        "invalid ZIP member")
                with archive.open(item) as stream:
                    data = stream.read(limits[item.filename] + 1)
                require(len(data) == item.file_size, "ZIP member length mismatch")
                files[item.filename] = data
            return files
    except (zipfile.BadZipFile, RuntimeError, NotImplementedError, EOFError, zlib.error) as error:
        raise CandidateError("invalid ZIP") from error


def _pe(raw):
    require(len(raw) >= 64 and raw[:2] == b"MZ", "expected Windows executable")
    offset, = struct.unpack_from("<I", raw, 60)
    require(offset <= len(raw) - 26 and raw[offset:offset + 4] == b"PE\0\0"
            and struct.unpack_from("<H", raw, offset + 4)[0] == 0x8664
            and struct.unpack_from("<H", raw, offset + 24)[0] == 0x20B,
            "expected Windows x64 PE32+")


@dataclass(frozen=True)
class Portable:
    raw: bytes
    schema: str
    source_commit: str
    files: dict[str, bytes]
    inventory_sha256: str

    @property
    def sha256(self):
        return digest(self.raw)

    def binding(self):
        return {"source_commit": self.source_commit, "portable_sha256": self.sha256,
                "portable_bytes": len(self.raw), "portable_schema": self.schema,
                "inventory_sha256": self.inventory_sha256}

    def target(self):
        return {**self.binding(), "files": [
            {"path": name, "length": len(raw), "sha256": digest(raw)}
            for name, raw in self.files.items()]}


def _detect_portable_schema(raw):
    """Only two complete known inventories; historical6 remains explicit."""
    try:
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            names = archive.namelist()
            for schema, limits in ((CURRENT_SCHEMA, PAYLOAD_LIMITS), (LEGACY_SCHEMA, LEGACY_LIMITS)):
                if len(names) == len(limits) and set(names) == set(limits):
                    return schema
    except (zipfile.BadZipFile, RuntimeError, NotImplementedError, EOFError, zlib.error) as error:
        raise CandidateError("invalid ZIP") from error
    raise CandidateError("Portable is neither the exact 15-file nor the legacy 8-file inventory")


def inspect_portable(raw, sha, commit, schema=None):
    hex_value(sha, 64, "invalid expected Portable SHA")
    hex_value(commit, 40, "invalid expected source commit")
    require(0 < len(raw) <= MAX_ZIP and digest(raw) == sha, "Portable SHA mismatch")
    if schema is None:
        schema = _detect_portable_schema(raw)
    limits = payload_limits(schema)
    files = archive_files(raw, limits)
    # Canonical order is independent of ZIP order and retained by target().
    files = {name: files[name] for name in limits}
    build = read_json(files["build.json"])
    require(build.get("commit") == commit and build.get("version") == "3.18.7"
            and build.get("unsigned") is True
            and build.get("ordinary_start_without_external_midi") is True
            and build.get("dettato_real_model_accepted") is False,
            "Portable source/version/approval mismatch")
    for name, field in (("Pianino_Studio.exe", "exe_sha256"),
                        ("pianino-profile.exe", "recognition_worker_sha256")):
        _pe(files[name])
        require(build.get(field) == digest(files[name]), "Portable executable hash mismatch")
    require(files["bank.bin"].startswith(b"PNPIANO1")
            and build.get("bank_sha256") == BANK_SHA256 == digest(files["bank.bin"]),
            "stock bank mismatch")
    if schema in (CURRENT_SCHEMA, LEGACY_SCHEMA):
        _pe(files["WebView2Loader.dll"])
        require(build.get("webview2_loader_sha256") == LOADER_SHA256 == digest(files["WebView2Loader.dll"])
                and build.get("release_accepted") is False, "loader/acceptance mismatch")
    if schema == CURRENT_SCHEMA:
        require(build.get("portable_schema") == CURRENT_SCHEMA
                and build.get("font_assets") == {name: pin["sha256"] for name, pin in FONT_ASSETS.items()},
                "Portable font schema/provenance binding mismatch")
        for name, pin in FONT_ASSETS.items():
            require(len(files[name]) == pin["bytes"] and digest(files[name]) == pin["sha256"],
                    "pinned font/license/provenance bytes mismatch: " + name)
    elif schema == LEGACY_SCHEMA:
        require(build.get("portable_schema", LEGACY_SCHEMA) == LEGACY_SCHEMA
                and "font_assets" not in build, "font-bearing build cannot masquerade as legacy8")
    sums = files["SHA256SUMS.txt"]
    require(sums.endswith(b"\n"), "checksum final LF missing")
    declared = {}
    try:
        for line in sums.decode("ascii").splitlines():
            match = re.fullmatch(r"([0-9a-f]{64})  ([A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)?)", line)
            require(match is not None, "invalid checksum row")
            value, name = match.groups()
            require(name in limits and name not in declared and name != "SHA256SUMS.txt",
                    "unknown/duplicate/self checksum")
            declared[name] = value
    except UnicodeError as error:
        raise CandidateError("invalid checksum encoding") from error
    require(declared == {name: digest(data) for name, data in files.items() if name != "SHA256SUMS.txt"},
            "Portable member checksums mismatch")
    prefix = inventory_header(schema)
    body = prefix + "".join(f"{digest(data)}  {name}\n" for name, data in files.items())
    return Portable(raw, schema, commit, files, digest(body.encode("ascii")))


def manifest_for(portable, kind, release_sequence, previous=None, previous_sequence=None):
    require(portable.schema in (CURRENT_SCHEMA, LEGACY_SCHEMA), "historical6 Portable cannot be a candidate target")
    sequence(release_sequence)
    require(kind in ("full", "update"), "invalid candidate kind")
    if kind == "full":
        require(previous is None and previous_sequence is None, "Full cannot carry previous binding")
        before = None
    else:
        require(previous is not None, "Update needs the exact previous Portable")
        sequence(previous_sequence)
        require(release_sequence > previous_sequence and portable.sha256 != previous.sha256,
                "Update release sequence must increase and payload must differ")
        before = {**previous.binding(), "release_sequence": previous_sequence}
    return {**METADATA, "kind": kind, "release_sequence": release_sequence,
            "build_id": portable.source_commit, "target": portable.target(),
            "previous": before, "execution": dict(EXECUTION), "acceptance": dict(ACCEPTANCE)}


def candidate_readme(manifest):
    previous = manifest["previous"]
    base = ("Предыдущая сборка: " + previous["source_commit"] + "\n") if previous else ""
    return ("Pianino Studio 3.18.7 Rust — программный кандидат " + manifest["kind"] + "\n"
            "Это неподписанный кандидат, а не принятый полный выпуск или установщик.\n"
            "portable.zip содержит точные проверяемые файлы Rust-программы.\n"
            "Full предназначен для отдельной чистой папки. Update привязан к указанной предыдущей сборке.\n"
            "verify проверяет пакет; stage создаёт новую папку. Установки, активации и запуска нет.\n"
            "Запуск и восстановление проверяются отдельным native-стендом; его helper и тестовые ключи не включены.\n"
            "Текущий пользовательский плейлист из 155 записей, пользовательские данные, WebView2 Runtime\n"
            "и модели распознавания не входят в архив. Приёмка Full и реальной игры остаётся открытой.\n"
            "data_schema=1 обозначает сохранение существующего профиля NeonPreview без миграции этим пакетом.\n"
            "Сборка: " + manifest["build_id"] + "\n" + base).encode("utf-8")


@dataclass(frozen=True)
class Candidate:
    raw: bytes
    manifest: dict
    portable: Portable

    @property
    def sha256(self):
        return digest(self.raw)


def read_candidate(path, expected_sha, *, expected_commit=None, previous=None,
                   previous_sequence=None, minimum_sequence=0):
    hex_value(expected_sha, 64, "invalid candidate SHA")
    raw = bounded_file(path, MAX_ZIP + (256 << 10))
    require(digest(raw) == expected_sha, "candidate SHA mismatch")
    files = archive_files(raw, OUTER_LIMITS, MAX_ZIP + (128 << 10))
    manifest = read_json(files["manifest.json"])
    require(files["manifest.json"] == json_bytes(manifest), "noncanonical manifest")
    target = manifest.get("target")
    require(type(target) is dict, "missing target binding")
    portable = inspect_portable(files["portable.zip"], target.get("portable_sha256"),
                                target.get("source_commit"), target.get("portable_schema"))
    if expected_commit is not None:
        require(portable.source_commit == expected_commit, "unexpected candidate source")
    require(type(minimum_sequence) is int and 0 <= minimum_sequence <= (1 << 64) - 1,
            "invalid minimum release sequence")
    expected = manifest_for(portable, manifest.get("kind"), manifest.get("release_sequence"),
                            previous, previous_sequence)
    require(json_bytes(manifest) == json_bytes(expected), "candidate metadata/previous binding mismatch")
    require(manifest["release_sequence"] > minimum_sequence, "candidate sequence is not newer")
    require(files["README_RU.txt"] == candidate_readme(manifest), "candidate instructions mismatch")
    return Candidate(raw, manifest, portable)
