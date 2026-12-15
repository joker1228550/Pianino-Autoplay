"""Synthetic threshold-map research receipts: validate, preserve and refuse."""
import copy
import unittest

from dettato_frontend_extension import FIXED
from dettato_frontend_inference_study import HISTORICAL_POLICY
from dettato_threshold_original import (
    HEAD_FIELDS, STUDY_SCHEMA, SCHEMA, checked_study, checked_platform, compare,
    counters, decode_threshold, BUCKETS,
)
from dettato_t18_research_ledger import EXPANDED_COMMIT
from test_dettato_historical_expanded import fake_platform


def head(slot, present, frames):
    h=dict(slot=slot,present=present,onset_bits="3f000000" if present else "00000000",
           local_peaks=1 if present else 0,
           onset_above=[0,0,0,0,0,0,1 if present else 0],
           onset_below=[0]*7,
           raw_onsets=1 if present else 0,
           retained_onsets=1 if present else 0,
           offset_peak_above=[0]*7, offset_peak_below=[0]*7,
           frame_above=[0,0,0,0,0,0,frames*88 if present else 0],
           frame_below=[0]*7)
    assert set(h)==HEAD_FIELDS
    return h


def study(row):
    frames=20
    return dict(schema=STUDY_SCHEMA,
                segments=[dict(segment=i,
                    survey=dict(frames=frames,candidates=1,offset_bits="3f000000",
                        frame_bits="3e4ccccd",low_frames=2,suppression=0,
                        heads=[head(1,True,frames),head(2,False,frames)]))
                    for i in range(1,row["segments"]+1)],
                raw_probability_maps_retained=False,notes_modified=False,
                thresholds_modified=False,new_decoding=False)


def inputs():
    linux,windows=fake_platform("linux"),fake_platform("windows")
    for platform,prior in (("linux",linux),("windows",windows)):
        rows=[]
        for old in prior["results"]:
            name=old["case"]
            previous=old["policies"][HISTORICAL_POLICY]
            rows.append(dict(case=name,source_sha256=FIXED[name][0],
                             previous_midi_sha256=previous["midi_sha256"],
                             unchanged_model_midi=True,unchanged_trace=True,
                             unchanged_quality=True,
                             result=copy.deepcopy(previous),
                             threshold_study=study(previous)))
        data=dict(schema=SCHEMA,platform=platform,commit="f"*40,
                  host_sha256="a"*64,corpus_sha256=prior["corpus_sha256"],
                  model_lock_sha256=prior["model_lock_sha256"],
                  previous_commit=EXPANDED_COMMIT,previous_receipt_sha256="b"*64,
                  complete=True,results=rows,
                  raw_audio_retained=False,raw_midi_retained=False,raw_maps_retained=False,
                  thresholds_changed=False,new_decoding=False,
                  production_dispatch_changed=False,promoted=False,release_accepted=False)
        if platform=="linux":
            current_left=data
        else:
            current_right=data
    return current_left,current_right,linux,windows


class OriginalThresholdSurveyTests(unittest.TestCase):
    def test_original_decoder_threshold_counts_are_exact_and_not_promoted(self):
        a,b,l,w=inputs()
        row=checked_platform(a,"linux",l)
        for name,case in row.items():
            checked_study(case["threshold_study"],44100,case["result"]["trace"])
            self.assertFalse(case["threshold_study"]["new_decoding"])
        result=compare(a,b,l,w,"f"*40)
        self.assertTrue(result["original_midi_and_quality_reproduced"])
        self.assertTrue(result["model_threshold_configuration_exact"])
        self.assertEqual(len(result["recordings"]),2)
        self.assertTrue(all(r["aggregated_threshold_counters_exact"]
                            for r in result["recordings"]))
        self.assertFalse(result["strict_music_quality_accepted"])
        self.assertFalse(result["release_accepted"])

    def test_differing_buckets_can_coexist_with_identical_midi(self):
        a,b,l,w=inputs()
        changed=b["results"][0]["threshold_study"]["segments"][0]["survey"]["heads"][0]
        changed["frame_above"][-1]-=1
        changed["frame_below"][1]+=1
        # This changes only the diagnostic histogram. The actual MIDI,
        # prior original result and strict quality remain identical.
        result=compare(a,b,l,w,"f"*40)
        first=result["recordings"][0]
        self.assertTrue(first["prior_historical_midi_cross_os_exact"])
        self.assertFalse(first["aggregated_threshold_counters_exact"])
        self.assertIn("frame_above",first["first_differing_threshold_aggregate"]["differing_aggregates"])
        self.assertFalse(first["numeric_root_cause_proven"])

    def test_wrong_candidate_count_configuration_and_forged_activation_refused(self):
        for action in ("count","threshold","switch","sha","stored"):
            a,b,l,w=inputs()
            survey=a["results"][0]["threshold_study"]["segments"][0]["survey"]
            if action=="count":
                survey["candidates"]+=1
            elif action=="threshold":
                survey["heads"][0]["onset_bits"]="7fc00000"
            elif action=="switch":
                a["thresholds_changed"]=True
            elif action=="sha":
                a["results"][0]["result"]["midi_sha256"]="0"*64
            else:
                a["results"][0]["threshold_study"]["raw_probability_maps_retained"]=True
            with self.subTest(action=action),self.assertRaises(ValueError):
                checked_platform(a,"linux",l)

    def test_cross_platform_config_fingerprint_not_replaceable_with_margin_tolerance(self):
        a,b,l,w=inputs()
        b["results"][0]["threshold_study"]["segments"][0]["survey"]["frame_bits"]="3e4ccccb"
        with self.assertRaises(ValueError):
            compare(a,b,l,w,"f"*40)

    def test_head_data_and_unavailable_voice_can_never_claim_candidates(self):
        h=head(2,False,20)
        h["retained_onsets"]=1
        with self.assertRaises(ValueError):
            counters(h)
        h=head(1,True,20)
        h["onset_above"]=[0]*7
        with self.assertRaises(ValueError):
            counters(h)

    def test_no_raw_midi_or_untrusted_schema_in_host_transport(self):
        import json
        a,_,_,_=inputs()
        item=a["results"][0]
        row=copy.deepcopy(item["result"])
        row["schema"]="pianino-dettato-frontend-inference-threshold-v2"
        row["threshold_study"]=item["threshold_study"]
        # A model-generated transport must include validated raw MIDI that
        # is independently parsed then discarded. Aggregate receipts cannot
        # be falsely treated as a valid host transport.
        with self.assertRaises((ValueError,KeyError)):
            decode_threshold(json.dumps(row),dict(id=item["case"],rate=44100))
        self.assertNotIn("midi_hex",item["result"])


if __name__=="__main__":
    unittest.main()
