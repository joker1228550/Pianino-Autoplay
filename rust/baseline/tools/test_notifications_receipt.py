"""N01 retained-evidence refusal controls; fixtures are not native acceptance."""
from copy import deepcopy
from hashlib import sha256
from pathlib import Path
import tempfile
import unittest

from notifications_receipt import (EXPECTED, FRAMES, ISOLATED_SCHEMA, _fixture_png,
    fixed_evidence, isolated_inputs, profile_fixtures, verify_native_receipt)
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, FONTS, fixture_bytes


class NotificationEvidenceControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        notice = fixed_evidence()
        notice["checks"] = [dict(step=step, metric=metric, value=value)
                            for step, metric, value in EXPECTED]
        notice["captures"] = []
        for name, raw in profile_fixtures().items():
            (self.root / name).write_bytes(raw)
        # Deliberately synthetic validator records, never a Windows capture.
        for name, (width, height) in FRAMES.items():
            raw = _fixture_png(width, height)
            (self.root / name).write_bytes(raw)
            notice["captures"].append(dict(file=name, width=width, height=height,
                dpi=96, state="Ready", capture="PrintWindow/PW_CLIENTONLY",
                sha256=sha256(raw).hexdigest(), colors=9, nonblack=101, bright=11, sampled=200))
        self.proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
            commit="a" * 40, exe_sha256="b" * 64, physical_input=False, physical_sound=False,
            notifications=notice)

    def changed(self, step, value):
        proof = deepcopy(self.proof)
        row = next(row for row in proof["notifications"]["checks"] if row["step"] == step)
        row["value"] = value
        return proof

    def reject_values(self, values):
        for step, value in values:
            with self.subTest(step=step), self.assertRaises(ValueError):
                verify_native_receipt(self.changed(step, value), self.root)

    def test_v2_requires_the_entire_ordered_route_and_seven_frames(self):
        result = verify_native_receipt(self.proof, self.root)
        self.assertEqual(result["native_checks"], 111)
        self.assertEqual(result["rendered_windows"], 7)
        self.assertTrue(result["unread_filter_and_explicit_read_verified"])
        self.assertTrue(result["confirmed_revision_scoped_clear_verified"])
        self.assertFalse(result["physical_input_verified"])
        for operation in ("remove", "reverse"):
            wrong = deepcopy(self.proof)
            if operation == "remove":
                wrong["notifications"]["checks"].pop(20)
            else:
                wrong["notifications"]["checks"].reverse()
            with self.subTest(operation=operation), self.assertRaises(ValueError):
                verify_native_receipt(wrong, self.root)

    def test_legacy_open_marks_all_read_cannot_satisfy_the_new_contract(self):
        legacy = deepcopy(self.proof)
        legacy["notifications"]["schema"] = "pianino.notifications.native.v1"
        with self.assertRaises(ValueError):
            verify_native_receipt(legacy, self.root)
        self.reject_values((("Notifications opening center preserves unread events", 0),))

    def test_unread_filter_and_reopen_keep_the_query_and_exact_event(self):
        self.reject_values((
            ("Notifications unread filter is explicitly selected", 0),
            ("Notifications unread filter retains query", 0),
            ("Notifications filtered selection identifies the exact event", 2),
            ("Notifications reopen retains unread filter", 0),
            ("Notifications reopen retains exact query length", 0),
            ("Notifications reopen retains empty unread result", 1),
            ("Notifications All restores the same filtered event", 2),
        ))

    def test_explicit_read_retires_only_the_selected_revision(self):
        self.reject_values((
            ("Notifications explicit MarkRead acknowledges only selected event", 1),
            ("Notifications read event leaves unread results", 1),
            ("Notifications MarkRead preserves the query", 0),
            ("Notifications empty unread result cannot be cleared", 1),
            ("Notifications read action advances selected event revision", 2),
            ("Notifications restored selected event is read", 1),
        ))

    def test_clear_requires_a_concrete_plan_and_safe_initial_focus(self):
        self.reject_values((
            ("Notifications Clear shows one exact removable event", -1),
            ("Notifications Clear does not erase before confirmation", 1),
            ("Notifications confirmation initially focuses Cancel", 415),
            ("Notifications second Clear captures two exact event revisions", 1),
        ))

    def test_escape_cancels_confirmation_without_dismissing_or_erasing_history(self):
        self.reject_values((
            ("Notifications Escape cancels only confirmation", 1),
            ("Notifications Cancel keeps center open", 0),
            ("Notifications Cancel preserves both events", 1),
            ("Notifications Cancel preserves exact selected ID", 2),
        ))

    def test_confirmation_does_not_expand_or_delete_late_changed_entries(self):
        self.reject_values((
            ("Notifications late events arrive while confirmation is open", 3),
            ("Notifications late occurrence advances the selected revision", 1),
            ("Notifications pending clear plan never expands", 3),
            ("Notifications explicit confirmation consumes its plan once", 2),
            ("Notifications confirmed old plan preserves changed and new events", 1),
            ("Notifications retained repeated event keeps its full count", 1),
            ("Notifications retained warning keeps exact selected ID", 4),
        ))

    def test_current_update_is_retained_without_implicit_acknowledgement(self):
        self.reject_values((
            ("Notifications old confirmation preserves current update", 0),
            ("Notifications clear retains only update", 0),
            ("Notifications clear retains update action", 0),
            ("Notifications clearing history does not acknowledge update", 0),
            ("Notifications current update is not a clearable event", 1),
        ))

    def test_confirmation_requires_its_own_retained_compact_capture(self):
        name = "notifications-center-confirm-compact.png"
        for mutation in ("absent", "other-frame", "bad-size", "truncated"):
            wrong = deepcopy(self.proof)
            row = next(row for row in wrong["notifications"]["captures"] if row["file"] == name)
            if mutation == "absent":
                wrong["notifications"]["captures"].remove(row)
            elif mutation == "other-frame":
                row["file"] = "notifications-center-compact.png"
            elif mutation == "bad-size":
                row["width"] = 800
            else:
                data = (self.root / name).read_bytes()[:-5]
                (self.root / name).write_bytes(data)
                row["sha256"] = sha256(data).hexdigest()
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                verify_native_receipt(wrong, self.root)

    def test_isolated_route_never_satisfies_the_full_package_receipt(self):
        proof = deepcopy(self.proof); proof["schema"] = ISOLATED_SCHEMA
        with self.assertRaises(ValueError):
            verify_native_receipt(proof, self.root)

    def test_isolated_binding_requires_exact_original_bytes_and_common_inputs(self):
        commit, tree = "a" * 40, "c" * 40
        source = fixture_bytes()
        inputs = dict(schema="pianino.r2-personal-assist.inputs.v1", commit=commit, tree=tree,
            exe_sha256="b" * 64, bank_sha256=BANK_SHA256, bank_bytes=3984,
            midi_sha256=sha256(source).hexdigest(), fonts=FONTS, synthetic_bank=True,
            ci_bank_fixture=CI_BANK_FIXTURE)
        inputs.update({key: False for key in ("physical_input", "physical_sound", "physical_game",
            "network_inputs", "model_weights", "sampled_piano_quality", "full_corpus",
            "user_playlist", "production_acceptance")})
        proof = dict(schema=ISOLATED_SCHEMA, commit=commit, isolated_notifications=True,
            exe_sha256=inputs["exe_sha256"], bank_sha256=BANK_SHA256,
            midi_sha256=inputs["midi_sha256"], physical_input=False, physical_sound=False,
            full_tz_accepted=False, production_acceptance=False)
        isolated_inputs(proof, inputs, source, source, commit, tree)
        for key, value in (("commit", "d" * 40), ("exe_sha256", "0" * 64),
                           ("physical_sound", True), ("full_tz_accepted", True)):
            wrong = dict(proof); wrong[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                isolated_inputs(wrong, inputs, source, source, commit, tree)
        for before, after in ((source, source + b" "), (source[:-1], source[:-1])):
            with self.subTest(before=len(before), after=len(after)), self.assertRaises(ValueError):
                isolated_inputs(proof, inputs, before, after, commit, tree)
        wrong = dict(inputs); wrong["bank_bytes"] += 1
        with self.assertRaises(ValueError):
            isolated_inputs(proof, wrong, source, source, commit, tree)


if __name__ == "__main__":
    unittest.main()
