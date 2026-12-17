"""Check exact owner-supplied fixtures without loading a whole file into RAM."""
import hashlib
import json
import sys
from pathlib import Path


def main():
    root = Path(__file__).resolve().parents[2]
    manifest = json.loads(
        (root / "rust/fixtures/p09/user-manifest.json").read_text(encoding="utf-8")
    )
    ok = True
    for item in manifest["files"]:
        path = root / item["target"]
        try:
            digest = hashlib.sha256()
            length = 0
            with path.open("rb") as source:
                while block := source.read(64 * 1024):
                    digest.update(block)
                    length += len(block)
            match = length == item["bytes"] and digest.hexdigest() == item["sha256"]
        except OSError as error:
            print(f"MISSING/UNREADABLE {item['target']}: {error}")
            ok = False
            continue
        print(f"{'OK' if match else 'MISMATCH'} {item['target']} {length} {digest.hexdigest()}")
        ok &= match
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
