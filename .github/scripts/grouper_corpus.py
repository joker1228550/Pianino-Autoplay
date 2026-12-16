"""Evaluate the NoteNet scratch host on the two non-development MusicNet excerpts."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from grouper_common import (FIXED, HOST, NEW, OS, PRIOR_CORPUS, TRUTH, decode_tick,
    digest, environment, key, probe, read, require, source_corpus, verify_models)
from dettato_tick_risk_original import PREVIOUS_2628
import dettato_routes
from dettato_frontend_inference_study import quality_nonregression

DURATION = os.environ.get('STUDY') == 'duration'
CASES = (PREVIOUS_2628, NEW[1])


def instrument(folder):
    """Observe only the isolated replay. Reuse its exact little-endian hash writer."""
    from grouper_common import ROOT
    module = Path("crates/recognition/src/dettato/grouper_model.rs")
    path = folder/module
    require(not path.samefile(ROOT/module), "Scratch sources only")
    src = path.read_text("utf-8")
    require("fn vector(tag:" in src and "fn mark(tag:" in src, "Missing research probes")
    for boundary, extra in [
        ("let mut tokens = vec![0.; n * d];", """
        vector("flow_pcm",0,&window.audio);
        mark("flow_notes",0,window.notes.iter().flatten().flat_map(|v| v.to_le_bytes()));
        for (i,row) in window.taps.iter().enumerate() {
            mark("flow_taps",i,row.iter().flatten().flat_map(|v| v.to_le_bytes()));
        }
        let mut flow_row = 0usize;
        let mut evidence_cols = vec![Vec::<f32>::with_capacity(n); 13];
        let mut shadow = Vec::with_capacity(n*d);
        let mut shadow_scratch = Vec::new();"""),
        ("scalars[10] = note[2] / 64. - 1.;",
         """
            vector("flow_scalars",flow_row,&scalars);
            for (column, &sample) in evidence_cols.iter_mut().zip(&scalars) {
                column.push(sample);
            }
            let arg = (note[1]-note[0]).max(0.01);
            evidence_cols[11].push(arg);
            let mut alternate = scalars;
            alternate[0] = f64::from(arg).ln() as f32;
            evidence_cols[12].push(alternate[0]);
            let mut local = token.to_vec();
            self.feat.add(&alternate,&mut local,&mut shadow_scratch,stop)?;
            shadow.extend_from_slice(&local);
            vector("flow_alt_scalars",flow_row,&alternate);
            flow_row+=1;"""),
        ("let features = self.front.compute_grouper(&window.audio, stop)?;", """
        for (i, col) in evidence_cols.iter().enumerate() {
            vector(&format!("flow_column_{i:02}"),0,col);
        }
        vector("flow_alt_features",0,&shadow);
        vector("flow_pitch_features",0,&tokens);
        vector("flow_power",0,features.extended_power());
        vector("flow_pcen",0,features.log_power());"""),
        ("let token = &mut tokens[i * d..(i + 1) * d];", """
                vector("flow_demix",i,demix);
                vector("flow_profile",i,profile);"""),
        ("self.demix.add(demix, token, &mut scratch, stop)?;",
         'vector("flow_after_demix",i,token);'),
        ("self.lane.add(&features, &window.notes, &mut tokens, stop)?;",
         'vector("flow_after_lane",0,&tokens);'),
        ("self.add_taps(window, &mut tokens, stop)?;",
         'vector("flow_after_taps",0,&tokens);'),
        ("block.apply(&mut tokens, &positions, stop)?;",
         'vector(&format!("flow_block_{layer:02}"),0,&tokens);'),
        ("self.inst.apply(&normal, &mut probabilities, stop)?;",
         'vector("flow_logits",out.len(),&probabilities);'),
        ("softmax(&mut probabilities,true)?;", 'vector("flow_class",out.len(),&probabilities);'),
        ("unit(&mut embedding)?;", 'vector("flow_emb",out.len(),&embedding);'),
    ]:
        require(src.count(boundary)==1, "Changed boundary: "+boundary)
        src = src.replace(boundary,boundary+"\n        "+extra)
    for before, extra in [
        ("self.lane.add(&features, &window.notes, &mut tokens, stop)?;",
         'vector("flow_after_profile",0,&tokens);'),
        ("let mark_rows = |tag:", 'vector("flow_norm",0,&tokens);vector("flow_pos",0,&positions);'),
    ]:
        require(src.count(before)==1, "Missing boundary: "+before)
        src = src.replace(before,extra+"\n        "+before)
    if DURATION:
        before = 'vector("flow_alt_scalars",flow_row,&alternate);'
        require(src.count(before)==1, "Alternative logarithm missing")
        src = src.replace(before,before+"\n            scalars[0] = alternate[0];")
    path.write_bytes(src.encode())


STAGES = ("pcm notes taps scalars pitch_features power pcen demix after_demix profile "
          "after_profile after_lane after_taps norm pos").split()
HEADS = ["logits","class","emb"]
COLUMNS = [f"column_{i:02}" for i in range(13)]+["alt_scalars","alt_features"]


def fingerprints(path):
    require(0 < path.stat().st_size < 64<<20, "Bad observation log")
    windows = []
    for line in path.read_text("ascii").splitlines():
        if not line.startswith("flow_"):
            continue
        tag, index, size, sha = line[5:].split()
        if tag == "pcm":
            windows.append({})
        values = windows[-1].setdefault(tag, [])
        require(int(index)==len(values) and int(size)>0 and len(bytes.fromhex(sha))==32,
                "Interrupted stage or invalid digest")
        values.append([int(size),sha])
    require(windows, "No Grouper windows")
    for window in windows:
        blocks = sorted(k for k in window if k.startswith("block_"))
        require(blocks and blocks==[f"block_{i:02}" for i in range(len(blocks))]
                and set(window)==set(STAGES+blocks+HEADS+COLUMNS), "Incomplete flow")
        n = len(window["taps"])
        require(n and all(len(window[k])==n for k in
                ("scalars","demix","after_demix","profile","alt_scalars")), "Wrong input count")
        require(0 < len(window["class"]) <= n and
                all(len(window[k])==len(window["class"]) for k in HEADS), "Wrong output count")
        require(all(len(window[k])==1 and window[k][0][0]==4*n for k in COLUMNS[:13])
                and window["alt_features"][0][0]==window["pitch_features"][0][0],
                "Incomplete isolated scalar calculation")
        for tag, values in window.items():
            window[tag] = [len(values),key(values)]
    return windows


def differences(x,y):
    result = []
    for i,(left,right) in enumerate(zip(x,y,strict=True)):
        require(left.keys()==right.keys(), "Mismatched stages")
        left = {k:v for k,v in left.items() if k not in COLUMNS}
        right = {k:v for k,v in right.items() if k not in COLUMNS}
        blocks = sorted(k for k in left if k.startswith("block_"))
        order = STAGES+blocks+HEADS
        changed = [k for k in order if left[k]!=right[k]]
        result.append(dict(index=i, notes=left["class"][0], changed=changed,
                           linux=key(left), windows=key(right)))
    return result


def measure(host, work, prior, output):
    require(digest(work/"evidence/corpus.json") == PRIOR_CORPUS, "Changed truth")
    control = prior/HOST/"tick-risk.json"
    require(digest(control)==probe.CONTROL["sha256"][HOST+"/tick-risk.json"], "Bad control")
    old = {r["case"]:r for r in read(control)["results"]}
    cases = {r["id"]:r for r in source_corpus(work)}
    models = work/"models"
    weights = verify_models(models)
    report = dict(host=HOST, commit=os.environ["GITHUB_SHA"], binary=digest(host),
                  corpus=PRIOR_CORPUS, full_T18_accepted=False, release_accepted=False,
                  production_engine_changed=False, thresholds_changed=False, cases={}, observations={})
    if DURATION:
        report["duration_experiment"] = "ln-f64-then-f32"
    for name in CASES:
        case, ref = cases[name], old[name]
        sha,rate,frames,historical = FIXED[name]
        wav = work/"corpus"/case["file"]
        require(digest(wav)==sha==case["source_sha256"]==ref["source_sha256"] and
                case["rate"]==rate and case["seconds"]==frames/rate and
                len(case["truth"])==TRUTH[name], "Bad source")
        with tempfile.TemporaryDirectory(dir=work.parent) as tmp:
            p = subprocess.run([host,"--historical-log-route",models,wav],capture_output=True,
                               timeout=1200,env=environment(),cwd=tmp)
            if p.returncode == 0:
                flow = fingerprints(Path(tmp)/'inputs.tsv')
        require(p.returncode==0 and len(p.stdout)<=34<<20 and len(p.stderr)<=8<<20 and
                digest(wav)==sha and digest(host)==report["binary"] and
                verify_models(models)==weights, "Incomplete or modified replay")
        payload = json.loads(p.stdout)
        routes = payload.pop("routing")
        row, risk, _ = decode_tick(json.dumps(payload,allow_nan=False),case)
        baseline = ref["result"]
        summary = dict(source=sha,notes=row["notes"],midi=row["midi_sha256"],
                       historical_exact=row["midi_sha256"]==historical,
                       same_score=row["quality"]==baseline["quality"],
                       quality=key(row["quality"]),routes=key(routes),tick=key(risk),
                       previous_strict=ref["previous_strict_quality_nonregression"],
                       versus_prior_replay=quality_nonregression(baseline["quality"],row["quality"]))
        # Retain only existing group digests and counters, never note events or vectors.
        inputs = [{k:t[k] for k in ("phase","segment","count","lineage",
                                    "onsets","offsets","confidence")}
                  for t in row["trace"][2::3]]
        for route, frame in zip(routes,inputs,strict=True):
            dettato_routes.validate(route, frame["count"])
        report["observations"][name] = dict(inputs=inputs, routes=routes, flow=flow)
        report["cases"][name] = summary
        print("CORPUS_CASE",name,json.dumps(summary),flush=True)
    output.write_text(json.dumps(report,indent=2,allow_nan=False),encoding="utf-8")


def compare(left,right):
    pair = [read(left),read(right)]
    for side,data in zip(OS,pair,strict=True):
        require(data["host"]==side and data["commit"]==os.environ["GITHUB_SHA"] and
                data["corpus"]==PRIOR_CORPUS and list(data["cases"])==list(CASES) and
                data["full_T18_accepted"] is data["release_accepted"] is
                data["production_engine_changed"] is data["thresholds_changed"] is False,
                "Unexpected provenance")
    # Evaluate both excerpts before applying either acceptance gate.
    # Compare to the already reviewed run, so a new compiler or changed
    # numerical branch cannot silently replace the original observation.
    baseline = read(Path(__file__).resolve().parents[2] /
                    "rust/progress/Studio-3187-20261216-corpus.json")
    require(baseline["run"]==49683184381 and baseline["full_T18_accepted"] is False,
            "Wrong baseline")
    for side,data in zip(OS,pair,strict=True):
        if DURATION:
            original = read(Path("original")/side/"demix.json")
            require(original["commit"]=="6e293471a4dd77b6a5be1b42ba93128163234218"
                    and original["host"]==side and original["cases"]==baseline[side]
                    and data["duration_experiment"]=="ln-f64-then-f32", "Wrong original")
            for name in CASES:
                old,new = (r["observations"][name] for r in (original,data))
                require(old["inputs"]==new["inputs"],"Upstream notes changed")
                for a,b in zip(old["flow"],new["flow"],strict=True):
                    require(all(a[k]==b[k] for k in COLUMNS+["pcm","notes","taps",
                            "scalars","power","pcen","demix","profile"])
                            and b["pitch_features"]==a["alt_features"], "Changed inputs")
                result = dict(flow=differences(old["flow"],new["flow"]),
                              changed=[k for k in baseline[side][name]
                                       if data["cases"][name][k]!=baseline[side][name][k]])
                print("DURATION_RESULT",side,name,json.dumps(result,separators=(",",":")),flush=True)
        else:
            require(data["cases"]==baseline[side], "Changed scratch replay: "+side)
    pinned = read(Path(__file__).resolve().parents[2]/"rust/progress/Studio-3187-20261216-flow.json")
    require(pinned["run"]==49697363856 and pinned["full_T18_accepted"] is False,
            "Missing original flow")
    for name in CASES:
        x,y = [v["observations"][name] for v in pair]
        for v,details in zip(pair,(x,y),strict=True):
            require(key(details["routes"])==v["cases"][name]["routes"]
                    and len(details["routes"])==2, "Wrong route digest or segment count")
        delta_flow = differences(x["flow"],y["flow"])
        require(len(delta_flow)==sum(len(t["windows"]) for t in x["routes"]),
                "Different number of inference windows")
        if not DURATION:
            require(delta_flow==pinned["cases"][name], "Extra computation changed actual inference")
        cols = []
        for a,b in zip(x["flow"],y["flow"],strict=True):
            left,right = ({k:window[k] for k in COLUMNS} for window in (a,b))
            cols.append(dict(changed=[k for k in COLUMNS if left[k]!=right[k]],
                             linux=key(left),windows=key(right),
                             native_equals_alt=[w["alt_features"]==w["pitch_features"] for w in (a,b)]))
        print("COLUMN_RESULT",name,json.dumps(cols,separators=(",",":")),flush=True)
        print("FLOW_RESULT", name, json.dumps(delta_flow,separators=(",",":")),flush=True)
        segments = []
        for a,b,first,second in zip(x["routes"],y["routes"],x["inputs"],y["inputs"],strict=True):
            delta = dettato_routes.compare(a,b,first,second)
            delta["identical_group_tables"] = a["groups"] == b["groups"]
            delta["identical_render_counts"] = all(a[k]==b[k] for k in ("rendered","duplicates","gm42"))
            segments.append({k:v for k,v in delta.items() if not k.startswith("groups_")})
        print("SCRATCH_ROUTE", name, json.dumps(segments,separators=(",",":")),flush=True)
    for name in CASES:
        a,b = [v["cases"][name] for v in pair]
        equal = {k:a[k]==b[k] for k in ("source","notes","midi","quality","routes","tick")}
        print("CORPUS_CROSS_OS",name,json.dumps(equal),flush=True)
    for name in CASES:
        a,b = [v["cases"][name] for v in pair]
        equal = {k:a[k]==b[k] for k in ("source","notes","midi","quality","routes","tick")}
        require(a["source"]==FIXED[name][0] and a["midi"]==FIXED[name][3] and
                all(equal[k] for k in ("source","notes","midi","quality","tick")) and
                all(r["historical_exact"] and r["same_score"] and r["versus_prior_replay"]
                    for r in (a,b)), "Changed historical result: "+name)
        require(a["previous_strict"] is True and b["previous_strict"] is (name!=PREVIOUS_2628),
                "Unexpected prior regression status")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"instrument":instrument,"measure":measure,"compare":compare}[mode](*(Path(p).resolve() for p in args))
