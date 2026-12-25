"""Read exact retained Windows inventory ordering on any reader platform.

Only the inventory function of the immutable 62084548 receipt is adapted, in
memory and for one bounded context. Its original filesystem, type, size, count
and SHA checks run before ordering. Neither the native report nor its original
sequence is rewritten. This module performs no application or UI execution.
"""
from contextlib import contextmanager
from hashlib import sha256
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
from types import CodeType, FunctionType, ModuleType

ORIGINAL_RECEIPT_SHA256 = "d6dc1322bb4921825a13d1411fd07eb609bfe25e2bf76f5ce2ddc962da47ede7"
ORIGINAL_RELATIVE = ("rust", "progress", "p03_retained_return", "receipt.py")
SHA = re.compile(r"[0-9a-f]{64}")


def need(condition, message):
    if not condition:
        raise ValueError(message)


def original_inventory(module):
    """Bind the callable to the exact original source, not just its filename."""
    need(type(module) is ModuleType and type(getattr(module, "__file__", None)) is str,
         "Original receipt module is required")
    path = Path(module.__file__)
    need(path.is_absolute() and path.parts[-4:] == ORIGINAL_RELATIVE and not path.is_symlink(),
         "Original receipt source path differs")
    source = path.read_bytes()
    need(sha256(source).hexdigest() == ORIGINAL_RECEIPT_SHA256, "Original receipt source bytes differ")
    function = getattr(module, "inventory", None)
    need(type(function) is FunctionType and function.__globals__ is module.__dict__
         and function.__module__ == module.__name__ and function.__name__ == "inventory"
         and function.__closure__ is None and function.__defaults__ is None
         and function.__kwdefaults__ == {"exclude": ()}, "Original inventory callable differs")
    compiled = compile(source, str(path), "exec")
    expected = [item for item in compiled.co_consts if type(item) is CodeType and item.co_name == "inventory"]
    need(len(expected) == 1 and function.__code__ == expected[0]
         and Path(function.__code__.co_filename) == path, "Original inventory code differs")
    return function


def _windows_order(rows):
    """Order original validated descriptors; reject ambiguous Windows names."""
    need(type(rows) is list, "Original inventory rows differ")
    seen = {}
    for row in rows:
        need(type(row) is dict and set(row) == {"file", "bytes", "sha256"}
             and type(row["file"]) is str and type(row["bytes"]) is int and row["bytes"] >= 0
             and type(row["sha256"]) is str and SHA.fullmatch(row["sha256"]) is not None,
             "Original inventory descriptor differs")
        name = row["file"]
        posix, windows = PurePosixPath(name), PureWindowsPath(name)
        parts = tuple(name.split("/"))
        need(name and not posix.is_absolute() and not windows.is_absolute()
             and not windows.drive and not windows.root and "\\" not in name
             and parts == posix.parts == windows.parts
             and all(part not in ("", ".", "..") and ":" not in part
                     and not part.endswith((".", " ")) for part in parts),
             "Ambiguous relative inventory path")
        # Check intermediate directory spelling as well as duplicate leaves.
        # A case alias or a file/directory conflict cannot come from this
        # original Windows walk and must not acquire an arbitrary sort order.
        for depth in range(1, len(parts) + 1):
            prefix = PureWindowsPath(*parts[:depth])
            spelling = "/".join(parts[:depth])
            leaf = depth == len(parts)
            if prefix in seen:
                previous, was_leaf = seen[prefix]
                need(previous == spelling and not was_leaf and not leaf,
                     "Duplicate or case-ambiguous inventory path")
            else:
                seen[prefix] = (spelling, leaf)
    return sorted(rows, key=lambda row: PureWindowsPath(row["file"]))


@contextmanager
def windows_inventory(receipt_module):
    """Temporarily reproduce original Windows Path order after all old guards.

The caller must bind the complete original reader dependency closure before
entry. Every call retains its exact ``root`` and ``exclude`` arguments. Nested
or replaced adapters are refused. Restoration also occurs on reader failure.
"""
    original = original_inventory(receipt_module)

    def inventory(root, *, exclude=()):
        return _windows_order(original(root, exclude=exclude))

    receipt_module.inventory = inventory
    try:
        yield
    finally:
        changed = receipt_module.inventory is not inventory
        receipt_module.inventory = original
        need(not changed, "Inventory adapter changed during readback")
