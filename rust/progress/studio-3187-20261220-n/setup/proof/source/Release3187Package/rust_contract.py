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


CURRENT_SCHEMA = "pianino-rust-portable-8-v1"
HISTORICAL_SCHEMA = "pianino-rust-portable-6-v1"
FORMAT = "pianino-rust-software-candidate"
BANK_SHA256 = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
LOADER_SHA256 = "aab9cedc175f7c4173a864e4d8b5708ccde7a2bd5fd07ea7365e85944e6aaff3"
MAX_ZIP = 256 << 20
MAX_EXPANDED = 256 << 20
PAYLOAD_LIMITS = {
    "Pianino_Studio.exe": 64 << 20,
    "pianino-profile.exe": 64 << 20,
    "bank.bin": 128 << 20,
    "WebView2Loader.dll": 2 << 20,
    "README_RU.txt": 64 << 10,
    "build.json": 64 << 10,
    "THIRD_PARTY_NOTICES.txt": 256 << 10,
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


def inspect_portable(raw, sha, commit, schema=CURRENT_SCHEMA):
    hex_value(sha, 64, "invalid expected Portable SHA")
    hex_value(commit, 40, "invalid expected source commit")
    require(schema in (CURRENT_SCHEMA, HISTORICAL_SCHEMA), "unsupported Portable schema")
    require(0 < len(raw) <= MAX_ZIP and digest(raw) == sha, "Portable SHA mismatch")
    limits = PAYLOAD_LIMITS if schema == CURRENT_SCHEMA else HISTORICAL_LIMITS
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
    if schema == CURRENT_SCHEMA:
        _pe(files["WebView2Loader.dll"])
        require(build.get("webview2_loader_sha256") == LOADER_SHA256 == digest(files["WebView2Loader.dll"])
                and build.get("release_accepted") is False, "loader/acceptance mismatch")
    sums = files["SHA256SUMS.txt"]
    require(sums.endswith(b"\n"), "checksum final LF missing")
    declared = {}
    try:
        for line in sums.decode("ascii").splitlines():
            match = re.fullmatch(r"([0-9a-f]{64})  ([A-Za-z0-9_.-]+)", line)
            require(match is not None, "invalid checksum row")
            value, name = match.groups()
            require(name not in declared and name != "SHA256SUMS.txt", "duplicate/self checksum")
            declared[name] = value
    except UnicodeError as error:
        raise CandidateError("invalid checksum encoding") from error
    require(declared == {name: digest(data) for name, data in files.items() if name != "SHA256SUMS.txt"},
            "Portable member checksums mismatch")
    prefix = "PNFILES2\n" if schema == CURRENT_SCHEMA else "PNFILES1\n"
    body = prefix + "".join(f"{digest(data)}  {name}\n" for name, data in files.items())
    return Portable(raw, schema, commit, files, digest(body.encode("ascii")))


def manifest_for(portable, kind, release_sequence, previous=None, previous_sequence=None):
    require(portable.schema == CURRENT_SCHEMA, "historical Portable cannot be a current candidate target")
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
                                target.get("source_commit"), CURRENT_SCHEMA)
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
