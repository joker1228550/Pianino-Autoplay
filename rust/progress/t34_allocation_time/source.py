"""Exact successor closure; all 47 preceding observer sources stay unchanged."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
BASE = "19428145366f3328a3029a7ef66d490b20c7692c"
FILES = (
    ".github/workflows/pianino-t34-allocation-time.yml",
    "rust/progress/t34_allocation_time/README.md",
    "rust/progress/t34_allocation_time/source.py",
    "rust/progress/t34_allocation_time/allocation_protocol.py",
    "rust/progress/t34_allocation_time/ledger.py",
    "rust/progress/t34_allocation_time/calibrate.py",
    "rust/progress/t34_allocation_time/native_helper.c",
    "rust/progress/t34_allocation_time/test_protocol.py",
    "rust/progress/t34_allocation_time/test_ledger.py",
)


def need(ok, why):
    if not ok:
        raise ValueError(why)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def record(path):
    need(path.is_file() and not path.is_symlink() and path.stat().st_size <= 64 << 20,
         "nonordinary or oversized source/evidence")
    raw = path.read_bytes()
    return {"bytes": len(raw), "sha256": digest(raw)}


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], capture_output=True,
                          check=True, timeout=30).stdout


def guard(repo, commit):
    repo = Path(repo).resolve(strict=True)
    need(re.fullmatch(r"[0-9a-f]{40}", commit or ""), "exact proof commit required")
    need(git(repo, "rev-parse", "HEAD").decode().strip() == commit
         and not git(repo, "status", "--porcelain").strip(), "unclean or wrong proof checkout")
    git(repo, "merge-base", "--is-ancestor", BASE, commit)
    need(set(git(repo, "diff", "--name-only", BASE, commit).decode().splitlines()) == set(FILES),
         "allocation observer changed a legacy/product file")
    for folder in ("t34_owned_image", "t34_symbols", "t34_htrace"):
        sys.path.insert(0, str(repo / "rust/progress" / folder))
    import disk_receipt as old
    need(Path(old.__file__).resolve() == repo / "rust/progress/t34_owned_image/disk_receipt.py",
         "foreign legacy observer import")
    legacy = tuple(old.HARNESS_FILES) + tuple(old.SYMBOL_FILES) + tuple(old.OWN_FILES)
    need(len(legacy) == len(set(legacy)) == 47, "legacy observer closure changed")
    paths = legacy + FILES
    entries = []
    for name in paths:
        path = repo / name
        actual = record(path)
        need(path.read_bytes() == git(repo, "show", commit + ":" + name), "source differs from published blob")
        if name in legacy:
            need(path.read_bytes() == git(repo, "show", BASE + ":" + name), "legacy source bytes changed")
        entries.append({"file": name, **actual})
    imports = ["rust/progress/" + name for name in
               ("t34_owned_image", "t34_symbols", "t34_htrace", "t34_allocation_time")]
    need(not git(repo, "ls-files", "--others", "--ignored", "--exclude-standard", "--",
                 *imports, "rust/baseline/tools").strip(), "ignored/untracked import shadow")
    observed = {p.relative_to(repo).as_posix() for p in (repo / "rust/progress/t34_allocation_time").rglob("*")
                if p.is_file()}
    need(observed == {p for p in FILES if p.startswith("rust/")}, "new import closure differs")
    return {"schema": "pianino.t34-allocation-time.source.v1", "commit": commit,
            "tree": git(repo, "rev-parse", "HEAD^{tree}").decode().strip(), "base": BASE,
            "legacy_files": len(legacy), "files": entries, "legacy_helpers": old.source_binding(repo),
            "retained_product_sources": old.product_sources(repo)}


def write(path, value):
    raw = (json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + "\n").encode()
    need(len(raw) <= 8 << 20, "report byte bound")
    with Path(path).open("xb") as out:
        out.write(raw)
