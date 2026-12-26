"""Read every source archive member back against the exact Git blob.

No extraction, execution or network access. A commit comment and a ZIP CRC are
not a substitute for checking the complete committed source inventory.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import zipfile

SOURCE_PREFIX = "Pianino_Studio_3.18.7_C4_Source/"


def need(ok, message):
    if not ok:
        raise ValueError(message)


def verify(root, archive, commit, prefix=SOURCE_PREFIX):
    root, archive = Path(root), Path(archive)
    need(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "Exact source commit required")
    need(archive.is_file() and not archive.is_symlink(), "Ordinary source ZIP required")
    need(prefix.endswith("/") and not PurePosixPath(prefix).is_absolute()
         and ".." not in PurePosixPath(prefix).parts and "\\" not in prefix,
         "Invalid source archive prefix")
    listing = subprocess.check_output(["git", "ls-tree", "-r", "-z", "--full-tree", commit], cwd=root)
    expected = {}
    for item in listing.split(b"\0"):
        if not item:
            continue
        meta, name = item.split(b"\t", 1)
        mode, kind, object_id = meta.split()
        need(kind == b"blob" and mode in (b"100644", b"100755", b"120000"),
             "Source archive cannot silently omit a non-blob Git entry")
        path = name.decode("utf-8")
        need(path == PurePosixPath(path).as_posix() and not PurePosixPath(path).is_absolute()
             and ".." not in PurePosixPath(path).parts and "\\" not in path,
             "Nonportable source path")
        expected[prefix + path] = object_id.decode("ascii")
    need(bool(expected), "Empty committed source inventory")
    directories = {prefix}
    for name in expected:
        directories.update(str(p) + "/" for p in PurePosixPath(name).parents if str(p) != ".")
    with zipfile.ZipFile(archive) as zipped:
        infos = zipped.infolist()
        need(zipped.comment == commit.encode("ascii"), "Source ZIP commit comment differs")
        need(len(infos) == len({i.filename for i in infos}), "Duplicate source ZIP member")
        need(all(i.orig_filename == i.filename and not i.flag_bits & 1
                 and i.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                 for i in infos), "Unsupported source ZIP member")
        need({i.filename for i in infos if not i.is_dir()} == set(expected),
             "Source ZIP does not contain the complete exact Git inventory")
        need(all(i.filename in directories for i in infos if i.is_dir()), "Extra source ZIP directory")
        need(zipped.testzip() is None, "Source ZIP CRC differs")
        process = subprocess.Popen(["git", "cat-file", "--batch"], cwd=root,
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        total = 0
        try:
            for name, object_id in sorted(expected.items()):
                process.stdin.write((object_id + "\n").encode("ascii"))
                process.stdin.flush()
                header = process.stdout.readline().split()
                need(len(header) == 3 and header[:2] == [object_id.encode("ascii"), b"blob"],
                     "Missing committed source object")
                size = int(header[2])
                data = process.stdout.read(size)
                need(len(data) == size and process.stdout.read(1) == b"\n", "Incomplete Git blob stream")
                need(zipped.getinfo(name).file_size == size and zipped.read(name) == data,
                     "Source ZIP differs from Git blob: " + name)
                total += size
        finally:
            process.stdin.close()
            process.stdout.close()
            code = process.wait(timeout=10)
        need(code == 0, "Git blob reader failed")
    with archive.open("rb") as stream:
        hasher = sha256()
        for block in iter(lambda: stream.read(1 << 20), b""):
            hasher.update(block)
    return dict(schema="pianino.source-archive.git-readback.v1", passed=True,
                commit=commit, files=len(expected), source_bytes=total,
                filename=archive.name, bytes=archive.stat().st_size,
                sha256=hasher.hexdigest(), exact_git_blobs=True, crc_verified=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    print(json.dumps(verify(args.root, args.archive, args.commit), ensure_ascii=False, indent=2))
