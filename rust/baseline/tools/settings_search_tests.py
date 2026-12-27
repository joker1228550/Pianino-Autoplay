"""Reader-only adversarial checks; these do not claim Windows execution."""
import copy
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

from settings_search_receipt import (DESTINATIONS, DIAGNOSTIC_SCHEMA, SCHEMA, SUBDIR,
    checked, expected_actions, native_panel, numbers, receipt_mode, search_nodes, transcript, verify)


class ReaderTests(unittest.TestCase):
    def test_adaptation_preparation_requires_its_stable_command_before_each_export(self):
        actions=expected_actions()
        self.assertEqual(actions[0],("before_prepare","invoke","studio.game",""))
        self.assertEqual(actions[-1],("after_prepare","invoke","studio.game",""))
        def read(root, sequence):
            records=[("bind_main",dict(op="bind",hwnd=88,pid=77))]
            records += [(label,dict(op=op,id=identity,text=text)) for label,op,identity,text in sequence]
            records += [("quit",dict(op="quit"))]
            lines=[json.dumps(dict(ready=True,apartment="MTA",api="System.Windows.Automation")).encode()+b"\n"]
            commands=[]
            for ordinal,(label,request) in enumerate(records,1):
                line=json.dumps(dict(ok=True)).encode()+b"\n"
                lines.append(line)
                commands.append(dict(ordinal=ordinal,label=label,request=request,
                    response_bytes=len(line),response_sha256=sha256(line).hexdigest()))
            raw=b"".join(lines); (root/"uia.jsonl").write_bytes(raw)
            report=dict(commands=commands,client_exit=0,
                transcript=dict(file="uia.jsonl",bytes=len(raw),sha256=sha256(raw).hexdigest()))
            return transcript(root,report,77,88)
        with tempfile.TemporaryDirectory(prefix="settings-search-command-") as temp:
            root=Path(temp)
            read(root,actions)
            variants=[actions[1:],actions[:-1],actions[1:-1],actions[::-1],actions+[actions[-1]]]
            for index in (0,len(actions)-1):
                wrong=list(actions)
                label,op,_,text=wrong[index]
                wrong[index]=(label,op,"studio.performance",text)
                variants.append(wrong)
            for changed in variants:
                with self.subTest(actions=changed), self.assertRaisesRegex(ValueError,"action coverage/order"):
                    read(root,changed)

    def test_diagnostic_receipt_never_satisfies_ordinary_native_gate(self):
        with tempfile.TemporaryDirectory(prefix="settings-search-diagnostic-reader-") as temp:
            root=Path(temp)/SUBDIR; root.mkdir()
            exe=Path(temp)/"owned-exe.bin"; exe.write_bytes(b"identity only; never executed")
            commit="a"*40
            report=dict(schema=DIAGNOSTIC_SCHEMA, commit=commit, diagnostic_only=True,
                main_window_bound=False, native_acceptance=False,
                exe_sha256=sha256(exe.read_bytes()).hexdigest())
            (root/"check.json").write_text(json.dumps(report),encoding="utf-8")
            with self.assertRaisesRegex(ValueError,"cannot satisfy the native gate"):
                verify(root,exe,commit)
            with self.assertRaisesRegex(ValueError,"process incomplete"):
                verify(root,exe,commit,allow_diagnostic=True)
            self.assertFalse((root.parent/"window-check.json").exists())

    def test_diagnostic_mode_requires_exact_nonacceptance_claims(self):
        native=dict(schema=SCHEMA,diagnostic_only=False,main_window_bound=True)
        diagnostic=dict(schema=DIAGNOSTIC_SCHEMA,diagnostic_only=True,
            main_window_bound=False,native_acceptance=False)
        self.assertFalse(receipt_mode(native))
        self.assertTrue(receipt_mode(diagnostic,True))
        for change in (dict(schema=SCHEMA),dict(diagnostic_only=False),dict(diagnostic_only=1),
                       dict(main_window_bound=True),dict(main_window_bound=0),
                       dict(native_acceptance=True),dict(native_acceptance=0)):
            with self.subTest(change=change):
                with self.assertRaises(ValueError):receipt_mode({**diagnostic,**change},True)
        with self.assertRaises(ValueError):receipt_mode(diagnostic,1)

    def test_integer_metrics_reject_boolean_disguised_as_one(self):
        numbers({"1":1, "4":2}, {1:1,4:2}, "valid")
        with self.assertRaises(ValueError):
            numbers({"1":True, "4":2}, {1:1,4:2}, "boolean")
        with self.assertRaises(ValueError):
            numbers({"1":1, "4":2, "99":0}, {1:1,4:2}, "extra")

    def panel(self):
        spec=DESTINATIONS["midi"]
        return dict(hwnd=202,pid=41,owner_hwnd=101,**{"class":spec["window_class"]},
            caption=spec["caption"],client=spec["size"],dpi=96,visible=True,
            values={str(k):v for k,v in spec["values"].items()},
            labels={str(k):v for k,v in spec["labels"].items()},
            child_pids={str(k):41 for k in spec["labels"]},cancel_control_id=1005,cancel_enabled=True)

    def test_native_identity_requires_owned_parent_children_and_real_current_values(self):
        spec=DESTINATIONS["midi"]
        native_panel(self.panel(),spec,41,101)
        mutations=(lambda p:p.update(owner_hwnd=999), lambda p:p.update(pid=42),
                   lambda p:p.update(hwnd=101), lambda p:p["child_pids"].update({"1005":42}),
                   lambda p:p["values"].update({"9":1}), lambda p:p["labels"].update({"1012":"+1 октава"}),
                   lambda p:p.update(cancel_enabled=False), lambda p:p.update(visible=False))
        for mutate in mutations:
            with self.subTest(mutation=mutate):
                p=self.panel(); mutate(p)
                with self.assertRaises(ValueError):native_panel(p,spec,41,101)

    def test_search_proves_actual_value_and_invokable_destination_without_hidden_binding(self):
        spec=DESTINATIONS["midi"]
        good={"controls.find":dict(value="импорт октава",patterns=[10002],enabled=True),
              spec["identity"]:dict(name=spec["title"],patterns=[10000],enabled=True,offscreen=False)}
        search_nodes(good,"импорт октава",spec)
        for change in ("stale-query","hidden-binding","hidden-save","disabled","offscreen","wrong-name","no-invoke"):
            p=copy.deepcopy(good)
            if change=="stale-query":p["controls.find"]["value"]="данные"
            elif change=="hidden-binding":p["controls.bind.72"]={}
            elif change=="hidden-save":p["controls.save"]={}
            elif change=="disabled":p[spec["identity"]]["enabled"]=False
            elif change=="offscreen":p[spec["identity"]]["offscreen"]=True
            elif change=="wrong-name":p[spec["identity"]]["name"]="Открыть данные"
            else:p[spec["identity"]]["patterns"]=[]
            with self.subTest(change=change):
                with self.assertRaises(ValueError):search_nodes(p,"импорт октава",spec)

    def test_empty_result_cannot_leave_hidden_clear_controls(self):
        nodes={"controls.find":dict(value="неттакой настройки",patterns=[10002],enabled=True)}
        search_nodes(nodes,"неттакой настройки",no_results=True)
        nodes["controls.clear.72"]={}
        with self.assertRaises(ValueError):search_nodes(nodes,"неттакой настройки",no_results=True)

    def test_retained_bytes_reject_path_escape_symlink_and_false_size(self):
        with tempfile.TemporaryDirectory(prefix="settings-search-reader-") as temp:
            root=Path(temp); p=root/"retained.bin"; p.write_bytes(b"owned")
            row=dict(file=p.name,bytes=5,sha256=sha256(b"owned").hexdigest())
            self.assertEqual(checked(root,row),b"owned")
            for bad in ({**row,"file":"../retained.bin"},{**row,"bytes":6},{**row,"bytes":True},
                        {**row,"sha256":"0"*64},{**row,"file":"C:retained.bin"}):
                with self.assertRaises(ValueError):checked(root,bad)
            link=root/"linked.bin"
            try:link.symlink_to(p)
            except (OSError,NotImplementedError):return
            with self.assertRaises(ValueError):checked(root,{**row,"file":link.name})


if __name__=="__main__":
    unittest.main()
