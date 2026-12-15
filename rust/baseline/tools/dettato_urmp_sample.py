"""Stage the authors' public URMP sample for a bounded, diagnostic CPU run.

Use the official linked sample, an explicitly supplied local ZIP, or the pinned mirror. This
dataset overlaps disclosed Dettato training material: no holdout or release
claim. Never extract or publish video, stems, models, or original audio.
"""
import argparse
import hashlib
import re
import shutil
import stat
import tempfile
import urllib.parse
import urllib.request
import wave
import zipfile
from pathlib import Path, PurePosixPath

from dettato_corpus import (URMP_PROGRAMS, import_urmp, read_manifest, require,
                            stage_corpus, write_json)
from dettato_eval import LOCK, digest, fetch_file, pinned_files, verify_models

SOURCE = "https://labsites.rochester.edu/air/datasets/URMP_sample.zip"
HOST = "labsites.rochester.edu"
ARCHIVE_MAX = 512 * 1024**2
MIX_MAX = 128*48000*3+1024*1024
NOTES_MAX = 2*1024**2
MIX_RE = re.compile(r"AuMix_((?:0[1-9]|[1-3][0-9]|4[0-4])_[A-Za-z0-9]+(?:_[a-z]+){2,5})\.wav")


MIRROR_REVISION = "6ee250182da43717feb9f8c053ef7ff2cd71cb9c"
MIRROR_BASE = "https://huggingface.co/datasets/Eredis02/URMP/resolve/" + MIRROR_REVISION
MIRROR_PIECE = "01_Jupiter_vn_vc"
MIRROR_FILES = (
    ("AuMix_01_Jupiter_vn_vc.wav", MIX_MAX,
     "7c996b978c75c8761ea51e45be897cecc45619a1c2832653c9aa7db0720ae59b"),
    ("Notes_1_vn_01_Jupiter.txt", NOTES_MAX, None),
    ("Notes_2_vc_01_Jupiter.txt", NOTES_MAX, None),
)


def mirror_url(url):
    p = urllib.parse.urlsplit(url)
    host = p.hostname or ""
    return (p.scheme == "https" and p.port in (None, 443) and not p.username
            and not p.password and (host == "huggingface.co" or host.endswith(".huggingface.co")
                                    or host.endswith(".hf.co")))


class MirrorRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        require(mirror_url(newurl), "Unexpected mirror redirect")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def download_mirror_member(path, limit, expected, piece=MIRROR_PIECE):
    require(MIX_RE.fullmatch("AuMix_"+piece+".wav") is not None, "Invalid mirror piece")
    url = MIRROR_BASE + "/" + piece + "/" + urllib.parse.quote(path.name, safe="")
    opener = urllib.request.build_opener(MirrorRedirect)
    req = urllib.request.Request(url, headers={"User-Agent": "Pianino-Diagnostic/1"})
    with opener.open(req, timeout=45) as response, path.open("xb") as out:
        require(mirror_url(response.geturl()), "Unexpected mirror URL")
        length = response.headers.get("Content-Length")
        if length is not None:
            require(length.isdecimal() and 0 < int(length) <= limit, "Mirror member exceeds budget")
        sha = hashlib.sha256()
        count = 0
        while True:
            block = response.read(min(1024**2, limit-count+1))
            if not block:
                break
            count += len(block)
            require(count <= limit, "Mirror member exceeds budget")
            sha.update(block)
            out.write(block)
        require(count > 0 and (length is None or count == int(length)), "Incomplete mirror transfer")
        checksum = sha.hexdigest()
        require(expected is None or checksum == expected, "Mirror audio SHA-256 differs from published pin")
    require(digest(path) == checksum, "Mirror member changed during staging")
    return dict(file=path.name, url=url, bytes=count, sha256=checksum,
                published_sha256=expected, pinned_sha256_verified=expected is not None)


def stage_mirror(work):
    require(not work.exists() and not work.is_symlink(), "Use a new isolated work directory")
    with tempfile.TemporaryDirectory(prefix="pianino-urmp-mirror-") as temp:
        root = Path(temp)
        folder = root/MIRROR_PIECE
        folder.mkdir()
        members = [download_mirror_member(folder/name, limit, expected)
                   for name, limit, expected in MIRROR_FILES]
        require(all(digest(folder/r["file"]) == r["sha256"] for r in members),
                "Mirror source changed before import")
        proof = dict(source_kind="third-party-pinned-mirror", mirror_revision=MIRROR_REVISION,
                     members=members, archive_sha256=None, archive_bytes=None,
                     original_dataset_archive_equivalence_verified=False)
        stage_piece(work, root, folder, proof, MIRROR_BASE)
    print("M1_DETTATO_URMP_MIRROR_STAGED", proof["piece"], proof["corpus_sha256"], flush=True)


def official_url(url):
    p = urllib.parse.urlsplit(url)
    return p.scheme == "https" and p.netloc == HOST and not p.username and not p.password


class OfficialRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        require(official_url(newurl), "Unexpected sample redirect")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def download_sample(path):
    opener = urllib.request.build_opener(OfficialRedirect)
    req = urllib.request.Request(SOURCE, headers={"User-Agent": "Pianino-Diagnostic/1"})
    with opener.open(req, timeout=45) as response, path.open("xb") as out:
        require(official_url(response.geturl()), "Unexpected sample URL")
        length = response.headers.get("Content-Length")
        if length is not None:
            require(length.isdecimal() and 0 < int(length) <= ARCHIVE_MAX, "Sample exceeds transfer budget")
        count = 0
        while True:
            block = response.read(min(1024**2, ARCHIVE_MAX-count+1))
            if not block:
                break
            count += len(block)
            require(count <= ARCHIVE_MAX, "Sample exceeds transfer budget")
            out.write(block)
        require(count > 0 and (length is None or count == int(length)), "Incomplete sample transfer")


def sample_members(archive):
    """Resolve exactly one complete, distinct-instrument sample using ZIP metadata."""
    entries = archive.infolist()
    require(0 < len(entries) <= 10000, "Invalid archive entry count")
    by_path = {}
    for entry in entries:
        name = entry.filename
        p = PurePosixPath(name)
        require("\\" not in name and not p.is_absolute() and ".." not in p.parts
                and not any(":" in v for v in p.parts), "Unsafe ZIP path")
        if entry.is_dir():
            continue
        require(p not in by_path, "Duplicate ZIP member")
        by_path[p] = entry
    found = []
    for path, entry in by_path.items():
        m = MIX_RE.fullmatch(path.name)
        if m is None:
            continue
        piece = m.group(1)
        number, title, *codes = piece.split("_")
        if not all(c in URMP_PROGRAMS for c in codes):
            continue
        if len({URMP_PROGRAMS[c] for c in codes}) != len(codes):
            continue
        files = [(entry, MIX_MAX)]
        for i, code in enumerate(codes, 1):
            annotation = path.parent/f"Notes_{i}_{code}_{number}_{title}.txt"
            if annotation not in by_path:
                break
            files.append((by_path[annotation], NOTES_MAX))
        if len(files) == len(codes)+1:
            found.append((piece, files))
    require(len(found) == 1, "Expected one complete URMP sample with distinct supported instruments")
    return found[0]


def extract_sample(path, destination):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= ARCHIVE_MAX,
            "Invalid sample ZIP")
    before = digest(path)
    with zipfile.ZipFile(path) as archive:
        piece, files = sample_members(archive)
        folder = destination / piece
        folder.mkdir()
        members = []
        for info, limit in files:
            name = PurePosixPath(info.filename).name
            kind = stat.S_IFMT(info.external_attr >> 16)
            require(kind in (0, stat.S_IFREG) and not info.flag_bits & 1
                    and 0 < info.file_size <= limit, "Invalid or oversized selected ZIP member")
            target = folder/name
            sha = hashlib.sha256()
            count = 0
            with archive.open(info) as inp, target.open("xb") as out:
                while True:
                    chunk = inp.read(min(1024**2, limit-count+1))
                    if not chunk:
                        break
                    count += len(chunk)
                    require(count <= limit and count <= info.file_size, "ZIP member exceeds budget")
                    sha.update(chunk)
                    out.write(chunk)
            require(count == info.file_size, "Truncated selected ZIP member")
            members.append(dict(file=name, bytes=count, sha256=sha.hexdigest()))
    require(digest(path) == before, "Sample ZIP changed during extraction")
    return folder, dict(archive_sha256=before, archive_bytes=path.stat().st_size, members=members)


def stage(work, archive_path=None):
    require(not work.exists() and not work.is_symlink(), "Use a new isolated work directory")
    with tempfile.TemporaryDirectory(prefix="pianino-urmp-") as temp:
        root = Path(temp)
        if archive_path is None:
            archive_path = root/"sample.zip"
            download_sample(archive_path)
            origin = SOURCE
        else:
            origin = "caller-supplied-local-zip"
        folder, proof = extract_sample(archive_path, root)
        proof["source_kind"] = "official-sample-url" if archive_path == root/"sample.zip" else "caller-local-zip"
        stage_piece(work, root, folder, proof, origin)
    print("M1_DETTATO_URMP_SAMPLE_STAGED", proof["piece"], proof["archive_sha256"], flush=True)


def stage_piece(work, root, folder, proof, origin):
    imported = root/"imported"
    import_urmp(folder, imported)
    prepared = read_manifest(imported/"corpus.json", True)
    work.mkdir()
    evidence = work/"evidence"
    evidence.mkdir()
    stage_corpus(work, prepared, True)
    shutil.copyfile(imported/"urmp-receipt.json", evidence/"urmp-receipt.json")
    proof.update(schema="pianino-dettato-urmp-sample-proof-v1", source=origin,
                 official_archive_hash_available=False,
                 piece=folder.name, corpus_sha256=digest(evidence/"corpus.json"),
                 training_exposure="known-dataset-overlap", heldout_confirmed=False,
                 real_recordings_accepted=False, release_accepted=False)
    write_json(evidence/"urmp-sample-proof.json", proof)


def models(work):
    require((work/"evidence"/"urmp-sample-proof.json").is_file(), "Stage sample before downloading models")
    folder = work/"models"
    folder.mkdir()
    for name, revision, filename, size, checksum in pinned_files():
        target = folder/name/filename
        target.parent.mkdir(exist_ok=True)
        fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                   target, size, checksum)
    rows = verify_models(folder)
    write_json(work/"evidence"/"weights.json", dict(verified=True, lock_sha256=LOCK, files=rows,
                 total_bytes=sum(r["bytes"] for r in rows), acquired="pinned-official-assets"))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("stage", "models"))
    p.add_argument("--work", type=Path, required=True)
    source = p.add_mutually_exclusive_group()
    source.add_argument("--archive", type=Path)
    source.add_argument("--download", action="store_true")
    source.add_argument("--mirror", action="store_true")
    a = p.parse_args()
    if a.action == "stage":
        require(a.archive is not None or a.download or a.mirror, "Specify local --archive, --download or --mirror")
        if a.mirror:
            stage_mirror(a.work)
        else:
            stage(a.work, a.archive)
    else:
        require(a.archive is None and not a.download and not a.mirror, "No sample source for models action")
        models(a.work)


if __name__ == "__main__":
    main()
