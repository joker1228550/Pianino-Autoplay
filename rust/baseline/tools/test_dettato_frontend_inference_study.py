import copy
import unittest
import json
from pathlib import Path
import tempfile
import hashlib
import struct
from unittest.mock import patch
from dettato_frontend_inference_study import (FIXED, identity_except_offset, offset_delta,
    quality, quality_nonregression, validate_quality, validate_trace, study_policy,
    log_preflight, HISTORICAL_POLICY, LOG_REFERENCE_COMMIT, checked, review,
    WINDOWS_REAL, REAL_CASE, LOCK, PRIOR_CORPUS, measure_case, ProgressEvidence)
from dettato_cross_platform import midi_fingerprints
from test_dettato_arithmetic_review import log_receipt


def event(on,off,pitch=60):
    return dict(on=on,off=off,pitch=pitch,program=0,drum=False,velocity=80)


def clock(notes):
    return dict(notes=notes,end_tick=9600,ppq=4800,tempo_us=500000,tracks=[dict(program=0)])


def historical_fixture(platform):
    # Generated receipts, not an actual model run. The original-weight
    # workflow separately checks the real files and native processes.
    results=[]
    for name,(source,rate,frames,historical) in FIXED.items():
        segments=(frames+16*rate-1)//(16*rate)
        real=name==REAL_CASE
        notes=[event(.1,.4)]
        reference=dict(truth=notes,velocity_truth="not-annotated" if real else "annotation")
        q=quality(reference,notes)
        data=clock(notes)
        data["end_tick"]=round(frames*9600/rate)
        f=midi_fingerprints(data)
        native=dict(schema="pianino-dettato-frontend-inference-v1",
            policy="native",frames=frames,rate=rate,segments=segments,notes=1,dense_kernel="wide",
            trace=[dict(segment=s,phase=p,count=1,lineage="a"*64,onsets="b"*64,
                        offsets="c"*64,confidence="d"*64)
                   for s in range(1,segments+1)
                   for p in ("transcriber","evidence","grouper_input")],
            stitched=dict(count=1,lineage="a"*64,onsets="b"*64,offsets="c"*64),
            midi_sha256=WINDOWS_REAL if real and platform=="windows" else historical,
            midi_fingerprints=f,quality=q,checkpoint=False,writes=False,activation=False,
            process=dict(exit_code=0,timeout=False,wall_seconds=10.,peak_rss_kib=200,
                peak_memory_metric="windows-peak-working-set" if platform=="windows" else "linux-gnu-time-max-rss",
                peak_memory_final_read=True))
        candidate=copy.deepcopy(native)
        candidate.update(policy=HISTORICAL_POLICY,midi_sha256=historical)
        results.append(dict(case=name,source_sha256=source,
            policies={"native":native,HISTORICAL_POLICY:candidate},
            native_reproduced=True,candidate_historical_exact=True,
            identity_except_offset=True,offset_delta=offset_delta(data,data),
            quality_nonregression=True))
    return dict(schema="pianino-dettato-frontend-inference-study-v2",
        candidate_policy=HISTORICAL_POLICY,platform=platform,host_sha256="e"*64,
        model_lock_sha256=LOCK,corpus_sha256=PRIOR_CORPUS,complete=True,results=results,
        raw_midi_retained=False,production_dispatch_changed=False,promoted=False,release_accepted=False)


def vlq(value):
    out=[value&127]
    value>>=7
    while value:
        out.append((value&127)|128)
        value>>=7
    return bytes(reversed(out))


def native_smf(end_tick,off):
    # Independent canonical SMF fixture with a single real note. The
    # actual native parser, event fingerprints and quality code run below.
    def track(body):
        return b"MTrk"+struct.pack(">I",len(body))+body
    conductor=b"\0\xff\x51\x03\x07\xa1\x20"+vlq(end_tick)+b"\xff\x2f\0"
    body=(b"\0\xff\x03\x01P\0\xff\x21\x01\0\0\xc0\0"
          +vlq(960)+bytes([0x90,60,80])+vlq(off-960)+bytes([0x80,60,0])
          +vlq(end_tick-off)+b"\xff\x2f\0")
    return b"MThd\0\0\0\x06"+struct.pack(">HHH",1,2,4800)+track(conductor)+track(body)


def process_fixture(case,policy):
    _,rate,frames,_=FIXED[case]
    segments=(frames+16*rate-1)//(16*rate)
    midi=native_smf(round(frames*9600/rate),3840 if policy=="native" else 3841)
    row=dict(schema="pianino-dettato-frontend-inference-v1",policy=policy,
        frames=frames,rate=rate,segments=segments,notes=1,dense_kernel="wide",
        trace=[dict(segment=s,phase=p,count=1,lineage="a"*64,onsets="b"*64,
                    offsets="c"*64,confidence="d"*64) for s in range(1,segments+1)
                    for p in ("transcriber","evidence","grouper_input")],
        stitched=dict(count=1,lineage="a"*64,onsets="b"*64,offsets="c"*64),
        midi_sha256=hashlib.sha256(midi).hexdigest(),midi_hex=midi.hex(),
        checkpoint=False,writes=False,activation=False)
    return dict(exit_code=0,timeout=False,wall_seconds=1.,peak_rss_kib=100,
                peak_memory_metric="linux-gnu-time-max-rss",peak_memory_final_read=True),json.dumps(row)


class FrontendInferenceTests(unittest.TestCase):
    def test_release_changes_do_not_change_other_identity(self):
        a=clock([event(0.,.5),event(0.,.6),event(.7,.9,64)])
        b=clock([event(0.,.5),event(0.,.61),event(.7,.9,64)])
        self.assertTrue(identity_except_offset(midi_fingerprints(a),midi_fingerprints(b)))
        r=offset_delta(a,b)
        self.assertEqual(r["changed_offsets"],1)
        self.assertEqual(r["max_abs_ticks"],96)
        self.assertEqual(r["ambiguous_identity_groups"],1)
        b["notes"][0]["pitch"]=61
        self.assertFalse(identity_except_offset(midi_fingerprints(a),midi_fingerprints(b)))
        self.assertIsNone(offset_delta(a,b))

    def test_duration_quality_and_unknown_velocity(self):
        truth=[event(.1,.4)]
        case=dict(truth=truth,velocity_truth="not-annotated")
        a=quality(case,truth)
        b=quality(case,[event(.1,.9)])
        self.assertTrue(quality_nonregression(a,a))
        self.assertFalse(quality_nonregression(a,b))
        self.assertIsNone(a["program"]["velocity_mae"])
        validate_quality(a,1,True)
        bad=copy.deepcopy(a)
        bad["per_program"][0]["metrics"]["matched"]=0
        with self.assertRaises(ValueError):
            validate_quality(bad,1,True)

    def test_trace_requires_complete_ordered_contexts(self):
        row=dict(segments=2,notes=3,
            trace=[dict(segment=s,phase=p,count=2,lineage="a"*64,onsets="b"*64,
                       offsets="c"*64,confidence="d"*64)
                   for s in (1,2) for p in ("transcriber","evidence","grouper_input")],
            stitched=dict(count=3,lineage="a"*64,onsets="b"*64,offsets="c"*64))
        validate_trace(row,1238528,44100)
        for key,value in (("phase","other"),("segment",1),("offsets","bad")):
            bad=copy.deepcopy(row)
            bad["trace"][-1][key]=value
            with self.assertRaises(ValueError):
                validate_trace(bad,1238528,44100)

    def test_historical_study_scope_is_separate(self):
        policies,schema,key=study_policy(HISTORICAL_POLICY)
        self.assertEqual(policies,("native","historical-log"))
        self.assertTrue(schema.endswith("-v2"))
        self.assertEqual(key,"candidate_historical_exact")
        with self.assertRaises(ValueError):
            study_policy("automatic")
        with self.assertRaises(ValueError):
            checked(dict(schema="pianino-dettato-frontend-inference-study-v1"),
                    "linux",HISTORICAL_POLICY)

    def test_log_preflight_binds_measured_linux_and_split_candidate(self):
        with tempfile.TemporaryDirectory() as name:
            prior=Path(name)
            (prior/"commit.txt").write_text(LOG_REFERENCE_COMMIT,encoding="utf-8")
            data=log_receipt()
            (prior/"dettato-arithmetic-boundaries.json").write_text(json.dumps(dict(
                schema="pianino-dettato-arithmetic-boundaries-v1",log=data)),encoding="utf-8")
            good=copy.deepcopy(data)
            self.assertTrue(log_preflight(prior,good)["log_reference_exact"])
            good["primitive"]["split"].update(sha256="0"*64,changed=1,max_ulp=1)
            with self.assertRaises(ValueError):
                log_preflight(prior,good)
            (prior/"commit.txt").write_text("0"*40,encoding="utf-8")
            with self.assertRaises(ValueError):
                log_preflight(prior,data)

    def test_historical_candidate_gate_cannot_promote(self):
        a=historical_fixture("linux")
        b=historical_fixture("windows")
        logs=log_receipt()
        r=review(a,b,logs,logs,HISTORICAL_POLICY)
        self.assertTrue(r["candidate_for_further_validation"])
        self.assertTrue(r["historical_midi_exact_both"])
        self.assertTrue(r["expanded_corpus_required"])
        self.assertFalse(r["release_accepted"])
        self.assertFalse(r["automatic_dispatch_changed"])
        # Equal final bytes alone cannot hide a changed Linux neural trace.
        a["results"][0]["policies"][HISTORICAL_POLICY]["trace"][0]["offsets"]="f"*64
        r=review(a,b,logs,logs,HISTORICAL_POLICY)
        self.assertFalse(r["candidate_for_further_validation"])

    def test_cross_os_same_hash_cannot_hide_contradictory_projections(self):
        a=historical_fixture("linux")
        b=historical_fixture("windows")
        row=next(r for r in b["results"] if r["case"]==REAL_CASE)
        row["policies"][HISTORICAL_POLICY]["midi_fingerprints"]["all_events"]="f"*64
        # The Windows baseline and candidate have different hashes, so the
        # platform-local comparison cannot catch this cross-OS contradiction.
        with self.assertRaises(ValueError):
            review(a,b,log_receipt(),log_receipt(),HISTORICAL_POLICY)

    def test_actual_measurement_orchestration_uses_selected_policy(self):
        # Mock only process execution and source digest, not the decoder,
        # independent SMF parser, aggregation or progress serialization.
        for case_id in FIXED:
            for candidate in ("portable",HISTORICAL_POLICY):
                with self.subTest(case=case_id,candidate=candidate), tempfile.TemporaryDirectory() as name:
                    folder=Path(name)
                    source,rate,frames,_=FIXED[case_id]
                    case=dict(id=case_id,rate=rate,seconds=frames/rate,source_sha256=source,
                              truth=[event(.1,.4)],velocity_truth="not-annotated")
                    progress=ProgressEvidence(folder/"progress","linux","e"*64,PRIOR_CORPUS,candidate)
                    order=[]
                    def execute(argv,*_):
                        policy=argv[1][2:]
                        order.append(policy)
                        return process_fixture(case_id,policy)
                    with patch("dettato_frontend_inference_study.digest",return_value=source), \
                         patch("dettato_frontend_inference_study.measured_host",side_effect=execute):
                        r=measure_case(folder/"host",folder/"models",case,folder/"input.wav",
                                       folder,"linux",candidate,progress.record)
                    self.assertEqual(order,["native",candidate] if case_id=="pitched-smoke"
                                     else [candidate,"native"])
                    self.assertEqual(r["offset_delta"]["changed_offsets"],1)
                    self.assertEqual(r["offset_delta"]["max_abs_ticks"],1)
                    self.assertEqual(set(r["policies"]),{"native",candidate})
                    self.assertIn(study_policy(candidate)[2],r)
                    for policy in order:
                        item=json.loads((folder/"progress"/(case_id+"."+policy+".json")).read_text())
                        self.assertFalse(item["complete"])
                        self.assertFalse(item["release_accepted"])
                        self.assertNotIn("midi_hex",item["result"])

    def test_failure_preserves_only_completed_policy_receipt(self):
        name="pitched-smoke"
        source,rate,frames,_=FIXED[name]
        case=dict(id=name,rate=rate,seconds=frames/rate,source_sha256=source,
                  truth=[event(.1,.4)],velocity_truth="not-annotated")
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp)
            progress=ProgressEvidence(root/"progress","linux","e"*64,PRIOR_CORPUS,HISTORICAL_POLICY)
            with patch("dettato_frontend_inference_study.digest",return_value=source), \
                 patch("dettato_frontend_inference_study.measured_host",side_effect=[
                     process_fixture(name,"native"),ValueError("simulated process failure")]):
                with self.assertRaisesRegex(ValueError,"simulated"):
                    measure_case(root/"host",root/"models",case,root/"input.wav",root,"linux",
                                 HISTORICAL_POLICY,progress.record)
            files=sorted(p.name for p in (root/"progress").iterdir())
            self.assertEqual(files,["identity.json",name+".native.json"])
            with self.assertRaises(FileExistsError):
                ProgressEvidence(root/"progress","linux","e"*64,PRIOR_CORPUS,HISTORICAL_POLICY)
            self.assertFalse((root/"inference.json").exists())

    def test_exact_historical_control_clock(self):
        self.assertEqual(len(FIXED),2)
        self.assertEqual(FIXED["pitched-smoke"][2],24000)


if __name__=="__main__":
    unittest.main()
