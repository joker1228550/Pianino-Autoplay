"""Independent reader controls for the E02 pending-edit viewport series."""
import copy
import unittest

import piano_roll_receipt as receipt


def fixture():
    owner = dict(label="edit", ci=True, pid=123, hwnd=456)
    values = {str(key): 0 for key in receipt.METRICS}
    values.update({"30": 2, "60": 1, "61": 1, "70": 2})
    roll = dict(receipt.expected_roll("pending100"), **{"7": 17})
    reference = dict(command=1, values=values, roll=roll)
    commands = [dict(label="pending100_snapshot_0", request=dict(op="snapshot"))]
    snapshots, rows = {}, []
    def name(pitch):
        return ("C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B")[pitch % 12] + str(pitch // 12 - 1)
    for step, action, view in receipt.PITCH_ZOOM_STEPS:
        low, high, start, stop = view
        if action is not None:
            commands.append(dict(label=step + "_action", request=dict(op="invoke", id=action, text="", number=0)))
        label = step + "_snapshot_0"
        commands.append(dict(label=label, request=dict(op="snapshot")))
        ordinal = len(commands)
        root = dict(bounds=[0, 0, 880, 520], offscreen=False, parent="", control_type=50033)
        surface = dict(bounds=[86, 190, 758, 180], offscreen=False, parent="pianino.studio",
                       control_type=50033, help=f"Видимая высота: {name(low)}–{name(high)}. Время: {start}–{stop} тиков.")
        height = min(10, max(4, 160 // (high - low) + 2))
        x = 86 + 480 * 758 // stop
        end = 86 + 1080 * 758 // stop
        y = 360 - (61 - low) * 160 // (high - low) - height // 2
        note = dict(bounds=[x, y, end - x - 2, height], offscreen=False, parent="roll.surface",
                    control_type=50020, name="C#4 · тики 480–1080 · источник 0:0 · отмечена")
        nodes = {"pianino.studio": root, "roll.surface": surface, "roll.note.0.0": note}
        for identity, title, enabled, left, width in (
            ("roll.pitch-zoom.in", "Увеличить масштаб высоты", high - low > 12, 712, 92),
            ("roll.pitch-zoom.out", "Уменьшить масштаб высоты", high - low < 127, 610, 92),
            ("roll.lower", "Показать более низкие ноты", low > 0, 330, 32),
            ("roll.higher", "Показать более высокие ноты", high < 127, 372, 32),
        ):
            nodes[identity] = dict(name=title, bounds=[left, 387, width, 34], offscreen=False,
                                   parent="pianino.studio", control_type=50000, enabled=enabled, patterns=[10000])
        snapshots[ordinal] = (label, owner, nodes)
        rows.append(dict(step=step, command=ordinal, pid=owner["pid"], hwnd=owner["hwnd"],
                         view=list(view), roll=copy.deepcopy(roll), values=copy.deepcopy(values),
                         source_sha256=receipt.digest(receipt.fixture_bytes())))
    return dict(rows=rows, snapshots=snapshots, commands=commands, reference=reference,
                following=dict(command=len(commands) + 1), owner=owner)


def node(data, step, identity):
    row = next(row for row in data["rows"] if row["step"] == step)
    return data["snapshots"][row["command"]][2][identity]


class PitchZoomReaderTests(unittest.TestCase):
    def test_complete_current_series_passes(self):
        result = receipt.pitch_zoom_contract(**fixture())
        self.assertEqual(list(result), [step for step, _, _ in receipt.PITCH_ZOOM_STEPS])

    def reject(self, mutate):
        data = fixture()
        mutate(data)
        with self.assertRaises((ValueError, AssertionError, KeyError, TypeError)):
            receipt.pitch_zoom_contract(**data)

    def test_missing_or_reordered_steps_are_rejected(self):
        self.reject(lambda data: data["rows"].pop())
        self.reject(lambda data: data["rows"].reverse())

    def test_invoke_requires_the_actual_client_wire_fields(self):
        def change(data, mutate):
            command = next(row for row in data["commands"] if row["request"]["op"] == "invoke")
            mutate(command["request"])
        for mutate in (lambda row: row.pop("text"), lambda row: row.pop("number"),
                       lambda row: row.update(text="another target"),
                       lambda row: row.update(number=1), lambda row: row.update(number=False),
                       lambda row: row.update(extra=True)):
            with self.subTest(mutate=mutate):
                self.reject(lambda data: change(data, mutate))

    def test_pending_note_changes_are_rejected(self):
        self.reject(lambda data: data["rows"][1]["roll"].__setitem__("12", 62))
        self.reject(lambda data: data["rows"][1]["roll"].__setitem__("6", True))

    def test_applied_history_and_source_changes_are_rejected(self):
        self.reject(lambda data: data["rows"][1]["values"].__setitem__("38", 1))
        self.reject(lambda data: data["rows"][1].__setitem__("source_sha256", "0" * 64))

    def test_time_changes_during_pitch_zoom_are_rejected(self):
        self.reject(lambda data: data["rows"][1]["view"].__setitem__(3, 1920))
        self.reject(lambda data: data["rows"][1]["view"].__setitem__(2, False))

    def test_owner_and_reused_snapshot_are_rejected(self):
        self.reject(lambda data: data["rows"][1].__setitem__("pid", 124))
        self.reject(lambda data: data["rows"][1].__setitem__("command", data["rows"][0]["command"]))

    def test_different_action_cannot_explain_same_view(self):
        self.reject(lambda data: data["commands"][2]["request"].__setitem__("id", "roll.apply"))

    def test_accessible_range_is_bound_to_current_view(self):
        self.reject(lambda data: node(data, "pitch_full", "roll.surface").__setitem__("help", "Старый диапазон"))

    def test_disabled_boundaries_and_visible_controls_are_required(self):
        self.reject(lambda data: node(data, "pitch_close", "roll.pitch-zoom.in").__setitem__("enabled", True))
        self.reject(lambda data: node(data, "pitch_full", "roll.lower").__setitem__("enabled", True))
        self.reject(lambda data: node(data, "pitch_wide", "roll.pitch-zoom.in").__setitem__("offscreen", True))

    def test_visible_note_and_horizontal_geometry_are_required(self):
        self.reject(lambda data: node(data, "pitch_close", "roll.note.0.0").__setitem__("offscreen", True))
        self.reject(lambda data: node(data, "pitch_wide", "roll.note.0.0")["bounds"].__setitem__(0, 200))

    def test_zoom_needs_real_note_height_and_exact_return(self):
        self.reject(lambda data: node(data, "pitch_close", "roll.note.0.0")["bounds"].__setitem__(3, 8))
        self.reject(lambda data: node(data, "pitch_return", "roll.note.0.0")["bounds"].__setitem__(1, 300))

    def test_time_zoom_cannot_change_pitch_geometry(self):
        self.reject(lambda data: node(data, "pitch_time_close", "roll.note.0.0")["bounds"].__setitem__(3, 5))
        self.reject(lambda data: node(data, "pitch_time_return", "roll.note.0.0")["bounds"].__setitem__(1, 300))


if __name__ == "__main__":
    unittest.main()
