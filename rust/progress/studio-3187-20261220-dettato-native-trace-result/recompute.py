"""Read the exact two retained CI archives; never run models or change gates."""
import copy
import hashlib
import io
import json
from pathlib import Path
import sys
import zipfile

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
TOOLS = REPO / "rust/baseline/tools"
sys.path.insert(0, str(TOOLS))
import dettato_build_comparison as build
import dettato_cpu_admission as admission
import dettato_cross_platform as cross
import dettato_segment_trace as trace

COMMIT = "35d693bb8835039b59ce1269c576ac3f4bd619fb"
ARCHIVES = {
    "linux": ("linux-native-proof.zip", 15061,
              "b5060763a40c2ae56e683cb2baec7acd4a9db4bdcaaa967cc06cda943de6453d"),
    "windows": ("windows-native-proof.zip", 33335,
                "0935edad4bc827fe3016fa6fe239289ac0419a7c75de17d617026d7d62b4a406"),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def load_archive(platform):
    name, size, expected = ARCHIVES[platform]
    raw = (HERE / name).read_bytes()
    require(len(raw) == size and sha(raw) == expected, "Changed CI archive")
    z = zipfile.ZipFile(io.BytesIO(raw))
    names = z.namelist()
    require(len(names) == len(set(names)), "Duplicate archive member")
    rows = []
    for item in z.infolist():
        require(not item.is_dir() and item.file_size < 1024 * 1024,
                "Unexpected diagnostic member")
        data = z.read(item)
        rows.append(dict(path=item.filename, bytes=len(data), sha256=sha(data)))
    return z, dict(file=name, bytes=len(raw), sha256=sha(raw),
                   members=sorted(rows, key=lambda row: row["path"]))


def read(z, name):
    return json.loads(z.read(name).decode("utf-8-sig"))


def real(report):
    return next(row for row in report["results"] if row["case"] == cross.REAL_CASE)


def checked(report, platform):
    cases = cross.checked_host(report)
    cross.verify_instrumented(report, cases)
    return cases, admission.host_gate(report, platform)


def negative_controls(report, platform):
    def target(value):
        return real(value)["builds"]["generic"]

    def missing_both(value):
        for row in real(value)["builds"].values():
            row["trace_sha256"] = None

    edits = [
        ("missing_long_trace", lambda r: target(r).__setitem__("trace_sha256", None)),
        ("both_long_traces_missing", missing_both),
        ("missing_diagnostic_batch", lambda r: target(r)["trace_research"]["trace"].pop()),
        ("wrong_segment_owner", lambda r: target(r)["trace_research"]["trace"][0].__setitem__("segment", 2)),
        ("wrong_summary_context", lambda r: target(r)["trace_summary"]["segments"][0].__setitem__("context", [1, 882000])),
        ("wrong_trace_binary", lambda r: target(r)["trace_execution"].__setitem__("host_sha256", "0" * 64)),
        ("wrong_trace_source", lambda r: target(r)["trace_execution"].__setitem__("source_sha256", "0" * 64)),
        ("diagnostic_midi_mismatch", lambda r: target(r)["trace_research"].__setitem__("midi_sha256", "0" * 64)),
        ("ordinary_bits_overclaim", lambda r: target(r)["trace_execution"].__setitem__("ordinary_intermediate_bits_proven", True)),
        ("ordinary_fulltrace_overclaim", lambda r: real(r)["comparison"].__setitem__("full_pre_midi_trace_verified", True)),
        ("candidate_overclaim", lambda r: r.__setitem__("candidate_for_independent_replication", True)),
        ("missing_real_frontend", lambda r: r.__setitem__("frontend_proofs", {})),
        ("incomplete_memory_overclaim", lambda r: target(r)["process"].__setitem__("peak_memory_final_read", False)),
        ("non_native_diagnostic", lambda r: target(r)["trace_research"].__setitem__("policy", "portable")),
    ]
    rows = []
    for name, edit in edits:
        mutated = copy.deepcopy(report)
        edit(mutated)
        try:
            checked(mutated, platform)
        except ValueError as error:
            rows.append(dict(case=name, rejected=True, reason=str(error)))
        else:
            raise ValueError("Accepted negative control: " + platform + "/" + name)
    return rows


def host_readback(report, platform):
    cases, gate = checked(report, platform)
    rows = []
    for name, row in sorted(cases.items()):
        a, b = (row["builds"][key] for key in ("generic", "avx2-no-fma"))
        value = build.decision(a, b, require_trace=True)
        require(value == row["comparison"], "Comparison differs from frozen decision")
        rebound = {}
        if name == cross.REAL_CASE:
            for label, item in row["builds"].items():
                bound = trace.bind_research(item["trace_research"], item)
                require(bound == item["trace_summary"] and trace.identity(bound) == item["trace_sha256"],
                        "Changed bound diagnostic trace")
                rebound[label] = dict(trace_sha256=trace.identity(bound), segments=len(bound["segments"]),
                    batches=sum(len(segment["batches"]) for segment in bound["segments"]),
                    stitched_notes=bound["stitched"]["count"], ordinary_intermediate_bits_proven=False)
            require(value["full_pre_midi_trace_verified"] is False
                    and value["diagnostic_pre_midi_trace_verified"] is True,
                    "Diagnostic equality admitted ordinary intermediate bits")
        rows.append(dict(case=name, comparison_recomputed_exactly=True,
                         diagnostic_traces_rebound=rebound, comparison=value))
    require(report["candidate_for_independent_replication"] is False,
            "Unexpected candidate admission")
    return dict(cases=rows, host_gate=gate, actual_negative_controls=negative_controls(report, platform),
                ordinary_long_fulltrace_verified=False, diagnostic_long_trace_complete=True,
                candidate_for_independent_replication=False)


def prior_windows_readback(windows):
    relative = "rust/progress/studio-3187-20261220-dettato-queue-result/native-proof.zip"
    data = (REPO / relative).read_bytes()
    expected = "cf0c09584e8abde37890ca750bd007a4935a39eff09895385d897eaa257ae0bb"
    require(len(data) == 31105 and sha(data) == expected, "Changed prior Windows archive")
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        old = read(z, "cpu-research/avx2-comparison.json")
        commit = z.read("dettato-queue-eval/evidence/commit.txt").decode("utf-8-sig").strip()
    require(commit == "70c6c6bf1eef08539319d75561015c8ed47d7d6f", "Wrong prior Windows commit")
    require(old["schema"] == "pianino-dettato-host-build-comparison-v1", "Wrong legacy receipt")
    old_cases, _ = checked(old, "windows")
    new_cases = cross.checked_host(windows)
    rows = []
    for name, row in sorted(old_cases.items()):
        for label, x in row["builds"].items():
            y = new_cases[name]["builds"][label]
            fields = {key: x[key] == y[key] for key in
                      ("status", "midi_sha256", "midi_fingerprints", "historical_midi_exact")}
            timing = {"stages", "intervals", "layer_profiles"}
            fields["non_measurement_diagnostics"] = (
                {key: value for key, value in x["diagnostics"].items() if key not in timing}
                == {key: value for key, value in y["diagnostics"].items() if key not in timing})
            require(all(fields.values()), "Ordinary output or dispatch changed from prior v1")
            rows.append(dict(case=name, build=label, exact=fields,
                             prior_trace_sha256=x["trace_sha256"]))
    require(real(old)["comparison"]["full_pre_midi_trace_verified"] is False,
            "Prior long trace unexpectedly complete")
    return dict(run_id=50631633162, artifact_id=17368593110, source_commit=commit,
                archive=dict(path=relative, bytes=len(data), sha256=expected),
                schema=old["schema"], ordinary_comparisons=rows,
                prior_ordinary_long_trace_verified=False,
                production_dispatch_changed=False)


def run():
    pins = json.loads((HERE / "source-manifest.json").read_text())
    for row in pins["reader_sources"]:
        raw = (REPO / row["path"]).read_bytes()
        require(len(raw) == row["bytes"] and sha(raw) == row["sha256"], "Changed pinned reader: " + row["path"])
    lzip, linventory = load_archive("linux")
    wzip, winventory = load_archive("windows")
    for z, path in ((lzip, "research-report/commit.txt"), (wzip, "dettato-queue-eval/evidence/commit.txt")):
        require(z.read(path).decode("utf-8-sig").strip() == COMMIT, "Wrong build commit")
    linux = read(lzip, "research-report/avx2-comparison.json")
    windows = read(wzip, "cpu-research/avx2-comparison.json")
    lsource = read(lzip, "musicnet-eval/evidence/musicnet-mirror-proof.json")
    wsource = read(wzip, "musicnet-eval/evidence/musicnet-mirror-proof.json")
    hosts = {platform: host_readback(report, platform) for platform, report in (("linux", linux), ("windows", windows))}
    drift = cross.review_hosts(linux, windows, lsource, wsource, require_instrumented=True)
    full_gate = admission.review(COMMIT, COMMIT, linux, windows, lsource, wsource,
        read(wzip, "dettato-queue-eval/evidence/queue-acceptance.json"),
        read(wzip, "specialized-queue/evidence/queue-acceptance.json"),
        read(wzip, "cpu-research/specialized-queue.json"),
        read(wzip, "cpu-research/cpu-plan-dual.json"),
        read(wzip, "cpu-research/checkpoint-isolation.json"),
        read(wzip, "dettato-queue-eval/evidence/weights.json"))
    a, b = (real(report)["builds"]["generic"]["trace_summary"] for report in (linux, windows))
    stages = []
    for left, right in zip(a["segments"], b["segments"]):
        for x, y in zip(left["batches"], right["batches"]):
            stages.append(dict(segment=x["segment"], phase=x["phase"], count=x["count"],
                exact={field: x[field] == y[field] for field in ("count", *trace.HASHES)}))
    stitched = {field: a["stitched"][field] == b["stitched"][field] for field in a["stitched"]}
    return dict(schema="pianino-dettato-native-pair-readback-v1", commit=COMMIT,
        archive_inventory=dict(linux=linventory, windows=winventory), hosts=hosts,
        prior_windows_ordinary=prior_windows_readback(windows),
        cross_platform=drift, cpu_admission=full_gate,
        diagnostic_trace_cross_platform=dict(scope="diagnostic-native-output-bound",
            stages=stages, stitched_exact=stitched, first_observed_note_stage="transcriber",
            ordinary_intermediate_bits_proven=False, root_cause_proven=False),
        additional_inference=0, production_dispatch_changed=False, promoted=False, release_accepted=False)


if __name__ == "__main__":
    result = run()
    path = HERE / "readback.json"
    if sys.argv[1:] == ["--write"]:
        path.write_text(json.dumps(result, ensure_ascii=False, allow_nan=False, indent=2) + "\n", encoding="utf-8")
    else:
        require(not sys.argv[1:], "Only --write is supported")
        require(result == json.loads(path.read_text(encoding="utf-8")), "Stored readback differs")
    print(json.dumps(dict(readback_exact=True, host_reports=2, diagnostic_segments=8,
        rejected_controls=sum(len(row["actual_negative_controls"]) for row in result["hosts"].values()),
        queue_verified=result["cpu_admission"]["queue"]["passed"],
        candidate_evidence_complete=result["cpu_admission"]["candidate_evidence_complete"],
        ordinary_long_fulltrace_verified=False, release_accepted=False), sort_keys=True))
