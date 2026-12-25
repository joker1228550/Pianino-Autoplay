"""Reader regressions from a retained native 125% Studio observation.

Replay exact UIA/GDI bytes from run 51666055505, artifact 17802216474.
The earlier 50598165507 fixture remains unchanged as historical evidence.
The partial current observation is not full 100/110/125% native acceptance.
"""
import base64
import gzip
import copy
from hashlib import sha256
import json
from pathlib import Path
import unittest

from accessibility_receipt import tree
from text_scale_receipt import geometry, glyph_contract, ruler_contract, visible_action_label


class StudioGlyphTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).resolve().parents[2] / "fixtures/text-scale-studio-125-owner.json.gz.b64"
        fixture = json.loads(gzip.decompress(base64.b64decode(path.read_bytes().strip(), validate=True)))
        origin = fixture["origin"]
        if (origin["run"], origin["artifact"], origin["commit"], origin["archive_sha256"],
            origin["actual_partial_native_observation"], origin["full_native_accepted"]) != (
                51666055505, 17802216474, "0fb2c6ddc7c9fbfbb6ea5a23a6b3958452382bd6",
                "2171ded742b111429c1dd753da8ed143f12c80f4c256b941887208d4f591eb23", True, False):
            raise ValueError("retained current observation origin differs")
        reply = fixture["snapshot_reply_json"].encode("utf-8")
        layout = fixture["layout_json"].encode("utf-8")
        if sha256(reply).hexdigest() != "bab6fc29ce68c4a3b426e21334f2c149b74205db879c5a36b59b75c6e0af8561" or sha256(reply).hexdigest() != origin["snapshot_reply_sha256"]:
            raise ValueError("retained native UIA fixture bytes differ")
        if sha256(layout).hexdigest() != "d0b23937a4cb24de4a57395aeac750a1413ad9f8af8b11bb170dc19696be83c3" or sha256(layout).hexdigest() != origin["layout_sha256"]:
            raise ValueError("retained native GDI fixture bytes differ")
        snapshot = json.loads(reply)["result"]
        cls.observed = tree(snapshot, snapshot["process_id"])
        cls.layout = json.loads(layout)

    def contract(self, nodes=None, layout=None):
        return glyph_contract(json.dumps(self.layout if layout is None else layout).encode("utf-8"),
                              self.observed if nodes is None else nodes, "studio", 125)

    def test_real_studio_actions_cover_navigation_transport_and_compact_controls(self):
        geometry(self.observed, "studio", 125)
        result = self.contract()
        self.assertEqual(len(result["actions"]), 17)
        for key in ("performance", "game", "assist", "new"):
            self.assertIn("studio."+key, result["actions"])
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
        with self.assertRaisesRegex(ValueError, "essential Studio action identity"):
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
        for key, name, glyph in (("game","Адаптация Majestic","Адаптация"),
                                 ("new","Новая партия","+ Новая"),
                                 ("performance","Majestic / MP3","Majestic / MP3"),
                                 ("assist","Assist (ПК)","Assist (ПК)")):
            self.assertEqual(visible_action_label("studio."+key,dict(name=name)),glyph)
        with self.assertRaises(ValueError):
            visible_action_label("studio.game",dict(name="Игра и акапелла"))

    def test_compact_icons_must_have_unique_fitting_glyphs(self):
        nodes, layout = copy.deepcopy(self.observed), copy.deepcopy(self.layout)
        # The current actual Studio receipt already contains all four
        # compact controls. Do not add synthetic controls over that view.
        result=self.contract(nodes=nodes,layout=layout)
        self.assertEqual(result["actions"]["studio.compact.import"]["text"],"+")
        for mutation in ("missing","duplicate","clipped","wrong-glyph"):
            broken=copy.deepcopy(layout)
            target=next(r for r in broken["labels"] if r["text"]=="+" and r["position"][0]==750)
            if mutation=="missing": broken["labels"].remove(target)
            elif mutation=="duplicate": broken["labels"].append(copy.deepcopy(target))
            elif mutation=="clipped": target["natural"][0]=target["position"][2]+1
            else: target["text"]="Добавить MIDI"
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                self.contract(nodes=nodes,layout=broken)

    def test_new_navigation_requires_exact_semantic_and_visible_labels(self):
        for key, caption in (("performance","Majestic / MP3"),("assist","Assist (ПК)"),("game","Адаптация")):
            for mutation in ("missing", "clipped", "old-caption", "hidden"):
                nodes, layout = copy.deepcopy(self.observed), copy.deepcopy(self.layout)
                label = next(r for r in layout["labels"] if r["text"] == caption)
                if mutation == "missing":
                    layout["labels"].remove(label)
                elif mutation == "clipped":
                    label["natural"][0] = label["position"][2]+1
                elif mutation == "old-caption":
                    label["text"] = "Игра / вокал"
                else:
                    nodes["studio."+key]["offscreen"] = True
                with self.subTest(key=key,mutation=mutation), self.assertRaises(ValueError):
                    self.contract(nodes=nodes,layout=layout)

    def test_duplicate_hud_draw_is_rejected(self):
        layout = copy.deepcopy(self.layout)
        layout["labels"].append(copy.deepcopy(next(row for row in layout["labels"] if row["text"] == "HUD")))
        with self.assertRaisesRegex(ValueError, "no unique drawn label.*studio.hud"):
            self.contract(layout=layout)

    def test_retained_native_ruler_collision_is_rejected(self):
        # The action witness remains valid for its original purpose. Its
        # timestamps reproduce the separately discovered final-label overlap.
        with self.assertRaisesRegex(ValueError, "ruler timestamps overlap"):
            ruler_contract(json.dumps(self.layout).encode("utf-8"), self.observed, 125)

    def test_ruler_reader_checks_actual_ink_coverage_and_spacing(self):
        # Analytical reader controls only, never labelled native evidence.
        layout = dict(format="pianino-text-layout-1", client=[880, 520], scope=2,
                      text_scale=125, dpi_scale=1, labels=[
                          dict(text=f"00:{second:02}", position=[79+50*second, 215, 44],
                               font=[15,600], natural=[40,21]) for second in range(0,11,2)])
        raw = lambda value: json.dumps(value).encode("utf-8")
        result = ruler_contract(raw(layout), self.observed, 125)
        self.assertEqual(result["interval_seconds"], 2)
        self.assertEqual(len(result["labels"]), 6)
        for mutation in ("missing-endpoint", "overlap", "clipped", "list-overlap",
                         "irregular", "wrong-scale", "missing-labels"):
            broken = copy.deepcopy(layout)
            if mutation == "missing-endpoint": broken["labels"].pop()
            elif mutation == "overlap": broken["labels"][-1]["position"][0] = 500
            elif mutation == "clipped": broken["labels"][0]["natural"][0] = 45
            elif mutation == "list-overlap": broken["labels"][-1]["position"][0] = 620
            elif mutation == "irregular": broken["labels"][1]["text"] = "00:03"
            elif mutation == "wrong-scale": broken["labels"][0]["font"] = [12,600]
            else: broken["labels"] = []
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                ruler_contract(raw(broken), self.observed, 125)


if __name__ == "__main__":
    unittest.main()
