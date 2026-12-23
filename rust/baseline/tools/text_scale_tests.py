"""Reader regressions from a retained native 125% Studio observation.

These replay the UIA/GDI witness from run 50598165507 without executing PE.
They do not certify the uncompleted 100/110/125% Windows route.
"""
import copy
from hashlib import sha256
import json
from pathlib import Path
import unittest

from accessibility_receipt import tree
from text_scale_receipt import geometry, glyph_contract, visible_action_label


class StudioGlyphTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).resolve().parents[2] / "fixtures/text-scale-studio-125.json"
        fixture = json.loads(path.read_bytes())
        reply = fixture["snapshot_reply_json"].encode("utf-8")
        layout = fixture["layout_json"].encode("utf-8")
        if sha256(reply).hexdigest() != fixture["origin"]["snapshot_reply_sha256"]:
            raise ValueError("retained native UIA fixture bytes differ")
        if sha256(layout).hexdigest() != fixture["origin"]["layout_sha256"]:
            raise ValueError("retained native GDI fixture bytes differ")
        snapshot = json.loads(reply)["result"]
        cls.observed = tree(snapshot, snapshot["process_id"])
        cls.layout = json.loads(layout)

    def contract(self, nodes=None, layout=None):
        return glyph_contract(json.dumps(self.layout if layout is None else layout).encode("utf-8"),
                              self.observed if nodes is None else nodes, "studio", 125)

    def test_real_nine_buttons_and_hud_checkbox_cover_ten_body_actions(self):
        geometry(self.observed, "studio", 125)
        result = self.contract()
        self.assertEqual(len(result["actions"]), 10)
        self.assertEqual(self.observed["studio.hud"]["control_type"], 50002)
        self.assertEqual(result["actions"]["studio.hud"]["text"], "HUD")
        self.assertNotIn("studio.sound", result["actions"])
        self.assertNotIn("studio.volume", result["actions"])

    def test_missing_hud_label_is_rejected(self):
        layout = copy.deepcopy(self.layout)
        layout["labels"] = [row for row in layout["labels"] if row["text"] != "HUD"]
        with self.assertRaisesRegex(ValueError, "no unique drawn label.*studio.hud"):
            self.contract(layout=layout)

    def test_ellipsized_hud_label_is_rejected(self):
        layout = copy.deepcopy(self.layout)
        label = next(row for row in layout["labels"] if row["text"] == "HUD")
        label["natural"][0] = label["position"][2] + 1
        with self.assertRaisesRegex(ValueError, "would be ellipsized: studio.hud"):
            self.contract(layout=layout)

    def test_hud_cannot_be_replaced_by_an_unrelated_tenth_button(self):
        nodes = copy.deepcopy(self.observed)
        nodes["studio.unrelated"] = nodes.pop("studio.hud")
        nodes["studio.unrelated"]["automation_id"] = "studio.unrelated"
        nodes["studio.unrelated"]["control_type"] = 50000
        with self.assertRaisesRegex(ValueError, "essential Studio action identity"):
            self.contract(nodes=nodes)

    def test_hidden_hud_cannot_count_as_visible_coverage(self):
        nodes = copy.deepcopy(self.observed)
        nodes["studio.hud"]["offscreen"] = True
        with self.assertRaisesRegex(ValueError, "essential action coverage"):
            self.contract(nodes=nodes)

    def test_hud_keeps_toggle_semantics_and_inactive_state(self):
        for mutation in ({"control_type": 50000}, {"patterns": [10000]}, {"toggle": 1}):
            with self.subTest(mutation=mutation):
                nodes = copy.deepcopy(self.observed)
                nodes["studio.hud"].update(mutation)
                with self.assertRaisesRegex(ValueError, "idle HUD toggle contract"):
                    self.contract(nodes=nodes)

    def test_compact_icon_semantics_are_independent_of_visible_glyphs(self):
        pairs = [("import","Добавить MIDI","+"), ("favorite","В избранное","☆"),
                 ("favorite","Убрать из избранного","★"),
                 ("more","Действия с композицией","···"), ("dismiss","Закрыть меню","×")]
        for key,name,glyph in pairs:
            with self.subTest(key=key,name=name):
                self.assertEqual(visible_action_label("studio.compact."+key,dict(name=name)),glyph)
                with self.assertRaises(ValueError):
                    visible_action_label("studio.compact."+key,dict(name=glyph))
        self.assertEqual(visible_action_label("studio.game",dict(name="Игра и акапелла")),
                         "Игра / вокал")

    def test_compact_icons_must_have_unique_fitting_glyphs(self):
        nodes, layout = copy.deepcopy(self.observed), copy.deepcopy(self.layout)
        root = nodes["pianino.studio"]["bounds"]
        # Synthetic additions only for reader controls. The actual Windows
        # proof separately checks the current real layout and font advances.
        for i,(key,name,glyph) in enumerate((("open","Открыть","Открыть"),
                    ("import","Добавить MIDI","+"),("favorite","В избранное","☆"),
                    ("more","Действия с композицией","···"))):
            x,y=500+i*80,250
            nodes["studio.compact."+key]=dict(control_type=50000,offscreen=False,
                bounds=[root[0]+x,root[1]+y,76,25],name=name)
            layout["labels"].append(dict(text=glyph,position=[x+2,y+12,72],
                                         font=[17,700],natural=[20,17]))
        result=self.contract(nodes=nodes,layout=layout)
        self.assertEqual(result["actions"]["studio.compact.import"]["text"],"+")
        for mutation in ("missing","duplicate","clipped","wrong-glyph"):
            broken=copy.deepcopy(layout)
            target=next(r for r in broken["labels"] if r["text"]=="+" and r["position"][0]==582)
            if mutation=="missing": broken["labels"].remove(target)
            elif mutation=="duplicate": broken["labels"].append(copy.deepcopy(target))
            elif mutation=="clipped": target["natural"][0]=73
            else: target["text"]="Добавить MIDI"
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                self.contract(nodes=nodes,layout=broken)

    def test_duplicate_hud_draw_is_rejected(self):
        layout = copy.deepcopy(self.layout)
        layout["labels"].append(copy.deepcopy(next(row for row in layout["labels"] if row["text"] == "HUD")))
        with self.assertRaisesRegex(ValueError, "no unique drawn label.*studio.hud"):
            self.contract(layout=layout)


if __name__ == "__main__":
    unittest.main()
