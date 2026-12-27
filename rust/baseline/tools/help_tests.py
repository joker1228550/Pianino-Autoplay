#!/usr/bin/env python3
"""Reader rejection controls only. These fixtures are not native evidence."""
import copy
from pathlib import Path
import struct
import tempfile
import unittest

from help_receipt import (
    IDS, BUTTONS, STEPS, CLASS, FIRST_ROUTES, panel, accessible, checked, row, custom_bindings, digest,
    verify_search_commands, verify_clear_commands, STALE_READ, FIRST_SCORE, verify_first_steps,
)
from test_shortcut_confirmation_receipt import confirmation


def example():
    text = "1. Выберите музыку\r\n2. Выберите режим исполнения\r\n3. Управляйте исполнением\r\nНачать» — F2\r\nпродолжение» — F3\r\nСтоп» — F4"
    controls = {str(i): dict(pid=11, visible=True, text=str(i), enabled=True, font_height=-14,
        rect=[16, 16+n*40, 744, 46+n*40], label_fits=True) for n,i in enumerate(IDS)}
    controls["110"].update(text=text, read_only=True, rect=[16,536,744,636])
    for ident, label in FIRST_ROUTES.items():
        controls[str(ident)].update(text=label, enabled=ident != 106)
    item = dict(step="default_steps", **{"class":CLASS}, pid=11, hwnd=101, owner=102, owner_enabled=False,
                metrics=[1,0,1,1,0,0,0,0,100,96,0,1], client=[760,660], controls=controls)
    nodes = [dict(automation_id=str(i), process_id=11, name=controls[str(i)]["text"], enabled=controls[str(i)]["enabled"],
                  patterns=[10000] if i in BUTTONS else [], framework="Win32", control_type=50000) for i in IDS]
    next(n for n in nodes if n["automation_id"] == "110").update(patterns=[10004,10014], control_type=50030,
        document_text=text, document_readonly=True, document_complete=True)
    return item, dict(process_id=11, nodes=nodes)


def first_steps_example():
    commands, responses, routes = [], [], []
    returned = None
    for name, ident in (("listening", 105), ("learning", 107), ("performance", 106)):
        if ident == 106:
            commands.append(dict(request=dict(op="snapshot")))
            responses.append(copy.deepcopy(responses[3]))
            returned = len(commands)
        before = len(commands) + 1
        commands.extend(dict(request=request) for request in (
            dict(op="snapshot"), dict(op="invoke", id=str(ident), text="", number=0),
            dict(op="bind", pid=11, hwnd=101), dict(op="snapshot")))
        buttons = [dict(automation_id=str(button), name=label, control_type=50000, process_id=11,
            enabled=button != 106 or ident == 106, framework="Win32", offscreen=False, patterns=[10000])
            for button, label in FIRST_ROUTES.items()]
        labels = {
            "listening": (("home.open", "Открыть композицию"), ("home.new", "Новая партия")),
            "learning": (("learning.tab.profile", "Мой профиль · выбран"), ("learning.assess", "Оценить уровень")),
            "performance": (("p09.calibration", "Калибровка"), ("p09.live", "Запуск в игре"), ("p09.back", "Назад или отмена")),
        }[name]
        nodes = []
        for i, (identity, label) in enumerate((("pianino.studio", "Pianino Studio"), *labels)):
            nodes.append(dict(automation_id=identity, name=label, control_type=50000 if i else 50033,
                runtime_id=[42, 101, i], process_id=11, enabled=True, focusable=bool(i), focused=False,
                offscreen=False, control=True, content=True, bounds_empty=False, bounds=[10,10+40*i,300,32],
                patterns=[10000] if i else [], parent="pianino.studio" if i else ""))
        if ident == 105: nodes[1]["focused"] = True
        if ident == 107:
            nodes[1]["selected"] = True
            nodes[2]["focused"] = True
        responses.extend([dict(ok=True, result=dict(process_id=11, nodes=buttons)), dict(ok=True), dict(ok=True),
                          dict(ok=True, result=dict(process_id=11, nodes=nodes, focused=""))])
        item = dict(route=name, before=before, invoke=before+1, after=before+3, owner_restored=True,
            help_closed=True, caption="Pianino Studio | M1 | Ready", position=0, audition=0, home=int(ident != 106), notes=int(ident == 106))
        if ident == 106:
            item["game"] = {"100":1,"101":1,"106":0,"129":0,"140":0,"141":0}
        routes.append(item)
    return dict(first_steps=routes, first_step_home_return=returned, first_step_source=dict(before=digest(FIRST_SCORE), after=digest(FIRST_SCORE),
        message=0x8157,fixture=1,result=1,ordinary_dropfiles=True)), commands, responses


class FirstStepReaderTests(unittest.TestCase):
    def test_component_first_step_fixture_does_not_claim_native_execution(self):
        data, commands, responses = first_steps_example()
        verify_first_steps(data, commands, responses, [11])

    def test_all_three_real_destinations_and_original_source_are_required(self):
        for mutate in (lambda d,c,r:d["first_steps"].pop(),
            lambda d,c,r:d["first_steps"].reverse(),
            lambda d,c,r:d["first_step_source"].update(after="0"*64),
            lambda d,c,r:d["first_step_source"].update(result=0),
            lambda d,c,r:r[-1]["result"]["nodes"].pop()):
            data, commands, responses = first_steps_example(); mutate(data,commands,responses)
            with self.assertRaises(ValueError): verify_first_steps(data,commands,responses,[11])

    def test_closed_help_and_idle_unarmed_owner_are_required(self):
        for route in range(3):
            for key, value in (("help_closed", False), ("owner_restored", False), ("caption", "Pianino Studio | M1 | Playing"),
                               ("position", 1), ("position", False), ("audition", 1), ("home", True)):
                data, commands, responses = first_steps_example(); data["first_steps"][route][key] = value
                with self.subTest(route=route,key=key), self.assertRaises(ValueError):
                    verify_first_steps(data,commands,responses,[11])
        data, commands, responses = first_steps_example(); data["first_steps"][2]["game"]["141"] = 1
        with self.assertRaises(ValueError): verify_first_steps(data,commands,responses,[11])

    def test_button_identity_availability_and_current_learning_focus_are_required(self):
        for mutate in (lambda r:r[0]["result"]["nodes"][0].update(enabled=False),
            lambda r:r[0]["result"]["nodes"][1].update(enabled=True),
            lambda r:r[9]["result"]["nodes"][1].update(enabled=False),
            lambda r:r[0]["result"]["nodes"][0].update(process_id=12),
            lambda r:r[0]["result"]["nodes"].append(copy.deepcopy(r[0]["result"]["nodes"][0])),
            lambda r:r[7]["result"]["nodes"][1].update(selected=False),
            lambda r:r[7]["result"]["nodes"][2].update(focused=False)):
            data, commands, responses = first_steps_example(); mutate(responses)
            with self.assertRaises(ValueError): verify_first_steps(data,commands,responses,[11])

    def test_routes_cannot_inject_a_start_or_skip_the_real_help_button(self):
        for mutate in (lambda c:c[1]["request"].update(id="studio.play"),
            lambda c:c[2].update(request=dict(op="invoke",id="learning.assess",text="",number=0)),
            lambda c:c[1]["request"].update(text="replacement"),
            lambda c:c[0].update(request=dict(op="node",id="105"))):
            data, commands, responses = first_steps_example(); mutate(commands)
            with self.assertRaises(ValueError): verify_first_steps(data,commands,responses,[11])


class ReaderTests(unittest.TestCase):
    def rejects_panel(self, mutate):
        item, _ = example(); mutate(item)
        with self.assertRaises((ValueError, TypeError, KeyError)):
            panel(item, STEPS[0], [11])

    def test_component_fixture_never_claims_native_execution(self):
        item, snapshot = example()
        panel(item, STEPS[0], [11]); accessible(snapshot, item["controls"], 11)

    def test_foreign_owner_missing_applied_values_or_failed_worker_are_rejected(self):
        for change in (lambda r:r.update(pid=12), lambda r:r.update(owner_enabled=True),
                       lambda r:r["metrics"].__setitem__(3,0), lambda r:r["metrics"].__setitem__(2,0),
                       lambda r:r["metrics"].__setitem__(5,2), lambda r:r["metrics"].__setitem__(6,1),
                       lambda r:r["metrics"].__setitem__(3,True), lambda r:r["controls"].pop("111")):
            self.rejects_panel(change)

    def test_removed_bindings_hidden_steps_and_dirty_draft_cannot_be_fabricated(self):
        self.rejects_panel(lambda r:r["controls"]["110"].update(text="Три шага без действующих клавиш"))
        for expected in (STEPS[5], STEPS[6], STEPS[12]):
            item,_ = example(); item.update(step=expected[0],pid=11)
            item["metrics"][1],item["metrics"][3],item["metrics"][8] = expected[2],expected[3],125 if expected[1] == 3 else 100
            with self.assertRaises(ValueError): panel(item,expected,[11]*5)

    def test_first_steps_require_each_current_instruction_and_applied_key(self):
        for text in ("1. Выберите музыку", "2. Выберите режим исполнения", "3. Управляйте исполнением",
                     "Начать» — F2", "продолжение» — F3", "Стоп» — F4"):
            with self.subTest(text=text):
                self.rejects_panel(lambda row: row["controls"]["110"].update(
                    text=row["controls"]["110"]["text"].replace(text, "")))
        self.rejects_panel(lambda row: row["controls"]["110"].update(
            text=row["controls"]["110"]["text"].replace("2. Выберите режим исполнения", "2. Проверьте")))

    def test_clipped_overlapping_or_shrunk_native_controls_are_rejected(self):
        for change in (lambda r:r["controls"]["110"].update(font_height=-12),
                       lambda r:r["controls"]["101"].update(label_fits=False),
                       lambda r:r["controls"]["102"].update(rect=r["controls"]["101"]["rect"]),
                       lambda r:r["controls"]["104"].update(rect=[-1,10,100,30]),
                       lambda r:r["controls"]["110"].update(rect=[16,536,744,537]),
                       lambda r:r["controls"]["110"].update(read_only=False)):
            self.rejects_panel(change)

    def test_native_uia_document_must_be_complete_readonly_owned_and_equal(self):
        item,snapshot = example()
        changes = (lambda s:s.update(nodes=[]), lambda s:s.update(process_id=12),
            lambda s:s["nodes"].append(copy.deepcopy(s["nodes"][0])),
            lambda s:s["nodes"][4].update(document_readonly=False),
            lambda s:s["nodes"][4].update(document_readonly=1),
            lambda s:s["nodes"][4].update(document_complete=False),
            lambda s:s["nodes"][4].update(document_text="1. Выберите"),
            lambda s:s["nodes"][4].update(document_text="x"*32769),
            lambda s:s["nodes"][4].update(patterns=[10004]),
            lambda s:s["nodes"][4].update(control_type=50004),
            lambda s:s["nodes"][4].update(framework="foreign"),
            lambda s:s["nodes"][0].update(patterns=[]),
            lambda s:s["nodes"][0].update(enabled=1))
        for mutate in changes:
            altered=copy.deepcopy(snapshot); mutate(altered)
            with self.assertRaises((ValueError, TypeError, KeyError)):
                accessible(altered,item["controls"],11)

    def test_retained_bytes_refuse_wrong_digest_links_and_path_escape(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp); raw=b"PNHELP1\0\0"; (root/"hidden.bin").write_bytes(raw)
            entry=row("hidden.bin",raw); self.assertEqual(checked(root,entry),raw)
            for field,value in (("file","../hidden.bin"),("file","C:\\hidden.bin"),("sha256","f"*64),("bytes",True)):
                altered={**entry,field:value}
                with self.assertRaises(ValueError):checked(root,altered)
            with self.assertRaises(ValueError):checked(root,entry,limit=2)

    def test_async_search_requires_fresh_owned_edit_and_single_successful_mutation(self):
        commands, responses = [], []
        for prefix, query, pid in (("home_search", "help_query", 11),
                                   ("hidden_search", "hidden_search_query", 12)):
            commands.extend([
                dict(label=prefix + "_ready_1", request=dict(op="node", id="controls.find")),
                dict(label=prefix + "_ready_2", request=dict(op="node", id="controls.find")),
                dict(label=query, request=dict(op="set-value", id="controls.find", text="первые шаги")),
            ])
            responses.extend([
                dict(ok=False, error=STALE_READ),
                dict(ok=True, result=dict(automation_id="controls.find", process_id=pid,
                    control_type=50004, enabled=True, focused=True, offscreen=False,
                    value_readonly=False, value="", patterns=[10002])),
                dict(ok=True),
            ])
        verify_search_commands(commands, responses, [11, 12])
        for mutate in (
            lambda c,r:r[1]["result"].update(control_type=50000, patterns=[10000]),
            lambda c,r:r[1]["result"].update(process_id=12),
            lambda c,r:r[1]["result"].update(value_readonly=True),
            lambda c,r:r[0].update(error="System.InvalidOperationException"),
            lambda c,r:c[0]["request"].update(op="invoke"),
            lambda c,r:r[2].update(ok=False, error=STALE_READ),
            lambda c,r:(c.append(copy.deepcopy(c[2])),r.append(dict(ok=True))),
            lambda c,r:(c.pop(1),r.pop(1)),
        ):
            c,r = copy.deepcopy(commands),copy.deepcopy(responses)
            mutate(c,r)
            with self.assertRaises(ValueError):
                verify_search_commands(c,r,[11,12])

    def test_custom_profile_uses_existing_wire_codec_and_exact_conflict(self):
        data=custom_bindings(); self.assertEqual(data[:8],b"PNSHORT6")
        self.assertEqual(data[-32:].hex(),digest(data[:-32]))
        values=struct.unpack("<71H",data[8:-32]); self.assertEqual(values[0],0x77)
        self.assertEqual(values[1],0); self.assertEqual(values[2],0x78); self.assertEqual(values[69],0x14b)
        self.assertEqual(sum(value!=0 for value in values),3)

    def test_clear_requires_fresh_review_then_single_confirmation_without_invoke_retry(self):
        nodes = confirmation()
        nodes["pianino.studio"] = dict(name="Pianino Studio", control_type=50033,
            enabled=True, focused=False, offscreen=False, patterns=[])
        for index, (ident, node) in enumerate(nodes.items(), 1):
            node.update(automation_id=ident, runtime_id=[17, index], process_id=11,
                parent="" if ident == "pianino.studio" else "pianino.studio",
                focusable=True, control=True, content=True, bounds_empty=False, bounds=[0, 0, 200, 40])
        snapshot = dict(process_id=11, nodes=list(nodes.values()), focused="controls.empty.keep")
        commands = [dict(label=label, request=request) for label, request in (
            ("make_dirty", dict(op="invoke", id="controls.empty")),
            ("clear_ready_1", dict(op="snapshot")),
            ("clear_ready_2", dict(op="snapshot")),
            ("confirm_make_dirty", dict(op="invoke", id="controls.empty.confirm")),
        )]
        responses = [dict(ok=True), dict(ok=False, error=STALE_READ),
                     dict(ok=True, result=snapshot), dict(ok=True)]
        self.assertEqual(verify_clear_commands(commands, responses, 11), {1})
        for change in (
            lambda c,r:(c.pop(), r.pop()),
            lambda c,r:c[-1]["request"].update(id="controls.empty.keep"),
            lambda c,r:c[1]["request"].update(op="invoke", id="controls.empty.confirm"),
            lambda c,r:r[1].update(error="System.InvalidOperationException"),
            lambda c,r:r[-1].update(ok=False, error=STALE_READ),
            lambda c,r:r[2].update(ok=False, error=STALE_READ),
            lambda c,r:r[1].update(ok=True, result=copy.deepcopy(snapshot)),
            lambda c,r:r[2]["result"].update(process_id=12),
            lambda c,r:(c.append(copy.deepcopy(c[-1])), r.append(dict(ok=True))),
        ):
            c, r = copy.deepcopy(commands), copy.deepcopy(responses)
            change(c, r)
            with self.assertRaises(ValueError):
                verify_clear_commands(c, r, 11)


if __name__ == "__main__":
    unittest.main(verbosity=2)
