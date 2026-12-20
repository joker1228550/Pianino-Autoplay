"""Four owned legacy-history rows; no user corpus or generated musical truth.

The preserved bridge fixture supplies both envelopes and independent projects.
Rows one and two deliberately refer to identical document/envelope bytes while
retaining different historical IDs. The final row has no directory: listing it
must not pre-load or validate every envelope in the old history.
"""
from hashlib import sha256
import json

from draft_bridge_v2 import changed, fixture, source_bytes

FIRST = "1" * 32
SECOND = "2" * 32
REVIEW = "3" * 32
MISSING = "4" * 32
IDS = (FIRST, SECOND, REVIEW, MISSING)


def digest(raw):
    return sha256(raw).hexdigest()


def encode(rows):
    return (json.dumps(rows, ensure_ascii=False, separators=(",", ":")) + "\n").encode("utf-8")


def inputs():
    golden, _ = fixture()
    primary = (golden / "primary.json").read_bytes()
    backup = (golden / "backup.json").read_bytes()
    review = changed(primary, CustomizedPauses="@")
    document = digest(source_bytes(primary)).upper()
    rows = [dict(Id=identity, DocumentKey=document,
                 Signature=digest(review if identity == REVIEW else primary).upper(),
                 Bytes=len(review if identity == REVIEW else primary))
            for identity in IDS]
    primary_index = encode(rows)
    backup_index = encode([rows[1], rows[0], rows[2], rows[3]])
    contents = {"history.json": primary_index, "history.json.bak": backup_index}
    for identity in IDS[:-1]:
        contents[identity + "/previous-studio.json"] = review if identity == REVIEW else primary
        contents[identity + "/previous-studio.json.bak"] = backup
    return dict(primary=primary, backup=backup, review=review, rows=rows,
                primary_index=primary_index, backup_index=backup_index,
                contents=contents, golden=golden)


def materialize(parent, *, broken_primary=False):
    source = parent / "история-🎹"
    source.mkdir(parents=True)
    data = inputs()
    for name, raw in data["contents"].items():
        path = source / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b'{"broken":' if broken_primary and name == "history.json" else raw)
    return source
