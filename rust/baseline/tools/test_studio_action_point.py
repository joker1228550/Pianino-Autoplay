"""Pointer preparation controls; synthetic snapshots are never native evidence."""
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

from accessibility_receipt import tree
from accessibility_window import Client
from studio_action_point import SCHEMA, SNAPSHOT_ATTEMPTS, point, verify_preparation


def snapshot():
    def node(name, bounds, ordinal, root=False):
        return dict(automation_id=name, runtime_id=[42, ordinal], process_id=123,
                    name=name, control_type=50033 if root else 50000,
                    enabled=True, focusable=not root, focused=False, offscreen=False,
                    control=True, content=True, bounds=bounds, bounds_empty=False,
                    patterns=[] if root else [10000], parent="" if root else "pianino.studio")
    return dict(process_id=123, focused="", nodes=[
        node("pianino.studio", [28, 51, 880, 520], 0, True),
        node("studio.performance", [252, 209, 124, 34], 1),
        node("studio.game", [382, 209, 92, 34], 2),
    ])


def receipt(root, *, requests=None, observations=None):
    read = snapshot()
    requests = requests or [dict(op="bind", hwnd=456, pid=123),
                            dict(op="snapshot"), dict(op="quit")]
    observations = observations or [dict(ok=True), dict(ok=True, result=read), dict(ok=True)]
    evidence = dict(schema=SCHEMA, hwnd=456, pid=123, target="studio.game", input_sent=False,
                    point=[400, 175], client_bounds=[28, 51, 880, 520], snapshot=read,
                    client_exit=0, commands=[])
    data = (json.dumps(Client.ready_message) + "\n").encode()
    for ordinal, (request, response) in enumerate(zip(requests, observations), 1):
        raw = (json.dumps(response) + "\n").encode()
        data += raw
        evidence["commands"].append(dict(ordinal=ordinal, request=request,
            response_bytes=len(raw), response_sha256=sha256(raw).hexdigest()))
    path = root / "accessibility-client-transcript.jsonl"
    path.write_bytes(data)
    evidence["transcript"] = dict(file=path.name, bytes=len(data), sha256=sha256(data).hexdigest())
    return evidence


class StudioPointer(unittest.TestCase):
    def test_transport_uses_visible_r2_bounds_after_rail_and_dpi_reflow(self):
        # The retained 1024x640 stopped frame placed Play at x=212..400;
        # the former x=115 coordinate hit the navigation rail instead.
        for target, bounds, expected in (
            ("studio.play", [212, 560, 188, 46], [306, 583]),
            ("studio.pause", [412, 560, 166, 46], [495, 583]),
            ("studio.stop", [590, 560, 146, 46], [663, 583]),
        ):
            for scale in (1, 1.25, 1.5, 2):
                with self.subTest(target=target, scale=scale):
                    read = snapshot()
                    read["nodes"][0]["bounds"] = [28 * scale, 51 * scale,
                                                   1024 * scale, 640 * scale]
                    row = read["nodes"][1]
                    row["automation_id"] = target
                    x, y, width, height = bounds
                    row["bounds"] = [(28 + x) * scale, (51 + y) * scale,
                                     width * scale, height * scale]
                    nodes = tree(read, 123)
                    actual = point(nodes, target, nodes["pianino.studio"]["bounds"])
                    self.assertEqual(actual, [round(value * scale) for value in expected])
                    self.assertGreater(actual[0], 115 * scale)
                    row["enabled"] = False
                    with self.assertRaisesRegex(ValueError, "enabled button"):
                        point(tree(read, 123), target, read["nodes"][0]["bounds"])

    def test_controls_button_follows_r2_toolbar_at_full_and_compact_sizes(self):
        for width, height, center_y in ((1280, 720, 117), (880, 520, 106), (864, 515, 106)):
            read = snapshot()
            read["nodes"][0]["bounds"] = [28, 51, width, height]
            row = read["nodes"][1]
            row["automation_id"] = "studio.controls"
            row["bounds"] = [28 + width - 236, 51 + center_y - 18, 128, 36]
            nodes = tree(read, 123)
            self.assertEqual(point(nodes, "studio.controls", nodes["pianino.studio"]["bounds"]),
                             [width - 172, center_y])
        self.assertFalse(1280 - 236 <= 900 < 1280 - 108)
        self.assertFalse(880 - 236 <= 495 < 880 - 108)

    def test_real_r2_bounds_replace_the_old_other_button_coordinate(self):
        nodes = tree(snapshot(), 123)
        self.assertEqual(point(nodes, "studio.game", nodes["pianino.studio"]["bounds"]), [400, 175])
        performance = nodes["studio.performance"]["bounds"]
        self.assertTrue(performance[0] <= 28 + 268 < sum(performance[::2]))
        self.assertLess(28 + 268, nodes["studio.game"]["bounds"][0])

    def test_physical_pixels_survive_dpi_and_text_reflow_without_double_scaling(self):
        for scale in (1, 1.25, 1.5, 2):
            read = snapshot()
            for row in read["nodes"]:
                row["bounds"] = [value * scale for value in row["bounds"]]
            nodes = tree(read, 123)
            self.assertEqual(point(nodes, "studio.game", nodes["pianino.studio"]["bounds"]),
                             [round(400 * scale), round(175 * scale)])

    def test_unavailable_or_foreign_target_is_refused(self):
        for key, value in (("enabled", False), ("offscreen", True), ("focusable", False),
                           ("control_type", 50020), ("patterns", []), ("parent", "other"),
                           ("bounds", [899, 209, 92, 34])):
            with self.subTest(key=key), self.assertRaises(ValueError):
                nodes = tree(snapshot(), 123)
                nodes["studio.game"][key] = value
                point(nodes, "studio.game", nodes["pianino.studio"]["bounds"])
        with self.assertRaisesRegex(ValueError, "physical client"):
            point(tree(snapshot(), 123), "studio.game", [28, 51, 864, 515])

    def test_retained_native_read_binds_the_exact_button_and_point(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            self.assertEqual(verify_preparation(receipt(root), root), [400, 175])

    def test_wrong_identity_point_scope_and_snapshot_are_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            baseline = receipt(root)
            for key, value in (("hwnd", 457), ("pid", 124), ("target", "studio.performance"),
                               ("point", [268, 175]), ("input_sent", True), ("client_exit", 1),
                               ("snapshot", {}), ("client_bounds", [0, 0, 880, 520])):
                with self.subTest(key=key), self.assertRaises(ValueError):
                    changed = deepcopy(baseline)
                    changed[key] = value
                    verify_preparation(changed, root)

    def test_input_is_refused_even_with_self_consistent_transcript_hashes(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for op in ("invoke", "focus", "select", "range"):
                with self.subTest(op=op), self.assertRaisesRegex(ValueError, "performed input"):
                    proof = receipt(root, requests=[dict(op="bind", hwnd=456, pid=123),
                        dict(op=op, id="studio.game"), dict(op="quit")])
                    verify_preparation(proof, root)

    def test_foreign_snapshot_and_transcript_tampering_are_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            foreign = snapshot()
            foreign["nodes"][2]["process_id"] = 124
            evidence = receipt(root, observations=[dict(ok=True), dict(ok=True, result=foreign), dict(ok=True)])
            evidence["snapshot"] = foreign
            with self.assertRaisesRegex(ValueError, "owned process"):
                verify_preparation(evidence, root)
            evidence = receipt(root)
            (root / evidence["transcript"]["file"]).write_bytes(b"changed\n")
            with self.assertRaisesRegex(ValueError, "bytes differ"):
                verify_preparation(evidence, root)

    def test_snapshot_attempt_bound_cannot_be_extended_by_a_retained_receipt(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            reads = SNAPSHOT_ATTEMPTS + 1
            proof = receipt(root, requests=[dict(op="bind", hwnd=456, pid=123)]
                + [dict(op="snapshot") for _ in range(reads)] + [dict(op="quit")],
                observations=[dict(ok=True)]
                + [dict(ok=True, result=snapshot()) for _ in range(reads)] + [dict(ok=True)])
            with self.assertRaisesRegex(ValueError, "bounded snapshot count"):
                verify_preparation(proof, root)


if __name__ == "__main__":
    unittest.main()
