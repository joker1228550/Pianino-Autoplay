"""Negative controls for L07 evidence; these never claim a native execution."""
import copy
import json
import unittest

import legacy_accessibility_receipt as reader
import legacy_recovery_fixture as fixture
import legacy_recovery_receipt as recovery


def migration_files():
    protected, initial, receipt = recovery._test_migration(durable=True)
    files, states, times, protected_inventory = {}, {}, {}, {}
    for name, entries in protected.items():
        protected_inventory[name] = []
        for path, raw in sorted(entries.items()):
            files[f"protected/{name}/{path}"] = raw
            protected_inventory[name].append(dict(path=path, length=len(raw), sha256=reader.digest(raw), modified_ns=1))
    current, clock = dict(initial), {name: 1 for name in initial}
    for stage in reader.STAGES:
        changes = {}
        if stage == "restored-b":
            changes = {recovery.INDEX: recovery._test_library(2, favorite=False),
                recovery.MUSIC + "pn-song-2-1-0.pianino": fixture.wrapper(fixture.B),
                recovery.LEDGER: recovery.ledger(receipt["preservation_sha256"], [(fixture.B, 2)]), recovery.LOCK: b""}
        elif stage == "queue-applied":
            changes = {recovery.QUEUE: fixture.queue_bytes([(2, reader.digest(fixture.wrapper(fixture.B)), 100),
                (1, fixture.SOURCE_NAMES["active"][1], 100)]), recovery.MUSIC + "queue.pnq.lease": b""}
        for name, raw in changes.items():
            current[name], clock[name] = raw, len(states) + 2
        states[stage] = dict(current)
        rows = [dict(path=name, length=len(raw), sha256=reader.digest(raw), modified_ns=clock[name])
                for name, raw in sorted(current.items())]
        times[stage] = {row["path"]: row for row in rows}
        prefix = "states/" + stage + "/"
        files[prefix + "inventory.json"] = json.dumps(dict(schema="pianino.legacy-recovery.inventory.v1",
            stage=stage, protected=protected_inventory, working=rows)).encode()
        files.update({prefix + "working/" + name: raw for name, raw in current.items()})
    return files, states, times, receipt


def nodes_for(step):
    state = reader.STATES[step]
    ready, queue = state["phase"] == 2, bool(state["tab"])
    prefix = reader.PREFIX
    def node(role, patterns, enabled=True, **kwargs):
        return dict(control_type=role, patterns=patterns, enabled=enabled, offscreen=False, **kwargs)
    tab = "queue" if queue else "trash"
    result = {prefix + "tabs": node(50008, [10001], selection=[prefix + tab], selection_required=True, multiple_selection=False)}
    for name in ("trash", "queue"):
        result[prefix + name] = node(50007, [10000, 10010], enabled=ready, selected=name == tab, parent=prefix + "tabs")
    guids = (fixture.B, fixture.D, fixture.A) if queue else (fixture.B, fixture.C)
    result[prefix + "list"] = node(50008, [10001], selection=[reader.row_id(state["current"], guids[state["current"]])],
                                  selection_required=True, multiple_selection=False)
    for i, guid in enumerate(guids):
        result[reader.row_id(i, guid)] = node(50007, [10000, 10010], enabled=ready, selected=i == state["current"],
            parent=prefix + "list", name=fixture.TITLES.get(guid, "Нет файла"), help="ID " + guid)
        if not queue:
            result[reader.mark_id(i, guid)] = node(50002, [10015], enabled=ready, toggle=int(i == 0 and bool(state["marked"])))
    if queue:
        result[prefix + "available-only"] = node(50002, [10015], enabled=ready, toggle=state["available"])
    else:
        result[prefix + "select-all"] = node(50000, [10000], enabled=ready)
    for name in ("refresh", "previous", "next"):
        result[prefix + name] = node(50000, [10000], enabled=ready and name == "refresh")
    result[prefix + "back"] = node(50000, [10000], name="К музыке" if ready else "Отмена")
    target = ("prepare-" if ready else "confirm-") + ("queue" if queue else "restore")
    result[prefix + target] = node(50000, [10000], enabled=bool(state["apply"]))
    for name in ("summary", "page", "notice"):
        result[prefix + name] = node(50020, [], name="Показанный план?" if name == "notice" else "Сохранённые записи")
    return result


def commands():
    rows, observations = [], []
    for label, op, identity in reader.ACTIONS:
        if op in ("invoke", "select", "toggle"):
            request = dict(op=op, id=identity, text="", number=0)
        elif op == "bind":
            request = dict(op=op, pid=123, hwnd=456)
        elif op in ("keep", "retained-invoke"):
            request = dict(op=op, key=reader.RETAINED_LABELS[label])
            if op == "keep":
                request["id"] = identity
        else:
            request = dict(op=op)
        rows.append(dict(label=label, request=request, ordinal=len(rows)+1))
        for step, boundary in reader.BOUNDARIES.items():
            if boundary == label:
                rows.append(dict(label=step + "-snapshot-0", request=dict(op="snapshot"), ordinal=len(rows)+1))
                observations.append(dict(step=step, command=len(rows)))
    return rows, observations


class LegacyEvidenceTests(unittest.TestCase):
    def test_exact_eight_stages_accept_original_migration_and_explicit_changes(self):
        files, states, times, receipt = migration_files()
        reader.verify_states(states, times, receipt)
        self.assertEqual(reader.retained_states(recovery._test_zip(files), receipt), len(files))
        self.assertGreater(len(files), 128)  # Aggregate archive is not one tiny profile inventory.

    def test_cancelled_plan_rejects_a_timestamp_only_mutation(self):
        _, states, times, receipt = migration_files()
        times["restore-cancelled"][recovery.ARCHIVE]["modified_ns"] += 1
        with self.assertRaisesRegex(ValueError, "timestamps"):
            reader.verify_states(states, times, receipt)

    def test_cancelled_queue_rejects_a_valid_but_changed_queue(self):
        _, states, times, receipt = migration_files()
        states["queue-cancelled"][recovery.QUEUE] = fixture.queue_bytes([(1, fixture.SOURCE_NAMES["active"][1], 100)])
        with self.assertRaises(ValueError):
            reader.verify_states(states, times, receipt)

    def test_confirmed_queue_rejects_reversed_order_with_valid_checksum(self):
        _, states, times, receipt = migration_files()
        states["queue-applied"][recovery.QUEUE] = fixture.queue_bytes([(1, fixture.SOURCE_NAMES["active"][1], 100),
            (2, reader.digest(fixture.wrapper(fixture.B)), 100)])
        with self.assertRaisesRegex(ValueError, "replacement/order/cursor"):
            reader.verify_states(states, times, receipt)

    def test_restore_does_not_accept_same_notes_with_another_legacy_identity(self):
        _, states, times, receipt = migration_files()
        self.assertNotEqual(fixture.wrapper(fixture.B), fixture.wrapper(fixture.C))
        states["restored-b"][recovery.MUSIC + "pn-song-2-1-0.pianino"] = fixture.wrapper(fixture.C)
        with self.assertRaisesRegex(ValueError, "wrapper/ledger/lease"):
            reader.verify_states(states, times, receipt)

    def test_missing_stage_and_unclaimed_member_are_refused(self):
        files, _, _, receipt = migration_files()
        changed = dict(files, unexpected=b"unclaimed")
        with self.assertRaisesRegex(ValueError, "unclaimed"):
            reader.retained_states(recovery._test_zip(changed), receipt)
        del files["states/queue-cancelled/inventory.json"]
        with self.assertRaisesRegex(ValueError, "missing retained"):
            reader.retained_states(recovery._test_zip(files), receipt)

    def test_all_actionable_children_are_disabled_while_plan_is_readable(self):
        for step in reader.STATES:
            reader.legacy_surface(nodes_for(step), step)
        changed = nodes_for("restore-confirm-first")
        changed[reader.mark_id(0, fixture.B)]["enabled"] = True
        with self.assertRaisesRegex(ValueError, "mark/mode"):
            reader.legacy_surface(changed, "restore-confirm-first")

    def test_current_row_selection_does_not_substitute_a_restore_mark(self):
        changed = nodes_for("selected-c")
        changed[reader.mark_id(1, fixture.C)]["toggle"] = 1
        with self.assertRaisesRegex(ValueError, "mark/mode"):
            reader.legacy_surface(changed, "selected-c")

    def test_confirmation_never_accepts_a_visible_prepare_identity(self):
        changed = nodes_for("restore-confirm-first")
        changed[reader.PREFIX + "prepare-restore"] = copy.deepcopy(changed[reader.PREFIX + "confirm-restore"])
        with self.assertRaisesRegex(ValueError, "identities overlap"):
            reader.legacy_surface(changed, "restore-confirm-first")

    def test_queue_mode_cannot_be_reported_as_implicit_restore_marks(self):
        changed = nodes_for("queue-available")
        changed[reader.mark_id(0, fixture.B)] = dict(control_type=50002, patterns=[10015], toggle=1)
        with self.assertRaisesRegex(ValueError, "marks leaked"):
            reader.legacy_surface(changed, "queue-available")

    def test_action_order_snapshots_and_retained_keys_are_bound(self):
        rows, observations = commands()
        reader.command_contract(rows)
        self.assertEqual(tuple(reader.observation_order(observations, rows)), reader.STEPS)
        changed = copy.deepcopy(rows)
        row = next(row for row in changed if row["label"] == "stale-confirm")
        row["request"]["key"] = "old-prepare"
        with self.assertRaisesRegex(ValueError, "rebound"):
            reader.command_contract(changed)

    def test_action_retries_and_cross_boundary_observations_are_refused(self):
        rows, observations = commands()
        changed = copy.deepcopy(rows)
        index = next(i for i, row in enumerate(changed) if row["label"] == "mark-b")
        changed.insert(index, copy.deepcopy(changed[index]))
        with self.assertRaisesRegex(ValueError, "sequence"):
            reader.command_contract(changed)
        observations[-2]["command"] = observations[-1]["command"]
        with self.assertRaisesRegex(ValueError, "final current"):
            reader.observation_order(observations, rows)

    def test_stale_action_requires_exact_native_element_unavailable(self):
        reply = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991)
        reader.stale_refusal(reply)
        with self.assertRaises(ValueError):
            reader.stale_refusal(dict(reply, hresult=0))
        with self.assertRaises(ValueError):
            reader.stale_refusal(dict(ok=True, result=True))


if __name__ == "__main__":
    unittest.main()
