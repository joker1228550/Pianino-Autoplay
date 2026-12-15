"""All 16 front-end arithmetic combinations on the exact common 2382 window."""
import json
import os
from pathlib import Path
import sys
import tempfile

import grouper_pcm as base
from grouper_inputs import ROOT, require, OS

COMMON = "cc44619237c7c088ea061007524021a88706f71fc644121ba182110669c52041"
FRONT = r"""
#[cfg(test)]
pub(super) fn observe_common(pcm:&[f32], stop:&AtomicBool) {
    use std::io::Write;
    struct Policy<const MASK:u8>;
    impl<const M:u8> FrontendMath for Policy<M> {
        fn exp(v:f32)->f32 {
            if M&2 != 0 {portable::portable_exp(v)} else {NativeMath::exp(v)}
        }
        fn denominator(v:f32)->f32 {
            if M&4 != 0 {portable::portable_denominator(v)} else {NativeMath::denominator(v)}
        }
        fn ln(v:f32)->f32 {
            if M&8 != 0 {portable::portable_ln(v)} else {NativeMath::ln(v)}
        }
    }
    fn sha(data:&[f32])->String {
        let raw:Vec<_> = data.iter().flat_map(|v|v.to_le_bytes()).collect();
        pianino_midi::project_file::sha256(&raw).iter().map(|b|format!("{b:02x}")).collect()
    }
    fn one<const M:u8>(plan:&Plan,pcm:&[f32],stop:&AtomicBool,f:&mut std::fs::File) {
        let mut x = if M&1 != 0 {
            plan.compute_validated_with::<portable::AllPortable>(pcm,stop).unwrap()
        } else {plan.compute_validated_with::<NativeMath>(pcm,stop).unwrap()};
        let power = sha(&x.extended_power);
        let logged = sha(&x.log_power);
        let frames = x.frames;
        for row in x.log_power.chunks_exact_mut(frames*BINS) {
            pcen_with::<Policy<M>>(row,frames,stop).unwrap();
        }
        let pcen = sha(&x.log_power);
        for row in x.log_power.chunks_exact_mut(frames*BINS) {
            standardise(row,stop).unwrap();
        }
        let final_hash = sha(&x.log_power);
        if M==0 {
            assert_eq!(sha(plan.compute_grouper(pcm,stop).unwrap().log_power()),final_hash);
        }
        writeln!(f,"{M} {power} {logged} {pcen} {final_hash}").unwrap();
    }
    let plan=Plan::new(&Config::default()).unwrap();
    let mut f=std::fs::File::create_new(std::env::var_os("PN_PCEN_REPORT").unwrap()).unwrap();
    // CALLS
}
"""


def measure(folder, work, evidence, output):
    path = Path("crates/recognition/src/dettato/frontend.rs")
    require(not (folder/path).samefile(ROOT/path), "Scratch only")
    calls = "\n".join(f"one::<{i}>(&plan,pcm,stop,&mut f);" for i in range(16))
    with (folder/path).open("ab") as stream:
        stream.write(FRONT.replace("// CALLS", calls).encode())
    marker = '        println!("PCM_STAGE {name}'
    require(base.TEST.count(marker) == 1, "Unexpected boundary")
    base.TEST = base.TEST.replace(marker, """
        if name == "weights" {
            crate::dettato::frontend::observe_common(&pcm,&stop);
        }
""" + marker)
    with tempfile.TemporaryDirectory(dir=work.parent) as tmp:
        raw = Path(tmp)/"pcen.txt"
        os.environ["PN_PCEN_REPORT"] = str(raw)
        proof = Path(tmp)/"base.json"
        base.measure(folder, work, evidence, proof)
        record = json.loads(proof.read_bytes())
        require(record["values"]["weights"][-1] == COMMON, "Not the common window")
        entries = [line.split() for line in raw.read_text(encoding="ascii").splitlines()]
    require(len(entries) == 16 and all(len(row)==5 and int(row[0])==i
            for i,row in enumerate(entries)), "Incomplete grid")
    record["grid"] = [row[1:] for row in entries]
    if record["side"] == "windows":
        original = json.loads(evidence.read_bytes())["rows"]
        require(entries[0][1] == original["hcqt"][0][1] and
                entries[0][-1] == original["pcen"][0][1], "Full inference boundary not reproduced")
    output.write_text(json.dumps(record, indent=2),encoding="utf-8")


def compare(*paths):
    base.compare(*paths)
    grids = []
    for side,path in zip(OS,paths,strict=True):
        record = json.loads(path.read_bytes())
        grid = record["grid"]
        require(record["side"] == side and record["values"]["weights"][-1] == COMMON and
                len(grid)==16 and all(len(r)==4 and all(len(bytes.fromhex(h))==32 for h in r)
                                     for r in grid), "Invalid grid")
        require(len({r[0] for r in grid}) == 1 and all(r[1] == grid[i%2][1]
                for i,r in enumerate(grid)), "Pre-PCEN inputs changed")
        grids.append(grid)
    equal = {k:[m for m in range(16) if grids[0][m][i]==grids[1][m][i]]
             for i,k in enumerate(("power","initial_log","pcen","standardised"))}
    print("PCEN_GRID", json.dumps(dict(pcm=COMMON, equal=equal, final=grids[0][15][-1],
          full_T18_accepted=False,release_accepted=False),separators=(",",":")))
    require(len(equal["power"])==16 and 0 not in equal["standardised"] and
            15 in equal["standardised"], "Check the common-input controls")


if __name__ == "__main__":
    mode, *args = sys.argv[1:]
    {"measure":measure, "compare":compare}[mode](*(Path(p).resolve() for p in args))
