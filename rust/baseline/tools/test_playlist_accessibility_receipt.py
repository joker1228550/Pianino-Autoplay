"""Portable refusal controls; these fixtures are not native Windows evidence."""
from copy import deepcopy
from hashlib import sha256
import struct
import unittest

from browser_window import png_bytes
from playlist_accessibility_receipt import (ACTIONS, BOUNDARIES, CONTROLS, METRICS, STEPS, TEXTS, VARIANT_TITLE,
    capture_pixels, command_contract, fixture_bytes, observation_order, preserved, queue_file, queue_surface,
    saved_queues, variant_bytes)


def queue_bytes(*, current=0, position=0, repeat=0, shuffle=False, fast=False):
    identities = (44, 43) if shuffle else (43, 44)
    sources = {43: fixture_bytes(), 44: variant_bytes()}
    raw = bytearray(b"PNQUEUE1" + struct.pack("<IQQBB", 2, current, position, repeat, shuffle))
    for identity in identities:
        raw.extend(struct.pack("<Q", identity) + sha256(sources[identity]).digest()
                   + bytes((105 if fast and identity == 43 else 100,)))
    if shuffle:
        raw.extend(struct.pack("<QQ", 43, 44))
    return bytes(raw) + sha256(raw).digest()


def values(*, selected=43, current=0, phase=0, fast=False, repeat=0, shuffle=0, position=0):
    result = dict.fromkeys(map(str, METRICS), 0)
    result.update({"210": 1, "211": 2, "212": current, "214": selected, "215": phase,
        "216": repeat, "217": shuffle, "218": 105 if selected == 43 and fast else 100, "223": position})
    return result


def nodes(metrics, fast=False):
    selected, current, phase = (metrics[str(key)] for key in (214, 212, 215))
    result = {"playlist.list": dict(control_type=50008, patterns=[10001, 10004],
        multiple_selection=False, selection_required=True, selection=[f"playlist.song.{selected}"])}
    for identity, title in ((43, "Original nine-note exercise"), (44, VARIANT_TITLE)):
        speed = 105 if fast and identity == 43 else 100
        result[f"playlist.song.{identity}"] = dict(name=title, control_type=50007,
            patterns=[10000, 10010, 10017], parent="playlist.list", selection_container="playlist.list",
            selected=identity == selected, enabled=True, offscreen=False,
            help=f"Темп {speed} %. " + ("Текущая запись транспорта. " if identity == current else "")
                 + "Выбор не запускает музыку")
    for name in CONTROLS:
        enabled = phase in (2, 3) if name == "pause" else (
            phase in (2, 3) or metrics["223"] > 0 if name == "stop" else True)
        result["playlist." + name] = dict(name=name, control_type=50002 if name == "shuffle" else 50000,
            enabled=enabled, offscreen=False, patterns=[10000])
    result["playlist.repeat"]["name"] = ("Без повтора", "Повтор одной", "Повтор всех")[metrics["216"]]
    result["playlist.shuffle"].update(name="Вернуть порядок" if metrics["217"] else "Перемешать",
        toggle=metrics["217"], patterns=[10000, 10015])
    result["playlist.pause"]["name"] = "Продолжить" if phase == 3 else "Пауза"
    result["playlist.play"]["name"] = "С начала" if phase in (2, 3) and selected == current else "Играть"
    for name in TEXTS:
        result["playlist." + name] = dict(name=name, control_type=50020)
    result["playlist.summary"]["name"] = "Очередь: 2 записей. Считаем длительность…"
    state = {0: "Сохранено" if metrics["223"] else "Готово", 2: "Звучит", 3: "Пауза", 4: "Остановлено"}[phase]
    title = {0: "Выберите композицию", 43: "Original nine-note exercise", 44: VARIANT_TITLE}[current]
    result["playlist.transport"]["name"] = f"{state} · {title}"
    return result


def commands():
    result = []
    for label, op, identity in ACTIONS:
        request = dict(op=op)
        if identity is not None:
            request["id"] = identity
        if op in ("invoke", "select", "add-selection", "toggle"):
            request.update(text="", number=0)
        if op in ("keep", "retained-select", "retained-invoke"):
            request["key"] = "old-queue-row"
        if op == "bind":
            request.update(pid=42, hwnd=123)
        result.append(dict(label=label, request=request))
    return result


class QueueReceiptTests(unittest.TestCase):
    def test_reads_saved_source_ids_digests_speeds_and_original_shuffle_order(self):
        raw = queue_bytes(current=44, position=1234, repeat=1, shuffle=True, fast=True)
        parsed = queue_file(raw)
        self.assertEqual([row["id"] for row in parsed["items"]], [44, 43])
        self.assertEqual(parsed["original"], [43, 44])
        self.assertEqual(parsed["items"][1]["speed"], 105)

    def test_queue_source_replacement_is_refused_even_with_recomputed_checksum(self):
        good = queue_bytes()
        for offset, value in ((30, 45), (38, good[38] ^ 1), (71, 43), (70, 151)):
            changed = bytearray(good[:-32])
            changed[offset] = value
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                queue_file(bytes(changed) + sha256(changed).digest())

    def test_queue_checksum_trailing_bytes_and_original_order_are_verified(self):
        raw = queue_bytes(current=44, position=1, repeat=1, shuffle=True, fast=True)
        changed = bytearray(raw[:-32]); changed[112] = 44
        for invalid in (raw[:-1], raw + b"x", bytes(changed) + sha256(changed).digest(), b"PNQUEUE1"):
            with self.subTest(length=len(invalid)), self.assertRaises(ValueError):
                queue_file(invalid)

    def test_select_and_back_reopen_preserve_actual_queue_bytes(self):
        saved = queue_bytes(current=44, position=1234, repeat=1, shuffle=True, fast=True)
        files = {"queue-selected.pnq": queue_bytes(), "queue-saved.pnq": saved,
                 "queue-reopened.pnq": saved,
                 "queue-stopped.pnq": queue_bytes(current=44, repeat=1, shuffle=True, fast=True)}
        self.assertEqual(saved_queues(files)["position"], 1234)
        for key, invalid in (("queue-selected.pnq", queue_bytes(current=44)),
                ("queue-reopened.pnq", queue_bytes(current=44, position=1235, repeat=1, shuffle=True, fast=True)),
                ("queue-stopped.pnq", saved),
                ("queue-saved.pnq", queue_bytes(current=44, position=1234, repeat=1, shuffle=True))):
            with self.subTest(key=key), self.assertRaises(ValueError):
                saved_queues(dict(files, **{key: invalid}))

    def test_required_selection_is_distinct_from_current_playing_source(self):
        metrics = values(selected=43, current=44, phase=3, position=1234)
        good = nodes(metrics)
        queue_surface(good, metrics)
        for identity, field, value in (("playlist.song.44", "selected", True),
                ("playlist.song.43", "help", "Текущая запись транспорта. Темп 100 %. Выбор не запускает музыку"),
                ("playlist.list", "selection", ["playlist.song.44"]),
                ("playlist.list", "selection_required", False),
                ("playlist.list", "multiple_selection", True)):
            bad = deepcopy(good); bad[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError):
                queue_surface(bad, metrics)

    def test_no_start_selection_has_disabled_pause_and_stop_and_truthful_transport(self):
        metrics = values(selected=44)
        good = nodes(metrics)
        queue_surface(good, metrics)
        for identity, field, value in (("playlist.pause", "enabled", True), ("playlist.stop", "enabled", True),
                ("playlist.transport", "name", "Звучит · " + VARIANT_TITLE),
                ("playlist.song.44", "name", "Another source")):
            bad = deepcopy(good); bad[identity][field] = value
            with self.subTest(identity=identity), self.assertRaises(ValueError):
                queue_surface(bad, metrics)

    def test_visible_queue_requires_roles_patterns_and_each_control(self):
        metrics = values()
        good = nodes(metrics)
        for identity in ("playlist.list", "playlist.song.43", "playlist.play", "playlist.notice"):
            bad = deepcopy(good); del bad[identity]
            with self.subTest(identity=identity), self.assertRaises(ValueError):
                queue_surface(bad, metrics)
        for identity, field, value in (("playlist.song.44", "patterns", [10000]),
                ("playlist.shuffle", "patterns", [10000]), ("playlist.play", "offscreen", True),
                ("playlist.summary", "control_type", 50000)):
            bad = deepcopy(good); bad[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError):
                queue_surface(bad, metrics)

    def test_preferences_match_accessible_labels_per_source_speed_and_toggle(self):
        metrics = values(selected=43, current=44, phase=3, position=1234, fast=True, repeat=1, shuffle=1)
        good = nodes(metrics, fast=True)
        queue_surface(good, metrics, fast=True)
        for identity, field, value in (("playlist.repeat", "name", "Без повтора"),
                ("playlist.shuffle", "toggle", 0), ("playlist.pause", "name", "Пауза"),
                ("playlist.play", "name", "С начала"),
                ("playlist.song.43", "help", "Темп 100 %. Выбор не запускает музыку")):
            bad = deepcopy(good); bad[identity][field] = value
            with self.subTest(identity=identity), self.assertRaises(ValueError):
                queue_surface(bad, metrics, fast=True)

    def test_studio_source_history_cursor_and_phase_are_preserved(self):
        before = dict(project_sha256="ab" * 32, document_metrics={"18": 4, "19": 1}, values=values())
        preserved(before, deepcopy(before))
        for key in (0, 43, 70, 286, 315, 316, 979, 981):
            bad = deepcopy(before); bad["values"][str(key)] += 1
            with self.subTest(key=key), self.assertRaises(ValueError):
                preserved(before, bad)
        for key, replacement in (("project_sha256", "cd" * 32), ("document_metrics", {"18": 0, "19": 0})):
            with self.subTest(key=key), self.assertRaises(ValueError):
                preserved(before, dict(before, **{key: replacement}))

    def test_exact_ordinary_action_sequence_refuses_extra_play_and_missing_stale_probe(self):
        good = commands()
        command_contract(good)
        for changed in (good[:10] + [deepcopy(good[10])] + good[10:], good[:-2] + good[-1:],
                        [row for row in good if row["label"] != "stale-select"]):
            with self.assertRaises(ValueError):
                command_contract(changed)

    def test_retained_request_cannot_be_rebound_to_fresh_provider_or_changed_payload(self):
        good = commands()
        for label, field, value in (("stale-select", "key", "fresh-row"),
                ("keep-row", "id", "playlist.song.43"), ("play-first", "number", 1),
                ("select-second", "text", "unexpected")):
            bad = deepcopy(good)
            next(row for row in bad if row["label"] == label)["request"][field] = value
            with self.subTest(label=label), self.assertRaises(ValueError):
                command_contract(bad)

    def test_snapshot_retries_are_only_known_bounded_reads(self):
        good = commands()
        for label in ("queue-ready-snapshot-0", "queue-ready-snapshot-19"):
            command_contract(good[:8] + [dict(label=label, request=dict(op="snapshot"))] + good[8:])
        for label in ("queue-ready-snapshot-20", "made-up-snapshot-0", "queue-ready"):
            with self.subTest(label=label), self.assertRaises(ValueError):
                command_contract(good[:8] + [dict(label=label, request=dict(op="snapshot"))] + good[8:])

    def test_observations_require_distinct_ordered_reads_after_their_actual_action(self):
        sequence, rows = [], []
        for action in commands():
            sequence.append(action)
            for step in STEPS:
                if BOUNDARIES[step] == action["label"]:
                    sequence.append(dict(label=step + "-snapshot-0", request=dict(op="snapshot")))
                    rows.append(dict(step=step, command=len(sequence)))
        self.assertEqual(list(observation_order(rows, sequence)), list(STEPS))
        reused = deepcopy(rows); reused[7]["command"] = reused[6]["command"]
        reordered = deepcopy(rows); reordered[7], reordered[8] = reordered[8], reordered[7]
        wrong_boundary = deepcopy(sequence)
        at = next(index for index, row in enumerate(wrong_boundary) if row["label"] == "play-first")
        wrong_boundary[at], wrong_boundary[at + 1] = wrong_boundary[at + 1], wrong_boundary[at]
        for observations, commands_in in ((reused, sequence), (reordered, sequence), (rows, wrong_boundary)):
            with self.assertRaises(ValueError):
                observation_order(observations, commands_in)

    def test_duration_readback_does_not_substitute_unknown_for_a_measured_total(self):
        metrics = values()
        good = nodes(metrics)
        queue_surface(good, metrics)
        metrics.update({"224": 1, "225": 2, "226": 10080})
        with self.assertRaises(ValueError):
            queue_surface(good, metrics)
        good["playlist.summary"]["name"] = "Доступно 2 из 2. Общая длительность доступных записей 00:10."
        queue_surface(good, metrics)
        for key, value in (("225", 1), ("226", 11000), ("224", 0)):
            with self.subTest(key=key), self.assertRaises(ValueError):
                queue_surface(good, dict(metrics, **{key: value}))

    def test_capture_reader_checks_pixels_and_dimensions_instead_of_pass_metadata(self):
        size = (32, 32)
        pixels = bytes(value for index in range(1024) for value in (32 * (index % 8), 160, 40))
        raw = png_bytes(*size, pixels)
        capture_pixels(raw, dict(colors=8), size)
        for content, metadata, dimensions in ((raw, dict(colors=9), size),
                (raw, dict(colors=8), (32, 31)), (png_bytes(*size, bytes(3072)), dict(colors=1), size)):
            with self.assertRaises(ValueError):
                capture_pixels(content, metadata, dimensions)


if __name__ == "__main__":
    unittest.main()
