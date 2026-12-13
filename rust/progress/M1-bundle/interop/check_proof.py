"""Verify the M1.49 and M1.50 receipts, optionally against the unmodified Actions ZIP."""
from hashlib import sha256
from pathlib import Path
import argparse
import json
import zipfile

HERE = Path(__file__).resolve().parent
REPORT = HERE.parent / "report"
RUST = HERE.parents[2]


def digest(data):
    return sha256(data).hexdigest()


def check(ok, label):
    if not ok:
        raise ValueError(label)


def receipts():
    transfer = json.loads((HERE / "exchange.json").read_bytes())
    window = json.loads((REPORT / "checkpoint.json").read_bytes())
    previous = json.loads((RUST / "progress/M1-text-latency/checkpoint.json").read_bytes())
    for name in ("commit", "runs", "artifact", "artifact_sha256"):
        check(window[name] == transfer[name], name)
    for name in ("wav_same_as_M1_23", "prepared_midi_sha256"):
        check(window[name] == previous[name], name)
    check(transfer["legacy"] == "PASS LegacyProbe 3.18.7 added=2 repeated=2 collectionsIn=2 "
          "collectionsOut=1 cover=1 original=1 v2Rejected=1", "legacy result")
    check(transfer["rust"].startswith("INTEROP_OK legacy=true songs=2 collections=1 name=Мой дуэт "),
          "return trip")
    for field, name in (("midi", "p06-dusk.mid"), ("score2", "t08-tail.autoplay")):
        check(field + "=" + digest((RUST / "fixtures" / name).read_bytes()) in transfer["rust"], field)
    check(transfer["rust_sha256"] == "d64f84f2d63b166570119591a880ed7cb3a0874b07bc774edcaee1beedd2ad88",
          "Rust v1 ZIP")
    check(transfer["neon2_sha256"] == "74a27775be37856b26c648e24ca5ad8044ab21a93778cf908d47a8b293f18da6",
          "Rust v2 ZIP")
    check(digest((HERE.parent / "retry-busy-before.png").read_bytes()) ==
          "bc8a9a05c55a7686dad9b59af70ff6cb9a1e7b0d60f73a5ecdb4fa6d23fa005c", "earlier capture")
    check(len(window["images"]) == 4, "retry images")
    for name, expected in window["images"].items():
        check(digest((REPORT / name).read_bytes()) == expected, name)
    print("PASS matching receipts, previous audio references, two sources and five report screenshots")
    return window, transfer


def archive(path, window, transfer):
    check(digest(path.read_bytes()) == window["artifact_sha256"], "Actions ZIP digest")
    with zipfile.ZipFile(path) as z:
        data = z.read("exchange.json")
        check(digest(data) == transfer["receipt_sha256"], "exchange receipt")
        for key, value in json.loads(data).items():
            check(transfer[key] == value, key)
        raw = z.read("window/window-check.json")
        check(digest(raw) == window["window_check_sha256"], "window receipt")
        source = json.loads(raw)
        check(source["passed"] and source["closed_cleanly"], "window result")
        for key in ("commit", "exe_sha256", "bank_sha256", "retry", "paint_test", "resize_checks",
                    "physical_input", "physical_sound", "clipped_prints", "black_margin_prints",
                    "client_only_recoveries"):
            check(source[key] == window[key], key)
        events = [x for x in source["notation"]["checks"] if x["step"].startswith("Retry ")]
        check(events == window["retry_checks"] and len(events) == 41, "retry observations")
        frames = source["captures"] + source["hud_captures"]
        check((len(source["captures"]), len(source["hud_captures"])) == (206, 13), "frame counts")
        check(len({f["file"] for f in frames}) == window["captures"] == 219, "distinct frames")
        check([f for f in frames if f["file"].startswith("retry-")] == window["retry_frames"], "report")
        for f in frames:
            check(digest(z.read("window/" + f["file"])) == f["sha256"], f["file"])
        check(len(source["closed_runs"]) == window["exits_ok"] == 107 and
              all(x["exit_code"] == 0 for x in source["closed_runs"]), "exits")
        check(len(source["resize_checks"]) == 6 and all(x["identical"] for x in source["resize_checks"]),
              "resize")
        for name, expected in window["wav_same_as_M1_23"].items():
            check(digest(z.read(name)) == expected, name)
        game = source["majestic"]
        check(game["tail_sha256"] == game["notation_sha256"] == source["composition"]["midi_sha256"]
              == window["prepared_midi_sha256"], "prepared MIDI")
        check(digest(z.read("majestic.mid")) == game["copy_sha256"], "Majestic export")
        check(z.read("dusk.mid") == (RUST / "fixtures/p06-transcribed.mid").read_bytes(), "recognition")
    print("PASS Actions ZIP, 41 observations, 219 PNG, 107 exits, 6 resizes, audio and MIDI")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("zip", type=Path, nargs="?")
    args = cli.parse_args()
    verified = receipts()
    if args.zip:
        archive(args.zip, *verified)
