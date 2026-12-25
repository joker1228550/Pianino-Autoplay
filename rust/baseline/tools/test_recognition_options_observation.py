"""Portable scheduling regressions for the shipped Win32 observation method.

Compile the real Proof.observe method without loading user32 on Linux. The
small control adapter schedules the same wait/read interleaving retained in
M0 51832856544. These unit observations are never native acceptance evidence.
"""
import ast
import copy
from pathlib import Path
from types import SimpleNamespace
import unittest

from recognition_options_native_receipt import (
    BUTTONS, CLASS, PANEL_IDS, RESULT, STEPS, snapshots_contract,
)
from accessibility_receipt import require

READY, WORK = 'a' * 32, 'b' * 32
PID, OWNER, PANEL, CHILD = 1000, 2000, 3000, 1001
REFRESH, LIST = 109, 108
PRODUCER_SOURCE = Path(__file__).with_name('recognition_options_window.py')


def valid_row(step):
    index = STEPS.index(step)
    active = 3 <= index <= 10
    selected_work = step in ('queued_blocked', 'idle_stopped', 'worker_running', 'worker_cancelled')
    selected = WORK if selected_work else READY
    enabled = {str(i): False for i in BUTTONS}
    if 4 <= index <= 10:
        enabled.update({str(i): True for i in (114, 116, 124, 128, 129)})
    if step == 'queued_blocked':
        enabled['130'] = True
    if step == 'idle_stopped':
        enabled['110'] = True
    if step == 'worker_running':
        enabled['111'] = True
    phase, frame = (2, 200) if step in ('idle_playing', 'queued_blocked', 'ready_playing', 'ready_resumed') else (
        (3, 150) if step == 'ready_paused' else (4, 0))
    return dict(step=step, elapsed_ms=index * 1000, owned_worker=int(active),
        audition_phase=phase, audition_frame=frame, child_pid=CHILD if index >= 3 else None,
        child_alive=active,
        panel=dict(hwnd=PANEL, pid=PID, **{'class': CLASS}, owner_hwnd=OWNER, visible=True,
                   child_ids=list(PANEL_IDS), selected_id=selected,
                   selected_row=selected + '  |  №3  |  Ready', enabled=enabled),
        main=dict(installed=int(index >= 10), home=int(index < 10), notes=53 if index >= 10 else 0,
                  source_sha256=RESULT if index >= 10 else '', playback_frame=0, audition=0,
                  loader_active=0, loader_worker=0))


def contract(rows):
    snapshots_contract(rows, {'pid': PID, 'hwnd': OWNER}, {'pid': CHILD}, READY, WORK, PANEL)


class ScheduledWindow:
    def __init__(self, event=None, permanently_busy=False):
        self.event = event
        self.fired = False
        self.busy = permanently_busy
        self.permanently_busy = permanently_busy
        self.selected_row = valid_row('ready_opened')['panel']['selected_row']
        self.owned = 1
        self.alive = True
        self.pid = CHILD
        self.loader = 0
        self.captures = 0
        self.option_pending = False

    def fire(self, boundary):
        if self.fired or self.event != boundary:
            return
        self.fired = True
        if boundary in ('refresh_during_controls', 'refresh_after_controls', 'refresh_finishes_during_controls'):
            self.busy = True
        elif boundary == 'selection_after_controls':
            self.selected_row = WORK + '  |  №1  |  Running'
        elif boundary == 'worker_after_controls':
            self.owned = 0
        elif boundary == 'child_exit_during_controls':
            self.alive = False
        elif boundary == 'child_replaced_during_controls':
            self.pid += 1
        elif boundary == 'options_only_during_controls':
            self.option_pending = True

    def between_attempts(self):
        if not self.permanently_busy:
            self.busy = False
        self.selected_row = valid_row('ready_opened')['panel']['selected_row']
        self.owned = 1

    def children(self, hwnd):
        require(hwnd == PANEL, 'wrong panel')
        self.captures += 1
        for event in ('refresh_during_controls', 'refresh_finishes_during_controls', 'options_only_during_controls',
                      'child_exit_during_controls', 'child_replaced_during_controls'):
            self.fire(event)
        return list(PANEL_IDS)


class Child:
    def __init__(self, schedule):
        self.schedule = schedule

    @property
    def pid(self):
        return self.schedule.pid

    def poll(self):
        return None if self.schedule.alive else 3


class Host:
    hwnd = PANEL
    process = SimpleNamespace(pid=PID)

    def __init__(self, schedule):
        self.schedule = schedule

    def control(self, ident):
        require(ident == LIST, 'wrong list ID')
        return 4000

    def message(self, control, message):
        require(control == 4000 and message == 0x188, 'wrong selection read')
        return 0 if self.schedule.selected_row.startswith(READY) else 1

    def row(self, selected):
        return self.schedule.selected_row

    def enabled(self, ident):
        if ident == REFRESH:
            return not self.schedule.busy
        state = valid_row('ready_opened')['panel']['enabled'][str(ident)] and not self.schedule.busy
        if ident == 128 and self.schedule.option_pending:
            self.schedule.option_pending = False
            return False
        if ident == BUTTONS[-1] and self.schedule.event == 'refresh_finishes_during_controls':
            self.schedule.busy = False
        return state

    def metric(self, ident):
        return {692: 1, 315: 0, 70: 53, 0: 0, 43: 0, 690: self.schedule.loader, 691: 0}[ident]

    def source_hash(self):
        for event in ('refresh_after_controls', 'selection_after_controls', 'worker_after_controls'):
            self.schedule.fire(event)
        return RESULT


class Probe:
    def __init__(self, schedule):
        self.schedule = schedule
        self.host = Host(schedule)
        self.child = Child(schedule)
        self.started = 0
        self.now = 10
        self.wait_calls = 0
        self.evidence = dict(observations=[valid_row(step) for step in STEPS[:10]], worker={'pid': CHILD})

    def own(self):
        pass

    def metric(self, ident):
        return {1: 4, 2: 0, 3: self.schedule.owned}[ident]

    def wait(self, predicate, reason, seconds=15):
        require(seconds == 15, 'the original timeout must remain unchanged')
        for _ in range(5):
            self.wait_calls += 1
            if predicate():
                return
            self.schedule.between_attempts()
            self.now += .03
        raise ValueError('recognition options timeout: ' + reason)

    def observe(self):
        source = PRODUCER_SOURCE
        parsed = ast.parse(source.read_text(encoding='utf-8'))
        proof = next(node for node in parsed.body if isinstance(node, ast.ClassDef) and node.name == 'Proof')
        method = next(node for node in proof.body if isinstance(node, ast.FunctionDef) and node.name == 'observe')
        namespace = dict(require=require, STEPS=STEPS, BUTTONS=BUTTONS, CLASS=CLASS,
                         time=SimpleNamespace(monotonic=lambda: self.now), children=self.schedule.children,
                         get_window=lambda hwnd, kind: OWNER,
                         native=SimpleNamespace(REFRESH=REFRESH, LIST=LIST, is_visible=lambda hwnd: True))
        exec(compile(ast.Module(body=[method], type_ignores=[]), str(source), 'exec'), namespace)
        namespace['observe'](self, 'ready_opened')


class ObservationTests(unittest.TestCase):
    def complete(self, probe):
        rows = [*probe.evidence['observations'], valid_row('worker_cancelled')]
        contract(rows)
        return rows

    def test_refresh_starting_between_wait_and_controls_is_retried_and_retained(self):
        probe = Probe(ScheduledWindow('refresh_during_controls'))
        probe.observe()
        self.complete(probe)
        self.assertEqual(probe.schedule.captures, 2)
        reads = probe.evidence['observation_reads']
        self.assertEqual([r['accepted'] for r in reads], [False, True])
        self.assertFalse(reads[0]['observation']['panel']['enabled']['124'])
        broken = [valid_row(step) for step in STEPS]
        broken[10] = reads[0]['observation']
        with self.assertRaisesRegex(ValueError, 'disabled by another worker'):
            contract(broken)

    def test_refresh_after_control_reads_requires_a_settled_after_gate(self):
        probe = Probe(ScheduledWindow('refresh_after_controls'))
        probe.observe()
        self.complete(probe)
        self.assertEqual(probe.schedule.captures, 2)
        reads = probe.evidence['observation_reads']
        self.assertTrue(reads[0]['observation']['panel']['enabled']['124'])
        self.assertFalse(reads[0]['after']['refresh'])
        self.assertFalse(reads[0]['accepted'])

    def test_two_settled_gates_do_not_accept_a_partial_control_mask(self):
        for event in ('refresh_finishes_during_controls', 'options_only_during_controls'):
            with self.subTest(event=event):
                probe = Probe(ScheduledWindow(event))
                probe.observe()
                self.complete(probe)
                self.assertEqual(probe.schedule.captures, 2)
                read = probe.evidence['observation_reads'][0]
                self.assertTrue(read['before']['refresh'])
                self.assertTrue(read['after']['refresh'])
                self.assertTrue(read['before']['enabled']['128'])
                self.assertTrue(read['after']['enabled']['128'])
                self.assertFalse(read['observation']['panel']['enabled']['128'])
                self.assertFalse(read['accepted'])

    def test_selection_and_worker_cannot_change_during_one_published_observation(self):
        for event in ('selection_after_controls', 'worker_after_controls'):
            with self.subTest(event=event):
                probe = Probe(ScheduledWindow(event))
                probe.observe()
                self.complete(probe)
                self.assertEqual(probe.schedule.captures, 2)
                self.assertEqual([r['accepted'] for r in probe.evidence['observation_reads']], [False, True])

    def test_persistent_disabled_controls_fail_without_publishing(self):
        probe = Probe(ScheduledWindow(permanently_busy=True))
        with self.assertRaisesRegex(ValueError, 'timeout'):
            probe.observe()
        self.assertEqual(len(probe.evidence['observations']), 10)
        self.assertEqual(probe.wait_calls, 5)

    def test_child_exit_or_replacement_during_read_fails_without_publishing(self):
        for event in ('child_exit_during_controls', 'child_replaced_during_controls'):
            with self.subTest(event=event):
                probe = Probe(ScheduledWindow(event))
                with self.assertRaisesRegex(ValueError, 'inference child'):
                    probe.observe()
                self.assertEqual(len(probe.evidence['observations']), 10)

    def test_other_invalid_semantics_still_fail_the_original_reader(self):
        probe = Probe(ScheduledWindow())
        probe.schedule.loader = 1
        probe.observe()
        with self.assertRaisesRegex(ValueError, 'original document'):
            self.complete(probe)
        changed = [valid_row(step) for step in STEPS]
        for ident in (114, 116, 124, 129):
            broken = copy.deepcopy(changed)
            broken[10]['panel']['enabled'][str(ident)] = False
            with self.assertRaisesRegex(ValueError, 'disabled by another worker'):
                contract(broken)


if __name__ == '__main__':
    unittest.main()
