"""Small synthetic observer controls, not model-quality measurements."""
import copy
import json
import os
from pathlib import Path
import unittest

import dettato_eval as ev
import dettato_stage_identity as si
from test_dettato_instrument_scope import smf


def pair(old, new):
    return {clock: si.comparison(old, new, clock) for clock in si.CLOCKS}


def receipts(before, rendered, stitched):
    return [
        dict(tracklet_head_split="v1", rows=len(before[0])),
        dict(tracklet_stage_identity="v1", scope="local", input_rows=len(before[0]),
             input_sha256="1"*64, before_render=pair(*before), after_render=pair(*rendered)),
        dict(tracklet_stage_identity="v1", scope="song", after_stitch=pair(*stitched)),
        *[dict(tracklet_stage_identity="v1",scope="smf",policy=policy,
               bytes=len(smf(notes,1.)),sha256=si.sha256(smf(notes,1.)).hexdigest())
          for policy,notes in zip(("baseline","candidate"),stitched)],
    ]


def observe(records, old, new):
    return si.readback([json.dumps(x) for x in records], smf(old, 1.), smf(new, 1.), 1.)


class StageIdentityTests(unittest.TestCase):
    def test_program_only_is_not_event_divergence(self):
        a = [ev.note(.25, .75, 60, 0, False, 80)]
        b = [dict(a[0], program=71)]
        result = observe(receipts((a,b), (a,b), (a,b)), a, b)
        self.assertIsNone(result["first_divergent_stage"])
        self.assertTrue(result["after_independent_smf_fifo"]["identity_exact"])
        self.assertEqual(result["after_stitch"]["ticks9600"]["program_only_changes"], 1)
        self.assertEqual(result["writer_identity_preserved"], dict(baseline=True, candidate=True))

    def test_all_existing_fields_and_duplicate_multiplicity_remain_in_identity(self):
        a = [ev.note(.25, .75, 60, 0, False, 80)]
        changes = dict(on=.375, off=.875, pitch=61, drum=True, velocity=81)
        for name, value in changes.items():
            b = [dict(a[0], **{name:value})]
            delta = si.comparison(a,b)
            self.assertFalse(delta["identity_exact"], name)
            self.assertEqual((delta["removed"], delta["added"]), (1,1))
            self.assertEqual(delta["additional_matches_ignoring_field"][name], 1)
        self.assertFalse(si.comparison(a+a,a)["identity_exact"])

    def test_pitch_change_is_localized_before_render(self):
        a = [ev.note(.25,.75,60)]
        b = [dict(a[0],pitch=61)]
        result = observe(receipts((a,b),(a,b),(a,b)),a,b)
        self.assertEqual(result["first_divergent_stage"], "before_render")

    def test_offset_change_and_note_loss_are_localized_at_render(self):
        a = [ev.note(.1,.5,60),ev.note(.6,.8,64)]
        for b in ([dict(a[0],off=.4),a[1]],a[:1]):
            result = observe(receipts((a,a),(a,b),(a,b)),a,b)
            self.assertEqual(result["first_divergent_stage"], "local_dedup_render")

    def test_stitch_divergence_is_not_attributed_to_local_dedup(self):
        a = [ev.note(.25,.75,60)]
        b = [dict(a[0],off=.875)]
        result = observe(receipts((a,a),(a,a),(a,b)),a,b)
        self.assertEqual(result["first_divergent_stage"], "stitch")
        self.assertTrue(result["local"][0]["after_render"]["ticks9600"]["identity_exact"])

    def test_independent_fifo_pairing_detects_new_nested_overlap_after_relabel(self):
        a = [ev.note(.1,.9,60,0,False,80), ev.note(.2,.4,60,71,False,90)]
        b = [dict(n,program=0) for n in a]
        result = observe(receipts((a,b),(a,b),(a,b)),a,b)
        self.assertEqual(result["first_divergent_stage"], "smf_fifo")
        self.assertEqual(result["writer_identity_preserved"], dict(baseline=True,candidate=False))
        self.assertFalse(result["after_independent_smf_fifo"]["identity_exact"])
        self.assertEqual(result["writer_change_kind"]["candidate"],"pairing_only")
        self.assertEqual(result["after_independent_smf_fifo"]["additional_matches_ignoring_field"]["off"],2)

    def test_normal_dedup_and_quantization_between_stages_are_not_false_divergences(self):
        raw = [ev.note(.10000001,.40000001,60),ev.note(.12000001,.42000001,60)]
        rendered = raw[:1]
        result = observe(receipts((raw,raw),(rendered,rendered),(rendered,rendered)),rendered,rendered)
        self.assertIsNone(result["first_divergent_stage"])
        self.assertIsNone(result["first_ieee_divergent_stage"])
        self.assertEqual(result["writer_identity_preserved"],dict(baseline=True,candidate=True))

    def test_missing_repeated_or_unbound_stage_refuses(self):
        a = [ev.note(.25,.75,60)]
        base = receipts((a,a),(a,a),(a,a))
        variants = [base[:2],base[1:],base[:1]+base[2:],base+[base[-1]]]
        missing = copy.deepcopy(base)
        del missing[1]["before_render"]
        variants.append(missing)
        unbound = copy.deepcopy(base)
        unbound[0]["rows"] = 2
        variants.append(unbound)
        for value in variants:
            with self.assertRaises(ValueError):
                observe(value,a,a)

    def test_unknown_payload_fields_and_inconsistent_counters_refuse(self):
        a = [ev.note(.25,.75,60)]
        base = receipts((a,a),(a,a),(a,a))
        payload = copy.deepcopy(base)
        payload[1]["notes"] = a
        wrong = copy.deepcopy(base)
        wrong[2]["after_stitch"]["ticks9600"]["removed"] = 1
        for value in (payload,wrong):
            with self.assertRaises(ValueError):
                observe(value,a,a)

    def test_unrelated_smf_cannot_be_misattributed_as_writer_divergence(self):
        a=[ev.note(.25,.75,60)]
        b=[dict(a[0],off=.875)]
        records=receipts((a,a),(a,a),(a,a))
        with self.assertRaisesRegex(ValueError,"actual producer output"):
            observe(records,a,b)

    def test_bound_wire_release_change_is_not_mislabeled_as_fifo_reassociation(self):
        a=[ev.note(.25,.75,60)]
        b=[dict(a[0],off=.875)]
        records=receipts((a,a),(a,a),(a,a))
        for r in records:
            if r.get("scope")=="smf" and r["policy"]=="candidate":
                r["bytes"]=len(smf(b,1.))
                r["sha256"]=si.sha256(smf(b,1.)).hexdigest()
        result=observe(records,a,b)
        self.assertEqual(result["first_divergent_stage"],"smf_fifo")
        self.assertEqual(result["writer_change_kind"]["candidate"],"event_stream_changed")
        self.assertEqual(result["writer_event_stream_preserved"]["candidate"],dict(attacks=True,releases=False))

    def test_subtick_difference_is_kept_separately_from_existing_smf_contract(self):
        a = [ev.note(.25,.75,60)]
        b = [dict(a[0],off=.7500000000000001)]
        result = observe(receipts((a,a),(a,b),(a,b)),a,b)
        self.assertIsNone(result["first_divergent_stage"])
        self.assertEqual(result["first_ieee_divergent_stage"], "local_dedup_render")
        self.assertTrue(result["after_independent_smf_fifo"]["identity_exact"])

    def test_order_independent_canonical_hash_and_payload_free_result(self):
        a = [ev.note(.25,.75,60),ev.note(.5,.9,72)]
        b = list(reversed(a))
        result = observe(receipts((a,b),(a,b),(a,b)),a,b)
        self.assertTrue(result["after_independent_smf_fifo"]["identity_exact"])
        self.assertTrue(result["new_receipts_and_readback_payload_free"])
        self.assertTrue(result["original_replay_stderr_may_contain_midi"])
        text = json.dumps(result)
        self.assertNotIn('"on": 0.',text)
        self.assertNotIn('"notes": [',text)
        self.assertNotIn('midi_hex',text)

    def test_offline_candidate_receipt_extraction_and_duplicate_refusal(self):
        a = [ev.note(.25,.75,60)]
        b = [dict(a[0],program=71)]
        records=receipts((a,b),(a,b),(a,b))
        midi=dict(partition_replay="shared-predictions-v2",min_notes=30,
                  policy="tracklet-head-split-v1",midi_hex=smf(b,1.).hex())
        lines=[json.dumps(r) for r in records+[midi]]
        result=si.readback(lines,smf(a,1.),None,1.)
        self.assertIsNone(result["first_divergent_stage"])
        with self.assertRaises(ValueError):
            si.readback(lines+[json.dumps(midi)],smf(a,1.),None,1.)

    @unittest.skipUnless(os.environ.get("PIANINO_STAGE_IDENTITY_CONTROL_FILE"),
                         "Requires the actual Rust-generated synthetic control bundle")
    def test_actual_rust_receipts_and_native_smf_cross_language(self):
        raw=Path(os.environ["PIANINO_STAGE_IDENTITY_CONTROL_FILE"]).read_bytes()
        bundle=json.loads(raw)
        self.assertEqual(bundle["schema"],"pianino.stage-identity-synthetic-controls.v1")
        expected=dict(unchanged=None,program_only=None,pitch="before_render",offset="before_render",
                      subtick=None,negative_zero=None,half_tick=None,fifo="smf_fifo",
                      loss="local_dedup_render",dedup="local_dedup_render",stitch="stitch")
        self.assertEqual({r["name"] for r in bundle["cases"]},set(expected))
        self.assertEqual(len(bundle["cases"]),len(expected))
        results={}
        for row in bundle["cases"]:
            result=si.readback([json.dumps(r) for r in row["receipts"]],
                               bytes.fromhex(row["baseline_hex"]),bytes.fromhex(row["candidate_hex"]),row["seconds"])
            self.assertEqual(result["first_divergent_stage"],expected[row["name"]],row["name"])
            self.assertEqual(result["writer_identity_preserved"],
                             dict(baseline=True,candidate=row["name"]!="fifo"),row["name"])
            if row["name"]=="subtick":
                self.assertEqual(result["first_ieee_divergent_stage"],"before_render")
            if row["name"]=="negative_zero":
                self.assertIsNone(result["first_ieee_divergent_stage"])
            self.assertEqual(result["writer_change_kind"]["candidate"],
                             "pairing_only" if row["name"]=="fifo" else "unchanged",row["name"])
            results[row["name"]]=result
        output=os.environ.get("PIANINO_STAGE_IDENTITY_READBACK_FILE")
        if output:
            with Path(output).open("x",encoding="utf-8") as stream:
                json.dump(dict(schema="pianino.stage-identity-cross-language-controls.v1",
                               rust_bundle_sha256=si.sha256(raw).hexdigest(),cases=len(results),
                               results=results,new_inference=False),stream,indent=2,sort_keys=True)
                stream.write("\n")


if __name__ == "__main__":
    unittest.main()
