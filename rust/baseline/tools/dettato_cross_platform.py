"""Compare exact cross-platform receipts without weakening historical MIDI gates.

The frontend probe is explicitly read-only and uses unpadded source contexts.
MIDI fingerprints retain only aggregate hashes of exact note-event projections,
not source audio, individual notes, model weights or executable contents.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import struct
import subprocess
import tempfile
import wave

from dettato_eval import digest, exact_config_matches, require
from dettato_corpus import write_json
from dettato_policy_audit import KNOWN
from dettato_recording_summary import SHA, read
import dettato_segment_trace as segment_trace

SMOKE_SOURCE = "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30"
SMOKE_MIDI = "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a"
REAL_CASE = "musicnet-2628-10718-1249246"
REAL_SOURCE = "1c95c433cba47e4ead7719871c3875fc83c02e728efca665026eb4d2c9fdb45e"
STAGES = (
    ("source", ("source_pcm",)),
    ("resample", ("mono_pcm", "mono_frames")),
    ("tuning", ("tuning_bits",)),
    ("retune", ("retuned_pcm", "retuned_frames")),
    ("lane_frontend", ("lane_shape", "lane_power", "lane_log")),
    ("grouper_frontend", ("grouper_shape", "grouper_power", "grouper_log")),
)
FIELDS = ("onset", "offset", "pitch", "program", "drum", "velocity")


def fingerprint(value):
    return hashlib.sha256(json.dumps(value, separators=(",", ":"),
                                    allow_nan=False, sort_keys=True).encode("ascii")).hexdigest()


def midi_fingerprints(clock):
    """Distinguish changed event fields, routing and exact MIDI bytes.

    Omitted-field projections are sorted multisets, preserving duplicates.
    Equal projection does not establish unique one-to-one note identity.
    """
    require(type(clock["end_tick"]) is int and 0 < clock["end_tick"] <= 1800*9600
            and clock["ppq"] == 4800 and clock["tempo_us"] == 500000,
            "Wrong canonical MIDI clock")
    notes = clock["notes"]
    require(isinstance(notes, list) and 1 <= len(notes) <= 200000, "Invalid MIDI notes")
    rows = []
    for n in notes:
        on, off = round(n["on"]*9600), round(n["off"]*9600)
        require(0 <= on < off <= clock["end_tick"]
                and abs(n["on"]*9600-on) < 1e-6 and abs(n["off"]*9600-off) < 1e-6
                and type(n["pitch"]) is int and 0 <= n["pitch"] < 128
                and type(n["program"]) is int and 0 <= n["program"] < 128
                and type(n["drum"]) is bool
                and type(n["velocity"]) is int and 1 <= n["velocity"] <= 127,
                "Invalid canonical note")
        rows.append((on, off, n["pitch"], n["program"], int(n["drum"]), n["velocity"]))
    return dict(notes=len(rows), end_tick=clock["end_tick"],
                all_events=fingerprint(sorted(rows)),
                routing=fingerprint(clock["tracks"]),
                without={field:fingerprint(sorted(r[:i]+r[i+1:] for r in rows))
                         for i,field in enumerate(FIELDS)},
                marginal={field:fingerprint(sorted(r[i] for r in rows))
                          for i,field in enumerate(FIELDS)})


def valid_sha(value):
    return isinstance(value, str) and SHA.fullmatch(value) is not None


def float_bits(value):
    require(isinstance(value, str) and len(value) == 16
            and all(c in "0123456789abcdef" for c in value), "Invalid tuning bits")
    out = struct.unpack(">d", bytes.fromhex(value))[0]
    require(math.isfinite(out), "Nonfinite tuning")
    return out


def validate_frontend(proof, frames, rate, pinned):
    require(proof["schema"] == "pianino-dettato-frontend-proof-v1"
            and type(frames) is int and type(rate) is int and 8000 <= rate <= 192000
            and rate//10 <= frames <= 32*rate
            and proof["source_frames"] == frames and proof["source_rate"] == rate
            and proof["config"] == ("pinned-lanenet-context" if pinned else "default-context")
            and proof["inference"] is False and proof["writes"] is False,
            "Wrong frontend proof envelope")
    chunks = [(start,min(start+16*rate,frames)) for start in range(0,frames,16*rate)]
    rows = proof["contexts"]
    require(isinstance(rows,list) and len(rows) == len(chunks), "Incomplete frontend proof")
    keys = {"core","context"} | {key for _,fields in STAGES for key in fields}
    for row,(start,end) in zip(rows,chunks):
        left,right = max(0,start-4*rate),min(frames,end+4*rate)
        require(set(row) == keys and row["core"] == [start,end]
                and row["context"] == [left,right], "Wrong source context geometry")
        for key in ("source_pcm","mono_pcm","retuned_pcm","lane_log","lane_power",
                    "grouper_log","grouper_power"):
            require(valid_sha(row[key]),"Invalid stage hash: "+key)
        require(type(row["mono_frames"]) is int and
                row["mono_frames"] == round((right-left)*16000/rate), "Wrong resampled clock")
        require(isinstance(row["tuning_bits"],list) and len(row["tuning_bits"]) == 4,
                "Invalid tuning receipt")
        cents,strength,shift,ratio = map(float_bits,row["tuning_bits"])
        require(abs(cents) <= 50.000001 and 0 <= strength <= 1.000001
                and shift == (-cents if abs(cents) >= 10 and strength >= .12 else 0)
                and .9 <= ratio <= 1.1 and (shift != 0 or ratio == 1.0),
                "Wrong tuning policy receipt")
        require(type(row["retuned_frames"]) is int
                and row["retuned_frames"] == round(row["mono_frames"]*(16000/ratio)/16000),
                "Wrong retuned clock")
        if rate == 16000:
            require(row["source_pcm"] == row["mono_pcm"], "Equal-rate PCM changed")
        if ratio == 1.0:
            require(row["mono_pcm"] == row["retuned_pcm"], "Inactive retuning changed PCM")
        for field in ("lane_shape","grouper_shape"):
            shape = row[field]
            require(isinstance(shape,list) and len(shape) == 3
                    and all(type(n) is int and n > 0 for n in shape)
                    and shape[0] <= 16 and shape[1] == row["retuned_frames"]//160
                    and 288 <= shape[2] <= 600,"Wrong frontend map shape")
    return proof


def frontend_probe(host, wav, source_sha, models=None, env=None):
    require(valid_sha(source_sha) and digest(wav) == source_sha, "Input SHA differs")
    with wave.open(str(wav),"rb") as stream:
        frames,rate = stream.getnframes(),stream.getframerate()
        require(stream.getsampwidth() == 2 and stream.getnchannels() in (1,2),
                "Expected staged PCM16 input")
    argv = [str(host),"--dettato-frontend-proof",str(wav)]
    if models is not None:
        argv.append(str(models))
    result = subprocess.run(argv,env=env,capture_output=True,text=True,encoding="utf-8",
                            timeout=180,check=False)
    require(result.returncode == 0, "Frontend proof failed: "+result.stderr[-500:])
    proof = validate_frontend(json.loads(result.stdout),frames,rate,models is not None)
    require(digest(wav) == source_sha, "Input changed during frontend proof")
    return dict(source_sha256=source_sha,proof=proof)


def compare_frontends(a,b):
    require(a["source_sha256"] == b["source_sha256"] and valid_sha(a["source_sha256"]),
            "Different source for frontend comparison")
    left,right = a["proof"],b["proof"]
    require(left["config"] == right["config"] and left["source_rate"] == right["source_rate"]
            and left["source_frames"] == right["source_frames"], "Different frontend configuration")
    for p in (left,right):
        validate_frontend(p,left["source_frames"],left["source_rate"],
                          left["config"] == "pinned-lanenet-context")
    rows = []
    for x,y in zip(left["contexts"],right["contexts"]):
        stages = [dict(stage=name,changed=[k for k in keys if x[k] != y[k]])
                  for name,keys in STAGES]
        changes = [r for r in stages if r["changed"]]
        rows.append(dict(core=x["core"],context=x["context"],exact=not changes,
                         first_different_stage=changes[0]["stage"] if changes else None,
                         differing_stages=changes))
    return dict(exact=all(r["exact"] for r in rows),contexts=rows,
                scope="unpadded-context-frontend-not-neural-trace")


def checked_host(report):
    require(report["schema"] in ("pianino-dettato-host-build-comparison-v1",
                                 "pianino-dettato-host-build-comparison-v2")
            and report["complete"] is True and report["promoted"] is False
            and report["production_dispatch_changed"] is False
            and report["release_accepted"] is False, "Wrong host comparison receipt")
    require(set(report["builds"]) == {"generic","avx2-no-fma"}
            and all(valid_sha(v) for v in report["builds"].values())
            and len(set(report["builds"].values())) == 2,"Invalid build identities")
    rows = report["results"]
    require(isinstance(rows,list) and len(rows) == 2
            and {r["case"] for r in rows} == {"pitched-smoke",REAL_CASE},
            "Unexpected fixed comparison cohort")
    strict_trace = report["schema"] == "pianino-dettato-host-build-comparison-v2"
    if strict_trace:
        require(report.get("trace_scope")=="diagnostic-native-output-bound"
                and report.get("trace_complete") is True and report.get("trace_errors")=={}
                and set(report["trace_builds"])=={"generic","avx2-no-fma"}
                and all(valid_sha(value) for value in report["trace_builds"].values())
                and len(set(report["trace_builds"].values()))==2,
                "Missing native diagnostic executable identities")
    for row in rows:
        expected_source = SMOKE_SOURCE if row["case"] == "pitched-smoke" else REAL_SOURCE
        expected = SMOKE_MIDI if row["case"] == "pitched-smoke" else KNOWN[REAL_SOURCE][0]
        require(row["source_sha256"] == expected_source
                and set(row["builds"]) == {"generic","avx2-no-fma"}, "Unknown fixed source")
        for label,build in row["builds"].items():
            require(valid_sha(build["midi_sha256"])
                    and build["historical_midi_exact"] is (build["midi_sha256"] == expected)
                    and build["status"]["status"] == "completed"
                    and build["status"]["engine"] == "dettato-native",
                    "Invalid historical host receipt")
            if strict_trace:
                require(valid_sha(build["trace_sha256"]), "Missing actual pre-MIDI trace")
                if row["case"] == "pitched-smoke":
                    require(build.get("trace_kind") == "raw-single-context-v1"
                            and build.get("trace_summary") is None, "Wrong short trace protocol")
                else:
                    require(build.get("trace_kind") == "diagnostic-native-output-bound-v1",
                            "Wrong multi-segment trace protocol")
                    execution=build["trace_execution"]
                    require(execution["host_sha256"]==report["trace_builds"][label]
                            and execution["source_sha256"]==row["source_sha256"]
                            and execution["command"]=="--native"
                            and execution["feature"]=="frontend-research"
                            and type(execution["exit_code"]) is int and execution["exit_code"]==0
                            and execution["timeout"] is False
                            and type(execution["wall_seconds"]) in (int,float)
                            and math.isfinite(execution["wall_seconds"]) and execution["wall_seconds"]>0
                            and execution["ordinary_intermediate_bits_proven"] is False,
                            "Trace was not bound to the native diagnostic build and source")
                    trace = segment_trace.bind_research(build["trace_research"], build)
                    require(trace["source_rate"] == 44100 and trace["source_frames"] == 1238528
                            and trace==build["trace_summary"]
                            and segment_trace.identity(trace) == build["trace_sha256"],
                            "Native trace hash or source differs")
        a,b = (row["builds"][key] for key in ("generic","avx2-no-fma"))
        checks = row["comparison"]["checks"]
        calculated = dict(exact_status=a["status"] == b["status"],
            exact_midi=a["midi_sha256"] == b["midi_sha256"],
            exact_config=exact_config_matches(a["diagnostics"],b["diagnostics"],{}),
            exact_segments=a["diagnostics"]["segment_receipts"] == b["diagnostics"]["segment_receipts"],
            exact_stitch=a["diagnostics"]["stitch_receipt"] == b["diagnostics"]["stitch_receipt"],
            exact_trace=a["trace_sha256"] == b["trace_sha256"] and (
                not strict_trace or valid_sha(a["trace_sha256"])),
            historical_midi_exact=a["historical_midi_exact"] and b["historical_midi_exact"])
        require(set(checks) == set(calculated) and all(checks[k] is v for k,v in calculated.items())
                and row["comparison"]["exact"] is all(calculated.values()),
                "Contradictory host gate")
        if strict_trace:
            ordinary=calculated["exact_trace"] and all(
                build["trace_kind"]=="raw-single-context-v1" for build in (a,b))
            diagnostic=calculated["exact_trace"] and all(
                build["trace_kind"]=="diagnostic-native-output-bound-v1" for build in (a,b))
            require(row["comparison"]["full_pre_midi_trace_verified"] is ordinary
                    and row["comparison"]["diagnostic_pre_midi_trace_verified"] is diagnostic,
                    "Diagnostic trace cannot stand in for ordinary intermediate bits")
    return {r["case"]:r for r in rows}


def checked_fingerprints(build, case):
    f=build["midi_fingerprints"]
    require(set(f)=={"notes","end_tick","all_events","routing","without","marginal"}
            and type(f["notes"]) is int and f["notes"]==build["status"]["notes"]
            and type(f["end_tick"]) is int
            and f["end_tick"]==(14400 if case=="pitched-smoke" else 269612)
            and valid_sha(f["all_events"]) and valid_sha(f["routing"]),
            "Invalid exact MIDI fingerprint")
    for key in ("without","marginal"):
        require(set(f[key])==set(FIELDS) and all(valid_sha(x) for x in f[key].values()),
                "Incomplete exact event projections")
    return f


def verify_instrumented(report, cases):
    for name,row in cases.items():
        a,b=(checked_fingerprints(row["builds"][k],name) for k in ("generic","avx2-no-fma"))
        if row["comparison"]["checks"]["exact_midi"]:
            require(a==b,"Identical MIDI bytes have different fingerprints")
    require(set(report["frontend_proofs"])=={REAL_CASE}
            and report["frontend_complete"] is True,"Missing real frontend proof")
    pair=report["frontend_proofs"][REAL_CASE]
    require(set(pair)=={"generic","avx2-no-fma"},"Incomplete actual frontend pair")
    for r in pair.values():
        p=r["proof"]
        require(r["source_sha256"]==REAL_SOURCE and p["source_rate"]==44100
                and p["source_frames"]==1238528 and p["config"]=="pinned-lanenet-context",
                "Wrong fixed real frontend geometry")
    comparison=compare_frontends(pair["generic"],pair["avx2-no-fma"])
    require(report["frontend_comparison"]=={REAL_CASE:comparison}
            and report["frontend_same_machine_exact"] is comparison["exact"],
            "Inconsistent real frontend gate")


def review_hosts(linux,windows,linux_source,windows_source,require_instrumented=False):
    require(linux_source == windows_source
            and linux_source["schema"] == "pianino-dettato-musicnet-mirror-v1"
            and linux_source["source_proof"]["local_pairs_verified"] is True,
            "Source proofs differ")
    source = linux_source["source_proof"]
    require(valid_sha(source["corpus_json_sha256"]), "Missing canonical corpus hash")
    matches = [(r["track"],w) for r in source["recordings"] for w in r["windows"]
               if w["id"] == REAL_CASE]
    require(len(matches) == 1 and matches[0][0] == "2628"
            and matches[0][1]["excerpt_sha256"] == REAL_SOURCE
            and matches[0][1]["first_frame"] == 10718
            and matches[0][1]["last_frame"] == 1249246,
            "Source proof does not bind the fixed real excerpt")
    left,right = checked_host(linux),checked_host(windows)
    if require_instrumented:
        verify_instrumented(linux,left)
        verify_instrumented(windows,right)
    result = []
    for name,a in sorted(left.items()):
        b = right[name]
        require(a["source_sha256"] == b["source_sha256"], "Source identity differs")
        x,y = (r["builds"]["generic"] for r in (a,b))
        sx,sy = (r["diagnostics"]["segment_receipts"] for r in (x,y))
        require(len(sx) == len(sy), "Different segment geometry")
        differences = []
        for i,(u,v) in enumerate(zip(sx,sy),1):
            require(u["core"] == v["core"] and u["context"] == v["context"],
                    "Different context geometry")
            changes = {k:dict(linux=u.get(k),windows=v.get(k)) for k in sorted(set(u)|set(v))
                       if u.get(k) != v.get(k)}
            if changes:
                differences.append(dict(segment=i,fields=changes))
        front = None
        if name in linux.get("frontend_proofs",{}) and name in windows.get("frontend_proofs",{}):
            left_front=linux["frontend_proofs"][name]["generic"]
            right_front=windows["frontend_proofs"][name]["generic"]
            front = compare_frontends(left_front,right_front)
            if require_instrumented:
                lrows,rrows=(r["proof"]["contexts"] for r in (left_front,right_front))
                front["retuning_inactive_both"]=all(
                    row["tuning_bits"][3]=="3ff0000000000000"
                    for row in lrows+rrows)
                front["linear_power_exact"]=all(
                    a["lane_power"]==b["lane_power"] and a["grouper_power"]==b["grouper_power"]
                    for a,b in zip(lrows,rrows))
                front["source_and_retuned_pcm_exact"]=all(
                    all(a[k]==b[k] for k in ("source_pcm","mono_pcm","retuned_pcm"))
                    for a,b in zip(lrows,rrows))
        projections = None
        if "midi_fingerprints" in x and "midi_fingerprints" in y:
            f,g = x["midi_fingerprints"],y["midi_fingerprints"]
            projections = dict(all_events_exact=f["all_events"] == g["all_events"],
                               routing_exact=f["routing"] == g["routing"],
                               equal_without=[k for k in FIELDS if f["without"][k] == g["without"][k]],
                               changed_marginals=[k for k in FIELDS if f["marginal"][k] != g["marginal"][k]])
            if require_instrumented:
                if x["midi_sha256"]==y["midi_sha256"]:
                    require(f==g,"Same cross-OS MIDI has different projections")
                projections["offset_only_projection"]=(
                    f["notes"]==g["notes"] and f["end_tick"]==g["end_tick"]
                    and projections["routing_exact"] and not projections["all_events_exact"]
                    and projections["equal_without"]==["offset"]
                    and projections["changed_marginals"]==["offset"])
        result.append(dict(case=name,source_sha256=a["source_sha256"],
            linux_midi=x["midi_sha256"],windows_midi=y["midi_sha256"],
            linux_same_machine_midi_exact=a["comparison"]["checks"]["exact_midi"],
            windows_same_machine_midi_exact=b["comparison"]["checks"]["exact_midi"],
            linux_historical_exact=x["historical_midi_exact"],
            windows_historical_exact=y["historical_midi_exact"],
            cross_platform_midi_exact=x["midi_sha256"] == y["midi_sha256"],
            same_status=x["status"] == y["status"],
            stitch_exact=x["diagnostics"]["stitch_receipt"] == y["diagnostics"]["stitch_receipt"],
            cross_platform_short_trace_exact=None if x["trace_sha256"] is None or y["trace_sha256"] is None
                else x["trace_sha256"] == y["trace_sha256"],
            differing_segment_fields=differences,frontend=front,midi_projections=projections))
    return dict(schema="pianino-dettato-cross-platform-review-v1",source_proof_exact=True,
                results=result,cross_platform_midi_exact=all(r["cross_platform_midi_exact"] for r in result),
                instrumented_pair_required=require_instrumented,
                root_cause_proven=False,promoted=False,release_accepted=False)


def synthetic(host,output):
    with tempfile.TemporaryDirectory(prefix="pn-frontend-") as folder:
        root = Path(folder)
        reports = []
        for rate,seconds in ((16000,17),(44100,2)):
            wav = root/f"{rate}.wav"
            pattern = struct.pack("<257h",*((i*197)%28000-14000 for i in range(257)))
            total = rate*seconds
            with wave.open(str(wav),"wb") as w:
                w.setparams((1,2,rate,0,"NONE","not compressed"))
                w.writeframes(pattern*(total//257)+pattern[:2*(total%257)])
            checksum = digest(wav)
            first = frontend_probe(host,wav,checksum)
            second = frontend_probe(host,wav,checksum)
            comparison = compare_frontends(first,second)
            require(comparison["exact"],"Frontend not repeatable on the same host")
            reports.append(first)
    write_json(output,dict(schema="pianino-dettato-frontend-synthetic-v1",reports=reports,
                           repeatable=True,release_accepted=False))
    print("M1_FRONTEND_PROOF_SYNTHETIC_PASS",len(reports),flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="action",required=True)
    synth = sub.add_parser("synthetic")
    synth.add_argument("--host",type=Path,required=True)
    synth.add_argument("--output",type=Path,required=True)
    review = sub.add_parser("review")
    for field in ("linux","windows","linux-source","windows-source","output"):
        review.add_argument("--"+field,type=Path,required=True)
    review.add_argument("--require-instrumented",action="store_true")
    a = p.parse_args()
    if a.action == "synthetic":
        synthetic(a.host.resolve(strict=True),a.output)
    else:
        result = review_hosts(read(a.linux),read(a.windows),read(a.linux_source),read(a.windows_source),a.require_instrumented)
        write_json(a.output,result)
        print("M1_CROSS_PLATFORM_REVIEW",json.dumps(result,allow_nan=False,separators=(",",":")),flush=True)


if __name__ == "__main__":
    main()
