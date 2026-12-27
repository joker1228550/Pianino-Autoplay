"""Synthetic refusal controls for G02 draft evidence, never native acceptance."""
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
from tempfile import TemporaryDirectory
import unittest

from accessibility_receipt import tree
from r2_personal_assist_inputs import fixture_bytes
from vocal_library_receipt import NAMES, binding_bytes, digest
from vocal_draft_exit_receipt import (ACTIONS, STEPS, command_contract, exit_surface, final_storage,
                                     profile_bytes, published_bytes, removal_surface, storage_contract)

# Retained public v1 byte fixture from the product compatibility contract.
LEGACY = bytes.fromhex(
    "504e414341503031380012003c003d00400001fa0000000000000000000000000000000014000000000000000000"
    "1cebd4036f9636bdfb3f881dd78ad40220e39722a325906668c63829eea1c47f")


def changed(raw, at, value):
    body = bytearray(raw[:-32]); body[at] = value
    return bytes(body) + sha256(body).digest()


def files():
    audio = b"existing local synthetic fixture"
    path = PureWindowsPath("C:/test/work/profile/Vocals") / NAMES[0]
    before = binding_bytes(43, sha256(fixture_bytes()).digest(), path, audio)
    return {"synthetic.mp3": audio, "library-before.pnlib": b"unchanged library",
        "binding-before.pnv": before, "binding-final.pnv": before,
        **{"binding-"+stage+".pnv": changed(before, 88, 68) for stage in ("first", "discarded", "reopened")},
        "profile-first.v1": changed(LEGACY, 18, 0), "profile-reopened.v1": changed(LEGACY, 18, 0),
        "profile-final.v1": LEGACY, "profile-removed-reopened.v1": LEGACY}


def surface(track=True, profile=True, after_save=False):
    actions = (("save-track", "Сохранить привязку", track), ("save-profile", "Сохранить профиль", profile),
        ("exit-discard", "Отбросить несохранённое и вернуться в Студию", True),
        ("exit-keep", "Продолжить настройку без потери черновика", True))
    nodes = {"p09."+ident: dict(control_type=50000, name=label, enabled=enabled, offscreen=False,
        patterns=[10000], focused=ident == "exit-keep") for ident, label, enabled in actions}
    texts = {"title": "Сохранить изменения перед выходом?", "song": "Композиция: Original nine-note exercise",
        "binding": "Привязка вокала: " + ("есть несохранённые изменения" if track else "нет несохранённых изменений"),
        "profile": "Устройства и управление: " + ("есть несохранённые изменения" if profile else "нет несохранённых изменений"),
        "scope": "Каждая кнопка сохраняет свою часть. Уже сохранённые изменения останутся.",
        "status": ("Эта часть сохранена. Решите, сохранить или отбросить оставшиеся изменения." if after_save else
                   "Сохраните нужные изменения либо явно отбросьте оставшийся черновик.")}
    nodes.update({"p09.exit."+ident: dict(name=text, control_type=50020, patterns=[], offscreen=False)
                  for ident, text in texts.items()})
    return nodes


def removal(path):
    nodes = {"p09."+ident: dict(name=label, control_type=50000, patterns=[10000], offscreen=False, enabled=True,
        focused=ident == "remove-cancel") for ident, label in (
            ("remove-confirm", "Отвязать вокал в черновике этой композиции"),
            ("remove-cancel", "Оставить текущую привязку без изменений"))}
    texts = {"title": "Отвязать вокал от композиции?", "song": "Композиция: Original nine-note exercise",
        "file": "Вокальный файл: " + str(path),
        "scope": "Будет изменена только привязка этой композиции. Аудиофайл останется на месте.",
        "save": "Чтобы сохранить отвязку, нажмите «Сохранить привязку» после подтверждения.",
        "status": "Подтвердите отвязку только от выбранной композиции."}
    nodes.update({"p09.removal."+ident: dict(name=label, control_type=50020, patterns=[], offscreen=False)
                  for ident, label in texts.items()})
    return nodes


def storage(retained):
    identity = lambda name: dict(bytes=len(retained[name]), sha256=digest(retained[name]))
    rows, observations = [], []
    saved_binding, saved_profile, final_profile, removed = False, False, False, False
    for ordinal, step in enumerate(STEPS, 1):
        if step == "track-saved": saved_binding = True
        if step == "profile-saved": saved_profile = True
        if step == "final-track-saved": saved_binding = False
        if step == "final-return": final_profile = True
        if step == "removal-saved": removed = True
        rows.append(dict(step=step, command=ordinal*2, library=identity("library-before.pnlib"),
            binding=(None if removed else identity("binding-first.pnv" if saved_binding else "binding-before.pnv")),
            profile=(identity("profile-final.v1" if final_profile else "profile-first.v1") if saved_profile else None)))
        observations.append(dict(step=step, command=ordinal*2))
    return rows, observations


class ReceiptTests(unittest.TestCase):
    def test_original_c11_native_dirty_confirmation_is_read_independently(self):
        # Original Windows UIA response, run 52024775289, job 160861633647,
        # command 19. Its failed complete run remains failed: this exercises
        # only the reader against independently retained native bytes.
        path = Path(__file__).parent / "fixtures/c11-vocal-exit-native-response.json"
        raw = path.read_bytes()
        self.assertEqual(sha256(raw).hexdigest(), "9d9aba322b31750d9ca99299062601b5f6294c307ec55c944d14a95c1cd837fd")
        response = json.loads(raw)
        self.assertIs(response["ok"], True)
        nodes = tree(response["result"], 5220)
        exit_surface(nodes, True, True)
        for ident, value in (("p09.exit.binding", "Привязка вокала: нет несохранённых изменений"),
                             ("p09.exit.profile", "Устройства и управление: нет несохранённых изменений")):
            candidate = deepcopy(nodes); candidate[ident]["name"] = value
            with self.subTest(ident=ident), self.assertRaises(ValueError):
                exit_surface(candidate, True, True)

    def test_profile_oracle_matches_fixed_v1_compatibility_bytes(self):
        self.assertEqual(len(LEGACY), 78)
        self.assertEqual(sha256(LEGACY[:-32]).digest(), LEGACY[-32:])
        self.assertEqual(profile_bytes(True), LEGACY)
        self.assertEqual(profile_bytes(False), changed(LEGACY, 18, 0))

    def test_confirmation_requires_explicit_choices_default_keep_and_current_draft_labels(self):
        for track, profile, after_save in ((True, True, False), (True, False, False), (True, False, True),
                                          (False, True, False), (False, True, True)):
            base = surface(track, profile, after_save)
            exit_surface(base, track, profile, after_save)
            mutations = (("p09.exit-keep", "focused", False), ("p09.exit-discard", "focused", True),
                ("p09.save-track", "enabled", not track), ("p09.save-profile", "enabled", not profile),
                ("p09.exit-keep", "offscreen", True), ("p09.exit-discard", "patterns", []),
                ("p09.exit.binding", "name", "Everything saved"), ("p09.exit.profile", "patterns", [10000]),
                ("p09.exit.song", "name", "Композиция: another owner"),
                ("p09.exit.status", "name", "Could not save"), ("p09.exit.scope", "offscreen", True))
            for ident, key, value in mutations:
                candidate = deepcopy(base); candidate[ident][key] = value
                with self.subTest(track=track, profile=profile, ident=ident, key=key), self.assertRaises(ValueError):
                    exit_surface(candidate, track, profile, after_save)

    def test_confirmation_rejects_covered_transport_and_unadvertised_actions(self):
        for ident in ("p09.preview", "p09.arm", "p09.volume-up", "p09.exit.save-all"):
            candidate = surface(); candidate[ident] = deepcopy(candidate["p09.exit-discard"])
            with self.subTest(ident=ident), self.assertRaises(ValueError): exit_surface(candidate, True, True)
        candidate = surface(); del candidate["p09.exit-discard"]
        with self.assertRaises(ValueError): exit_surface(candidate, True, True)

    def test_publication_requires_independent_saved_baselines_and_exact_reopened_bytes(self):
        base = files(); published_bytes(base)
        for name, replacement in (("binding-first.pnv", base["binding-before.pnv"]),
                ("binding-discarded.pnv", base["binding-before.pnv"]),
                ("binding-reopened.pnv", base["binding-before.pnv"]),
                ("binding-final.pnv", base["binding-first.pnv"]),
                ("profile-first.v1", base["profile-final.v1"]),
                ("profile-reopened.v1", base["profile-final.v1"]),
                ("profile-final.v1", base["profile-first.v1"]),
                ("profile-removed-reopened.v1", base["profile-first.v1"])):
            candidate = base | {name: replacement}
            with self.subTest(name=name), self.assertRaises(ValueError): published_bytes(candidate)
        for offset, value in ((8, 44), (16, 0), (88, 90), (89, 0), (97, 1)):
            candidate = base | {"binding-before.pnv": changed(base["binding-before.pnv"], offset, value)}
            with self.subTest(offset=offset), self.assertRaises(ValueError): published_bytes(candidate)
        for offset, value in ((8, 42), (19, 10), (27, 1), (28, 1)):
            candidate = base | {"profile-first.v1": changed(base["profile-first.v1"], offset, value)}
            with self.subTest(profile_offset=offset), self.assertRaises(ValueError): published_bytes(candidate)

    def test_storage_refuses_early_publication_rollback_and_foreign_library_mutation(self):
        retained = files(); base, observations = storage(retained)
        storage_contract(base, retained, observations)
        for step, key, replacement in (("draft-both", "profile", base[-1]["profile"]),
                ("exit-both", "binding", base[STEPS.index("track-saved")]["binding"]),
                ("track-return", "binding", base[0]["binding"]),
                ("reopened", "profile", None), ("final-return", "profile", base[STEPS.index("reopened")]["profile"]),
                ("continued", "library", dict(bytes=1, sha256="0"*64)), ("exit-again", "command", 999),
                ("removal-draft", "binding", None), ("removal-reopened", "binding", base[0]["binding"]),
                ("removal-reopened", "profile", None)):
            candidate = deepcopy(base); candidate[STEPS.index(step)][key] = replacement
            with self.subTest(step=step, key=key), self.assertRaises(ValueError):
                storage_contract(candidate, retained, observations)
        for candidate in (base[:-1], [*base, base[-1]], [base[1], base[0], *base[2:]]):
            with self.assertRaises(ValueError): storage_contract(candidate, retained, observations)

    def test_action_contract_refuses_implicit_exit_and_reordered_or_foreign_saves(self):
        base = [dict(label=label, request=dict(op=op, **({"id": ident} if ident else {}))) for label, op, ident in ACTIONS]
        command_contract(base)
        swapped = deepcopy(base); swapped[14], swapped[16] = swapped[16], swapped[14]
        foreign = deepcopy(base); foreign[14]["request"]["id"] = "p09.arm"
        implicit = [row for row in base if row["request"].get("id") != "p09.exit-discard"]
        for candidate in (base[:-1], [base[0], *base], swapped, foreign, implicit):
            with self.assertRaises(ValueError): command_contract(candidate)

    def test_removal_requires_correct_owner_file_draft_scope_and_cancel_default(self):
        path = PureWindowsPath("C:/test/work/profile/Vocals") / NAMES[0]
        base = removal(path); removal_surface(base, path)
        for ident, key, value in (("p09.remove-confirm", "focused", True), ("p09.remove-cancel", "focused", False),
                ("p09.remove-confirm", "patterns", []), ("p09.remove-cancel", "enabled", False),
                ("p09.removal.song", "name", "Another composition"), ("p09.removal.file", "name", "Another file"),
                ("p09.removal.save", "name", "Already saved"), ("p09.removal.scope", "name", "Delete source file")):
            candidate = deepcopy(base); candidate[ident][key] = value
            with self.subTest(ident=ident, key=key), self.assertRaises(ValueError): removal_surface(candidate, path)
        for ident in ("p09.save-track", "p09.volume-down", "p09.removal.save-and-delete"):
            candidate = deepcopy(base); candidate[ident] = deepcopy(base["p09.remove-confirm"])
            with self.subTest(ident=ident), self.assertRaises(ValueError): removal_surface(candidate, path)

    def test_final_retained_files_independently_prove_removal_and_preserved_audio(self):
        retained = files()
        with TemporaryDirectory() as folder:
            root = Path(folder)
            destinations = {"Music/P09/acapella.v1": "profile-removed-reopened.v1",
                "Music/music.pnlib": "library-before.pnlib", "Vocals/"+NAMES[0]: "synthetic.mp3"}
            records = root/"work/profile/Music/P09/vocals.v1"
            records.mkdir(parents=True)
            for destination, name in destinations.items():
                path = root/"work/profile"/destination
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(retained[name])
            final_storage(root, retained)
            for name in ("remaining.pnv", "abandoned.writing"):
                path = records/name; path.write_bytes(b"unexpected publication")
                with self.subTest(name=name), self.assertRaises(ValueError): final_storage(root, retained)
                path.unlink()
            for destination, name in destinations.items():
                path = root/"work/profile"/destination; path.write_bytes(b"changed")
                with self.subTest(destination=destination), self.assertRaises(ValueError): final_storage(root, retained)
                path.write_bytes(retained[name])


if __name__ == "__main__":
    unittest.main()
