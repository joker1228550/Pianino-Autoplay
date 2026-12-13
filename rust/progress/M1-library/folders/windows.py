"""M1.51. Verify both picker and drop observations and the optional Windows proof ZIP."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]


def check(value, label):
    if not value:
        raise ValueError(label)


def digest(data):
    return sha256(data).hexdigest()


def expected():
    choice = [
        ("library opened",190,1), ("empty list",191,0),
        ("cancelled files keeps focus",294,1), ("cancelled files idle",198,0),
        ("cancelled files clean",197,0), ("cancelled files still empty",191,0),
        ("only two selected files",191,2), ("two visible",192,2),
        ("files complete",198,0), ("files clean",197,0),
        ("cancelled folder keeps focus",293,1), ("cancelled folder idle",198,0),
        ("cancelled folder clean",197,0), ("cancelled folder kept both",191,2),
        ("third file from folder",191,3), ("no duplicate rows",192,3),
        ("folder complete",198,0), ("folder clean",197,0),
    ]
    for term in ("Этюд","архива","Финал"):
        choice += [(f"found {term}",192,1), (f"restored after {term}",192,3)]
    choice += [("returned to studio",190,0), ("score unchanged",70,83), ("no playback",43,0)]

    def begin(stage):
        return [(stage + " library",190,1), (stage + " idle",198,0)]

    def end(stage):
        return [(stage + " back to studio",190,0), (stage + " score unchanged",70,83),
                (stage + " no playback",43,0)]

    intake = begin("Drop") + [
        ("private profile empty",191,0), ("mixed folder and external MIDI",191,4),
        ("mixed worker ended",198,0), ("ignored child folder and PDF",197,0),
        ("four visible rows",192,4), ("rename started",199,1), ("manual title",199,0),
        ("duplicate skipped",291,1), ("duplicate idle",198,0), ("duplicate count",191,4),
        ("corrupt last file rejected",197,1), ("Russian MIDI diagnostic",200,1),
        ("failed group idle",198,0), ("no partial prefix",191,4),
        ("processed one actual file",288,1), ("three candidates",289,3),
        ("reading",198,1), ("no premature changes",191,4),
        ("retained scan after second drop",288,1), ("no superseding error",197,0),
        ("Esc completed",198,0), ("cancellation feedback",292,1),
        ("progress reset",288,0), ("total reset",289,0), ("Esc kept library open",190,1),
        ("Esc kept count",191,4), ("scanner reusable after Esc",291,1), ("scanner idle again",198,0),
    ] + end("Drop") + begin("Reopen") + [("retained four on disk",191,4)]
    for i,term in enumerate(("Янтарный","Ноты","Фраза","Соло","Копия","Новинка","Эскиз","Соната")):
        intake += [(f"reopened search {term}",192,int(i < 4)), (f"clear search {term}",192,4)]
    return {"Choice": choice, "Intake": intake + end("Reopen")}


def verify_runtime(d):
    choice, intake = d["choice"], d["intake"]
    check(not choice["physical_input"] and not intake["physical_explorer"], "input mode")
    check((choice["clean_exits"], intake["clean_exits"]) == (1, 2), "process count")
    for name, steps in expected().items():
        events = d[name.lower()+"_checks"]
        check(len(events) == d[name.lower()]["checks"] == len(steps), name)
        for row, (suffix, metric, value) in zip(events, steps, strict=True):
            check((row["step"],row["metric"],row["value"]) == (name+" "+suffix,metric,value), suffix)
    modes = [(False,2,0), (False,1,2), (True,2,0), (True,1,0)]
    for row, (folder,cmd,count) in zip(choice["dialogs"], modes, strict=True):
        check(row["system_dialog"] and row["owner_verified"], "native dialog owner")
        check((row["folder"],row["command"],row["file_count"]) == (folder,cmd,count), "dialog")
        check(row["cancelled"] == (cmd == 2) and row["names_verified"] == (count > 0), "chooser result")
    check(choice["files_sha256"] == choice["cancelled_sha256"] != choice["folder_sha256"], "folder cancel")
    check([digest((RUST / "fixtures" / f).read_bytes()) for f in
           ("t10-chords.mid","t08-tail.autoplay","p06-dusk.mid")] == choice["source_sha256"], "input files")
    check(intake["initial_sha256"] != intake["renamed_sha256"], "rename")
    for key in ("duplicate","reading","rejected","cancelled","reused","reopened"):
        check(intake[key+"_sha256"] == intake["renamed_sha256"], key)
    check((intake["scan_barrier_after"],intake["scan_total"]) == (1,3), "barrier")
    check(len(intake["source_sha256"]) == 13, "all inputs")


def verify(d):
    verify_runtime(d)
    check(len(d["images"]) == 13, "comparison and window screenshots")
    for name,h in d["images"].items():
        check(digest((HERE / name).read_bytes()) == h, name)


def archive(path, d, counts=(213, 13, 110)):
    client, hud, exits = counts
    check(digest(path.read_bytes()) == d["artifact_sha256"], "wrong Actions ZIP")
    with zipfile.ZipFile(path) as z:
        raw = z.read("window/window-check.json")
        check(digest(raw) == d["window_check_sha256"], "window evidence")
        source = json.loads(raw)
        check(source["passed"] and source["closed_cleanly"], "window run")
        for k in ("commit","bank_sha256","exe_sha256","choice","intake","paint_test",
                  "resize_checks","resize_acknowledged","clipped_prints","black_margin_prints",
                  "client_only_recoveries","physical_sound","physical_input"):
            check(d[k] == source[k], k)
        for name in expected():
            observed = [x for x in source["notation"]["checks"] if x["step"].startswith(name+" ")]
            check(observed == d[name.lower()+"_checks"], name)
        frames = source["captures"] + source["hud_captures"]
        check((len(source["captures"]),len(source["hud_captures"])) == (client, hud), "capture count")
        check(len({f["file"] for f in frames}) == d["captures"] == client + hud, "unique pictures")
        for f in frames:
            name = f["file"]
            check(digest(z.read("window/"+name)) == f["sha256"], name)
            if name in d["images"]:
                check(d["images"][name] == f["sha256"] and f["dpi"] == 96, name)
        check(len(source["closed_runs"]) == d["exits_ok"] == exits and
              all(r["exit_code"] == 0 for r in source["closed_runs"]), "process exits")
        check(len(d["resize_checks"]) == 6 and all(r["identical"] for r in d["resize_checks"]), "resizes")
        paint = d["paint_test"]
        check(paint["identical"] and paint["captures"] == 50 and
              paint["gdi_before"] == paint["gdi_after"], "paused paints")
        prior = json.loads((RUST / "progress/M1-bundle/report/checkpoint.json").read_bytes())
        for f,h in prior["wav_same_as_M1_23"].items():
            check(digest(z.read(f)) == h, f)
        check(z.read("dusk.mid") == (RUST / "fixtures/p06-transcribed.mid").read_bytes(), "Basic Pitch")
        check(source["majestic"]["tail_sha256"] == source["majestic"]["notation_sha256"]
              == source["composition"]["midi_sha256"] == prior["prepared_midi_sha256"], "Majestic")
        check(digest(z.read("majestic.mid")) == source["majestic"]["copy_sha256"], "MIDI export")
        check([x for x in source["notation"]["checks"] if x["step"].startswith("Retry ")]
              == prior["retry_checks"], "selective retry")
        exchange = json.loads(z.read("exchange.json"))
        original = json.loads((RUST / "progress/M1-bundle/interop/exchange.json").read_bytes())
        check(exchange["commit"] == d["commit"], "service commit")
        for key in ("rust","legacy","rust_sha256","neon2_sha256"):
            check(exchange[key] == original[key], "3.18.7 "+key)
        print(f"PASS Windows receipt, {client + hud} images, {exits} exits, resizes, GDI, WAV, MIDI, ZIP, retry")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("zip", type=Path, nargs="?")
    args = cli.parse_args()
    data = json.loads((HERE / "checkpoint.json").read_bytes())
    verify(data)
    print("PASS 4 native dialogs, 27 choice checks, 55 drop checks and 13 saved images")
    if args.zip:
        archive(args.zip, data)
