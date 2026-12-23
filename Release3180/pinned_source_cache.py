#!/usr/bin/env python3
"""Optional exact public source input reuse for isolated CI runners.

No authorization, alternate network endpoint, confirmation bypass, playlist,
private profile or build output is cached. A hit is not trusted: verify the
pinned bytes while copying into a fresh validation root, then the caller
independently verifies the extracted source tree. A corrupt hit fails closed.
"""
import hashlib
import os
from pathlib import Path
import re
import stat
import tempfile

LIMIT = 64 * 1024 * 1024
ENV = "PIANINO_PUBLIC_SOURCE_CACHE"
ZIP_MAGIC = b"PK\x03\x04"
CHUNK = 1024 * 1024


def ordinary_file(path):
    info = path.lstat()
    if (not stat.S_ISREG(info.st_mode) or path.is_symlink()
            or getattr(info, "st_file_attributes", 0) & 0x400):
        raise ValueError("Pinned source must be an ordinary file")
    return info


class PinnedSourceCache:
    def __init__(self, directory, pin):
        self.directory = Path(directory)
        self.digest = pin["sha256"]
        self.size = pin["bytes"]
        if (not self.directory.is_absolute()
                or not re.fullmatch(r"[0-9a-f]{64}", self.digest)
                or type(self.size) is not int or not 4 <= self.size <= LIMIT):
            raise ValueError("Invalid pinned public source cache identity")
        self.entry = self.directory / (self.digest + ".zip")

    @classmethod
    def from_environment(cls, pin):
        directory = os.environ.get(ENV)
        return cls(directory, pin) if directory else None

    def guard(self, create=False):
        if create:
            self.directory.mkdir(parents=True, exist_ok=True)
        try:
            info = self.directory.lstat()
        except FileNotFoundError:
            return False
        if (not stat.S_ISDIR(info.st_mode) or self.directory.is_symlink()
                or getattr(info, "st_file_attributes", 0) & 0x400):
            raise ValueError("Public source cache root is not an ordinary directory")
        return True

    def copy_verified(self, source, target=None):
        source = Path(source)
        info = ordinary_file(source)
        if info.st_size != self.size:
            raise ValueError("Pinned public source length mismatch")
        output, temporary = None, None
        try:
            if target is not None:
                target = Path(target)
                if target.exists() or target.is_symlink():
                    raise FileExistsError("Preserve the previous source delivery")
                # Temporary name is unique and in the final destination's
                # directory. Nothing is visible at the destination until
                # verification has succeeded.
                output = tempfile.NamedTemporaryFile(
                    mode="wb", dir=target.parent, prefix=".pinned-source-",
                    suffix=".part", delete=False)
                temporary = Path(output.name)
            digest = hashlib.sha256()
            total = 0
            with source.open("rb") as stream:
                opened = os.fstat(stream.fileno())
                if not stat.S_ISREG(opened.st_mode) or not os.path.samestat(info, opened):
                    raise ValueError("Pinned public source identity changed")
                first = stream.read(4)
                if first != ZIP_MAGIC:
                    raise ValueError("Pinned public source ZIP header mismatch")
                digest.update(first)
                total = len(first)
                if output is not None:
                    output.write(first)
                while True:
                    data = stream.read(CHUNK)
                    if not data:
                        break
                    total += len(data)
                    if total > self.size:
                        raise ValueError("Pinned public source exceeds its exact length")
                    digest.update(data)
                    if output is not None:
                        output.write(data)
                if not os.path.samestat(opened, os.fstat(stream.fileno())):
                    raise ValueError("Pinned public source identity changed")
            if total != self.size or digest.hexdigest() != self.digest:
                raise ValueError("Pinned public source SHA-256 mismatch")
            if output is not None:
                output.flush()
                os.fsync(output.fileno())
                output.close()
                output = None
                # Isolated CI job/fresh validation root. Hardlink only the
                # newly created temporary inode to publish without replacing
                # an existing destination. Never link the cache source itself.
                os.link(temporary, target)
        finally:
            if output is not None:
                output.close()
            if temporary is not None:
                temporary.unlink(missing_ok=True)

    def restore(self, target):
        if not self.guard():
            return False
        try:
            self.entry.lstat()
        except FileNotFoundError:
            return False
        self.copy_verified(self.entry, target)
        return True

    def publish(self, source):
        self.guard(create=True)
        try:
            self.entry.lstat()
        except FileNotFoundError:
            self.copy_verified(source, self.entry)
            return
        # Existing immutable cache entry is never silently replaced.
        self.copy_verified(self.entry)
