#!/usr/bin/env python3
"""Reader rejection controls; synthetic fixtures are never native acceptance."""
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import struct
import tempfile
import unittest

import legacy_timing_receipt as r


def signed(raw):
    return raw+sha256(raw).digest()


def single(kind,source):
    name=b"source.autoplay"
    return signed(b"PNPROJ01"+kind+struct.pack("<4I",1,len(name),len(source),0)+sha256(source).digest()+name+source)


def rules():
    data=bytearray(b"LRT1"+struct.pack("<5I",60,104,25,6,0))
    for code,pair in r.NEW_PAUSES.items():
        data+=struct.pack("<HIB",int(code),*pair)
    return bytes(data)


def vlq(value):
    out=[value&127]
    while value>>7:
        value>>=7
        out.append(128|(value&127))
    return bytes(reversed(out))


def active(duration=471000):
    body=bytearray(b"\0\xff\x51\x03\x07\xa1\x20\0\xff\x7f\x1b\x7dPNTR01"+b"\0\x01"*10)
    cursor=0
    for pitch,start in enumerate((0,121000,291000,351000,411000),60):
        tick=start//20
        body+=vlq(tick-cursor)+bytes((144,pitch,90))
        body+=vlq(1250)+bytes((128,pitch,0))
        cursor=tick+1250
    body+=vlq(duration//20-cursor)+b"\xff\x2f\0"
    midi=b"MThd\0\0\0\x06\0\0\0\x01\x61\xa8MTrk"+struct.pack(">I",len(body))+body
    return single(b"MIDI",midi)


def project(text=None,performance=b"",rule_bytes=None):
    text=(r.TEXT+"q" if text is None else text).encode()
    rule_bytes=rules() if rule_bytes is None else rule_bytes
    source=single(b"NOTE",r.SOURCE)
    return signed(b"PNPROJ07LTXT"+struct.pack("<4I",1,len(source),len(performance),len(text))
                  +sha256(r.SOURCE).digest()+struct.pack("<4I",len(text),len(text),0,len(rule_bytes))
                  +source+performance+text+rule_bytes)


def files():
    return {"source.autoplay":r.SOURCE,"review-on.v1":r.REVIEW_ON,"writer.v1":r.SENTINEL,"saved-on.v1":r.PROFILE_ON,
            "draft-save.pianino":project(),"applied-save.pianino":project(performance=active()),
            "invalid-save.pianino":project(r.TEXT+"q[",performance=active()),"corrupt-before.v1":r.CORRUPT,
            "corrupt-after.v1":r.CORRUPT,"source-after.autoplay":r.SOURCE}


def states():
    rows={}
    for ordinal,step in enumerate(r.STEPS):
        values={str(k):0 for k in r.KEYS}
        wanted,pauses=r.expected_editor(step)
        values.update({str(k):v for k,v in wanted.items()})
        profile=r.CORRUPT if wanted[774]==-1 else r.PROFILE_ON if wanted[774] else None
        row=dict(step=step,ms=ordinal*100,values=values,pauses=deepcopy(pauses),
                 source_sha256=sha256(r.SOURCE).hexdigest(),profile_sha256=sha256(profile).hexdigest() if profile else None,
                 writer_sha256=sha256(r.SENTINEL).hexdigest() if step=="save_refused" else None,panel=None)
        if step in r.PANELS:
            v,p=r.PANELS[step]
            row["panel"]=dict(values=deepcopy(v),pauses=deepcopy(p))
        rows[step]=row
    return rows


class ReaderControls(unittest.TestCase):
    def reject_state(self,mutate):
        rows=states()
        mutate(rows)
        with self.assertRaises((ValueError,AssertionError)):
            r.verify_states(rows)

    def test_consistent_control_states(self):
        r.verify_states(states())

    def test_cancel_cannot_change_live_rules(self):
        self.reject_state(lambda x:x["cancelled"]["values"].update({"762":60}))

    def test_cancel_cannot_publish_checkbox(self):
        self.reject_state(lambda x:x["cancelled"].update(profile_sha256=sha256(r.PROFILE_ON).hexdigest()))

    def test_invalid_numeric_apply_is_an_observed_refusal(self):
        self.reject_state(lambda x:x["invalid_normal"]["panel"]["values"].update({"10":0}))

    def test_review_import_is_candidate_only(self):
        self.reject_state(lambda x:x["review_imported"]["values"].update({"774":1}))

    def test_zero_pause_still_gets_manual_marker(self):
        self.reject_state(lambda x:x["rules_nudged"]["panel"]["pauses"].update({"58":[0,0]}))

    def test_raw_space_and_alias_key_are_not_nudged(self):
        self.reject_state(lambda x:x["rules_nudged"]["panel"]["pauses"].update({"32":[22,1]}))
        self.reject_state(lambda x:x["rules_nudged"]["panel"]["pauses"].update({"64":[85,1]}))

    def test_writer_failure_keeps_file_and_live_editor(self):
        self.reject_state(lambda x:x["save_refused"].update(writer_sha256=sha256(b"lost").hexdigest()))
        self.reject_state(lambda x:x["save_refused"]["values"].update({"762":60}))

    def test_rules_commit_is_one_history_transaction(self):
        self.reject_state(lambda x:x["undo_rules"]["values"].update({"767":1}))
        self.reject_state(lambda x:x["undo_rules"]["values"].update({"762":60}))

    def test_text_undo_precedes_rules_undo(self):
        self.reject_state(lambda x:x["undo_text"]["values"].update({"762":55}))
        self.reject_state(lambda x:x["undo_text"]["values"].update({"162":8}))

    def test_document_undo_does_not_revert_profile(self):
        self.reject_state(lambda x:x["undo_rules"]["values"].update({"774":0}))

    def test_rule_draft_does_not_replace_last_good(self):
        self.reject_state(lambda x:x["draft_saved"]["values"].update({"772":471000}))

    def test_restart_preserves_content_without_durable_undo(self):
        self.reject_state(lambda x:x["valid_restart"]["values"].update({"767":1}))
        self.reject_state(lambda x:x["valid_restart"]["values"].update({"766":0}))

    def test_restart_never_starts_playback(self):
        self.reject_state(lambda x:x["valid_restart"]["values"].update({"0":1}))
        self.reject_state(lambda x:x["invalid_restart"]["values"].update({"43":1}))

    def test_invalid_draft_preserves_last_good_and_error(self):
        self.reject_state(lambda x:x["invalid_restart"]["values"].update({"772":375000}))
        self.reject_state(lambda x:x["invalid_restart"]["values"].update({"775":0,"164":-1}))

    def test_corrupt_profile_bytes_cannot_be_reset(self):
        self.reject_state(lambda x:x["corrupt_cancelled"].update(profile_sha256=sha256(r.PROFILE_ON).hexdigest()))

    def test_midi_never_offers_legacy_editor(self):
        self.reject_state(lambda x:x["midi_source"]["values"].update({"760":1}))

    def test_independent_codec_control(self):
        decoded=r.decode_project(project(performance=active()))
        self.assertEqual(decoded["rules"],r.expected_rules())
        self.assertEqual(r.performance(decoded["active"])["duration_us"],471000)

    def test_corrupt_checksum_and_old_schema_are_rejected(self):
        raw=bytearray(project())
        raw[-1]^=1
        with self.assertRaises(ValueError):
            r.decode_project(raw)
        for change in (lambda x:x.__setitem__(slice(0,8),b"PNPROJ05"),
                       lambda x:x.__setitem__(slice(8,12),b"TEXT"),
                       lambda x:struct.pack_into("<I",x,12,2)):
            payload=bytearray(project()[:-32]); change(payload)
            with self.assertRaises(ValueError):
                r.decode_project(signed(payload))

    def test_rules_reject_duplicate_and_invalid_manual_entries(self):
        for offset,value,format in ((24+7,32,"<H"),(24+6,2,"<B"),(4,0,"<I"),(24,91,"<H")):
            altered=bytearray(rules())
            struct.pack_into(format,altered,offset,value)
            with self.assertRaises(ValueError):
                r.decode_project(project(rule_bytes=altered))

    def test_complete_retained_files_and_missing_rules_rejection(self):
        with tempfile.TemporaryDirectory(prefix="timing-reader-unit-") as directory:
            root=Path(directory)
            data=files()
            def descriptors():
                rows=[]
                for name in r.FILES:
                    raw=data[name]
                    (root/name).write_bytes(raw)
                    rows.append(dict(file=name,bytes=len(raw),sha256=sha256(raw).hexdigest()))
                return rows
            r.verify_files(root,descriptors())
            old=bytearray(rules()); old[24+6]=1
            data["applied-save.pianino"]=project(performance=active(),rule_bytes=old)
            with self.assertRaisesRegex(ValueError,"rules/manual"):
                r.verify_files(root,descriptors())

    def test_invalid_saved_draft_cannot_replace_active_even_with_valid_hashes(self):
        with tempfile.TemporaryDirectory(prefix="timing-active-unit-") as directory:
            root=Path(directory)
            data=files()
            data["invalid-save.pianino"]=project(r.TEXT+"q[",performance=active(duration=472000))
            rows=[]
            for name in r.FILES:
                raw=data[name]; (root/name).write_bytes(raw)
                rows.append(dict(file=name,bytes=len(raw),sha256=sha256(raw).hexdigest()))
            with self.assertRaisesRegex(ValueError,"last-good"):
                r.verify_files(root,rows)

    def test_file_reader_rejects_path_escape_and_digest_mismatch(self):
        with tempfile.TemporaryDirectory(prefix="timing-path-unit-") as directory:
            root=Path(directory)
            (root/"file.bin").write_bytes(b"x")
            for row in (dict(file="../file.bin",bytes=1,sha256=sha256(b"x").hexdigest()),
                        dict(file="file.bin",bytes=1,sha256=sha256(b"y").hexdigest())):
                with self.assertRaises(ValueError):
                    r.checked(root,row)

    def test_proof_command_budget_is_fixed_and_small(self):
        rows=states()
        owners={label:dict(pid=100+i,hwnd=1000+i) for i,label in enumerate(("ordinary","valid_restart","invalid_restart","midi"))}
        for step in r.PANELS:
            owner=owners["invalid_restart" if step.startswith("corrupt_") else "ordinary"]
            rows[step]["pid"]=owner["pid"]
            rows[step]["panel"]["hwnd"]=2000+owner["pid"]
        actions=r.expected_actions(rows,owners)
        self.assertLess(len(actions),100)
        self.assertEqual(len(actions),len({label for label,_ in actions}))
        self.assertEqual(actions[-1],("client_quit",dict(op="quit")))

    def test_public_reader_refuses_diagnostic_or_partial_acceptance(self):
        with tempfile.TemporaryDirectory(prefix="timing-public-unit-") as directory:
            parent=Path(directory)
            exe=parent/"not-a-PE.bin"; exe.write_bytes(b"reader control only")
            commit="1"*40
            root=parent/r.SUBDIR; root.mkdir()
            identity=dict(commit=commit,exe_sha256=sha256(exe.read_bytes()).hexdigest(),bank_sha256="2"*64,midi_sha256="3"*64)
            main=json.dumps(dict(schema="pianino.m1.window.v1",passed=True,closed_cleanly=True,**identity)).encode()
            (parent/"window-check.json").write_bytes(main)
            report=dict(schema=r.SCHEMA,**identity,passed=True,clean_exits=4,fixture_clocked_output=True,
                        main_window_bound=True,main_window_sha256=sha256(main).hexdigest(),physical_input=False,
                        physical_sound=False,physical_game=False,narrator_manual=False,production_acceptance=False,
                        diagnostic_only=False,live_recommendation_claim=False)
            for change,reason in ((dict(passed=False),"incomplete"),(dict(diagnostic_only=True),"diagnostic_only"),
                                  (dict(main_window_bound=False),"parent build"),(dict(schema=r.SCHEMA+".diagnostic"),"source identity")):
                (root/"check.json").write_text(json.dumps(dict(report,**change)),encoding="utf-8")
                with self.assertRaisesRegex(ValueError,reason):
                    r.verify(parent,exe,commit)


if __name__=="__main__":
    unittest.main(verbosity=2)
