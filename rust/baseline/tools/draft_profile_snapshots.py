"""Retain exact file snapshots, including an empty tree, through artifact upload.

GitHub artifacts omit empty directories. A bounded stored ZIP is an explicit
snapshot; absence of a directory alone is never proof of an empty profile.
"""
from hashlib import sha256
import io
import os
from pathlib import Path, PurePosixPath
from zipfile import BadZipFile, ZIP_STORED, ZipFile, ZipInfo

from draft_profile_receipt import _linked, read_tree
from profile_plan import require

LIMIT = 16 * 1024 * 1024


def serialize(files):
    require(len(files) <= 1024 and sum(map(len, files.values())) <= LIMIT,
            "parent snapshot exceeds its retained bound")
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_STORED, allowZip64=False) as archive:
        for name, raw in sorted(files.items()):
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type, info.create_system = ZIP_STORED, 0
            info.external_attr = 0x20
            archive.writestr(info, raw)
    result = stream.getvalue()
    require(len(result) <= LIMIT, "parent snapshot archive exceeds its bound")
    return result


def retain(directory, archive_path):
    files = read_tree(directory)
    raw = serialize(files)
    with Path(archive_path).open("xb") as stream:
        stream.write(raw)
    require(read_tree(directory) == files and Path(archive_path).read_bytes() == raw,
            "parent snapshot changed while retained")
    return dict(file=Path(archive_path).name, bytes=len(raw), sha256=sha256(raw).hexdigest())


def inspect(raw):
    require(22 <= len(raw) <= LIMIT, "missing or oversized parent snapshot ZIP")
    try:
        with ZipFile(io.BytesIO(raw)) as archive:
            rows = archive.infolist()
            names = [row.filename for row in rows]
            require(len(rows) <= 1024 and names == sorted(set(names))
                    and len({name.casefold() for name in names}) == len(names)
                    and not archive.comment, "ambiguous parent snapshot inventory")
            files = {}
            total = 0
            for row in rows:
                name = row.filename
                path = PurePosixPath(name)
                require(name and not path.is_absolute() and path.as_posix() == name
                        and all(part not in (".", "..") for part in path.parts)
                        and "\\" not in name and ":" not in name and not row.is_dir()
                        and row.compress_type == ZIP_STORED
                        and row.file_size == row.compress_size
                        and 0 <= row.file_size <= LIMIT,
                        "unsafe parent snapshot member")
                total += row.file_size
                require(total <= LIMIT, "expanded parent snapshot exceeds its bound")
                files[name] = archive.read(row)
            require(serialize(files) == raw,
                    "parent snapshot contains alternative headers, metadata or extra bytes")
    except (BadZipFile, RuntimeError, EOFError, NotImplementedError) as error:
        raise ValueError("invalid parent snapshot ZIP") from error
    return {name: dict(bytes=len(data), sha256=sha256(data).hexdigest())
            for name, data in sorted(files.items())}


def compare(directory, raw, expected):
    actual = inspect(raw)
    require(actual == expected, "retained parent snapshot differs from observation")
    directory = Path(directory)
    for parent in directory.absolute().parents:
        if os.path.lexists(parent):
            require(not _linked(parent), "parent snapshot ancestor is redirected")
    if os.path.lexists(directory):
        files = read_tree(directory)
        retained = {name: dict(bytes=len(data), sha256=sha256(data).hexdigest())
                    for name, data in sorted(files.items())}
        require(retained == actual, "parent snapshot directory and archive differ")
    else:
        require(actual == {}, "a nonempty parent snapshot directory is missing")
    return actual
