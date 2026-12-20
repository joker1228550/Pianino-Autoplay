import copy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from dettato_segment_trace import SCHEMA, identity, validate
from dettato_cross_platform import checked_host
from test_dettato_cross_platform import host_report


def fixture():
    frames,rate=1238528,44100
    rows=[]; infos=[]
    for index,(start,end) in enumerate(((0,705600),(705600,frames)),1):
        context=[max(0,start-176400),min(frames,end+176400)]
        batches=[dict(segment=index,phase=phase,count=count,
                      lineage="1"*64,onsets="2"*64,offsets="3"*64,confidence="4"*64)
                 for phase,count in (("transcriber",3),("evidence",4),("grouper_input",4))]
        rows.append(dict(segment=index,core=[start,end],context=context,batches=batches))
        infos.append(dict(segment_info=index,core=[start,end],context=context,transcribed=3,repaired=4))
    proof=dict(native_segment_trace=SCHEMA,source_frames=frames,source_rate=rate,
               segments=rows,stitched=dict(count=7,lineage="5"*64,onsets="6"*64,offsets="7"*64),
               ordinary_drums=True,checkpoint=False,notes_modified=False)
    diagnostics=dict(segment_receipts=infos,stitch_receipt=dict(stitch_info="source-samples-v1",
                      frames=frames,rate=rate,segments=2,notes=7))
    return proof,diagnostics


def v2_report():
    report=host_report()
    report["schema"]="pianino-dettato-host-build-comparison-v2"
    report["trace_scope"]="diagnostic-native-output-bound"
    report["trace_complete"]=True
    report["trace_errors"]={}
    report["trace_builds"]={"generic":"8"*64,"avx2-no-fma":"9"*64}
    short,real=report["results"]
    short["comparison"].update(full_pre_midi_trace_verified=True,diagnostic_pre_midi_trace_verified=False)
    real["comparison"].update(full_pre_midi_trace_verified=False,diagnostic_pre_midi_trace_verified=True)
    for build in short["builds"].values():
        build.update(trace_kind="raw-single-context-v1",trace_summary=None)
    for label,build in real["builds"].items():
        trace,diag=fixture()
        build["diagnostics"].update(diag)
        build["status"].update(source_rate=44100,segments=2,notes=7)
        build["midi_fingerprints"]={"synthetic_fixture":"explicit-not-measured"}
        raw=dict(schema="pianino-dettato-frontend-inference-v1",policy="native",dense_kernel="wide",
                 frames=1238528,rate=44100,segments=2,notes=7,checkpoint=False,writes=False,activation=False,
                 midi_sha256=build["midi_sha256"],midi_fingerprints=build["midi_fingerprints"],
                 trace=[batch for segment in trace["segments"] for batch in segment["batches"]],
                 stitched=trace["stitched"])
        build.update(trace_kind="diagnostic-native-output-bound-v1",trace_summary=trace,
                     trace_sha256=identity(trace),trace_research=raw,
                     trace_execution=dict(host_sha256=report["trace_builds"][label],
                        source_sha256=real["source_sha256"],command="--native",feature="frontend-research",
                        exit_code=0,timeout=False,wall_seconds=5.,ordinary_intermediate_bits_proven=False))
    return report


class NativeSegmentTraceTests(unittest.TestCase):
    def test_both_contexts_and_all_stages_are_read_without_raw_note_data(self):
        proof,diag=fixture()
        parsed=validate(proof,diag)
        self.assertEqual(parsed,proof)
        self.assertEqual(len(identity(parsed)),64)
        self.assertEqual(checked_host(v2_report()).keys(),checked_host(host_report()).keys())

    def test_missing_duplicate_wrong_phase_or_context_is_refused(self):
        proof,diag=fixture()
        mutations=(lambda p:p["segments"].pop(),
                   lambda p:p["segments"][1]["batches"].pop(),
                   lambda p:p["segments"][1]["batches"].reverse(),
                   lambda p:p["segments"][1]["batches"][0].update(segment=1),
                   lambda p:p["segments"][1].update(context=[0,1238528]),
                   lambda p:p["segments"][0]["batches"][0].update(count=True),
                   lambda p:p["segments"][0]["batches"][0].update(count=4097),
                   lambda p:p["segments"][0]["batches"][0].update(onsets=None),
                   lambda p:p["stitched"].update(count=8),
                   lambda p:p.update(source_frames=32*44100+1),
                   lambda p:p.update(ordinary_drums=False),
                   lambda p:p.update(notes_modified=True),
                   lambda p:p.update(checkpoint=True),
                   lambda p:p.update(raw_notes=[]))
        for mutate in mutations:
            broken=copy.deepcopy(proof); mutate(broken)
            with self.subTest(broken=broken),self.assertRaises(ValueError):
                validate(broken,diag)

    def test_actual_hash_change_detects_sub_tick_or_stage_divergence(self):
        report=v2_report()
        build=report["results"][1]["builds"]["avx2-no-fma"]
        build["trace_summary"]["segments"][1]["batches"][2]["offsets"]="8"*64
        with self.assertRaises(ValueError):
            checked_host(report)
        build["trace_sha256"]=identity(build["trace_summary"])
        with self.assertRaises(ValueError):
            checked_host(report)
        comparison=report["results"][1]["comparison"]
        comparison["checks"]["exact_trace"]=False
        comparison["exact"]=False
        comparison["diagnostic_pre_midi_trace_verified"]=False
        self.assertFalse(checked_host(report)[report["results"][1]["case"]]["comparison"]["exact"])

    def test_research_must_match_ordinary_midi_and_native_policy(self):
        for mutate in (
            lambda b:b["trace_research"].update(policy="historical-log"),
            lambda b:b["trace_research"].update(activation=True),
            lambda b:b["trace_research"].update(midi_hex="0000"),
            lambda b:b["trace_research"].update(midi_sha256="0"*64),
            lambda b:b["trace_research"].update(midi_fingerprints={}),
            lambda b:b["trace_execution"].update(host_sha256="0"*64),
            lambda b:b["trace_execution"].update(source_sha256="0"*64),
            lambda b:b["trace_execution"].update(ordinary_intermediate_bits_proven=True),
        ):
            report=v2_report(); mutate(report["results"][1]["builds"]["generic"])
            with self.assertRaises(ValueError):
                checked_host(report)

    def test_legacy_receipt_remains_legacy_and_cannot_be_relabelled(self):
        legacy=host_report()
        checked_host(legacy)
        legacy["schema"]="pianino-dettato-host-build-comparison-v2"
        with self.assertRaises(ValueError):
            checked_host(legacy)
        report=v2_report()
        for build in report["results"][1]["builds"].values():
            build["trace_sha256"]=None
        with self.assertRaises(ValueError):
            checked_host(report)

    def test_equal_diagnostic_trace_cannot_accept_ordinary_intermediates(self):
        report=v2_report()
        checked_host(report)
        self.assertTrue(report["results"][1]["comparison"]["diagnostic_pre_midi_trace_verified"])
        self.assertFalse(report["results"][1]["comparison"]["full_pre_midi_trace_verified"])
        report["results"][1]["comparison"]["full_pre_midi_trace_verified"]=True
        with self.assertRaises(ValueError):
            checked_host(report)

    def test_orchestration_uses_native_and_real_smf_decoder_without_retaining_midi(self):
        from dettato_build_comparison import collect_native_trace
        from dettato_cross_platform import midi_fingerprints, REAL_CASE
        from dettato_eval import inspect_native_smf
        from test_dettato_frontend_inference_study import process_fixture, event
        _,stdout=process_fixture(REAL_CASE,"native")
        raw=json.loads(stdout)
        midi=bytes.fromhex(raw["midi_hex"])
        _,diag=fixture()
        for info in diag["segment_receipts"]:
            info.update(transcribed=1,repaired=1)
        diag["stitch_receipt"]["notes"]=1
        baseline=dict(midi_sha256=hashlib.sha256(midi).hexdigest(),
            midi_fingerprints=midi_fingerprints(inspect_native_smf(midi,1238528/44100)),
            status=dict(notes=1,source_rate=44100,segments=2),diagnostics=diag)
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary); host=root/"research"; wav=root/"input.wav"
            host.write_bytes(b"explicit executable fixture")
            wav.write_bytes(b"explicit source fixture; process execution mocked")
            case=dict(id=REAL_CASE,source_sha256=hashlib.sha256(wav.read_bytes()).hexdigest(),
                      truth=[event(.1,.4)],velocity_truth="not-annotated")
            result=subprocess.CompletedProcess([],0,stdout,"")
            with patch("dettato_build_comparison.subprocess.run",return_value=result) as call:
                collect_native_trace(host,root/"models",wav,case,baseline)
            self.assertEqual(call.call_args.args[0],[str(host),"--native",str(root/"models"),str(wav)])
            self.assertNotIn("midi_hex",baseline["trace_research"])
            self.assertFalse(baseline["trace_execution"]["ordinary_intermediate_bits_proven"])
            self.assertEqual(baseline["trace_execution"]["host_sha256"],hashlib.sha256(host.read_bytes()).hexdigest())
            self.assertEqual(set(p.name for p in root.iterdir()),{"research","input.wav"})
            def change_source(*args,**kwargs):
                wav.write_bytes(b"changed source")
                return result
            with patch("dettato_build_comparison.subprocess.run",side_effect=change_source):
                with self.assertRaises(ValueError):
                    collect_native_trace(host,root/"models",wav,case,baseline)


if __name__=="__main__":
    unittest.main()
