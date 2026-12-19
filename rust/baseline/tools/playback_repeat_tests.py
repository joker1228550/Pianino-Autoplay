#!/usr/bin/env python3
"""Reader contract controls only. These fixtures are never native acceptance."""
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

import playback_repeat_receipt as r


def states():
    """Small in-memory proof states, for testing rejection of altered evidence."""
    rows={}
    for i,step in enumerate(r.STEPS):
        player={str(k):0 for k in r.PLAYER_KEYS}
        player["746"]=r.WHOLE[1]
        values={str(k):0 for k in r.EXTRA_KEYS}
        rows[step]=dict(step=step,ms=i*2500,player=player,
            audition={str(k):-1 for k in r.PLAYER_KEYS},values=values,
            profile_sha256=None,panel={"values":{"9":0}})
    def p(step,phase,identity,enabled,cycles,armed,bounds=r.WHOLE,part="player",frame=0):
        rows[step][part]=dict(zip(map(str,r.PLAYER_KEYS),
            (phase,identity,enabled,cycles,armed,*bounds,frame)))
    def v(step,**values):
        rows[step]["values"].update(values)
    v("data_menu",**{"120":1,"133":0,"134":13,"139":0})
    for step in ("saved_on","before_start","range_saved","restart_no_autoplay","restart_held","reset_cancelled",
                 "source_refused","queue_ready","queue_finished","queue_held","training_ready","training_held"):
        rows[step]["profile_sha256"]=sha256(r.PROFILE_ON).hexdigest()
        v(step,**{"748":1})
    for step in ("default_changed_live","whole_cycle_three","whole_stopped","whole_stop_held",
                 "off_finished","off_held","cas_refused"):
        rows[step]["profile_sha256"]=sha256(r.PROFILE_OFF).hexdigest()
        v(step,**{"748":0})
    for step in ("corrupt_ready","corrupt_refused","corrupt_cancelled"):
        rows[step]["profile_sha256"]=sha256(r.CORRUPT).hexdigest()
        v(step,**{"748":-1})
    rows["save_refused"]["writer_sha256"]=sha256(r.SENTINEL).hexdigest()
    for step in ("save_refused","source_refused","cas_refused"):
        rows[step]["panel"]["values"]["9"]=1
    for prefix,part,bounds,cycles in (("whole","player",r.WHOLE,3),("range","audition",r.MIDDLE,2),
                                     ("all","audition",r.WHOLE,1)):
        p(prefix+"_started",2,3,1,0,1,bounds,part)
        for count in range(1,cycles+1):
            p(prefix+"_cycle_"+{1:"one",2:"two",3:"three"}[count],2,3,1,count,1,bounds,part)
        if prefix!="all":
            for suffix,phase in (("_paused",3),("_pause_held",3),("_resumed",2)):
                p(prefix+suffix,phase,3,1,1,1,bounds,part)
    p("duplicate_start",2,3,1,1,1)
    p("default_changed_live",2,3,1,2,1)
    p("stop_requested",7,3,1,3,0)
    p("whole_stopped",4,3,1,3,0)
    p("whole_stop_held",4,3,1,3,0)
    for prefix,bounds in (("off",r.WHOLE),("training",(0,0))):
        p(prefix+"_started",2,5,0,0,0,bounds)
        p(prefix+"_finished",5,5,0,1,0,bounds)
        p(prefix+"_held",5,5,0,1,0,bounds)
    p("training_ready",0,0,0,0,0,(0,0))
    for step,mask,count in (("middle_selected",2,1),("selection_changed",7,3)):
        v(step,**{"30":1,"43":0,"60":count,"83":mask})
    for step in ("document_replaced","replacement_held"):
        p(step,0,0,0,0,0,r.REPLACED)
        v(step,**{"70":2,"71":72,"43":0,"748":1})
    p("replacement_started",2,7,1,0,1)
    p("replacement_stopped",4,7,1,0,0)
    p("replacement_ready",4,7,1,0,0)
    rows["replacement_ready"]["window_title"]="Pianino Studio | M1 | Stopped"
    for step,phase,current in (("queue_ready",0,0),("queue_first",2,1),("queue_second",2,2),
                               ("queue_finished",5,2),("queue_held",5,2)):
        v(step,**{"210":1,"211":2,"212":current,"215":phase,"216":0,"219":0,"748":1})
    return rows


class ReceiptControls(unittest.TestCase):
    def reject_state(self,mutate):
        rows=states()
        mutate(rows)
        with self.assertRaises((ValueError,AssertionError)):
            r.verify_states(rows)

    def test_control_states_are_consistent(self):
        r.verify_states(states())

    def test_repeat_cannot_silently_open_another_run(self):
        self.reject_state(lambda x:x["whole_cycle_two"]["player"].update({"741":7}))

    def test_cycle_counter_is_not_an_elapsed_timer(self):
        self.reject_state(lambda x:x["whole_cycle_three"].update(ms=x["whole_started"]["ms"]+100))

    def test_selected_bounds_are_not_whole_composition(self):
        self.reject_state(lambda x:x["range_cycle_one"]["audition"].update({"745":0,"746":r.WHOLE[1]}))

    def test_stop_must_disarm_before_owner_refresh(self):
        self.reject_state(lambda x:x["stop_requested"]["player"].update({"744":1}))

    def test_stopped_worker_cannot_publish_new_completion(self):
        self.reject_state(lambda x:x["whole_stop_held"]["player"].update({"743":4}))

    def test_pause_must_freeze_actual_cursor(self):
        self.reject_state(lambda x:x["range_pause_held"]["audition"].update({"747":1}))

    def test_restart_does_not_capture_a_run(self):
        self.reject_state(lambda x:x["restart_no_autoplay"]["player"].update({"741":3}))

    def test_off_finishes_once(self):
        self.reject_state(lambda x:x["off_finished"]["player"].update({"743":2}))

    def test_noop_refusal_cannot_reuse_old_error(self):
        self.reject_state(lambda x:x["source_draft"]["panel"]["values"].update({"9":1}))

    def test_old_document_cannot_reappear(self):
        self.reject_state(lambda x:x["replacement_held"]["values"].update({"70":3,"71":60}))

    def test_replacement_requires_cancelling_a_real_new_run(self):
        self.reject_state(lambda x:x["replacement_started"]["player"].update({"741":0,"740":0}))

    def test_drop_requires_published_stopped_owner_not_only_worker(self):
        self.reject_state(lambda x:x["replacement_ready"].update(window_title="Pianino Studio | M1 | Stopping"))

    def test_queue_cannot_adopt_global_repeat(self):
        self.reject_state(lambda x:x["queue_second"]["values"].update({"212":1,"216":1}))

    def test_training_cannot_adopt_global_repeat(self):
        self.reject_state(lambda x:x["training_started"]["player"].update({"742":1,"744":1}))

    def test_failed_save_cannot_overwrite_writer(self):
        self.reject_state(lambda x:x["save_refused"].update(writer_sha256=sha256(b"changed").hexdigest()))

    def test_corrupt_settings_must_remain_exact(self):
        self.reject_state(lambda x:x["corrupt_cancelled"].update(profile_sha256=sha256(r.PROFILE_OFF).hexdigest()))

    def test_hold_is_longer_than_fixture(self):
        self.reject_state(lambda x:x["off_held"].update(ms=x["off_finished"]["ms"]+100))

    def test_parent_ladder_is_required(self):
        with self.assertRaises((ValueError,AssertionError)):
            r.parent_regressions(dict(schema="pianino.m1.window.v1",passed=True,closed_cleanly=True,review={}))

    def test_public_reader_rejects_diagnostic_and_incomplete_receipts(self):
        # The ordinary reader has no diagnostic opt-in. A focused script cannot
        # turn a synthetic parent marker into the main native acceptance gate.
        with tempfile.TemporaryDirectory(prefix="repeat-reader-unit-") as directory:
            root=Path(directory)
            exe=root/"unit-not-an-executable.bin"
            exe.write_bytes(b"reader-only test fixture")
            source="1"*40
            target=root/r.SUBDIR
            target.mkdir()
            identity=dict(commit=source,exe_sha256=sha256(exe.read_bytes()).hexdigest(),
                          bank_sha256="2"*64,midi_sha256="3"*64)
            main=dict(schema="pianino.m1.window.v1",passed=True,closed_cleanly=True,**identity,
                review={"checks":[dict(step="Four clean repeats",metric=16,index=0,value=4),
                                  dict(step="Only two hits in final repeat",metric=1,index=0,value=2)]},
                queue=dict(clean_exits=4,natural_transition_ms=1700))
            raw=json.dumps(main).encode()
            (root/"window-check.json").write_bytes(raw)
            valid=dict(schema=r.SCHEMA,**identity,passed=True,clean_exits=3,fixture_clocked_output=True,
                main_window_bound=True,main_window_sha256=sha256(raw).hexdigest(),
                physical_input=False,physical_sound=False,physical_game=False,narrator_manual=False,
                production_acceptance=False,diagnostic_only=False,forced_completion=False,queued_worker_race_claim=False)
            for mutation,reason in ((dict(schema="pianino.playback-repeat.diagnostic.v1"),"source identity"),
                                    (dict(diagnostic_only=True),"diagnostic_only"),
                                    (dict(main_window_bound=False),"parent build"),
                                    (dict(passed=False),"incomplete")):
                report=dict(valid,**mutation)
                (target/"check.json").write_text(json.dumps(report),encoding="utf-8")
                with self.assertRaisesRegex((ValueError,AssertionError),reason):
                    r.verify(root,exe,source)


if __name__=="__main__":
    unittest.main(verbosity=2)
