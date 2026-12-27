import copy
import ast
from pathlib import Path
from types import SimpleNamespace
import unittest

from diagnostic_cycle_receipt import (screen_summary, histogram_delta, diagnose_growth, flush_work_summary,
                                      search_reentry_action, validate_reopen)


def fixture():
    rows=[]
    for i in range(50):
        handles=200 if i<25 else 203
        rows.append(dict(private_bytes=1000000,working_set_bytes=2000000,
            handles=handles,gdi=47,user_objects=14,cpu_100ns=i*100,
            handle_types=dict(status="observed",count=handles,by_type={"18":handles}),
            providers=dict(created=i*3+5,dropped=i*3,registry=5,retired=0,disconnect_failed=0)))
    keys=("private_bytes","working_set_bytes","handles","gdi","user_objects")
    resources=dict(warmup_cycles=3,baseline={k:rows[3][k] for k in keys},
        final={k:rows[-1][k] for k in keys},private_growth=0.,
        private_growth_within_10_percent=True,handle_medians_not_increased=False,
        measured_process_cpu_seconds=4900/10000000)
    return rows,resources


class FailedReceiptTests(unittest.TestCase):
    def reopened(self, editor=True):
        node=dict(automation_id="controls.find",process_id=41,enabled=True,offscreen=False,
                  control_type=50004 if editor else 50000,patterns=[10002] if editor else [10000])
        if editor:node.update(value_readonly=False,value="диагностика отчёт")
        actions=[("owner_bind_2",dict(op="bind",hwnd=71,pid=41)),
                 ("find_owner_2",dict(op="node",id="controls.find"))]
        if not editor:actions.append(("find_2",dict(op="invoke",id="controls.find")))
        actions.extend([("query_2",dict(op="set-value",id="controls.find",text="диагностика отчёт")),
                        ("open_2",dict(op="invoke",id="controls.open-diagnostics")),
                        ("panel_bind_2",dict(op="bind-native-settings",hwnd=81,pid=41)),
                        ("close_2",dict(op="invoke",id="114"))])
        commands=[dict(ordinal=i,label=label,request=request) for i,(label,request) in enumerate(actions,1)]
        replies=[dict(ok=True,result=node if i==1 else {}) for i in range(len(commands))]
        return commands,replies,dict(index=2,command=len(commands),panel=81)

    def test_reopen_reader_binds_both_current_provider_routes_to_retained_response(self):
        for editor in (True,False):
            with self.subTest(editor=editor):
                commands,replies,cycle=self.reopened(editor)
                validate_reopen(commands,replies,cycle,41,71)
                # A second transcript session starts at command one, while
                # the same route can also follow earlier retained commands.
                prefix=[dict(ordinal=i,label="earlier",request={}) for i in range(1,4)]
                shifted=[{**row,"ordinal":row["ordinal"]+3} for row in commands]
                validate_reopen(prefix+shifted,[{}, {}, {}]+replies,{**cycle,"command":cycle["command"]+3},41,71)

    def test_reopen_reader_rejects_changed_owner_provider_query_and_target(self):
        for editor in (True,False):
            commands,replies,cycle=self.reopened(editor)
            for offset,field,value in ((0,"pid",42),(0,"hwnd",72),(1,"id","controls.other"),
                                       (-4,"op","invoke"),(-4,"text","other query"),
                                       (-4,"id","controls.other"),(-3,"id","controls.open-data"),
                                       (-3,"op","set-value"),(-2,"hwnd",82),(-2,"pid",42)):
                bad=copy.deepcopy(commands);bad[offset]["request"][field]=value
                with self.subTest(editor=editor,offset=offset,field=field),self.assertRaises(ValueError):
                    validate_reopen(bad,replies,cycle,41,71)
            bad=copy.deepcopy(replies);bad[1]["result"]["process_id"]=42
            with self.assertRaises(ValueError):validate_reopen(commands,bad,cycle,41,71)
            bad=copy.deepcopy(commands);bad[1]["label"]="find_2"
            with self.assertRaises(ValueError):validate_reopen(bad,replies,cycle,41,71)
            with self.assertRaises(ValueError):validate_reopen(commands,[],cycle,41,71)
            with self.assertRaises(ValueError):validate_reopen(commands,replies,{**cycle,"command":1},41,71)

    def test_reopen_reader_rejects_extra_invoke_on_retained_edit_and_missing_button_invoke(self):
        for commands_editor,reply_editor in ((True,False),(False,True)):
            commands,_,cycle=self.reopened(commands_editor)
            _,replies,_=self.reopened(reply_editor)
            with self.assertRaises(ValueError):validate_reopen(commands,replies,cycle,41,71)

    def test_current_owned_search_distinguishes_button_and_restored_value(self):
        button=dict(automation_id="controls.find",process_id=41,enabled=True,offscreen=False,
                    control_type=50000,patterns=[10000])
        editor={**button,"control_type":50004,"patterns":[10002],"value_readonly":False,"value":"диагностика отчёт"}
        self.assertEqual(search_reentry_action(button,41),"invoke")
        self.assertEqual(search_reentry_action(editor,41),"value")
        for field,value in (("automation_id","controls.other"),("process_id",42),("process_id",True),
                            ("enabled",False),("enabled",1),("offscreen",True),("offscreen",0),
                            ("control_type",50020),("patterns",[10000,10002]),("patterns",[True])):
            for node in (button,editor):
                with self.subTest(field=field,value=value),self.assertRaises(ValueError):
                    search_reentry_action({**node,field:value},41)
        for change in ({"value_readonly":True},{"value_readonly":0},{"value":"other query"},{"patterns":[]}):
            with self.subTest(change=change),self.assertRaises(ValueError):search_reentry_action({**editor,**change},41)
        for pid in (0,True,"41"):
            with self.assertRaises(ValueError):search_reentry_action(editor,pid)

    def test_actual_reentry_sends_one_query_and_never_invokes_active_edit(self):
        source=ast.parse(Path(__file__).with_name("diagnostic_close_cycles.py").read_bytes())
        cycles=next(item for item in source.body if isinstance(item,ast.ClassDef) and item.name=="Cycles")
        method=next(item for item in cycles.body if isinstance(item,ast.FunctionDef) and item.name=="reenter_search")
        declaration=ast.ClassDef(name="Route",bases=[],keywords=[],body=[method],decorator_list=[])
        namespace=dict(search_reentry_action=search_reentry_action)
        exec(compile(ast.fix_missing_locations(ast.Module(body=[declaration],type_ignores=[])),
                     "actual diagnostic search reentry","exec"),namespace)

        class Driver(namespace["Route"]):
            def __init__(self,editor=True,foreign=False):
                self.editor,self.foreign,self.actions=editor,foreign,[]
                self.host=SimpleNamespace(main=71,process=SimpleNamespace(pid=41),metric=self.metric)
            def metric(self,key):return {133:int(self.editor),135:1,137:8}[key]
            def call(self,label,op,**args):
                self.actions.append((label,op,args))
                if op=="node":
                    node=dict(automation_id="controls.find",process_id=42 if self.foreign else 41,
                        enabled=True,offscreen=False,control_type=50004 if self.editor else 50000,
                        patterns=[10002] if self.editor else [10000])
                    if self.editor:node.update(value_readonly=False,value="диагностика отчёт")
                    return dict(ok=True,result=node)
                if op=="invoke":self.editor=True
                return dict(ok=True)
            def wait(self,test,label):
                if not test():raise AssertionError(label)

        for editor in (False,True):
            route=Driver(editor);route.reenter_search(2)
            expected=[("owner_bind_2","bind",dict(hwnd=71,pid=41)),
                      ("find_owner_2","node",dict(id="controls.find"))]
            if not editor:expected.append(("find_2","invoke",dict(id="controls.find")))
            expected.append(("query_2","set-value",dict(id="controls.find",text="диагностика отчёт")))
            self.assertEqual(route.actions,expected)
        foreign=Driver(foreign=True)
        with self.assertRaises(ValueError):foreign.reenter_search(2)
        self.assertFalse(any(op in ("invoke","set-value") for _,op,_ in foreign.actions))

    def test_native_idle_flush_counters_and_negative_controls(self):
        before=dict(idle=30, deferred=2, wake_only=1, batch=10, listener=8)
        after=dict(idle=330, deferred=4, wake_only=10, batch=80, listener=62)
        evidence=dict(before=before, after=after)
        result=flush_work_summary(evidence)
        self.assertEqual(result["delta"],dict(idle=300, deferred=2, wake_only=9,
                                             batch=70, listener=54))
        self.assertTrue(result["resource_gate_unchanged"])
        for key,value in (("idle",30),("batch",9),("listener",81),
                          ("listener",8),("deferred",-1),("wake_only",True)):
            bad=copy.deepcopy(evidence); bad["after"][key]=value
            with self.subTest(key=key,value=value),self.assertRaises(ValueError):
                flush_work_summary(bad)
        with self.assertRaises(ValueError):
            flush_work_summary({"before":before})

    def test_completed_failed_resource_screen_is_not_pass(self):
        rows,expected=fixture()
        got,passed=screen_summary(rows,expected)
        self.assertEqual(got,expected)
        self.assertFalse(passed)
        result=diagnose_growth(rows,dict(before_final_exit=rows[3],after_final_exit=rows[-1]))
        self.assertEqual(result["settled_handle_type_delta"],{"18":3})
        self.assertEqual(result["changed_cycle_pairs"],1)
        self.assertEqual(result["largest_handle_increase"],3)
        self.assertEqual(result["live_providers_at_last"],5)
        self.assertFalse(result["root_cause_proven"])

    def test_forged_counter_or_status_fails(self):
        rows,expected=fixture()
        for key,value in (("handle_medians_not_increased",True),("private_growth",.01),
                          ("measured_process_cpu_seconds",1),("warmup_cycles",4)):
            bad=copy.deepcopy(expected); bad[key]=value
            with self.subTest(key=key),self.assertRaises(ValueError):
                screen_summary(rows,bad)
        with self.assertRaises(ValueError):
            screen_summary(rows[:8],expected)

    def test_unavailable_histogram_does_not_fabricate_type(self):
        rows,_=fixture()
        other=copy.deepcopy(rows[-1])
        other["handle_types"]={"status":"bounded-refusal"}
        self.assertIsNone(histogram_delta(rows[0],other))


if __name__=="__main__":
    unittest.main()
