"""Use the archived first-window state to test a one-step spectral substitution."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import json

from grouper_common import digest, environment, verify_models
from original_power import NAME, ROOT, HOST, require, key, read


def instrument(folder):
    module=folder/"crates/recognition/src/dettato"
    def edit(name,at,after):
        path=module/name
        src=path.read_text("utf-8")
        require(not path.samefile(ROOT/"rust"/path.relative_to(folder)) and src.count(at)==1,
                "wrong isolated boundary "+name)
        path.write_bytes(src.replace(at,at+"\n"+after).encode())

    edit("frontend.rs","impl Features {", """
    pub(super) fn replace_probe_cell(&mut self, index:usize, replacement:f32) {
        assert!(replacement.is_finite() && replacement>=0.);
        self.extended_power[index]=replacement;
    }""")
    edit("grouper_audio.rs","let share = (shares[h] / denom).min(1.);", """
                    if variant==3 {
                        use std::sync::Once;
                        static FIRST: Once = Once::new();
                        let offset=t*f.bins+bin;
                        FIRST.call_once(||std::fs::write("positive.idx",offset.to_string()).unwrap());
                        if offset==35600 {
                            eprintln!("CELL_READ {i} {h} {k}");
                        }
                    }""")
    edit("grouper_model.rs",'vector("flow_after_profile",0,&tokens);', """
        assert_eq!(window.notes.len(),345);
        let mut probe_features=features;
        let control:usize=std::fs::read_to_string("positive.idx").unwrap().parse().unwrap();
        let before=probe_features.extended_power()[35600];
        assert!(before.is_finite() && before>0.);
        let bits=before.to_bits();
        let foreign=f32::from_bits(if cfg!(windows) {bits+1} else {bits-1});
        for (name,cell,replacement) in [
            ("same",35600,before), ("foreign",35600,foreign),
            ("stress",35600,1e8), ("positive",control,1e8)
        ] {
            probe_features.replace_probe_cell(35600,before);
            probe_features.replace_probe_cell(cell,replacement);
            vector(&format!("test_{name}_power"),0,probe_features.extended_power());
            grouper_audio::readers(3,&probe_features,&window.notes,&self.prior,
                self.cfg.sustain,stop,|i,demix,profile| {
                    vector(&format!("test_{name}_demix"),i,demix);
                    vector(&format!("test_{name}_profile"),i,profile);
                    Ok(())
                })?;
        }
        // Explicit sentinel. Do not execute the remainder of the classifier.
        std::process::exit(42);
        let features=probe_features;
""")


def measure(exe):
    tmp=Path(os.environ["RUNNER_TEMP"])
    work=tmp/"musicnet-eval"
    archive=read(ROOT/"rust/progress/Studio-3187-20261216-duration.json")
    raw=read(tmp/"prior-power/demix.json")
    require(raw["commit"]==archive["commit"] and raw["host"]==HOST,"wrong previous run")
    flow=raw["observations"][NAME]["flow"][0]
    omit={f"column_{i:02}" for i in range(13)} | {"alt_scalars","alt_features"}
    require(key({k:v for k,v in flow.items() if k not in omit})==
            archive["cross_os"][NAME][0][HOST],"different flow")
    sha=archive[HOST][NAME]["result"]["source"]
    wav,=[p for p in (work/"corpus").rglob("*.wav") if digest(p)==sha]
    models=work/"models"
    weights=verify_models(models)
    with tempfile.TemporaryDirectory(dir=tmp) as cwd:
        proc=subprocess.run([exe,"--historical-log-route",models,wav],cwd=cwd,env=environment(),
                            capture_output=True,timeout=900)
        if proc.returncode!=42:
            raise ValueError((proc.returncode,proc.stderr[-420:]))
        control=int((Path(cwd)/"positive.idx").read_text("ascii"))
        rows=(Path(cwd)/"inputs.tsv").read_text("ascii").splitlines()
    require(weights==verify_models(models) and digest(wav)==sha,"changed inputs")
    hits=[line for line in proc.stderr.splitlines() if line.startswith(b"CELL_READ ")]
    groups={}
    for line in rows:
        if line.startswith(("flow_","test_")):
            tag,i,n,h=line.split()
            seq=groups.setdefault(tag,[])
            require(int(i)==len(seq) and int(n)>0 and len(bytes.fromhex(h))==32,"bad stream")
            seq.append([int(n),h])
    checks="pcm notes taps power pcen pitch_features demix profile after_demix after_profile".split()
    for tag in checks:
        seq=groups["flow_"+tag]
        require([len(seq),key(seq)]==flow[tag],"changed "+tag)
    result={}
    spectrum=read(ROOT/"rust/progress/Studio-3187-20261216-I-power.json")
    for mode in ("same","foreign","stress","positive"):
        power=groups["test_"+mode+"_power"]
        if mode in ("same","foreign"):
            side=HOST if mode=="same" else ("linux" if HOST=="windows" else "windows")
            require(power==[spectrum[side]["stock_2048_bands"]],"wrong substituted power")
        else:
            require(power!=groups["flow_power"],"missing intervention")
        altered={}
        for part in ("demix","profile"):
            base=groups["flow_"+part]
            seq=groups["test_"+mode+"_"+part]
            require(len(base)==len(seq)==345,"note count")
            altered[part]=sum(x!=y for x,y in zip(base,seq))
        result[mode]=altered
    require(result["positive"]["demix"]>0 and result["same"]["demix"]==0
            and all(r["profile"]==0 for r in result.values()) and len(hits)%5==0,"control failed")
    print("CELL_RESULT",json.dumps(dict(host=HOST,source=sha,window=0,cell=35600,notes=345,
          commit=os.environ["GITHUB_SHA"],matched=checks,reads=len(hits)//5,positive=control,
          changes=result,full_T18_accepted=False,release_accepted=False)),flush=True)


if __name__=="__main__":
    {"instrument":instrument,"measure":measure}[sys.argv[1]](Path(sys.argv[2]).resolve())
