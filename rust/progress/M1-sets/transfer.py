"""Pin the legacy menu and report, then derive export sets without building a ZIP."""
import csv
from hashlib import sha256
import json
from pathlib import Path
import sys

here = Path(__file__).resolve().parent
rust = here.parents[1]
root = rust.parent
sources = dict((path, digest) for digest, path in
               (line.split("  ", 1) for line in
                (rust / "reference/sources.sha256").read_text(encoding="utf-8-sig").splitlines()))


def legacy(release, suffix):
    key = "Tower Unite Instrument Autoplayer/GUI/GraphicalUserInterface." + suffix + ".cs"
    data = (root / release / "Overlay/files" / key).read_bytes()
    if sha256(data).hexdigest() != sources[key]:
        raise ValueError(key)
    return data.decode("utf-8-sig")


def require_all(text, words):
    for word in words:
        if word not in text:
            raise ValueError(word)


menu = legacy("Release3180", "Collections")
report = legacy("Release3175", "LibraryReport311")
require_all(menu, ["ExportLibraryBundleAsync(false)", "ExportLibraryBundleAsync(true)",
                   "all ? playlistLibrary.Entries : VisiblePlaylistEntries()",
                   "entries.Length == 0", "*.pianino.zip;*.zip", "LibraryBundleService.ImportAsync",
                   "result.Added", "result.Existing", "result.Collections", "result.MetadataWarnings"])
require_all(report, ["LibraryBundleService.RetryIncompleteAsync", "result.HasIncomplete",
                     "item.MusicStatus", "item.AppearanceStatus", "result.CollectionsPending",
                     "result.CollectionWarning", "result.CollectionNames", "BuildReport("])
registry = json.loads((rust / "baseline/commands.json").read_bytes())
commands = [c for c in registry["items"] if 35 <= c["id"] <= 38]
assert [c["original"] for c in commands] == ["c[9]", "c[10]", "c[11]", "c[12]"]
require_all(menu, [c["action_ru"] for c in commands])
with (here.parent / "M1-version-corpus/results.csv").open(encoding="utf-8") as source:
    rows = [r for r in csv.DictReader(source) if r["kind"] == "score"]
manifest = json.loads((rust / "baseline/reference.json").read_bytes())
assert len(rows) == 128
assert {r["source_sha256"] for r in rows} == {s["sha256"] for s in manifest["songs"]}
active = [r for r in rows if r["version"] == "3.2" and int(r["source_sha256"][:2], 16) % 2]
assert len(active) == 51


def sample(group):
    return {"source_ids": [r["id"] for r in group],
            "source_bytes": sum(int(r["source_bytes"]) for r in group),
            "notes": sum(int(r["attacks"]) for r in group)}


# IDs identify rows of the reference manifest. They are not local database IDs.
expected = {"selection_while_filtered": sample(active[:1]), "shown": sample(active),
            "all": sample(rows), "no_results": sample([])}
body = json.dumps(expected, indent=2, ensure_ascii=False) + "\n"
out = here / "transfer.json"
if sys.argv[1:] == ["--write"]:
    out.write_text(body, encoding="utf-8")
elif out.read_text(encoding="utf-8") != body:
    raise ValueError("Expected transfer subsets differ")
for name, info in expected.items():
    print(name, len(info["source_ids"]), info["source_bytes"], info["notes"])
