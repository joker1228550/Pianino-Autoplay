"""Portable refusal controls for E06; synthetic cases are not native evidence."""
from copy import deepcopy
from hashlib import sha256
import unittest

from accessibility_versions_fixture import filename, item_id, project_bytes, title
from browser_receipt import png_bytes
from r2_personal_assist_inputs import fixture_bytes
from versions_resume_receipt import (ACTIONS, BOUNDARIES, CAPTURES, COUNT, CUE, STEPS,
    captured_owner, capture_pixels, command_contract, digest, fixture_metadata, metadata_preserved,
    observation_order, owned_surface, resume_surface, resumed_surface, same_version_return,
    session_choice, source_state, stale_refusal, version_surface)


def button(name="", enabled=True):
    return dict(control_type=50000, patterns=[10000], enabled=enabled, offscreen=False,
                focused=False, name=name, bounds=[36, 451, 142, 36])


def versions(selected=3, focused=2, first=7):
    nodes = {"versions.list": dict(control_type=50008, patterns=[10001, 10004], enabled=True,
        offscreen=False, selection=[item_id(selected)], multiple_selection=False, selection_required=True,
        scroll=dict(horizontal_scrollable=False, vertical_scrollable=True,
            vertical_percent=first * 100 / 7, vertical_view_size=5 * 100 / COUNT))}
    visible = set(range(COUNT - first, COUNT - first - 5, -1))
    for serial in visible | {selected} | ({focused} if type(focused) is int else set()):
        nodes[item_id(serial)] = dict(control_type=50007, patterns=[10000, 10010, 10017],
            parent="versions.list", selection_container="versions.list", name=title(serial), enabled=True,
            offscreen=serial not in visible, selected=serial == selected, focused=serial == focused,
            bounds=[36, 149 + (COUNT - serial - first) * 45, 808, 41])
    for action in ("back", "name", "refresh", "restore", "resume"):
        nodes["versions.action." + action] = button("Возврат к работе" if action == "resume" else action,
                                                    action != "name")
        nodes["versions.action." + action]["focused"] = focused == action
    return nodes


def resume():
    nodes = {"session." + action: button(action) for action in ("continue", "draft", "refresh", "back")}
    nodes["session.continue"]["help"] = "Original nine-note exercise. Сохранённая позиция 1.250 с. Открытие без воспроизведения."
    nodes["session.back"].update(name="К версиям  Esc", help="Вернуться к тому же списку версий, выбору и прокрутке без смены композиции.")
    nodes["screen.status"] = dict(name="Original nine-note exercise")
    return nodes


def action(label, op, identity):
    request = dict(op=op)
    if op == "bind": request.update(pid=7, hwnd=17)
    elif op == "scroll-percent": request.update(id=identity, horizontal=-1, vertical=100)
    elif op in ("invoke", "select", "focus"): request.update(id=identity, text="", number=0)
    elif op in ("keep", "retained-invoke"):
        request["key"] = "old-continue" if "continue" in label else "old-back"
        if op == "keep": request["id"] = identity
    return dict(label=label, request=request)


def ordered():
    commands, rows, at = [], [], 0
    for step in STEPS:
        target = next(i for i, item in enumerate(ACTIONS) if item[0] == BOUNDARIES[step])
        while at <= target:
            commands.append(action(*ACTIONS[at])); at += 1
        commands.append(dict(label=step + "-snapshot-0", request=dict(op="snapshot")))
        rows.append(dict(step=step, command=len(commands)))
    commands.extend(action(*item) for item in ACTIONS[at:])
    return commands, rows


def source(resumed=False):
    values = {str(key): 0 for key in (0, 43, 70, 286, 315, 316, 690, 691, 692, 693, 694, 695, 697, 981)}
    values.update({"0": CUE if resumed else 0, "315": int(not resumed), "70": 9 if resumed else 0,
                   "286": 43 if resumed else 0, "316": 232848 if resumed else 0})
    if resumed: values.update({"692": 1, "695": 5, "697": 1})
    return dict(phase="Ready", game_open=0, values=values,
        project_sha256=digest(fixture_bytes()) if resumed else "a" * 64,
        document_metrics={"18": 0, "19": 0})


class VersionsResumeControls(unittest.TestCase):
    def test_metadata_envelopes_use_only_the_pinned_original_and_all_hashes(self):
        seed = fixture_metadata()
        self.assertEqual(len(seed), 13)
        self.assertEqual(len(fixture_bytes()), 126)
        choice = session_choice(seed["studio.pns"])
        self.assertEqual((choice["id"], choice["frame"], choice["pin"]),
                         (43, CUE, digest(project_bytes(fixture_bytes()))))
        files = {f"session-{stage}.pns": seed["studio.pns"] for stage in ("before", "after")}
        files.update({f"{stage}-{filename(serial)}": seed[filename(serial)]
                      for stage in ("before", "after") for serial in range(1, COUNT + 1)})
        metadata_preserved(files)
        for offset in (8, 9, 17, 49, 57, 89, 97):
            bad = bytearray(seed["studio.pns"]); bad[offset] ^= 1
            # A re-signed different fixture still must not pass as this choice.
            bad[-32:] = sha256(bad[:-32]).digest()
            with self.subTest(offset=offset), self.assertRaises(ValueError): session_choice(bytes(bad))
        for key in ("session-after.pns", "after-" + filename(3)):
            changed = dict(files); value = bytearray(changed[key]); value[-1] ^= 1; changed[key] = bytes(value)
            with self.subTest(file=key), self.assertRaises(ValueError): metadata_preserved(changed)

    def test_each_snapshot_is_bound_to_the_actual_pid_and_hwnd(self):
        owner = dict(pid=7, hwnd=17)
        nodes = {"pianino.studio": dict(process_id=7, native_window_handle=17, parent="")}
        owned_surface(nodes, owner)
        for key, value in (("process_id", 8), ("native_window_handle", 0), ("native_window_handle", 18), ("parent", "versions.list")):
            bad = deepcopy(nodes); bad["pianino.studio"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): owned_surface(bad, owner)

    def test_versions_selection_focus_and_scroll_are_independent_real_patterns(self):
        for selected, focused, first in ((12, 12, 0), (12, 12, 7), (3, 3, 5), (3, 3, 7), (3, 2, 7), (3, "resume", 7)):
            version_surface(versions(selected, focused, first), selected, focused, first)
        baseline = versions()
        for identity, key, value in (("versions.list", "selection", [item_id(2)]),
                (item_id(2), "focused", False), (item_id(3), "selected", False),
                (item_id(2), "selection_container", "library.list"), (item_id(2), "patterns", [10000]),
                ("versions.action.resume", "offscreen", True), ("versions.action.resume", "enabled", False)):
            bad = deepcopy(baseline); bad[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): version_surface(bad, 3, 2, 7)
        bad = deepcopy(baseline); bad["versions.list"]["scroll"]["vertical_percent"] = 0
        with self.assertRaises(ValueError): version_surface(bad, 3, 2, 7)

    def test_back_restores_the_exact_page_selection_and_distinct_focus(self):
        before = versions()
        same_version_return(before, deepcopy(before))
        for after in (versions(2, 2, 7), versions(3, 3, 7), versions(3, 2, 5)):
            with self.assertRaises(ValueError): same_version_return(before, after)
        after = deepcopy(before); after[item_id(3)]["name"] = "Заменённая запись"
        with self.assertRaises(ValueError): same_version_return(before, after)

    def test_entry_baseline_includes_the_normal_invoke_target_focus(self):
        # The original 90e native run retained row focus before Invoke, while
        # its actual Back returned the normally focused Resume entry. Keep
        # the row-focus check, then capture the explicit entry state separately.
        row_focus, entry = versions(3, 2, 7), versions(3, "resume", 7)
        version_surface(row_focus, 3, 2, 7)
        version_surface(entry, 3, "resume", 7)
        self.assertEqual(row_focus["versions.list"], entry["versions.list"])
        with self.assertRaises(ValueError): same_version_return(row_focus, entry)
        same_version_return(entry, deepcopy(entry))
        for after in (row_focus, versions(2, "resume", 7), versions(3, "resume", 5)):
            with self.subTest(after=after), self.assertRaises(ValueError): same_version_return(entry, after)
        for identity in (item_id(2), "versions.action.refresh", "versions.action.resume"):
            bad = deepcopy(entry); bad[identity]["focused"] = not bad[identity]["focused"]
            with self.subTest(identity=identity), self.assertRaises(ValueError): version_surface(bad, 3, "resume", 7)
        commands, rows = ordered()
        command_contract(commands)
        observation_order(rows, commands)
        changed = deepcopy(commands)
        next(row for row in changed if row["label"] == "focus-resume-entry")["request"]["id"] = item_id(2)
        with self.assertRaises(ValueError): command_contract(changed)
        changed_rows = deepcopy(rows)
        entry_row = next(row for row in changed_rows if row["step"] == "versions-entry-focused")
        entry_row["command"] = next(row for row in changed_rows if row["step"] == "versions-focused")["command"]
        with self.assertRaises(ValueError): observation_order(changed_rows, commands)

    def test_resume_identifies_versions_origin_and_does_not_expose_covered_controls(self):
        nodes = resume()
        resume_surface(nodes)
        for identity, key, value in (("session.back", "name", "К списку"),
                ("session.continue", "help", "Сохранённая позиция 0.000 с. Открытие без воспроизведения."),
                ("session.draft", "enabled", False), ("session.back", "patterns", [])):
            bad = deepcopy(nodes); bad[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): resume_surface(bad)
        for hidden in ("versions.action.restore", "studio.play", "session.draft-preview"):
            bad = deepcopy(nodes); bad[hidden] = button()
            with self.subTest(hidden=hidden), self.assertRaises(ValueError): resume_surface(bad)

    def test_stale_invocation_requires_exact_element_not_available(self):
        reply = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991)
        stale_refusal(reply)
        for key, value in (("ok", True), ("error", "System.NullReferenceException"),
                           ("error", "System.Windows.Automation.ElementNotEnabledException"), ("hresult", -2147220992)):
            bad = dict(reply); bad[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): stale_refusal(bad)

    def test_refresh_reopen_owner_changes_and_stale_requests_keep_current_owner(self):
        rows = {step: dict(resume_metrics={"1191": owner}) for step, owner in (
            ("resume-first", 1), ("resume-refreshed", 2), ("resume-second", 3), ("resume-third", 4),
            ("stale-continue-refused", 2), ("stale-back-refused", 4))}
        captured_owner(rows)
        for step, value in (("resume-first", 0), ("resume-second", 2), ("resume-third", True),
                             ("stale-continue-refused", 3), ("stale-back-refused", 5)):
            bad = deepcopy(rows); bad[step]["resume_metrics"]["1191"] = value
            with self.subTest(step=step), self.assertRaises(ValueError): captured_owner(bad)

    def test_action_contract_rejects_hidden_start_extra_payload_or_rebound_patterns(self):
        commands, rows = ordered()
        command_contract(commands)
        observation_order(rows, commands)
        for label, key, value in (("continue-captured", "id", "studio.play"), ("select-version", "number", 1),
                ("focus-version", "extra", "unobserved"), ("stale-back", "key", "old-continue"),
                ("scroll-bottom", "vertical", 0)):
            bad = deepcopy(commands); next(row for row in bad if row["label"] == label)["request"][key] = value
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(commands); bad.insert(2, action("open-versions", "invoke", "home.versions"))
        with self.assertRaises(ValueError): command_contract(bad)

    def test_reused_reordered_snapshot_or_wrong_boundary_cannot_become_later_state(self):
        commands, rows = ordered()
        for index in (2, 6, 9, 12, 14):
            bad = deepcopy(rows); bad[index]["command"] = rows[index - 1]["command"]
            with self.subTest(index=index), self.assertRaises(ValueError): observation_order(bad, commands)
        bad = deepcopy(commands)
        index = next(i for i, row in enumerate(bad) if row["label"] == "resume-first-snapshot-0")
        bad[index]["label"] = "resume-third-snapshot-0"
        with self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(commands)
        index = next(i for i, row in enumerate(bad) if row["label"] == "home-snapshot-0")
        bad[index]["label"] = "home-snapshot-20"
        with self.assertRaises(ValueError): command_contract(bad)

    def test_continue_uses_real_ready_phase_source_digest_and_exact_cue(self):
        home, resumed = source(), source(True)
        source_state(home, home)
        source_state(home, resumed, True)
        for key in ("0", "43", "70", "286", "315", "690", "691", "692", "693", "694", "695", "697", "981"):
            bad = deepcopy(resumed); bad["values"][key] += 1
            with self.subTest(key=key), self.assertRaises(ValueError): source_state(home, bad, True)
        for key, value in (("phase", "Playing"), ("project_sha256", "b" * 64), ("game_open", 1)):
            bad = deepcopy(resumed); bad[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): source_state(home, bad, True)
        bad = deepcopy(home); bad["document_metrics"]["18"] = 1
        with self.assertRaises(ValueError): source_state(home, bad)
        nodes = {"studio.play": button(), "studio.mode.automatic": dict(selected=True),
            "studio.seek": dict(control_type=50015, patterns=[10003], enabled=True,
                range_readonly=False, range=[1.25, 0, 5.28, 5, 25])}
        resumed_surface(nodes)
        for value in (0, 1.25001, float("nan"), True):
            bad = deepcopy(nodes); bad["studio.seek"]["range"][0] = value
            with self.subTest(value=value), self.assertRaises(ValueError): resumed_surface(bad)

    def test_capture_reader_decodes_both_compact_frames_and_rejects_blank_or_wrong_size(self):
        length = 880 * 520 * 3
        rgb = (bytes(range(256)) * ((length + 255) // 256))[:length]
        colors = len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3])))
        raw = png_bytes(880, 520, rgb)
        for name in CAPTURES:
            capture_pixels(raw, dict(file=name, colors=colors))
        corrupt = bytearray(raw); corrupt[-1] ^= 1
        for bad in (png_bytes(1080, 720, bytes(1080 * 720 * 3)), png_bytes(880, 520, bytes(length)), raw[:-1], bytes(corrupt)):
            with self.subTest(bytes=len(bad)), self.assertRaises(ValueError): capture_pixels(bad, dict(colors=colors))


if __name__ == "__main__":
    unittest.main()
