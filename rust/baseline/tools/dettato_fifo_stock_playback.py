"""Read-only real archive render gate. Uses a previously verified Portable only for bank bytes."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import zipfile

import dettato_eval as ev
import dettato_fifo_recorded as fifo

PORTABLE_SHA = "c8b12507130c24b477e90a3cccbe08701c625b2daa7870dd9dcbed591c824fc9"
PORTABLE_BYTES = 29566249
BANK_SHA = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
ARCHIVES = {
    "musicnet-2382-10206-1244126": (414, "492779edd8fec477932a0a9afd0b96523073a2791d55238d187c0b4ba1f4a488"),
    "musicnet-2628-10718-1249246": (407, "232298312a5181f24cf5016b85ae731bae6f871f77ba2091f41cb4f72ff1e4e9"),
}
require = ev.require


def bank_bytes(root):
    matches = [p for p in root.rglob("*.zip") if p.is_file() and not p.is_symlink()
               and p.stat().st_size == PORTABLE_BYTES and ev.digest(p) == PORTABLE_SHA]
    require(matches, "Pinned Portable missing")
    with zipfile.ZipFile(matches[0]) as archive:
        rows = [i for i in archive.infolist() if i.filename == "bank.bin"]
        require(len(rows) == 1 and 0 < rows[0].file_size <= 28_681_288, "Invalid bank member")
        data = archive.read(rows[0])
    require(hashlib.sha256(data).hexdigest() == BANK_SHA and data.startswith(b"PNPIANO1"),
            "Stock bank identity differs")
    return data


def audit(probe, portable, recorded, evidence, headroom=False):
    evidence.mkdir()
    proof = fifo.inspect(recorded)
    require(proof["all_two_pass"] is True, "Recorded raw interval proof incomplete")
    bank = evidence.parent/"stock-bank.bin"
    with bank.open("xb") as out:
        out.write(bank_bytes(portable))
    reports = []
    for case,(notes,checksum) in ARCHIVES.items():
        midi = recorded/case/"archive.mid"
        require(ev.digest(midi) == checksum, "Recorded archive identity differs")
        for tone in ("classic", "expressive"):
            label = case+"-"+tone
            mode = "--archive-audit-headroom" if headroom else "--archive-audit"
            process = subprocess.run([str(probe.resolve()), mode, tone,
                                      str(bank.resolve()), str(midi.resolve())],
                                     capture_output=True, timeout=180, check=False)
            (evidence/(label+".stdout.txt")).write_bytes(process.stdout)
            (evidence/(label+".stderr.txt")).write_bytes(process.stderr)
            row = dict(case=case, tone=tone, notes=notes, archive_sha256=checksum,
                       exit_code=process.returncode, receipt=None, route_render_pass=False)
            if process.returncode == 0:
                receipt = json.loads(process.stdout)
                if headroom:
                    h = receipt
                    require(h["schema"]=="pianino-archive-headroom-v1"
                            and h["physical_accepted"] is False
                            and type(h["gain"]) in (int,float) and math.isfinite(h["gain"])
                            and 0 < h["gain"] <= 1, "Invalid explicit headroom receipt")
                    raw, receipt = h["unity"], h["attenuated"]
                    expected_clips = 0 if notes == 414 else (658 if tone == "classic" else 252)
                    require(raw["clipped_samples"] == expected_clips
                            and raw["sample_exact_seek"] is True
                            and all(raw[k] == receipt[k] for k in
                                    ("notes","routes","ports","split_programs","frames","seek_probes",
                                     "shortened_tails","shortened_held_layers")),
                            "Unity control or render plan differs")
                    require(receipt["peak"] <= 29491
                            and (h["gain"] == 1 and raw == receipt if notes == 414
                                 else h["gain"] < 1), "Headroom did not preserve quiet/control gain")
                    row.update(unity_receipt=raw, gain=h["gain"])
                require(receipt["schema"]=="pianino-archive-audition-v1"
                        and receipt["notes"]==notes and receipt["routes"]==3
                        and receipt["split_programs"]==1
                        and receipt["sample_exact_seek"] is True
                        and receipt["physical_accepted"] is False
                        and type(receipt["nonzero_samples"]) is int and receipt["nonzero_samples"]>0,
                        "Unexpected archive render receipt")
                for key in ("clipped_samples", "shortened_tails", "shortened_held_layers"):
                    require(type(receipt[key]) is int and receipt[key]>=0, "Invalid render counter")
                row.update(receipt=receipt,route_render_pass=True)
            reports.append(row)
        require(ev.digest(midi)==checksum, "Archive changed during read-only probe")
    require(ev.digest(bank)==BANK_SHA,"Stock bank changed during probe")
    result=dict(schema="pianino-fifo-stock-playback-v1",probe_sha256=ev.digest(probe),
                bank_sha256=BANK_SHA,portable_sha256=PORTABLE_SHA,results=reports,
                explicit_static_headroom=headroom,
                all_render_pass=all(r["route_render_pass"] for r in reports),
                no_clipping_or_held_shortening=all(r["receipt"] is not None
                    and r["receipt"]["clipped_samples"]==0
                    and r["receipt"]["shortened_held_layers"]==0 for r in reports),
                physical_accepted=False,external_player_accepted=False,
                production_default_changed=False,release_accepted=False)
    ev.write_json(evidence/"result.json",result)
    print("FIFO_STOCK_PLAYBACK_RESULT",json.dumps(result),flush=True)
    require(result["all_render_pass"] and result["no_clipping_or_held_shortening"],
            "Archive render gate failed; raw evidence retained")


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("probe","portable","recorded","evidence"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--headroom",action="store_true")
    a=p.parse_args()
    audit(a.probe,a.portable,a.recorded,a.evidence,a.headroom)
