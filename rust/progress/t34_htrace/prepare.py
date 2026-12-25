"""Download one exact existing Actions ZIP; never build or install anything."""
import argparse
import json
import os
from pathlib import Path, PurePosixPath
import stat
import urllib.error
import urllib.parse
import urllib.request
import zipfile

from binding import (ARCHIVE_BYTES, ARCHIVE_SHA, ARTIFACT, ARTIFACT_NAME,
                     MAX_ARCHIVE_EXPANDED, PRODUCT, REPOSITORY, RUN, require,
                     retained_binding, sha, source_binding)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def metadata_ok(data):
    require(data["id"] == ARTIFACT and data["name"] == ARTIFACT_NAME
            and data["size_in_bytes"] == ARCHIVE_BYTES
            and data["digest"] == "sha256:" + ARCHIVE_SHA
            and data["expired"] is False
            and data["workflow_run"]["id"] == RUN
            and data["workflow_run"]["head_sha"] == PRODUCT,
            "retained Actions metadata differs")


def extract(archive, output):
    require(archive.stat().st_size == ARCHIVE_BYTES and sha(archive) == ARCHIVE_SHA,
            "retained ZIP identity differs")
    require(not output.exists(), "retained output must be fresh")
    with zipfile.ZipFile(archive) as bundle:
        entries = bundle.infolist()
        require(len(entries) == 23 and len({e.filename.casefold() for e in entries}) == 23,
                "retained ZIP entry count or duplicate names")
        require(sum(e.file_size for e in entries) <= MAX_ARCHIVE_EXPANDED,
                "retained ZIP expansion bound")
        for entry in entries:
            name = PurePosixPath(entry.filename)
            require(not name.is_absolute() and ".." not in name.parts
                    and "\\" not in entry.filename and ":" not in entry.filename
                    and not stat.S_ISLNK(entry.external_attr >> 16), "unsafe ZIP member")
        require(bundle.testzip() is None, "retained ZIP CRC failure")
        bundle.extractall(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--archive", type=Path, help="Use already retained exact ZIP locally")
    args = parser.parse_args()
    source = source_binding(args.repo)
    args.output.mkdir(parents=True, exist_ok=True)
    metadata = None
    if args.archive:
        archive = args.archive.resolve(strict=True)
    else:
        archive = args.output / "retained.zip"
        require(not archive.exists(), "download target already exists")
        token = os.environ.get("GH_TOKEN")
        require(bool(token), "read-only Actions token unavailable")
        base = f"https://api.github.com/repos/{REPOSITORY}/actions/artifacts/{ARTIFACT}"
        headers = {"Authorization": "Bearer " + token,
                   "Accept": "application/vnd.github+json", "User-Agent": "Pianino-T34-diagnostic"}
        with urllib.request.urlopen(urllib.request.Request(base, headers=headers), timeout=30) as response:
            raw = response.read(1024 * 1024 + 1)
        require(len(raw) <= 1024 * 1024, "Actions metadata byte bound")
        metadata = json.loads(raw)
        metadata_ok(metadata)
        # Never forward the GitHub credential to the signed blob redirect.
        opener = urllib.request.build_opener(NoRedirect())
        try:
            opener.open(urllib.request.Request(base + "/zip", headers=headers), timeout=30)
            raise ValueError("expected signed Actions redirect")
        except urllib.error.HTTPError as response:
            require(response.code in (301, 302, 303, 307, 308), "Actions download redirect unavailable")
            location = response.headers.get("Location", "")
        parsed = urllib.parse.urlsplit(location)
        require(parsed.scheme == "https" and bool(parsed.hostname)
                and not parsed.username and not parsed.password and not parsed.fragment,
                "invalid signed Actions redirect")
        with urllib.request.urlopen(location, timeout=60) as response, archive.open("xb") as stream:
            count = 0
            while True:
                block = response.read(64 * 1024)
                if not block:
                    break
                count += len(block)
                require(count <= ARCHIVE_BYTES, "download exceeded exact archive bound")
                stream.write(block)
    extract(archive, args.output / "retained")
    bound = retained_binding(args.output / "retained")
    record = {"schema": "pianino.t34-htrace.retained.v1", "source": source,
              "retained": bound, "archive_bytes": archive.stat().st_size,
              "archive_sha256": sha(archive), "metadata_checked": metadata is not None,
              "build_performed": False, "installation_performed": False}
    (args.output / "retained-binding.json").write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps(record, sort_keys=True))


if __name__ == "__main__":
    main()
