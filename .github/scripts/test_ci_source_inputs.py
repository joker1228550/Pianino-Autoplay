"""Shared source preparation must not acquire an implicit musical input.

These controls inspect the actual workflow commands. The separate generated
archive tests exercise every Release3187 -> Release3180 scope forwarding edge
without network access or musical inputs.
"""
from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[2]
DIRECT = (
    "pianino-attempt-review-focused.yml",
    "pianino-browser-cache.yml",
    "pianino-calibration-focused.yml",
    "pianino-current-bundle-focused.yml",
    "pianino-editor-focused.yml",
    "pianino-piano-roll-focused.yml",
    "pianino-recognition-output-focused.yml",
    "pianino-studio-accessibility-focused.yml",
    "pianino-update-settings-focused.yml",
    "pianino-versions-proof.yml",
)
ALREADY_SOURCE_ONLY = (
    "pianino-assist-preferences.yml",
    "pianino-compact-context.yml",
    "pianino-draft-transfer-focused.yml",
    "pianino-game-assist-ui.yml",
    "pianino-help-focused.yml",
    "pianino-k01-search.yml",
    "pianino-learning-choice.yml",
    "pianino-learning-entry.yml",
    "pianino-rehearsal-take.yml",
)


class CiSourceInputTests(unittest.TestCase):
    def test_reused_public_source_action_selects_source_only_and_checks_scope(self):
        action = (ROOT / ".github/actions/pinned-public-source/action.yml").read_text()
        commands = re.findall(r"Release3187/native\.py\s+(prepare(?:-source-only)?)\s", action)
        self.assertEqual(commands, ["prepare-source-only"],
                         "shared source action would also acquire the external playlist")
        self.assertIn("-p test_source_only_prepare.py", action)

    def test_every_current_direct_preparation_excludes_playlist_acquisition(self):
        for name in DIRECT + ALREADY_SOURCE_ONLY:
            with self.subTest(workflow=name):
                data = (ROOT / ".github/workflows" / name).read_text()
                commands = re.findall(r"Release3187/native\.py\s+(prepare(?:-source-only)?)\s", data)
                self.assertEqual(commands, ["prepare-source-only"],
                                 "focused preparation would also acquire the external playlist")

    def test_stock_gate_has_separate_provenance_bound_input_and_keeps_its_original_checks(self):
        data = (ROOT / ".github/workflows/pianino-rust3187-reference.yml").read_text()
        self.assertIn("provided_stock_input.py --manifest rust/baseline/provided-stock.json --provenance ", data)
        self.assertIn('profile_corpus.py "$root/playlist.zip"', data)
        self.assertIn('portable_stock.py "$root/playlist.zip"', data)
        self.assertIn("steps.corpus.outcome == 'success'", data)


if __name__ == "__main__":
    unittest.main()
