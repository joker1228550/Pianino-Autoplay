"""Unit checks for receipt predicates, using synthetic in-memory inputs only.

These are not native observations, receipts, frames or acceptance evidence.
The full reader and its retained-byte negative controls run in Windows CI.
"""
from pathlib import Path
import copy
import json
import sys

REPO = Path('/workspace/scratch/18ee926994bb/Pianino-Autoplay')
sys.path.insert(0, str(REPO / 'rust/baseline/tools'))
import piano_roll_receipt as p

owner = dict(label='edit', ci=True, pid=17, hwnd=101)


def nodes(kind=0, snap=0):
    def node(bounds, parent='pianino.studio', control_type=50033, **extra):
        return dict(bounds=bounds, parent=parent, control_type=control_type,
                    offscreen=False, **extra)
    return {
        'pianino.studio': node([31, 47, 880, 520], parent=''),
        'roll.surface': node([117, 221, 758, 196]),
        'roll.note.0.0': node([201, 277, 120, 6], parent='roll.surface'),
        'roll.apply': node([679, 498, 196, 40], enabled=False),
        'roll.modes': node([67, 157, 462, 36], selection=['roll.' + ('move', 'start', 'end')[kind]]),
        'roll.snaps': node([641, 157, 234, 36], selection=['roll.snap.' + str(snap)]),
    }


checks = []


def rejected(name, function):
    try:
        function()
    except (ValueError, AssertionError, KeyError):
        checks.append(name)
    else:
        raise AssertionError('predicate accepted unit corruption: ' + name)


startup = dict(phase='client-bootstrap', timeout_ms=45000, startup_ms=13000,
               pid=7, exit_code=None, ready=True)
p.startup_contract(startup)
checks.append('bounded_bootstrap_contract')
for key, value in (('phase', 'action'), ('timeout_ms', 12000), ('timeout_ms', 45000.0),
                   ('startup_ms', -1), ('startup_ms', 45001), ('startup_ms', True),
                   ('pid', 0), ('pid', True), ('exit_code', 0), ('ready', False),
                   ('error', 'timeout')):
    wrong = dict(startup, **{key: value})
    rejected('bootstrap_' + key + '_' + str(value), lambda wrong=wrong: p.startup_contract(wrong))
rejected('bootstrap_absent', lambda: p.startup_contract(None))
rejected('bootstrap_incomplete', lambda: p.startup_contract({k: v for k, v in startup.items() if k != 'exit_code'}))


# Exact-message predicate: test actual boundary conditions independently from
# native execution, including the old gap where all MOVE/UP rows disappeared.
messages, snapshots, observations = [], {}, {}
for index, (label, dx, dy, step) in enumerate(p.GESTURES):
    ordinal = index * 4 + 1
    snapshots[ordinal] = (label + '_target_snapshot_0', owner, nodes())
    observations[step] = {'command': ordinal + 2}
    if label == 'snap0':
        observations['motion0'] = {'command': ordinal + 1}
        snapshots[ordinal + 1] = ('motion0_snapshot_0', owner, nodes())
    phases = [('down', 0x201, 1), ('move', 0x200, 1)]
    if label not in p.CAPTURE_CANCELS:
        phases.append(('up', 0x202, 0))
    for phase, message, wp in phases:
        point = [230, 233] if phase == 'down' else [230 + dx, 233 + dy]
        command = ordinal + 1 if label == 'snap0' and phase == 'up' else ordinal
        messages.append(dict(label=label + '_' + phase, message=message, wp=wp,
                             point=point, command=command, pid=17, hwnd=101, physical=False))
p.pointer_stream(messages, owner, snapshots, observations)
checks.append('complete_message_contract')
for phase in ('move', 'up'):
    rejected('deleted_' + phase, lambda phase=phase: p.pointer_stream(
        [r for r in messages if r['label'] != 'snap0_' + phase], owner, snapshots, observations))
rejected('deleted_all_motion_and_release', lambda: p.pointer_stream(
    [r for r in messages if r['message'] == 0x201], owner, snapshots, observations))
for index, key, value, name in (
    (0, 'point', [231, 233], 'wrong_hit'),
    (1, 'point', [230, 225], 'wrong_motion'),
    (2, 'point', [230, 225], 'wrong_release'),
    (0, 'wp', 0, 'wrong_buttons'),
    (0, 'pid', 18, 'wrong_owner'),
    (0, 'message', 0x200, 'wrong_message'),
    (1, 'point', [230.0, 226], 'noninteger_motion'),
    (0, 'command', 2, 'wrong_target_snapshot'),
):
    broken = copy.deepcopy(messages)
    broken[index][key] = value
    rejected(name, lambda broken=broken: p.pointer_stream(broken, owner, snapshots, observations))
broken = copy.deepcopy(messages)
broken[:2] = broken[1::-1]
rejected('reordered_events', lambda: p.pointer_stream(broken, owner, snapshots, observations))


# Applied-state predicate: a small state model with known two-note values.
# No .pianino, check.json, transcript or image is fabricated by this check.
states = {
    'single_card': (0, 0, 0, 510, 600, 0, 0),
    'applied100': (1, 0, 1, 480, 600, 1, -30),
    'undo100': (0, 1, 0, 510, 600, 0, 0),
    'redo100': (1, 0, 1, 480, 600, 1, -30),
    'group_applied': (1, 0, 2, 602, 600, 2, 92),
    'group_undone': (1, 1, 1, 480, 600, 1, -30),
    'end_applied': (1, 0, 1, 480, 722, 1, -30),
    'end_undone': (1, 1, 1, 480, 600, 1, -30),
    'recovery_offer': (0, 0, 0, 510, 600, 0, 0),
    'recovery_restored': (0, 0, 1, 480, 600, 1, -30),
    'recovery_applied': (1, 0, 2, 541, 600, 2, 31),
    'recovery_undone': (0, 1, 1, 480, 600, 1, -30),
}
revisions = dict(single=0, snap50=0, snap100=0, group=3, start=5, end=5, invalid=7, recovery=7)
baselines, snapshots, observations = [], {}, {}
before = {row[5][0]: row for row in p.BASELINES}
source = p.digest(p.fixture_bytes())
values = {str(k): 0 for k in p.METRICS}
values.update({'70': 2, '30': 2, '60': 2, '61': 1})
ordinal = 0
revision = 0
for step in p.STEPS:
    if step in before:
        label, _, count, kind, snap, _ = before[step]
        revision = revisions[label]
        ordinal += 1
        snapshots[ordinal] = (label + '_baseline_snapshot_0', owner, nodes(kind, snap))
        roll = {'0': 1, '1': 0, '2': count, '3': kind, '4': snap, '5': 120,
                '6': 0, '7': revision, '8': 0, '9': 1, '10': -1, '11': -1, '12': -1}
        baselines.append(dict(label=label, pid=17, hwnd=101, command=ordinal,
                              values=values.copy(), roll=roll, source_sha256=source))
    if step in states:
        values.update(zip(('38', '39', '42', '32', '34', '40', '41'), states[step]))
    ordinal += 1
    roll = p.expected_roll(step)
    if roll['0']:
        roll['7'] = revision
    observations[step] = dict(command=ordinal, values=values.copy(), roll=roll, source_sha256=source)
p.applied_stages(baselines, owner, snapshots, observations)
checks.append('complete_applied_state_contract')
for step, area, key, value in (
    ('motion0', 'values', '42', 1),
    ('group_pending', 'values', '42', 2),
    ('group_pending', 'values', '39', 1),
    ('start_pending', 'values', '32', 541),
    ('start_cancelled', 'values', '38', 0),
    ('end_pending', 'values', '34', 722),
    ('end_pending', 'roll', '7', 6),
    ('invalid_refused', 'values', '41', 1970),
    ('recovery_pending', 'values', '42', 2),
    ('recovery_restored', 'values', '38', 1),
    ('undo100', 'values', '38', 1),
    ('group_undone', 'values', '42', 2),
):
    broken = copy.deepcopy(observations)
    broken[step][area][key] = value
    rejected(step + '_' + key, lambda broken=broken: p.applied_stages(baselines, owner, snapshots, broken))
broken = copy.deepcopy(observations)
broken['recovery_pending']['source_sha256'] = '0' * 64
rejected('source_changed_during_pending', lambda: p.applied_stages(baselines, owner, snapshots, broken))
print(json.dumps(dict(schema='pianino.piano-roll.receipt-unit.v1', unit_model_only=True,
                     native_executed=False, native_receipt_evaluated=False, passed=True,
                     checks=checks), ensure_ascii=False, indent=2))
