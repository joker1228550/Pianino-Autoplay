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
from dettato_frontend_inference_study import quality_nonregression

CASES = (PREVIOUS_2628, NEW[1])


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
                  production_engine_changed=False, thresholds_changed=False, cases={})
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
    for name in CASES:
        a,b = [v["cases"][name] for v in pair]
        equal = {k:a[k]==b[k] for k in ("source","notes","midi","quality","routes","tick")}
        print("CORPUS_CROSS_OS",name,json.dumps(equal),flush=True)
        require(a["source"]==FIXED[name][0] and a["midi"]==FIXED[name][3] and
                all(equal[k] for k in ("source","notes","midi","quality","tick")) and
                all(r["historical_exact"] and r["same_score"] and r["versus_prior_replay"]
                    for r in (a,b)), "Changed historical result: "+name)
        require(a["previous_strict"] is True and b["previous_strict"] is (name!=PREVIOUS_2628),
                "Unexpected prior regression status")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"measure":measure,"compare":compare}[mode](*(Path(p).resolve() for p in args))
