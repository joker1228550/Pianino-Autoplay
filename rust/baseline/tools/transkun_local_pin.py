"""Offline pin verification only. No download, install or model import."""
import argparse
import base64
import csv
import hashlib
import importlib.metadata
import io
import json
from pathlib import Path, PurePosixPath
import stat
import zipfile

WHEEL = "transkun-2.0.1-py3-none-any.whl"
SIZE = 50758783
SHA256 = "7d7f5bf88b0d21f7da0415b089cff3bcbcbdda04e1a3c9719964947942c859fe"
WEIGHT = "transkun/pretrained/2.0.pt"
CONFIG = "transkun/pretrained/2.0.conf"
RECORD = "transkun-2.0.1.dist-info/RECORD"

def require(ok, message):
    if not ok:
        raise ValueError(message)

def digest(data):
    return hashlib.sha256(data).hexdigest()

def verify_members(z):
    infos = z.infolist()
    names = [i.filename for i in infos]
    require(len(names) == len(set(names)), "Duplicate ZIP member")
    require(sum(i.file_size for i in infos) < 300_000_000, "Expanded wheel exceeds limit")
    for i in infos:
        n = PurePosixPath(i.filename)
        require(not n.is_absolute() and ".." not in n.parts and "\\" not in i.filename
                and ":" not in i.filename and not stat.S_ISLNK(i.external_attr >> 16),
                "Unsafe ZIP member")
    required = {WEIGHT, CONFIG}
    required.update(n for n in names if n.startswith("transkun/") and n.endswith(".py"))
    require(required.issubset(names) and len(required) > 2, "Missing packaged model/code")
    records = {}
    for row in csv.reader(io.StringIO(z.read(RECORD).decode("utf-8"))):
        require(len(row) == 3 and row[0] not in records, "Invalid RECORD row")
        records[row[0]] = row[1:]
    result = {}
    for name in sorted(required):
        data = z.read(name)
        h = hashlib.sha256(data)
        expected = "sha256=" + base64.urlsafe_b64encode(h.digest()).decode().rstrip("=")
        require(records.get(name) == [expected, str(len(data))], "RECORD mismatch: " + name)
        result[name] = {"sha256": h.hexdigest(), "bytes": len(data)}
    return result

def verify_wheel(path):
    path = Path(path)
    require(not path.is_symlink() and path.is_file() and path.name == WHEEL
            and path.stat().st_size == SIZE, "Wrong exact wheel")
    raw = path.read_bytes()
    require(digest(raw) == SHA256, "Wrong wheel digest")
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        members = verify_members(z)
    return {"candidate": "transkun-2.0.1-v2-no-ext", "wheel_sha256": SHA256,
            "wheel_bytes": SIZE, "members": members}

def verify_installed(pin):
    dist = importlib.metadata.distribution("transkun")
    require(dist.version == "2.0.1", "Wrong installed Transkun version")
    for name, meta in pin["members"].items():
        p = Path(dist.locate_file(name))
        require(p.is_file() and not p.is_symlink() and p.stat().st_size == meta["bytes"]
                and digest(p.read_bytes()) == meta["sha256"], "Installed member mismatch: " + name)
    # Reject extra importable modules in package, which RECORD alone would not detect.
    package = Path(dist.locate_file("transkun"))
    actual = {"transkun/" + p.relative_to(package).as_posix() for p in package.rglob("*.py")}
    expected = {n for n in pin["members"] if n.endswith(".py")}
    require(actual == expected, "Unexpected installed Python module")
    return {name: importlib.metadata.version(name) for name in
            ("transkun", "torch", "torchaudio", "numpy", "scipy", "mido", "pretty-midi",
             "moduleconf", "ncls")}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wheel", type=Path)
    parser.add_argument("--verify-installed", action="store_true")
    args = parser.parse_args()
    pin = verify_wheel(args.wheel)
    if args.verify_installed:
        pin["installed"] = verify_installed(pin)
    print(json.dumps(pin, indent=2, sort_keys=True))

if __name__ == "__main__":
    main()
