"""Same-context provenance, ambiguous membership and observer lifetime controls.

No model, weights or audio inference is used by these tests. NumPy controls
exercise the observer's original-call/restore boundary with a tiny stand-in.
The pinned upstream implementation is exercised separately by CPU CI.
"""
import copy
from collections import Counter
import importlib.util
import json
import sys
import types
import unittest
from unittest.mock import patch

import dettato_context_parity as audit


PARAMS = dict(min_notes=30, alpha=.5, merge=True, ec=True)


def decoder(program=71, members=None, notes=None):
    notes = notes or [[.25, .55, 60., 0.], [1., 1.4, 64., 1.]]
    members = members or [list(range(len(notes)))]
    row = dict(instrument_context_decode=audit.DECODE, rows=len(notes), ratio=1., notes=notes,
               notes_sha256=audit.note_identity(notes), meta_sha256="1"*64,
               probs_sha256="2"*64, embeddings_sha256="3"*64, hidden_sha256="4"*64,
               dimensions=[73, 8, 4], pre_merge_members=members)
    naming = dict(instrument_naming="pre-merge-v1", rows=len(notes), merge=True,
                  groups=[dict(notes=len(ids), chosen=program, argmax=73, expected_credit=program)
                          for ids in members])
    components = dict(instrument_components="posterior-top2-v1", rows=len(notes), alpha=.5,
        groups=[dict(notes=len(ids), note=[[73,.6],[71,.3]], head=[[71,.7],[73,.2]],
                     blended=[[73,.55],[71,.4]]) for ids in members])
    return row, naming, components


def fixture():
    rate, frames = 8000, 17*8000
    geometry = [dict(segment_info=1,core=[0,16*rate],context=[0,frames]),
                dict(segment_info=2,core=[16*rate,frames],context=[12*rate,frames])]
    native, refs, infos, names, components = [], [], [], [], []
    for i, item in enumerate(geometry):
        pcm = dict(instrument_context_input=audit.INPUT, rate=rate, core=item["core"],
                   context=item["context"], frames=item["context"][1]-item["context"][0],
                   pcm_sha256=str(i+1)*64)
        row, name, comp = decoder()
        native.extend([copy.deepcopy(pcm), copy.deepcopy(row)])
        refs.append(dict(**item, owned_attacks=[], drums="skipped", grouper=dict(
            input=pcm, decoder=row, naming=name, components=comp, params=dict(audit.DECODE_DEFAULTS,**PARAMS),
            group_info=dict(notes_in=row["rows"],retune_ratio=1.),
            pinned_params=PARAMS, observer_calls=dict(group=1,predict=1,decode=1),
            output_groups_verified=True, prediction_arrays_unchanged=True,
            additional_model_inference=False, parameters_changed=False)))
        infos.append(dict(**item,repaired=row["rows"]))
        names.append(copy.deepcopy(name))
        components.append(copy.deepcopy(comp))
    return dict(native=native, diagnostic=dict(segment_receipts=infos),
        study=dict(pre_merge_naming=names, posterior_components=components,
                   partition_stage_counts=[dict(min_notes=30,probe=False,global_probe=False) for _ in geometry]),
        reference=dict(source_commit="a"*40,input_sha256="b"*64,frames=frames,rate=rate,
            grouper_observer=audit.SCHEMA,grouper_observer_sha256=audit.observer_source_identity(),contexts=refs),
        frames=frames,rate=rate)


def review(data):
    return audit.compare_context_reference([json.dumps(x) for x in data["native"]],
        data["diagnostic"],data["study"],data["reference"],"b"*64,data["frames"],data["rate"],
        "a"*40,"c"*64,PARAMS)


class ContextComparisonTests(unittest.TestCase):
    def test_matching_contexts_do_not_claim_full_song_or_quality_acceptance(self):
        report = review(fixture())
        self.assertTrue(report["same_source_pcm_every_context"])
        self.assertEqual(report["contexts_with_equal_pre_merge_programs"],2)
        self.assertEqual(report["contexts_with_unresolved_pre_merge_programs"],0)
        self.assertTrue(report["full_composition_gate_unchanged"])
        self.assertFalse(report["model_quality_accepted"])
        self.assertFalse(report["release_accepted"])
        self.assertFalse(report["automatic_program_relabeling"])

    def test_label_difference_is_observed_before_writer(self):
        data=fixture()
        data["reference"]["contexts"][0]["grouper"]["naming"]["groups"][0]["chosen"]=68
        report=review(data)
        self.assertEqual(report["contexts_with_different_pre_merge_programs"],1)
        row=report["contexts"][0]
        self.assertTrue(row["pre_merge_partition_equal"])
        self.assertFalse(row["pre_merge_programs_equal"])
        self.assertEqual(row["first_observed_bit_difference"],"pre_merge_naming")
        self.assertFalse(row["numeric_cause_proved"])

    def test_reordered_rows_and_groups_use_membership_not_list_position(self):
        a,na,ca=decoder(members=[[0],[1]])
        b,nb,cb=decoder(members=[[1],[0]],notes=list(reversed(a["notes"])))
        na["groups"][0]["chosen"]=68
        nb["groups"][0]["chosen"]=68
        report=audit.compare_decoders(a,b,na,nb,ca,cb)
        self.assertTrue(report["input_note_pairing_complete"])
        self.assertTrue(report["pre_merge_partition_equal"])
        self.assertTrue(report["pre_merge_programs_equal"])
        self.assertFalse(report["input_note_bits_equal"])

    def test_repartition_and_ambiguity_do_not_invent_group_label_comparisons(self):
        a,na,ca=decoder(members=[[0],[1]])
        b,nb,cb=decoder()
        report=audit.compare_decoders(a,b,na,nb,ca,cb)
        self.assertFalse(report["pre_merge_partition_equal"])
        self.assertIsNone(report["pre_merge_programs_equal"])
        self.assertEqual(report["groups"],[])
        a,na,ca=decoder(notes=[[.25,.55,60.,0.],[.26,.6,60.,1.]])
        report=audit.compare_decoders(a,a,na,na,ca,ca)
        self.assertFalse(report["input_note_pairing_complete"])
        self.assertEqual(report["mutually_unique_rows"],0)
        self.assertIsNone(report["pre_merge_programs_equal"])

    def test_upstream_unassigned_rows_are_explicit_not_wrong_labels(self):
        a,na,ca=decoder()
        b,nb,cb=decoder(members=[[0]])
        b["upstream_tracklet_labels"]=[0,-1]
        row=audit.compare_decoders(a,b,na,nb,ca,cb)
        self.assertTrue(row["input_note_pairing_complete"])
        self.assertFalse(row["assigned_note_pairing_complete"])
        self.assertIsNone(row["pre_merge_partition_equal"])
        self.assertEqual(row["upstream_unassigned_rows"],[1])
        self.assertEqual(row["mutually_unique_but_upstream_unassigned"],[dict(native=1,upstream=1)])
        self.assertEqual(row["paired_subset"]["matched_rows"],1)
        self.assertEqual(row["unmatched_or_ambiguous_native"],[])
        for labels in ([0,0],[-1,-1],[True,-1],[0]):
            b["upstream_tracklet_labels"]=labels
            with self.assertRaises(ValueError):
                audit.compare_decoders(a,b,na,nb,ca,cb)
        b["upstream_tracklet_labels"]=[0,-1]
        with self.assertRaises(ValueError):
            audit.validate_decoder(b,nb,cb)  # native cannot claim upstream omission

    def test_partial_partition_counts_keep_unmatched_and_ambiguity_out(self):
        notes = [[.1,.2,60.,0.],[.4,.5,61.,0.],[.7,.8,62.,0.],
                 [1.,1.1,63.,0.],[1.3,1.4,64.,0.]]
        a,na,ca=decoder(notes=notes,members=[[0,1],[2,3,4]])
        b,nb,cb=decoder(notes=notes[:4],members=[[0,2],[1,3]])
        na["groups"][1]["chosen"]=40
        nb["groups"][1]["chosen"]=40
        row=audit.compare_decoders(a,b,na,nb,ca,cb)
        self.assertFalse(row["input_note_pairing_complete"])
        self.assertIsNone(row["pre_merge_partition_equal"])
        self.assertIsNone(row["pre_merge_programs_equal"])
        part=row["paired_subset"]
        self.assertEqual(part["matched_rows"],4)
        self.assertEqual(part["native_unmatched_rows"],1)
        self.assertEqual(part["possible_pairs"],6)
        self.assertEqual(part["same_group_both"],0)
        self.assertEqual(part["native_merged_pairs"],2)
        self.assertEqual(part["native_split_pairs"],2)
        self.assertEqual(part["different_group_both"],2)
        self.assertEqual(part["chosen_program_equal_rows"],2)
        self.assertFalse(part["full_pairing"])
        self.assertFalse(part["annotation_truth_verified"])

    def test_no_pairs_or_single_pair_does_not_prove_partition_agreement(self):
        a,na,ca=decoder(notes=[[.25,.55,60.,0.],[.26,.6,60.,1.]])
        row=audit.compare_decoders(a,a,na,na,ca,ca)
        self.assertEqual(row["paired_subset"]["matched_rows"],0)
        self.assertIsNone(row["paired_subset"]["partition_agreement"])
        self.assertIsNone(row["paired_subset"]["chosen_program_agreement"])
        a,na,ca=decoder(notes=[[.1,.2,60.,0.]])
        b,nb,cb=decoder(notes=[[.1,.2,60.,0.],[.7,.8,62.,0.]])
        row=audit.compare_decoders(a,b,na,nb,ca,cb)
        self.assertEqual(row["paired_subset"]["matched_rows"],1)
        self.assertIsNone(row["paired_subset"]["partition_agreement"])
        self.assertEqual(row["paired_subset"]["chosen_program_agreement"],1.)

    def test_bit_drift_is_not_instrument_truth_or_proved_numeric_cause(self):
        a,na,ca=decoder()
        b=copy.deepcopy(a)
        b["probs_sha256"]="9"*64
        report=audit.compare_decoders(a,b,na,na,ca,ca)
        self.assertEqual(report["first_observed_bit_difference"],"grouper_predictions")
        self.assertTrue(report["pre_merge_programs_equal"])
        self.assertFalse(report["numeric_cause_proved"])
        b["ratio"]=1.001
        report=audit.compare_decoders(a,b,na,na,ca,ca)
        self.assertEqual(report["first_observed_bit_difference"],"tuning_ratio")

    def test_empty_upstream_is_explicit_and_native_trace_is_still_validated(self):
        data=fixture()
        g=data["reference"]["contexts"][0]["grouper"]
        g.update(decoder=None,naming=None,components=None,params=None,
                 group_info=dict(notes_in=0,retune_ratio=1.),
                 observer_calls=dict(group=1,predict=0,decode=0))
        report=review(data)
        self.assertEqual(report["contexts"][0]["upstream_rows"],0)
        self.assertFalse(report["contexts"][0]["pre_merge_programs_equal"])
        data["native"][1]["notes_sha256"]="0"*64
        with self.assertRaises(ValueError):
            review(data)

    def test_foreign_stale_duplicate_and_weakened_receipts_are_rejected(self):
        def upstream(d):
            return d["reference"]["contexts"][0]["grouper"]
        mutations=[
            ("source",lambda d:d["reference"].update(input_sha256="0"*64)),
            ("upstream_revision",lambda d:d["reference"].update(source_commit="0"*40)),
            ("observer_revision",lambda d:d["reference"].update(grouper_observer_sha256="0"*64)),
            ("missing_context",lambda d:d["reference"]["contexts"].pop()),
            ("foreign_pcm",lambda d:upstream(d)["input"].update(pcm_sha256="9"*64)),
            ("boolean_clock",lambda d:d.update(rate=True)),
            ("boolean_segment",lambda d:d["reference"]["contexts"][0].update(segment_info=True)),
            ("wrong_geometry",lambda d:d["native"][0].update(context=[0,8000])),
            ("boolean_bound",lambda d:d["native"][0].update(core=[False,128000])),
            ("orphan_decoder",lambda d:d["native"].insert(0,copy.deepcopy(d["native"][1]))),
            ("duplicate_decoder",lambda d:d["native"].insert(2,copy.deepcopy(d["native"][1]))),
            ("missing_native_context",lambda d:d["native"].__delitem__(slice(2,4))),
            ("changed_note",lambda d:d["native"][1]["notes"][0].__setitem__(2,61)),
            ("duplicate_member",lambda d:d["native"][1].update(pre_merge_members=[[0,0]])),
            ("missing_member",lambda d:d["native"][1].update(pre_merge_members=[[0]])),
            ("foreign_member",lambda d:d["native"][1].update(pre_merge_members=[[0,2]])),
            ("unknown_field",lambda d:d["native"][1].update(injected=True)),
            ("boolean_dimension",lambda d:d["native"][1].update(dimensions=[73,True,4])),
            ("bad_component",lambda d:upstream(d)["components"]["groups"][0].update(blended=[[68,.6],[71,.3]])),
            ("repeated_prediction",lambda d:upstream(d).update(observer_calls=dict(group=1,predict=2,decode=1))),
            ("boolean_call",lambda d:upstream(d).update(observer_calls=dict(group=True,predict=1,decode=1))),
            ("missing_actual_rows",lambda d:upstream(d).update(group_info=dict(notes_in=0,retune_ratio=1.))),
            ("missing_native_batches",lambda d:d["study"]["pre_merge_naming"].pop()),
            ("extra_inference",lambda d:upstream(d).update(additional_model_inference=True)),
            ("changed_parameters",lambda d:upstream(d).update(parameters_changed=True)),
            ("wrong_pinned_parameters",lambda d:upstream(d).update(pinned_params=dict(PARAMS,min_notes=1))),
            ("changed_min_notes",lambda d:upstream(d).update(params=dict(PARAMS,min_notes=1))),
            ("changed_linkage_parameter",lambda d:upstream(d)["params"].update(tau=.99)),
            ("probe_instead_of_baseline",lambda d:d["study"]["partition_stage_counts"][0].update(probe=True)),
        ]
        for label,mutate in mutations:
            with self.subTest(control=label):
                data=fixture()
                mutate(data)
                with self.assertRaises(ValueError):
                    review(data)


class ObserverLifetimeTests(unittest.TestCase):
    def test_restore_inherited_and_existing_attributes_after_exception(self):
        class Owner:
            def method(self):
                return "original"
        obj=Owner()
        with self.assertRaises(RuntimeError):
            with audit.patched_attribute(obj,"method",lambda:"temporary"):
                self.assertEqual(obj.method(),"temporary")
                raise RuntimeError("stop")
        self.assertNotIn("method",vars(obj))
        self.assertEqual(obj.method(),"original")
        obj.method=lambda:"owned"
        with audit.patched_attribute(obj,"method",lambda:"replacement"):
            self.assertEqual(obj.method(),"replacement")
        self.assertEqual(obj.method(),"owned")


@unittest.skipUnless(importlib.util.find_spec("numpy"),"NumPy observer control runs in the pinned reference venv")
class ObserverCallTests(unittest.TestCase):
    def fake(self, fail=False):
        import numpy as np
        core=types.ModuleType("dettato.grouper.core")
        dec=types.ModuleType("dettato.grouper.decode")
        instruments=types.ModuleType("dettato.grouper.instruments")
        instruments.PROGRAM=np.arange(73)
        instruments.CREDIT=np.eye(73)
        calls=Counter()

        def logits(ids,pred,notes,head,alpha):
            calls["logits"]+=1
            mass=pred["probs"][ids].astype(np.float64).sum(0)
            return np.log(mass/mass.sum())
        dec.track_logits=logits

        def tracklet(pred,on,tau1,tau2,lam):
            calls["tracklet"]+=1
            return np.zeros(len(on),np.int64)
        dec.group_tracklet=tracklet

        def decode(pred,notes,head,tau=.1,tau2=.4,lam=.5,min_notes=30,refine=2,
                   alpha=.5,ec=True,merge=True,absorb=.3,absorb_frac=.25):
            calls["decode"]+=1
            if fail:
                raise RuntimeError("original decode failure")
            labels=dec.group_tracklet(pred,notes[0],tau,tau2,lam)
            ids=np.nonzero(labels>=0)[0]
            if not len(ids):
                return []
            z=dec.track_logits(ids,pred,notes,head,alpha)
            return [(int(np.argmax(z)),ids)]
        core.decode=decode

        class Grouper:
            def __init__(self):
                self.params=dict(PARAMS)

            def predict(self,song):
                calls["predict"]+=1
                n=len(song.meta)
                return dict(probs=np.full((n,73),1/73,np.float32),emb=np.ones((n,4),np.float32),
                            h=np.zeros((n,8),np.float16))

            def group(self,audio,notes,transcriber,tuning=None,run=None):
                calls["group"]+=1
                meta=np.zeros((len(notes),12),np.float32)
                meta[:,:3]=notes
                p=self.predict(types.SimpleNamespace(meta=meta))
                groups=core.decode(p,tuple(meta[:,i].astype(np.float64) for i in range(3)),object(),**self.params)
                return groups,dict(retune_ratio=tuning[3],notes_in=len(notes))

        class Model:
            def __init__(self):
                self.grouper=Grouper()

            def transcribe(self,samples,rate=None):
                calls["transcribe"]+=1
                notes=np.array([[.25,.55,60.],[1.,1.4,64.]],np.float32)
                groups,info=self.grouper.group(samples,notes,None,tuning=(0.,1.,0.,1.),run=(None,None))
                self.output=types.SimpleNamespace(seconds=len(samples)/rate,tracks=groups,info=info)
                return self.output

        return Model(),calls,core,dec,instruments

    def test_one_original_call_unchanged_output_and_restored_methods(self):
        import numpy as np
        model,calls,core,dec,inst=self.fake()
        original_decode,original_logits=core.decode,dec.track_logits
        modules={"dettato.grouper.core":core,"dettato.grouper.decode":dec,"dettato.grouper.instruments":inst}
        with patch.dict(sys.modules,modules):
            out,proof=audit.observed_reference(model,np.zeros(160,np.float32),16000,
                                              dict(core=[0,160],context=[0,160]))
        self.assertIs(out,model.output)
        self.assertEqual({k:calls[k] for k in ("transcribe","predict","decode","group")},
                         dict(transcribe=1,predict=1,decode=1,group=1))
        self.assertEqual(calls["tracklet"],1)
        self.assertEqual(proof["decoder"]["upstream_tracklet_labels"],[0,0])
        self.assertEqual(calls["logits"],3)  # actual naming plus two pure arithmetic summaries
        self.assertFalse(proof["additional_model_inference"])
        self.assertTrue(proof["output_groups_verified"])
        self.assertIs(core.decode,original_decode)
        self.assertIs(dec.track_logits,original_logits)
        self.assertNotIn("predict",vars(model.grouper))
        self.assertNotIn("group",vars(model.grouper))

    def test_original_unassigned_tracklet_is_observed_without_modifying_result(self):
        import numpy as np
        model,calls,core,dec,inst=self.fake()
        dec.group_tracklet=lambda *args:np.array([0,-1],np.int64)
        original=dec.group_tracklet
        modules={"dettato.grouper.core":core,"dettato.grouper.decode":dec,"dettato.grouper.instruments":inst}
        with patch.dict(sys.modules,modules):
            out,proof=audit.observed_reference(model,np.zeros(160,np.float32),16000,
                                              dict(core=[0,160],context=[0,160]))
        self.assertIs(dec.group_tracklet,original)
        self.assertEqual(proof["decoder"]["upstream_tracklet_labels"],[0,-1])
        self.assertEqual(proof["decoder"]["pre_merge_members"],[[0]])
        self.assertEqual(out.tracks[0][1].tolist(),[0])
        self.assertEqual(calls["decode"],1)

    def test_original_failure_restores_every_observer(self):
        import numpy as np
        model,_,core,dec,inst=self.fake(True)
        original_decode,original_logits=core.decode,dec.track_logits
        modules={"dettato.grouper.core":core,"dettato.grouper.decode":dec,"dettato.grouper.instruments":inst}
        with patch.dict(sys.modules,modules),self.assertRaisesRegex(RuntimeError,"original decode"):
            audit.observed_reference(model,np.zeros(160,np.float32),16000,dict(core=[0,160],context=[0,160]))
        self.assertIs(core.decode,original_decode)
        self.assertIs(dec.track_logits,original_logits)
        self.assertNotIn("predict",vars(model.grouper))
        self.assertNotIn("group",vars(model.grouper))


if __name__ == "__main__":
    unittest.main()
