"""Keep historical piano controls and independently verify the authored oboe."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import tempfile

from compare_render import BANK, CASES, FIXTURES, check_one, digest, invoke, require
import reference_render_oracle as oracle

STOCK = "14304bdf2a67f2f00caf27379988076df5b05b5d60930e2689b51ad516866a76"
SAMPLE_PATH = "Tower Unite Instrument Autoplayer/Core/Assets/PianoSamples315.bin.gz"
ROOT = Path(__file__).resolve().parents[2]


def verify(source, exe, dest):
    sample = source / SAMPLE_PATH
    require(digest(sample) == STOCK, "stock asset hash differs")
    raw = gzip.decompress(sample.read_bytes())
    require(hashlib.sha256(raw).hexdigest() == BANK, "expanded PCM hash differs")
    legacy = (source / oracle.LEGACY_PATH).read_bytes()
    legacy_binding = oracle.legacy_source(legacy)
    historical = ROOT / "progress/M1-render.json"
    expected = json.loads(historical.read_bytes())["identical_outputs"]
    original = (FIXTURES / "dettato.mid").read_bytes()
    counterfactual = oracle.piano_counterfactual(original)
    independent_wav, independent = oracle.oboe_wav(original)
    dest.mkdir(exist_ok=False)
    results = {"schema": "pianino.r.reference.v2", "commit": os.environ.get("GITHUB_SHA"),
               "os": platform.system(), "arch": platform.machine(), "executable_sha256": digest(exe),
               "bank_sha256": BANK, "render": {},
               "historical_reference": {"path": "rust/progress/M1-render.json",
                                        "sha256": digest(historical),
                                        "kind": "historical Rust piano-only optimization benchmark"},
               "legacy_formula_source": legacy_binding,
               "original_oboe_oracle": independent,
               "scope": {"unchanged_piano_goldens": True, "single_program_counterfactual": True,
                         "full_oboe_wav_compared": True, "all_instrument_families_covered": False,
                         "legacy_dotnet_binary_executed": False, "physical_listening": False}}
    with tempfile.TemporaryDirectory() as folder:
        tmp = Path(folder)
        bank = tmp / "stock.bin"
        bank.write_bytes(raw)
        for name in CASES:
            target = (dest if name in ("neon-etude", "dettato") else tmp) / (name + ".wav")
            check = check_one(exe, bank, name, target)
            check["matches_linux_reference"] = check == expected[name]
            if name == "dettato":
                oracle.verify_wav(target.read_bytes(), independent_wav)
                check["matches_original_program_oracle"] = True
            else:
                require(check["matches_linux_reference"], "historical piano WAV difference: " + name)
            results["render"][name] = check
            print(name, json.dumps(check))
        control_midi = dest / "dettato-piano-control.mid"
        control_midi.write_bytes(counterfactual)
        control_wav = dest / "dettato-piano-control.wav"
        fields = invoke(exe, bank, control_midi, control_wav)
        control = {"sha256": digest(control_wav), "notes": int(fields["notes"]),
                   "frames": int(fields["frames"]), "peak": int(fields["peak"])}
        require(control == {k: v for k, v in expected["dettato"].items() if k != "midi_sha256"}
                and int(fields["clipped"]) == 0, "historical Dettato piano control differs")
        control.update({"midi_sha256": digest(control_midi), "original_midi_sha256": oracle.MIDI_SHA,
                        "changed_bytes": [{"offset": 58, "before": 68, "after": 0}],
                        "notes_timing_routes_unchanged": True, "matches_historical_piano_wav": True})
        results["dettato_piano_counterfactual"] = control
        results["negative_controls"] = oracle.negative_controls(
            original, legacy, independent_wav, control_wav.read_bytes())
        print("dettato-piano-control", json.dumps(control))
        print("independent-oboe", json.dumps({k: v for k, v in independent.items() if k != "notes"}))
        print("negative-controls", json.dumps(results["negative_controls"]))
    (dest / "receipt.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("executable", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    verify(args.source, args.executable.resolve(), args.output)
