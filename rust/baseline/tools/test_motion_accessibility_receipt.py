"""Refusal controls for the reader; these fixtures are not native evidence."""
from copy import deepcopy
import unittest

from motion_accessibility_receipt import (ACTIONS, BOUNDARIES, EDITORS, METRICS,
    PROFILE_CHECKS, REDUCED_BYTES, STEPS, SYSTEM_BYTES, command_contract,
    cursor_boundaries, cursor_progress, digest, motion_editor, observation_order, observation_policy,
    profile_checks, slider)


def observed(applied=0, draft=-1, *, system=1, still=0):
    values = {"31": 100, "34": 100 if draft != -1 else 0, "35": int(draft != -1),
        "37": 0, "38": 0 if draft != -1 else -1, "41": applied, "42": draft,
        "43": system, "44": int(applied == 0 and system == 1 and still == 0), "45": system}
    return dict(motion_metrics=values, hud_still=still, system_animation=dict(
        before=dict(succeeded=system != -1, value=system),
        after=dict(succeeded=system != -1, value=system), before_ns=100, after_ns=200))


def editor(selected=0):
    choice = "appearance.motion." + ("reduced" if selected else "system")
    nodes = {"appearance.motion": dict(control_type=50008, patterns=[10001],
        multiple_selection=False, selection_required=True, selection=[choice])}
    for value, name, title in ((0, "system", "Учитывать Windows"), (1, "reduced", "Меньше движения")):
        nodes["appearance.motion." + name] = dict(name=title, control_type=50007,
            patterns=[10000, 10010], parent="appearance.motion", selection_container="appearance.motion",
            selected=value == selected, enabled=True, offscreen=False)
    for name in ("save", "cancel", "reset"):
        nodes["appearance." + name] = dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False)
    return nodes


def seek(value):
    return {"studio.seek": dict(control_type=50015, patterns=[10003], enabled=True,
        offscreen=False, range_readonly=False, range=[value, 0, 5, .1, 1])}


def route():
    commands, rows = [], []
    current = "motion"
    for label, op, identity in ACTIONS:
        request = dict(op=op)
        if identity is not None:
            request.update(id=identity, text="", number=1.25 if op == "range" else 0)
        if op == "bind":
            current = label.removesuffix("-bind")
            request.update(pid=100 + len(commands), hwnd=1000 + len(commands))
        commands.append(dict(label=label, request=request, ordinal=len(commands) + 1))
        for step in STEPS:
            if BOUNDARIES[step] == label:
                commands.append(dict(label=step + "-snapshot-0", request=dict(op="snapshot"), ordinal=len(commands) + 1))
                rows.append(dict(step=step, command=len(commands), process=current, pid=100))
    return commands, rows


class MotionReaderControls(unittest.TestCase):
    def test_system_and_reduced_policy_include_unknown_and_existing_still(self):
        for applied in (0, 1):
            for draft in (-1, 0, 1):
                for system in (-1, 0, 1):
                    for still in (0, 1):
                        with self.subTest(applied=applied, draft=draft, system=system, still=still):
                            self.assertTrue(observation_policy(observed(applied, draft, system=system, still=still), applied, draft))

    def test_draft_cannot_be_reported_as_applied_before_save(self):
        row = observed(0, 1)
        for key, value in (("41", 1), ("42", 0), ("31", 125), ("37", 1), ("34", 0), ("35", 0)):
            changed = deepcopy(row)
            changed["motion_metrics"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                observation_policy(changed, 0, 1)

    def test_reduced_and_unknown_cannot_enable_decorative_motion(self):
        for row, applied in ((observed(1), 1), (observed(system=-1), 0), (observed(still=1), 0)):
            row["motion_metrics"]["44"] = 1
            with self.assertRaises(ValueError):
                observation_policy(row, applied, -1)

    def test_native_getter_requires_typed_success_and_value(self):
        for result in (dict(succeeded=False, value=0), dict(succeeded=True, value=-1),
                       dict(succeeded=1, value=1), dict(succeeded=True, value=True)):
            row = observed()
            row["system_animation"]["before"] = result
            with self.subTest(result=result), self.assertRaises(ValueError):
                observation_policy(row, 0, -1)

    def test_stable_os_sample_cannot_hide_stale_cache_or_wrong_fresh_getter(self):
        for key in ("43", "45"):
            row = observed()
            row["motion_metrics"][key] = 0
            row["motion_metrics"]["44"] = int(row["motion_metrics"]["43"] == 1)
            with self.subTest(key=key), self.assertRaises(ValueError):
                observation_policy(row, 0, -1)

    def test_changing_os_sample_is_explicitly_not_a_stable_measurement(self):
        row = observed()
        row["system_animation"]["after"]["value"] = 0
        self.assertFalse(observation_policy(row, 0, -1))
        row["system_animation"]["after_ns"] = 50
        with self.assertRaises(ValueError):
            observation_policy(row, 0, -1)

    def test_metric_boolean_is_not_an_integer_observation(self):
        for key in map(str, METRICS):
            row = observed()
            row["motion_metrics"][key] = bool(row["motion_metrics"][key])
            with self.subTest(key=key), self.assertRaises(ValueError):
                observation_policy(row, 0, -1)

    def test_visible_single_selection_has_explicit_save_cancel_reset(self):
        motion_editor(editor(0), 0)
        motion_editor(editor(1), 1)
        for identity, key, value in (
            ("appearance.motion", "selection_required", False),
            ("appearance.motion", "multiple_selection", True),
            ("appearance.motion", "selection", ["appearance.motion.system", "appearance.motion.reduced"]),
            ("appearance.motion.reduced", "selected", True),
            ("appearance.motion.system", "selection_container", "another.group"),
            ("appearance.motion.system", "patterns", [10000]),
            ("appearance.cancel", "enabled", False),
            ("appearance.save", "offscreen", True),
        ):
            nodes = editor(0)
            nodes[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError):
                motion_editor(nodes, 0)

    def test_exact_actions_and_snapshot_boundaries(self):
        commands, rows = route()
        command_contract(commands)
        self.assertEqual(list(observation_order(rows, commands)), list(STEPS))
        self.assertEqual(len([r for r in commands if r["request"].get("id") == "studio.play"]), 1)

    def test_extra_start_or_missing_cancel_is_refused(self):
        commands, _ = route()
        extra = deepcopy(commands)
        extra.insert(-1, dict(label="extra-start", request=dict(op="invoke", id="studio.play", text="", number=0)))
        missing = [r for r in commands if r["label"] != "cancel-system"]
        for changed in (extra, missing):
            with self.assertRaises(ValueError):
                command_contract(changed)

    def test_range_and_choice_payload_cannot_change_silently(self):
        commands, _ = route()
        for label, value in (("cue-reduced", 0), ("cue-reduced", float("nan")),
                             ("choose-system", 1), ("choose-reduced", False)):
            changed = deepcopy(commands)
            next(r for r in changed if r["label"] == label)["request"]["number"] = value
            with self.subTest(label=label, value=value), self.assertRaises(ValueError):
                command_contract(changed)

    def test_observations_cannot_be_reused_reordered_or_cross_publication(self):
        commands, rows = route()
        for first, second in ((5, 6), (13, 14), (23, 24)):
            changed = deepcopy(rows)
            changed[first]["command"] = changed[second]["command"]
            with self.subTest(first=first), self.assertRaises(ValueError):
                observation_order(changed, commands)
        changed = deepcopy(rows)
        changed[5], changed[6] = changed[6], changed[5]
        with self.assertRaises(ValueError):
            observation_order(changed, commands)

    def test_profile_bytes_are_bound_to_exact_save_and_restart_stages(self):
        commands, rows = route()
        by_step = observation_order(rows, commands)
        checks = []
        for step, expected in PROFILE_CHECKS:
            observed_row = by_step[step]
            row = dict(step=step, command=observed_row["command"], pid=100,
                process=observed_row["process"], exists=expected is not None, stage_exists=False)
            if expected is not None:
                row.update(bytes=len(expected), sha256=digest(expected))
            checks.append(row)
        profile_checks(checks, by_step)
        self.assertEqual(len(REDUCED_BYTES), 11)
        self.assertEqual(SYSTEM_BYTES, b"PNAPPR1\0d")
        for index, key, value in ((0, "exists", True), (3, "sha256", digest(SYSTEM_BYTES)),
                                  (4, "stage_exists", True), (6, "pid", 999), (8, "bytes", 11)):
            changed = deepcopy(checks)
            changed[index][key] = value
            with self.subTest(index=index, key=key), self.assertRaises(ValueError):
                profile_checks(changed, by_step)

    def test_real_source_and_displayed_cursor_must_both_advance_under_reduced(self):
        before = dict(phase="Ready", values={"0": 55125})
        first = dict(phase="Playing", frame=80000, command=1)
        second = dict(phase="Playing", frame=95000, command=2)
        third = dict(phase="Playing", frame=110000, command=3)
        policies = [observed(1), observed(1)]
        nodes = {1: seek(1.8), 2: seek(2.1), 3: seek(2.4)}
        cursor_progress(before, [first, second, third], nodes, policies)
        for mutation in ("player", "display", "phase", "preference", "effect", "frame-type"):
            changed, screens, flags = deepcopy(second), deepcopy(nodes), deepcopy(policies)
            if mutation == "player": changed["frame"] = first["frame"]
            if mutation == "display": screens[2] = seek(1.8)
            if mutation == "phase": changed["phase"] = "Paused"
            if mutation == "preference": flags[1]["motion_metrics"]["41"] = 0
            if mutation == "effect": flags[1]["motion_metrics"]["44"] = 1
            if mutation == "frame-type": changed["frame"] = 95000.0
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                cursor_progress(before, [first, changed, third], screens, flags)
        with self.assertRaises(ValueError):
            cursor_progress(before, [first, second], nodes, policies)
        frozen = deepcopy(nodes)
        frozen[3] = seek(2.1)
        with self.assertRaises(ValueError):
            cursor_progress(before, [first, second, third], frozen, policies)

    def test_bare_cursor_pair_cannot_be_refreshed_by_an_intermediate_observation(self):
        before = dict(command=1, pid=7, hwnd=17)
        after = dict(command=6, pid=7, hwnd=17)
        by_step = {"playing-first": before, "playing-second": after}
        commands = [dict(label=name, request=dict(op="snapshot")) for name in (
            "playing-first-snapshot-0", "cursor-first-snapshot-0", "cursor-second-snapshot-0",
            "cursor-second-snapshot-1", "cursor-third-snapshot-0", "playing-second-snapshot-0")]
        samples = [dict(step=name, process="motion-restart", pid=7, hwnd=17,
            command=ordinal, size=[1366, 768], frame=60000 + ordinal, phase="Playing")
            for name, ordinal in (("cursor-first", 2), ("cursor-second", 4), ("cursor-third", 5))]
        cursor_boundaries(samples, by_step, commands)
        changed = deepcopy(commands)
        changed[2]["label"] = "playing-first-snapshot-1"
        with self.assertRaises(ValueError):
            cursor_boundaries(samples, by_step, changed)
        changed = deepcopy(commands)
        changed[2]["request"] = dict(op="invoke", id="studio.play")
        with self.assertRaises(ValueError):
            cursor_boundaries(samples, by_step, changed)
        for key, value in (("command", 1), ("pid", 8), ("hwnd", 18), ("phase", "Paused")):
            changed = deepcopy(samples)
            changed[0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                cursor_boundaries(changed, by_step, commands)

    def test_ready_seek_is_exact_finite_and_still_actionable(self):
        self.assertEqual(slider(seek(1.25), exact=1.25), 1.25)
        for value in (0, float("inf"), float("nan"), True):
            with self.subTest(value=value), self.assertRaises(ValueError):
                slider(seek(value), exact=1.25)
        nodes = seek(1.25)
        nodes["studio.seek"]["range_readonly"] = True
        with self.assertRaises(ValueError):
            slider(nodes, exact=1.25)


if __name__ == "__main__":
    unittest.main()
