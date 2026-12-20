"""Public tiny music-only fixture; no settings or private user music."""
from hashlib import sha256
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parents[3]
PROFILE = "PianinoStudio/NeonPreview"
A, B, C = (f"{i:032x}" for i in range(1, 4))


def digest(raw):
    return sha256(raw).hexdigest()


def source_files():
    song = (ROOT / "rust/fixtures/t08-tail.autoplay").read_bytes()
    trash = (ROOT / "rust/fixtures/t05-streams.autoplay").read_bytes()
    midi = (ROOT / "rust/fixtures/p06-dusk.mid").read_bytes()
    def entry(identity, data, cover=False):
        return dict(Id=identity, FileName=identity + ".autoplay", Title="Партия Ω",
                    ContentHash=digest(data), HasCover=cover, Source="C:/Synthetic/source.mid")
    index = dict(Version=1, LegacyImported=True, Repeat="None", Shuffle=False,
        Entries=[entry(A, song, True)], Trash=[dict(Entry=entry(identity, trash),
            Position=position, BatchId=identity, RemovedAtUtc=f"/Date({1790000000000 + position})/")
            for position, identity in enumerate((B, C), 1)])
    key = digest(("entry:" + A).encode())
    metadata = dict(Version=1, Identity="entry:" + A, Revision=1, KnownTitle="Название Ω",
        Artist="Автор", AutoCoverFile=f"auto-{key}-0000000000000000.image", CoverHidden=False)
    encoded = lambda value: (json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    return {
        "App/UserData/playlist/library.json": encoded(index),
        "App/UserData/playlist/workspace.json": encoded(dict(Version=1, Collections=[], Queue=[B])),
        **{f"App/UserData/playlist/{identity}.autoplay": raw for identity, raw in ((A, song), (B, trash), (C, trash))},
        f"App/UserData/workspace/metadata/{key}.json": encoded(metadata),
        f"App/UserData/workspace/metadata/{key}.json.bak": encoded(metadata),
        f"App/UserData/workspace/original-midi/{digest(midi)}.mid": midi,
    }


def create(root):
    root = Path(root)
    root.mkdir()
    for name, raw in source_files().items():
        target = root / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(raw)
    (root / "Local").mkdir()
    (root / "App/UserData/workspace/metadata/covers").mkdir()
    return root / "App", root / "Local"
