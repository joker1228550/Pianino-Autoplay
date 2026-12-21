#!/usr/bin/env python3
"""Real archive WAV proof: actual bytes, bounded PCM inspection and no overwrite."""
import argparse
from array import array
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

import dettato_eval as ev
import dettato_fifo_recorded as fifo
import dettato_fifo_stock_playback as stock
import dettato_instrument_scope as scope

SCHEMA = "pianino-fifo-archive-export-v1"
EXPECTED = {
    ("musicnet-2382-10206-1244126", "classic"): (1239210, 1, 17576, 2443606),
    ("musicnet-2382-10206-1244126", "expressive"): (1239210, 1, 17576, 2443606),
    ("musicnet-2628-10718-1249246", "classic"): (1263951, .7159042, 29490, 2525810),
    ("musicnet-2628-10718-1249246", "expressive"): (1263951, .76776654, 29490, 2525800),
}
require = ev.require


def inspect_wav(path, frames):
    """Read the canonical RIFF bytes directly, no native receipt trust."""
    require(type(frames) is int and 0 < frames <= 44100*1801, "Invalid frame bound")
    size = frames*4
    require(path.is_file() and not path.is_symlink() and path.stat().st_size == size+44,
            "Wrong stereo WAV size")
    pcm_hash, wave_hash = hashlib.sha256(), hashlib.sha256()
    peak = nonzero = observed = 0
    with path.open("rb") as stream:
        header = stream.read(44)
        expected = (b"RIFF"+struct.pack("<I",size+36)+b"WAVEfmt "
                    +struct.pack("<IHHIIHH",16,1,2,44100,176400,4,16)
                    +b"data"+struct.pack("<I",size))
        require(header==expected,"Noncanonical PCM16 stereo WAV")
        wave_hash.update(header)
        while observed < size:
            raw = stream.read(min(32768,size-observed))
            require(raw and len(raw)%4==0,"Truncated WAV frames")
            observed += len(raw)
            wave_hash.update(raw)
            pcm_hash.update(raw)
            values = array("h")
            values.frombytes(raw)
            if sys.byteorder!="little":
                values.byteswap()
            peak = max(peak,max(map(abs,values)))
            nonzero += sum(v!=0 for v in values)
        require(stream.read(1)==b"","Trailing WAV data")
    require(observed==size and 0 < peak <= 29491 and nonzero>0,"Silent or overloaded WAV")
    return dict(frames=frames,peak=peak,nonzero_samples=nonzero,bytes=size+44,
                sha256=wave_hash.hexdigest(),pcm_sha256=pcm_hash.hexdigest())


def receipt(raw,case,tone):
    parsed = scope.parse_json(raw.decode("utf-8"))
    notes,_ = stock.ARCHIVES[case]
    frames,gain,peak,nonzero = EXPECTED[case,tone]
    expected = dict(schema="pianino-archive-wav-v1",notes=notes,routes=3,ports=1,
                    split_programs=1,frames=frames,gain=gain,peak=peak,nonzero_samples=nonzero,
                    sample_rate=44100,channels=2,bits=16,clipped_samples=0,shortened_tails=0,
                    shortened_held_layers=0,physical_accepted=False)
    require(parsed==expected and all(type(parsed[k]) is int for k in
            ("notes","routes","ports","split_programs","frames","peak","nonzero_samples",
             "sample_rate","channels","bits","clipped_samples","shortened_tails","shortened_held_layers"))
            and type(parsed["gain"]) in (int,float) and parsed["physical_accepted"] is False,
            "Archive export changed prior measured render")
    return parsed


def measure(probe, portable, recorded, evidence, os_name):
    require(os_name in ("windows-2022","ubuntu-24.04"),"Wrong test OS")
    evidence.mkdir()
    require(fifo.inspect(recorded)["all_two_pass"] is True,"Prior archive proof failed")
    probe_sha=ev.digest(probe)
    rows=[]
    with tempfile.TemporaryDirectory(prefix="pianino-wav-",dir=evidence.parent) as folder:
        root=Path(folder)
        bank=root/"bank.bin"
        bank.write_bytes(stock.bank_bytes(portable))
        for (case,tone),(frames,gain,peak,nonzero) in EXPECTED.items():
            label=case+"-"+tone
            midi=recorded/case/"archive.mid"
            checksum=stock.ARCHIVES[case][1]
            require(ev.digest(midi)==checksum,"Changed archive")
            outputs=[]
            for attempt in (1,2):
                path=root/(label+f"-{attempt}.wav")
                command=[str(probe.resolve()),"--archive-export-headroom",tone,
                         str(bank.resolve()),str(midi.resolve()),str(path.resolve())]
                run=subprocess.run(command,capture_output=True,timeout=180,check=False)
                (evidence/(label+f"-{attempt}.stdout.txt")).write_bytes(run.stdout)
                (evidence/(label+f"-{attempt}.stderr.txt")).write_bytes(run.stderr)
                require(run.returncode==0,"Archive export failed: "+label)
                native=receipt(run.stdout,case,tone)
                actual=inspect_wav(path,frames)
                require(actual["peak"]==peak and actual["nonzero_samples"]==nonzero
                        and not path.with_suffix(".wav.partial").exists(),"PCM differs from receipt")
                collision=subprocess.run(command,capture_output=True,timeout=180,check=False)
                (evidence/(label+f"-{attempt}.collision.txt")).write_bytes(collision.stderr)
                require(collision.returncode!=0 and inspect_wav(path,frames)==actual
                        and not path.with_suffix(".wav.partial").exists(),"Existing WAV changed")
                outputs.append(actual)
            require(outputs[0]==outputs[1],"Repeated WAV bytes differ")
            require(ev.digest(midi)==checksum,"Archive mutated")
            rows.append(dict(case=case,tone=tone,archive_sha256=checksum,gain=gain,
                             receipt=native,wav=outputs[0],repeat_byte_exact=True,
                             overwrite_refused=True))
        require(ev.digest(bank)==stock.BANK_SHA and ev.digest(probe)==probe_sha,"Input changed")
    result=dict(schema=SCHEMA,os=os_name,probe_sha256=probe_sha,bank_sha256=stock.BANK_SHA,
                portable_sha256=stock.PORTABLE_SHA,results=rows,all_four_pass=True,
                physical_accepted=False,production_default_changed=False,release_accepted=False)
    ev.write_json(evidence/"result.json",result)
    print("FIFO_ARCHIVE_WAV_PASS",json.dumps(result),flush=True)


def compare(linux,windows,output):
    results=[scope.read_json(path) for path in (linux,windows)]
    for result,os_name in zip(results,("ubuntu-24.04","windows-2022")):
        require(result["schema"]==SCHEMA and result["os"]==os_name
                and result["all_four_pass"] is True and result["bank_sha256"]==stock.BANK_SHA
                and result["physical_accepted"] is False and result["release_accepted"] is False
                and [(r["case"],r["tone"]) for r in result["results"]]==list(EXPECTED),
                "Missing platform proof")
        for row in result["results"]:
            case,tone=row["case"],row["tone"]
            require(row["archive_sha256"]==stock.ARCHIVES[case][1]
                    and row["repeat_byte_exact"] is True and row["overwrite_refused"] is True,
                    "Invalid platform source binding")
            receipt(json.dumps(row["receipt"]).encode(),case,tone)
    rows=[dict(case=a["case"],tone=a["tone"],wave_sha_equal=a["wav"]["sha256"]==b["wav"]["sha256"],
               pcm_sha_equal=a["wav"]["pcm_sha256"]==b["wav"]["pcm_sha256"])
          for a,b in zip(results[0]["results"],results[1]["results"])]
    exact=all(r["wave_sha_equal"] and r["pcm_sha_equal"] for r in rows)
    report=dict(schema="pianino-fifo-archive-wav-parity-v1",results=rows,
                cross_os_byte_equal=exact,physical_accepted=False,release_accepted=False)
    ev.write_json(output,report)
    print("FIFO_ARCHIVE_WAV_PARITY",json.dumps(report),flush=True)
    require(exact,"Cross-OS PCM byte parity differs; retain individual platform proofs")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    sub=parser.add_subparsers(dest="action",required=True)
    p=sub.add_parser("measure")
    for name in ("probe","portable","recorded","evidence"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--os",required=True)
    p=sub.add_parser("compare")
    for name in ("linux","windows","output"):
        p.add_argument("--"+name,type=Path,required=True)
    a=parser.parse_args()
    if a.action=="measure":
        measure(a.probe,a.portable,a.recorded,a.evidence,a.os)
    else:
        compare(a.linux,a.windows,a.output)
