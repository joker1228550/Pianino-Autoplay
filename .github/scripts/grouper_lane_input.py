"""Trace both tuning segments with the real scheduler. No neural inference."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

from grouper_common import ROOT, read, FIXED, NEW, digest, source_corpus, require, OS, WEIGHTS
from grouper_layers import PROBE
from dettato_eval import pinned_files, fetch_file

TEST = r"""
#[test]
fn original_lane_input() {
    use crate::{audio::SourceWav, dettato::{chunks_at_rate, frontend, resample,
        transcriber, tuning_math::Portable}};
    struct Locked;
    impl Math for Locked {
        fn harmonic_weight(i:i32) -> f32 { f32::from_bits(WEIGHT_BITS[i as usize]) }
    }
    struct Wide;
    impl Math for Wide {
        fn harmonic_weight(i:i32) -> f32 { Locked::harmonic_weight(i) }
        fn sin_cos(x:f64)->(f64,f64) { Portable::sin_cos(x) }
        fn cos(x:f64)->f64 { Portable::cos(x) }
        fn log2(x:f64)->f64 { Portable::log2(x) }
        fn pow2(x:f64)->f64 { Portable::pow2(x) }
        fn atan2(y:f64,x:f64)->f64 { Portable::atan2(y,x) }
        fn hypot(x:f64,y:f64)->f64 { Portable::hypot(x,y) }
    }
    let file = |key| std::path::PathBuf::from(std::env::var_os(key).unwrap());
    let cfg = frontend::Config::from_json(&std::fs::read(file("CONFIG")).unwrap()).unwrap();
    let mut front = frontend::Plan::new(&cfg).unwrap();
    front.select_portable_research();
    let stop = AtomicBool::new(false);
    let mut wav = SourceWav::open(&file("SOURCE_WAV"),&stop).unwrap();
    let rate = wav.rate();
    let chunks = chunks_at_rate(wav.frames(),rate as usize).unwrap();
    assert_eq!(chunks.len(),2);
    for chunk in chunks {
        let src = wav.read_range(chunk.context.clone(),&stop).unwrap();
        let mono = resample::convert(&src, rate as f64, 16000., &stop).unwrap();
        layer_digest("source",&src);
        layer_digest("mono",&mono);
        for (name,t) in [
            ("locked",Plan::<Locked>::new(&stop).unwrap().estimate_validated(&mono,&stop).unwrap()),
            ("wide",Plan::<Wide>::new(&stop).unwrap().estimate_validated(&mono,&stop).unwrap()),
        ] {
            println!("PLAN {name} {} {} {}",t.cents.to_bits(),t.strength.to_bits(),t.ratio.to_bits());
            let pcm = if t.ratio == 1. { mono.clone() } else {
                resample::convert(&mono,16000.,16000./t.ratio,&stop).unwrap()
            };
            layer_digest("retuned",&pcm);
            transcriber::average(&pcm,&stop,|start,window,output| {
                let features = front.compute(window,&stop)?;
                layer_digest(&format!("pcm_{start}"),window);
                layer_digest("power",features.extended_power());
                layer_digest("log",features.log_power());
                for row in output { for value in row.as_flattened_mut() { *value = 0.; } }
                Ok(())
            }).unwrap();
        }
    }
}
"""


def measure(folder,work,prior,target):
    side = OS[int(os.name=="nt")]
    case, = [x for x in source_corpus(work) if x["id"] == NEW[0]]
    wav = work/"corpus"/case["file"]
    require(digest(wav) == FIXED[NEW[0]][0] == case["source_sha256"],"Wrong source")
    model,rev,name,size,checksum = next(pinned_files())
    require((model,name)==("dettato","config.json"), "Config moved")
    cfg = folder/name
    fetch_file(f"https://huggingface.co/kobimusic/{model}/resolve/{rev}/{name}", cfg,size,checksum)
    module = Path("crates/recognition/src/dettato/tuning.rs")
    src = folder/module
    require(not src.samefile(ROOT/module), "Scratch builds only")
    log = PROBE.split("    let mut f =")[0].replace("use std::io::Write;","")
    log += '    println!("ROW {name} {} {sha}",values.len());\n}\n'
    src.write_bytes((src.read_text("utf-8")+log+TEST.replace("WEIGHT_BITS",str(WEIGHTS["linux"]))).encode())
    job = subprocess.run(["cargo","test","--frozen","--release","-p","pianino-recognition",
                          "--features","frontend-research","--lib","original_lane_input","--","--nocapture"],
                         cwd=folder,env=dict(os.environ,SOURCE_WAV=str(wav),CONFIG=str(cfg)),
                         check=True,stdout=subprocess.PIPE)
    rows = iter(job.stdout.decode().splitlines())
    def take(tag):
        line = next(line for line in rows if line.startswith(("ROW ","PLAN ")))
        kind,k,*v = line.split()
        require(k==tag, "Unexpected input stage")
        if kind=="PLAN":
            return [int(x) for x in v]
        return [int(v[0]),v[1]]
    archive = read(prior/"common.json")
    pinned = read(ROOT/"progress/Studio-3187-20261216-layers.json")
    raw = json.dumps(archive["windows"],separators=(",",":")).encode()
    require(archive["host"]==side and hashlib.sha256(raw).hexdigest()==pinned["hashes"][side],
            "Wrong previous inference")
    segments = []
    for offset,count in ((0,13),(13,11)):
        s = dict(source=take("source"),mono=take("mono"))
        for mode in ("locked","wide"):
            t = dict(bits=take(mode),retuned=take("retuned"),windows=[])
            for i in range(count):
                row = dict(pcm=take(f"pcm_{i*32000}"),power=take("power"),log=take("log"))
                if mode=="locked":
                    control = archive["windows"][offset+i]["stages"]
                    require(all(row[k]==control[k] for k in row),"Does not reproduce original window")
                t["windows"].append(row)
            s[mode] = t
        segments.append(s)
    require(digest(wav)==FIXED[NEW[0]][0] and digest(cfg)==checksum,"Changed source")
    target.write_text(json.dumps(dict(commit=os.environ["GITHUB_SHA"],side=side,segments=segments)),
                      encoding="utf-8")


def compare(left,right):
    a,b = [read(p) for p in (left,right)]
    require([a["side"],b["side"]]==list(OS) and a["commit"]==b["commit"]==os.environ["GITHUB_SHA"],
            "Wrong builds")
    results = []
    for x,y in zip(a["segments"],b["segments"],strict=True):
        row = {k:x[k]==y[k] for k in ("source","mono")}
        for mode in ("locked","wide"):
            u,v = x[mode],y[mode]
            row[mode] = dict(bits=[u["bits"],v["bits"]],retuned=u["retuned"]==v["retuned"],
                             different={k:[i for i,(l,r) in enumerate(zip(u["windows"],v["windows"],strict=True))
                                           if l[k]!=r[k]] for k in ("pcm","power","log")})
        results.append(row)
    print("LANE_INPUT_RESULT",json.dumps(dict(commit=a["commit"],segments=results,
          full_T18_accepted=False,release_accepted=False,production_engine_changed=False,
          thresholds_changed=False),separators=(",",":")),flush=True)
    require(all(r["source"] and r["mono"] and r["wide"]["retuned"] and
                not r["wide"]["different"]["log"] for r in results), "Tuning alone is insufficient")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"measure":measure,"compare":compare}[mode](*(Path(a).resolve() for a in args))
