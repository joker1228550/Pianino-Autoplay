"""Validate the M1.55 cover editor observations in a Windows window-check.json."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
from struct import unpack


FIXTURES = Path(__file__).resolve().parents[3] / "fixtures"
# In capture order. Editor screenshots have no row-column measurement.
SCENES = {
    "before": "none", "invalid": None, "preview": None, "manual": "warm",
    "repeat": "warm", "wide": "warm", "reopened": "warm", "replace-preview": None,
    "cancelled": "warm", "replaced": "mint", "hidden": "none", "auto-empty": "none",
    "import": "warm", "archive-auto": "warm",
}


def check(ok, label):
    if not ok:
        raise ValueError(f"M1.55 covers: {label}")


def expected():
    def begin(stage):
        return [(stage + " library", 190, 1)]

    def end(stage):
        return [(stage + " healthy", 197, 0), (stage + " back to studio", 190, 0),
                (stage + " score unchanged", 70, 83), (stage + " no playback", 43, 0)]

    def rows(step, mode, visible):
        return [(step + " list", 295, 0), (step + " stored mode", 296, mode),
                (step + " thumbnail", 297, visible), (step + " worker idle", 298, 0),
                (step + " selected ID", 263, 1), (step + " focused index", 194, 0),
                (step + " selection", 193, 1)]

    def panel(step):
        return [(step + " panel open", 295, 1), (step + " panel ready", 298, 0)]

    def manual(step):
        return panel(step) + [(step + " manual candidate", 301, 1),
                              (step + " preview ready", 298, 0),
                              (step + " preview pixels", 302, 1), (step + " valid", 197, 0)]

    def hide(step):
        return panel(step) + [(step + " hide candidate", 301, 2),
                              (step + " hidden preview", 302, 0)] + rows(step, 2, 0)

    def restore(step, visible):
        return panel(step) + [(step + " auto candidate", 301, 0),
                              (step + " auto preview", 302, visible),
                              (step + " resolved", 298, 0)] + rows(step, 0, visible)

    def archive(step):
        return [(step + " archive panel", 250, 1), (step + " archive preview", 251, 2),
                (step + " all tracks", 252, 3), (step + " archive complete", 251, 4),
                (step + " archive closed", 250, 0)]

    steps = begin("Install") + [
        ("initial empty", 191, 0), ("imported three", 191, 3), ("import complete", 198, 0),
    ] + rows("initial", 0, 0) + panel("broken") + [
        ("broken input rejected", 197, 1), ("broken decoder idle", 298, 0),
        ("broken no preview", 302, 0), ("broken retained list mode", 296, 0),
    ] + rows("broken", 0, 0) + manual("first") + [("preview has not committed", 296, 0)]
    steps += rows("committed", 1, 1) + archive("export") + end("Install")
    steps += begin("Replace") + [("saved three", 191, 3)] + rows("reopened", 1, 1)
    steps += manual("cancel") + rows("cancelled", 1, 1) + manual("second")
    steps += rows("replaced", 1, 1) + hide("hide") + end("Replace")
    steps += begin("Restore") + [("hidden three", 191, 3)] + rows("persisted", 2, 0)
    steps += restore("original", 0) + end("Restore")
    steps += begin("Import") + [("clean target", 191, 0)] + archive("import")
    steps += [("imported all", 191, 3)] + rows("imported", 0, 1)
    return steps + hide("archived") + restore("recovered", 1) + end("Import")


def digest(data):
    return sha256(data).hexdigest()


def verify_files(c):
    check(c["song_sha256"] == {
        "01 Этюд.mid": digest((FIXTURES / "t10-chords.mid").read_bytes()),
        "02 Архив.autoplay": digest((FIXTURES / "t08-tail.autoplay").read_bytes()),
        "03 Буквы.txt": digest(b"t [uy] p"),
    }, "song fixtures")
    # The two BMPs are deterministic, while the WIC encoder and index paths can vary.
    check(c["warm_bmp_sha256"] == "4bac5db5db1b974c8a09d0dca2f241bd8664132d12d98bbac74ece8ded4c8f7b",
          "initial BMP")
    check(c["mint_bmp_sha256"] == "5ea650b3a53dd77a67d791d5aaf5905762a08e4ea43c32d777e779816fb302ed",
          "replacement BMP")
    check(c["index_sha256"] == c["final_index_sha256"], "index changed")
    hashes = [c[k + "_sha256"] for k in ("index", "png", "zip", "warm_bmp", "mint_bmp")]
    check(all(re.fullmatch("[0-9a-f]{64}", h) for h in hashes) and
          len(set(hashes)) == len(hashes), "index and archive hashes")
    check(type(c["png_bytes"]) is int and 57 < c["png_bytes"] <= 2 * 1024**2, "PNG size")


def captures(d):
    return [f for f in d["captures"] if f["file"].startswith("covers-")]


def verify_frames(d, c):
    frames = captures(d)
    check([f["file"] for f in frames] == [f"covers-{s}.png" for s in SCENES], "capture sequence")
    hashes = {}
    for scene, frame in zip(SCENES, frames, strict=True):
        w, h = (1280, 720) if scene == "wide" else (880, 520)
        check((frame["width"], frame["height"], frame["dpi"]) == (w, h, 96), scene + " size")
        check(frame["state"] == "Ready" and frame["keys"] == "F2,F3,F4", scene + " studio")
        n = len(range(3, w, 9)) * len(range(3, h, 9))
        check(frame["sampled"] == n and 8 <= frame["colors"] <= n and
              100 <= frame["nonblack"] <= n and 10 <= frame["bright"] <= frame["nonblack"],
              scene + " RGB samples")
        hashes[scene] = frame["sha256"]
        check(re.fullmatch("[0-9a-f]{64}", hashes[scene]), scene + " SHA-256")
    check(hashes["manual"] == hashes["repeat"] == c["unchanged_frame_sha256"], "50 rereads")
    check(len({hashes[s] for s in ("before", "invalid", "preview", "manual", "wide",
                                   "replace-preview", "replaced", "hidden")}) == 8,
          "different visual states")
    rows = [(scene, color) for scene, color in SCENES.items() if color]
    check(len(c["pixels"]) == len(rows), "thumbnail observations")
    for (scene, color), p in zip(rows, c["pixels"], strict=True):
        check(p["name"] == "covers-" + scene and p["stray"] == 0, scene + " neighboring rows")
        for hue in ("warm", "mint"):
            count = p[hue]
            check(type(count) is int and (30 <= count <= 46 * 37 if hue == color else count == 0),
                  scene + " " + hue)
    check(c["pixels"][1] == {**c["pixels"][2], "name": "covers-manual"}, "reread pixels")


def verify(d):
    """Check an in-memory window receipt. The archive verifier checks the PNG bytes."""
    try:
        c = d["covers"]
        check(d["passed"] is True and d["closed_cleanly"] is True, "window run")
        check(d["physical_input"] is False and d["physical_sound"] is False and
              c["physical_input"] is False and c["native_picker"] is False, "CI input")
        check(c["clean_exits"] == 4, "child exits")
        steps = expected()
        events = [e for e in d["notation"]["checks"] if e["step"].startswith("Covers ")]
        check(c["checks"] == len(events) == len(steps) == 164, "observation count")
        for event, (label, metric, value) in zip(events, steps, strict=True):
            check(event["step"] == "Covers " + label and type(event["value"]) is int and
                  (event["metric"], event["value"]) == (metric, value), label)
        check(c["unchanged_refreshes"] == 50 and c["extra_row_changes"] == 0 and
              c["new_reads"] >= c["completed_cycles"] >= 50, "background refreshes")
        verify_files(c)
        verify_frames(d, c)
    except (KeyError, TypeError, AttributeError) as e:
        raise ValueError(f"M1.55 covers: invalid receipt field {e}") from e


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("receipt", type=Path)
    path = cli.parse_args().receipt
    data = json.loads(path.read_bytes())
    verify(data)
    for frame in captures(data):
        file = path.parent / frame["file"]
        raw = file.read_bytes()
        check(digest(raw) == frame["sha256"] and raw.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") and
              unpack(">II", raw[16:24]) == (frame["width"], frame["height"]), file.name)
    print("PASS M1.55 covers: 164 observations, 50 refreshes, 4 clean exits, 14 PNG files")
