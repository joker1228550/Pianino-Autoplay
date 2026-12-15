"""Read-only verification of a downloaded internal Studio artifact, without launching it."""
import argparse
import io
from pathlib import Path
import sys
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "Release3187"))
from portable_check import PACKAGE, digest, need, verify

SUM = PACKAGE + ".sha256"
LIMIT = 256 << 20


def inspect(files, sha, source):
    need(set(files) == {PACKAGE, SUM}, "unexpected delivery contents")
    line = f"{sha}  {PACKAGE}"
    need(files[SUM] in [(line + end).encode("ascii") for end in ("\n", "\r\n")],
         "checksum receipt is missing or incorrect")
    return verify(files[PACKAGE], sha, source)


def load(path):
    limits = {PACKAGE: LIMIT, SUM: 160}
    if path.is_dir():
        paths = {p.name: p for p in path.iterdir()}
        need(paths.keys() == limits.keys(), "expected only the ZIP and checksum")
        for name, p in paths.items():
            need(not p.is_symlink() and p.is_file() and p.stat().st_size <= limits[name],
                 "not a bounded regular file")
        return {name: p.read_bytes() for name, p in paths.items()}
    need(path.is_file() and path.stat().st_size <= LIMIT + (1 << 20), "invalid outer archive")
    with zipfile.ZipFile(path) as z:
        need(len(z.infolist()) == 2 and set(z.namelist()) == limits.keys(), "wrong outer entries")
        for item in z.infolist():
            need(item.orig_filename == item.filename and not item.flag_bits & 1 and
                 item.compress_type in (zipfile.ZIP_DEFLATED, zipfile.ZIP_STORED) and
                 0 < item.file_size <= limits[item.filename] and
                 (item.external_attr >> 16) & 0o170000 in (0, 0o100000), "unsafe outer entry")
        return {name: z.read(name) for name in limits}


def controls(files, sha, source):
    for bad in [
        {PACKAGE: files[PACKAGE]},
        dict(files, extra=b"unexpected"),
        {**files, SUM: files[SUM] + b" "},
        {**files, PACKAGE: files[PACKAGE][:-1]},
    ]:
        try:
            inspect(bad, sha, source)
        except ValueError:
            continue
        raise ValueError("invalid delivery accepted")
    outer = io.BytesIO()
    with zipfile.ZipFile(outer, "w") as z:
        for name, data in files.items():
            z.writestr(name, data)
    return outer.getvalue()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("sha256", help="trusted inner ZIP digest from the independent build log")
    parser.add_argument("commit", help="full application source revision")
    parser.add_argument("--test", action="store_true")
    args = parser.parse_args()
    raw = load(args.artifact)
    contents = inspect(raw, args.sha256, args.commit)
    if args.test:
        import tempfile
        with tempfile.TemporaryDirectory() as folder:
            outer = Path(folder) / "download.zip"
            outer.write_bytes(controls(raw, args.sha256, args.commit))
            need(load(outer) == raw, "outer ZIP round-trip changed the files")
        print("DELIVERY_CONTROLS_PASS four refusals and outer ZIP readback")
    print("DELIVERY_PASS", args.commit, digest(raw[PACKAGE]), len(contents), "files, unsigned")
