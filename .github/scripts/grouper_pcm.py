"""Rebuild the real Grouper input from WAV without running a model or exporting audio."""
import json
import os
from pathlib import Path
import subprocess
import sys

from grouper_inputs import OS, PIN, validate, require, ROOT
from grouper_input_review import SOURCE
from dettato_tick_risk_original import digest, FIXED, source_corpus

LOCK = {"linux":"1bd9fb92b28790b3f9346033ae3591a56acd779f16e0ba6b8038d1bf0e8a5bd2","windows":"02baeac57844d52cc8c8abbdfae4378efa024cf0a0e7f24667bbe4d51ab1c369"}

TEST = r"""
#[test]
fn real_grouper_pcm_boundary() {
    use crate::{audio::SourceWav, dettato::{chunks_at_rate, grouper::Audio, resample, tuning_math::Portable}};
    struct Weights;
    impl Math for Weights {
        fn harmonic_weight(i:i32) -> f32 { Portable::harmonic_weight(i) }
    }
    fn sha(x:&[f32]) -> String {
        let raw:Vec<_> = x.iter().flat_map(|v|v.to_le_bytes()).collect();
        pianino_midi::project_file::sha256(&raw).iter().map(|b|format!("{b:02x}")).collect()
    }
    let path = std::path::PathBuf::from(std::env::var_os("PN_PCM_SOURCE").unwrap());
    let len:usize=std::env::var("PN_PCM_WINDOW").unwrap().parse().unwrap();
    let stop = AtomicBool::new(false);
    let mut source = SourceWav::open(&path,&stop).unwrap();
    let rate = source.rate();
    let chunks = chunks_at_rate(source.frames(), rate as usize).unwrap();
    assert_eq!(chunks.len(),2);
    let input = source.read_range(chunks[1].context.clone(), &stop).unwrap();
    let mono = resample::convert(&input,rate as f64,16000.,&stop).unwrap();
    let base = resample::pitched(&input, rate, &stop).unwrap();
    assert_eq!(base.tuning,estimate(&mono,&stop).unwrap());
    println!("PCM_STAGE source {} {}",input.len(),sha(&input));
    println!("PCM_STAGE mono {} {}",mono.len(),sha(&mono));
    for (name, tuning) in [
        ("native",base.tuning),
        ("weights",Plan::<Weights>::new(&stop).unwrap().estimate_validated(&mono,&stop).unwrap()),
        ("portable",Plan::<Portable>::new(&stop).unwrap().estimate_validated(&mono,&stop).unwrap()),
    ] {
        let retuned = if tuning.ratio == 1. { mono.clone() } else {
            resample::convert(&mono,16000.,16000./tuning.ratio,&stop).unwrap()
        };
        if name=="native" { assert_eq!(sha(&base.pcm),sha(&retuned)); }
        let pcm=Audio::new(&retuned,&stop).unwrap().slice(-0.5,len,&stop).unwrap();
        println!("PCM_STAGE {name} {} {} {} {} {} {}",tuning.cents.to_bits(),
                 tuning.strength.to_bits(),tuning.ratio.to_bits(),retuned.len(),sha(&retuned),sha(&pcm));
    }
}
"""


def measure(folder, work, evidence, output):
    side = "windows" if os.name == "nt" else "linux"
    require(digest(evidence) == LOCK[side], "Not the original input report")
    receipt = validate(json.loads(evidence.read_bytes()), side, SOURCE)
    size, expected = receipt["pcm"][0]
    require(size % 4 == 0 and 0 < size <= 408000*4, "Bad window length")
    case, = [c for c in source_corpus(work) if c["id"] == PIN["case"]]
    wav = work / "corpus" / case["file"]
    require(digest(wav) == case["source_sha256"] == FIXED[PIN["case"]][0], "Bad WAV")
    module = Path("crates/recognition/src/dettato")
    for filename in ("tuning.rs", "grouper.rs"):
        path = folder / module / filename
        require(not path.samefile(ROOT / module / filename), "Scratch copy only")
        text = path.read_text(encoding="utf-8")
        if filename == "tuning.rs":
            text += TEST
        else:
            require(text.count("    fn slice(&self, origin:") == 1, "Window accessor changed")
            text = text.replace("    fn slice(&self, origin:", "    pub(super) fn slice(&self, origin:")
        path.write_bytes(text.encode())
    result = subprocess.run(["cargo","test","--release","--frozen","-p","pianino-recognition",
        "--lib","real_grouper_pcm_boundary","--","--nocapture"], cwd=folder, check=True,
        stdout=subprocess.PIPE, env=dict(os.environ, PN_PCM_SOURCE=str(wav), PN_PCM_WINDOW=str(size//4)))
    values = {}
    for line in result.stdout.decode("utf-8").splitlines():
        if "PCM_STAGE " in line:
            key, *row = line.split("PCM_STAGE ")[1].split()
            require(key not in values, "Duplicate observation")
            values[key] = row
    print("PCM_ORIGINAL", side, expected, json.dumps(values), flush=True)
    require(values.keys() == {"source","mono","native","weights","portable"}
            and values["native"][-1] == expected and digest(wav) == case["source_sha256"],
            "The reconstructed window does not match the full original inference")
    output.write_text(json.dumps(dict(commit=os.environ["GITHUB_SHA"], side=side, size=size,
        evidence=LOCK[side], values=values), indent=2), encoding="utf-8")


def compare(*paths):
    tables = []
    for side, path in zip(OS, paths, strict=True):
        data = json.loads(path.read_bytes())
        require(data["side"] == side and data["commit"] == os.environ["GITHUB_SHA"] and
                data["evidence"] == LOCK[side], "Wrong PCM run")
        tables.append(data["values"])
    a,b = tables
    require(a["source"] == b["source"] and a["native"][-1] != b["native"][-1], "Wrong premise")
    results = {k: [x == y for x,y in zip(a[k], b[k], strict=True)] for k in a}
    print("PCM_COMPARISON", json.dumps(dict(equal=results, full_T18_accepted=False,
          release_accepted=False, model_run=False, changed_defaults=False)))


if __name__ == "__main__":
    mode, *args = sys.argv[1:]
    {"measure":measure, "compare":compare}[mode](*(Path(a).resolve() for a in args))
