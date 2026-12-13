"""Validate M1.59–60 in the Studio window. No network or desktop access."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
from struct import unpack

FIXTURES = Path(__file__).resolve().parents[3] / "fixtures"
SCENES = ("native", "dib", "choices", "exact", "wide", "draft", "reopened",
          "rejected", "page", "page-origin", "link", "link-draft", "restored")


def check(condition, step):
    if not condition:
        raise ValueError(f"Online: {step}")


def captures(d):
    return [f for f in d["captures"] if f["file"].startswith("online-")]


def expected(pages=True):
    def start(name):
        return [(name + " library", 190, 1)]

    def end(name):
        return [(name + " healthy", 197, 0), (name + " back", 190, 0),
                (name + " score", 70, 83), (name + " silent", 43, 0)]

    def rows(name, saved):
        return [(name + " list", 295, 0), (name + " stored mode", 296, saved),
                (name + " thumbnail", 297, saved), (name + " idle", 298, 0),
                (name + " selected ID", 263, 1), (name + " selection", 193, 1)]

    def editor(name, origin):
        return [(name + " editor", 295, 1), (name + " editor ready", 298, 0),
                (name + " editor origin", 308, origin)]

    def draft(name, origin):
        return [(name + " in editor", 304, 0), (name + " draft", 301, 1),
                (name + " preview", 302, 1), (name + " ready", 298, 0),
                (name + " origin", 308, origin), (name + " healthy", 197, 0)]

    def link(name, page=False):
        modes = [(name + " link", 304, 2)]
        if page:
            modes.append((name + " page", 304, 3))
        return modes + [(name + " no old preview", 306, 0)]

    steps = start("Search") + [("empty library", 191, 0), ("imported title", 191, 1),
                               ("import complete", 198, 0)]
    steps += rows("initial", 0) + editor("local", 0)
    steps += [("picker cancelled", 302, 0), ("picker idle", 298, 0), ("picker clean", 197, 0)]
    steps += draft("native", 0) + rows("nativeCancel", 0) + editor("clipboard", 0)
    steps += draft("dib", 0) + rows("dibCancel", 0) + editor("artist", 0)
    steps += [
        ("search entered", 304, 1), ("ambiguous rows", 305, 2), ("ambiguous confirm", 309, 1),
        ("ambiguous idle", 298, 0), ("ambiguous no preview", 306, 0), ("delayed selection", 307, 2),
        ("cancelled search", 304, 0), ("cancelled idle", 298, 0), ("cancelled no draft", 302, 0),
        ("cancelled no origin", 308, 0), ("exact entered", 304, 1), ("exact rows", 305, 2),
        ("exact automatic", 309, 0), ("exact selected", 307, 1), ("exact preview", 306, 1),
        ("exact ready", 298, 0),
    ]
    steps += draft("brainz", 1) + [("not committed", 296, 0)] + rows("saved", 1) + end("Search")
    steps += start("Link") + rows("reopened", 1) + editor("reopened", 1)
    for case in ("private", "redirect", "missing", "noArt"):
        if not pages and case == "noArt":
            continue
        steps += link(case, page=case == "noArt")
        steps += [(case + " rejected", 197, 1), (case + " idle", 298, 0),
                  (case + " empty", 306, 0), (case + " back", 304, 0),
                  (case + " kept draft", 308, 1)]
    for name, label, saved, origin in (("source", "sequence", "pageSaved", 3),
                                       ("direct", "website", "replaced", 2)):
        if not pages and origin == 3:
            continue
        steps += link(name, page=origin == 3)
        steps += [(name + " successful", 306, 1), (name + " complete", 298, 0),
                  (name + " healthy", 197, 0)]
        steps += draft(label, origin) + rows(saved, 1)
        if origin == 3:
            steps += editor("pageReopened", 3)
    steps += end("Link")
    steps += start("Restore") + rows("persisted", 1) + editor("restored", 2)
    return steps + rows("unchanged", 1) + end("Restore")


def verify(d, *, pages=True):
    """Check retained fields of window-check.json directly or from the complete proof."""
    try:
        p = d["online"]
        check(d["passed"] is True and d["closed_cleanly"] is True, "run")
        check(d["physical_input"] is False and d["physical_sound"] is False and
              p["physical_input"] is False and p["system_clipboard"] is False and
              p["simulated_replies"] is True, "fixture isolation")
        check(p["clean_exits"] == 3, "child exits")
        events = [e for e in d["notation"]["checks"] if e["step"].startswith("Online ")]
        steps = expected(pages)
        check(p["checks"] == len(steps) == len(events) == (180 if pages else 151), "observation count")
        for (name, key, value), e in zip(steps, events, strict=True):
            check((e["step"], e["metric"], e["value"]) == ("Online " + name, key, value)
                  and type(e["value"]) is int, name)
        check(len(p["dialogs"]) == 2, "modal count")
        for cmd, dlg in zip((2, 1), p["dialogs"], strict=True):
            check(dlg["system_dialog"] is True and dlg["owner_verified"] is True and
                  dlg["folder"] is False and dlg["command"] == cmd, "modal owner")
            check(dlg["cancelled"] is (cmd == 2) and dlg["names_verified"] is (cmd == 1) and
                  dlg["file_count"] == 2 - cmd, "modal result")

        check(p["song_sha256"] == sha256((FIXTURES / "t10-chords.mid").read_bytes()).hexdigest(),
              "original MIDI")
        check(p["local_sha256"] == "5ea650b3a53dd77a67d791d5aaf5905762a08e4ea43c32d777e779816fb302ed",
              "mint fixture")
        check(p["fixture_sha256"] == "4bac5db5db1b974c8a09d0dca2f241bd8664132d12d98bbac74ece8ded4c8f7b",
              "warm fixture")
        check(p["index_sha256"] == p["final_index_sha256"], "index unchanged")
        check(p["direct_sha256"] == p["restored_sha256"], "stored HTTPS origin")
        keys = ["index", "musicbrainz", "direct", "png"] + (["page"] if pages else [])
        hashes = {p[k + "_sha256"] for k in keys}
        check(len(hashes) == len(keys) and all(re.fullmatch("[0-9a-f]{64}", h) for h in hashes),
              "stored payload identities")
        scenes = [s for s in SCENES if pages or not s.startswith("page")]
        frames = captures(d)
        check([f["file"] for f in frames] == ["online-" + k + ".png" for k in scenes], "scenes")
        for name, frame in zip(scenes, frames, strict=True):
            w, h = (1280, 720) if name == "wide" else (880, 520)
            check((frame["width"], frame["height"], frame["dpi"]) == (w, h, 96), name + " size")
            check(frame["state"] == "Ready" and frame["keys"] == "F2,F3,F4", name + " state")
            sampled = len(range(3, w, 9)) * len(range(3, h, 9))
            check(frame["sampled"] == sampled and 8 <= frame["colors"] <= sampled and
                  10 <= frame["bright"] <= frame["nonblack"] <= sampled and
                  re.fullmatch("[0-9a-f]{64}", frame["sha256"]), name + " RGB and digest")
        shots = {name: frame["sha256"] for name, frame in zip(scenes, frames, strict=True)}
        check(shots["native"] != shots["dib"], "different fixture palettes")
        check(shots["choices"] != shots["exact"], "choices versus exact preview")
        for group in (("rejected", "page", "link"), ("reopened", "page-origin", "restored")):
            check(len({shots[s] for s in group if s in shots}) == (3 if pages else 2), group)
    except (KeyError, AttributeError, TypeError) as error:
        raise ValueError(f"Invalid editor receipt: {error}") from error


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("receipt", type=Path)
    path = cli.parse_args().receipt
    data = json.loads(path.read_bytes())
    verify(data)
    for frame in captures(data):
        raw = (path.parent / frame["file"]).read_bytes()
        check(sha256(raw).hexdigest() == frame["sha256"] and
              raw.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") and
              unpack(">II", raw[16:24]) == (frame["width"], frame["height"]), frame["file"])
    print("PASS M1.60: 180 observations, 2 native dialogs, 3 exits, 13 PNG files")
