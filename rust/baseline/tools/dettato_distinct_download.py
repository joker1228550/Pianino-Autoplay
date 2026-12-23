#!/usr/bin/env python3
"""Recover only transient network failures for immutable evaluation weights."""
import argparse
import http.client
from pathlib import Path
import time
import urllib.error

import dettato_eval as ev
import dettato_musicnet_expanded as expanded

RETRY_STATUS = {408, 429, 500, 502, 503, 504}


def fetch_retry(url, path, size, checksum):
    partial = path.with_suffix(path.suffix + ".partial")
    ev.require(not path.exists() and not path.is_symlink()
               and not partial.exists() and not partial.is_symlink(),
               "Refusing to overwrite existing model or partial")
    for attempt in range(3):
        try:
            ev.fetch_file(url, path, size, checksum)
            ev.verify_file(path, size, checksum)
            return
        except (urllib.error.URLError, TimeoutError, ConnectionError,
                http.client.IncompleteRead) as exc:
            if isinstance(exc, urllib.error.HTTPError) and exc.code not in RETRY_STATUS:
                raise
            if attempt == 2:
                raise
            # Only a regular partial created by this fresh staging
            # attempt may be removed; never replace existing data.
            ev.require(not path.exists() and not path.is_symlink()
                       and not partial.is_symlink(), "Unexpected owned staging state")
            if partial.exists():
                ev.require(partial.is_file(), "Unexpected model partial")
                partial.unlink()
            print("Pinned transfer transient retry", path.parent.name, path.name,
                  attempt + 1, type(exc).__name__, flush=True)
            time.sleep((2, 5)[attempt])
    raise AssertionError("unreachable")


def acquire(root, work, full):
    expanded.check_stage(root, work, full)
    models = work / "models"
    models.mkdir()
    for name, revision, filename, size, checksum in ev.pinned_files():
        target = models / name / filename
        target.parent.mkdir(exist_ok=True)
        fetch_retry(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                    target, size, checksum)
    ev.write_json(work / "evidence" / "weights.json",
                  dict(verified=True, lock_sha256=ev.LOCK, files=ev.verify_models(models)))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "work", "full"):
        p.add_argument("--" + name, type=Path, required=True)
    a = p.parse_args()
    acquire(a.root, a.work, a.full)
