"""Reader-only adversarial checks; these do not claim Windows execution."""
import copy
import ast
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

from accessibility_receipt import require
from settings_search_receipt import (DESTINATIONS, DIAGNOSTIC_SCHEMA, MIDI, SCHEMA, SUBDIR,
    checked, data_command_search, native_panel, numbers, owned_action, receipt_mode,
    retained_data_command_search, retained_native_search, search_nodes, verify)


class ReaderTests(unittest.TestCase):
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

    def test_native_return_requires_retained_search_cursor_selection_and_exact_query(self):
        spec=DESTINATIONS["midi"]
        values={"120":1,**{str(k):v for k,v in {132:0,133:1,134:13,135:1,136:1,137:2,138:0,139:0}.items()}}
        nodes={"controls.find":dict(value=spec["query"],patterns=[10002],enabled=True),
               spec["identity"]:dict(name=spec["title"],patterns=[10000],enabled=True,offscreen=False)}
        retained_native_search(values,values,values,nodes,spec)
        for stage in (0,1,2):
            for key,value in (("120",0),("133",0),("134",0),("135",0),("136",2),("137",1),("138",1),("139",1),("138",False)):
                rows=[dict(values),dict(values),dict(values)];rows[stage][key]=value
                with self.subTest(stage=stage,key=key,value=value),self.assertRaises(ValueError):
                    retained_native_search(*rows,nodes,spec)
        bad=copy.deepcopy(nodes);bad["controls.find"]["value"]="импорт"
        with self.assertRaises(ValueError):retained_native_search(values,values,values,bad,spec)
        with self.assertRaises(ValueError):retained_native_search(values,values,values,{},spec)

    def data_command_nodes(self):
        return {
            "controls.find":dict(value="данные",patterns=[10002],enabled=True,focused=True),
            "controls.search.open":dict(name="Открыть: Данные и место",control_type=50000,
                enabled=True,offscreen=False,patterns=[10000]),
            "controls.search.result":dict(name="Данные и место · Настройки → Библиотека и данные · Контекст: Студия"),
            "controls.bind.72":dict(control_type=50000,enabled=True,offscreen=False,patterns=[10000],focused=False),
        }

    def test_data_command_keeps_open_separate_from_assignment_and_exact_visible_destination(self):
        good=self.data_command_nodes()
        data_command_search(good)
        mutations=(
            lambda p:p["controls.find"].update(value="старые данные"),
            lambda p:p["controls.find"].update(focused=False),
            lambda p:p["controls.search.open"].update(name="Открыть: Перенос прежней программы"),
            lambda p:p["controls.search.open"].update(enabled=False),
            lambda p:p["controls.search.open"].update(offscreen=True),
            lambda p:p["controls.search.open"].update(patterns=[]),
            lambda p:p["controls.search.result"].update(name="Данные и место"),
            lambda p:p["controls.bind.72"].update(focused=True),
            lambda p:p["controls.bind.72"].update(focused=0),
            lambda p:p.pop("controls.bind.72"),
            lambda p:p.update({"controls.bind.71":{}}),
            lambda p:p.update({"controls.clear.72":{}}),
            lambda p:p.update({"controls.open-data":{}}),
            lambda p:p.update({"controls.save":{}}),
        )
        for mutate in mutations:
            with self.subTest(mutation=mutate):
                nodes=copy.deepcopy(good);mutate(nodes)
                with self.assertRaises(ValueError):data_command_search(nodes)

    def test_data_enter_and_back_require_two_results_and_the_exact_retained_find_visit(self):
        values={str(k):v for k,v in {120:1,132:1,133:1,134:13,135:0,136:2,137:0,138:0,139:0}.items()}
        nodes=self.data_command_nodes()
        retained_data_command_search(values,values,values,values,nodes,nodes,nodes)
        for stage in range(4):
            for key,value in (("120",0),("132",2),("133",0),("134",0),("135",1),
                              ("136",1),("136",3),("137",4),("138",1),("139",1),("132",True)):
                rows=[dict(values) for _ in range(4)];rows[stage][key]=value
                with self.subTest(stage=stage,key=key,value=value),self.assertRaises(ValueError):
                    retained_data_command_search(*rows,nodes,nodes,nodes)
        for stage in range(3):
            snapshots=[copy.deepcopy(nodes) for _ in range(3)]
            snapshots[stage]["controls.find"]["value"]="явный выбор кэша"
            with self.subTest(stage=stage),self.assertRaises(ValueError):
                retained_data_command_search(values,values,values,values,*snapshots)

    def test_preparation_and_controls_require_visible_current_invokable_buttons(self):
        for identity in ("workspace.more", "studio.game", "game.save", "game.confirm", "game.apply", "workspace.controls"):
            node=dict(control_type=50000, enabled=True, offscreen=False, patterns=[10000])
            owned_action({identity:node},identity)
            for field,value in (("control_type",50020),("enabled",False),("enabled",1),
                                ("offscreen",True),("offscreen",0),("patterns",[10002])):
                with self.subTest(identity=identity,field=field), self.assertRaises(ValueError):
                    owned_action({identity:{**node,field:value}},identity)
            with self.assertRaises(ValueError):owned_action({},identity)

    def test_actual_prepare_export_route_reads_actions_before_mutation_and_keeps_explicit_confirmation(self):
        source=ast.parse(Path(__file__).with_name("settings_search_window.py").read_bytes())
        proof=next(item for item in source.body if isinstance(item,ast.ClassDef) and item.name=="Proof")
        methods=[item for item in proof.body if isinstance(item,ast.FunctionDef)
                 and item.name in ("prepare_export","invoke")]
        namespace=dict(owned_action=owned_action,sha256=sha256,require=require)
        declaration=ast.ClassDef(name="Route",bases=[],keywords=[],body=methods,decorator_list=[])
        exec(compile(ast.fix_missing_locations(ast.Module(body=[declaration],type_ignores=[])),
                     "actual settings preparation route","exec"),namespace)

        class Driver(namespace["Route"]):
            def __init__(self,root):
                self.output,self.paths=root,{"ready.pianino":root/"ready.pianino"}
                self.evidence={"exports":[]}
                self.process=type("Process",(),{"pid":7})()
                self.hwnd,self.page,self.saved,self.active=17,"studio",0,False
                self.actions,self.snapshots,self.keyboard=[],[],[]
                self.hidden=False

            def snapshot(self,label):
                self.snapshots.append(label)
                if self.hidden:return {}
                ids={"studio":("workspace.more",),"more":("studio.game",),
                     "review":("game.save","game.apply"),"confirm":("game.confirm",)}[self.page]
                return {identity:dict(control_type=50000,enabled=True,offscreen=False,patterns=[10000]) for identity in ids}

            def call(self,label,op,**args):
                if self.snapshots[-1]!=label+"_before":raise AssertionError("action without fresh snapshot")
                identity=args["id"]
                self.actions.append((label,op,identity))
                if identity=="workspace.more":self.page="more"
                elif identity=="studio.game":self.page="review"
                elif identity=="game.save":self.page="confirm"
                elif identity=="game.confirm":
                    suffix=".majestic.mid" if self.saved==0 else ".majestic-2.mid"
                    self.paths["ready.pianino"].with_suffix(suffix).write_bytes(MIDI)
                    self.saved+=1;self.page="review"
                elif identity=="game.apply":self.active=True;self.page="studio"
                else:raise AssertionError("unexpected action: "+identity)

            def wait(self,test,why,*args,**kwargs):
                if not test():raise AssertionError("route predicate failed: "+why)

            def sound(self,key):
                return {100:int(self.page in ("review","confirm")),101:1,104:1,109:0,
                        110:self.saved,105:0x53 if self.page=="confirm" else 0,106:int(self.active)}[key]

            def retain(self,path,name):(self.output/name).write_bytes(path.read_bytes())
            def press(self,label,key):
                if (label,key)!=("final_game_back",27):raise AssertionError("unexpected key")
                self.keyboard.append((label,key));self.page="studio"

        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp);route=Driver(root)
            route.prepare_export("before");route.prepare_export("after")
            expected=[(f"{phase}_{label}","invoke",identity) for phase in ("before","after")
                for label,identity in (("more","workspace.more"),("prepare","studio.game"),
                                       ("export","game.save"),("confirm","game.confirm"))]
            expected.insert(4,("activate_prepared","invoke","game.apply"))
            self.assertEqual(route.actions,expected)
            self.assertEqual(route.keyboard,[("final_game_back",27)])
            self.assertEqual((root/"prepared-before.mid").read_bytes(),(root/"prepared-after.mid").read_bytes())
            self.assertEqual([row["confirm_before"] for row in route.evidence["exports"]],[0x53,0x53])
            hidden=Driver(root);hidden.hidden=True
            with self.assertRaisesRegex(AssertionError,"owned action"):
                hidden.prepare_export("before")
            self.assertEqual(hidden.actions,[])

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
