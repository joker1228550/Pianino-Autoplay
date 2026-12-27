"""Portable ordering controls for a posted queue Back; no native proof is fabricated."""
from pathlib import Path
import tempfile
import unittest

from playlist_accessibility_receipt import queue_file
from playlist_accessibility_barriers import retain_hidden_close_baseline
from test_playlist_accessibility_receipt import queue_bytes


class DeferredQueueBack:
    """Invoke returns while the owner still has the old on-disk cursor."""
    def __init__(self, root, *, settle=True, publish=True):
        self.music, self.output = root / "music", root / "evidence"
        self.music.mkdir()
        self.output.mkdir()
        self.evidence = dict(files=[])
        self.pending = False
        self.opened = True
        self.position = 1000
        self.settle, self.publish = settle, publish
        self.invocations = []
        self.retained_after_dispatch = []
        self.write_queue(0)

    def write_queue(self, position):
        (self.music / "queue.pnq").write_bytes(queue_bytes(
            current=44, position=position, repeat=1, shuffle=True, fast=True))

    def invoke(self, label, identity):
        self.invocations.append((label, identity))
        self.pending = True

    def metric(self, key):
        return {210: int(self.opened), 215: 2, 223: self.position}[key]

    def observe(self, step, *, check):
        if step != "closing-hidden" or not self.pending:
            raise AssertionError("Expected the posted Back observation")
        if not self.settle:
            raise TimeoutError("posted queue Back did not settle")
        self.pending = False
        self.opened = False
        if self.publish:
            self.write_queue(self.position)
        if not check({"library.action.queue": {}}):
            raise AssertionError("The hidden playing queue was not observed")

    def retain(self, path, name):
        self.retained_after_dispatch.append(not self.pending)
        (self.output / name).write_bytes(path.read_bytes())

    def wait(self, check, why, seconds):
        if self.pending:
            raise AssertionError("Playback progress cannot acknowledge an unconsumed Back")
        if not check():
            self.position += 100
        if not check():
            raise TimeoutError(why)


class QueueBackBarrierTests(unittest.TestCase):
    def test_persistence_baseline_is_copied_only_after_posted_back_is_consumed(self):
        with tempfile.TemporaryDirectory() as directory:
            proof = DeferredQueueBack(Path(directory))
            retain_hidden_close_baseline(proof)
            self.assertEqual(proof.invocations, [("hide-before-close", "playlist.back")])
            self.assertEqual(proof.retained_after_dispatch, [True])
            saved = queue_file((proof.output / "queue-before-close.pnq").read_bytes())
            self.assertEqual(saved["position"], 1000)
            self.assertGreater(proof.position, saved["position"])

    def test_unconsumed_back_never_copies_a_baseline_or_replays_the_action(self):
        with tempfile.TemporaryDirectory() as directory:
            proof = DeferredQueueBack(Path(directory), settle=False)
            with self.assertRaisesRegex(TimeoutError, "posted queue Back"):
                retain_hidden_close_baseline(proof)
            self.assertEqual(proof.invocations, [("hide-before-close", "playlist.back")])
            self.assertEqual(proof.retained_after_dispatch, [])
            self.assertFalse((proof.output / "queue-before-close.pnq").exists())

    def test_observed_hide_without_a_saved_cursor_still_refuses_close_proof(self):
        with tempfile.TemporaryDirectory() as directory:
            proof = DeferredQueueBack(Path(directory), publish=False)
            with self.assertRaisesRegex(ValueError, "Back did not save"):
                retain_hidden_close_baseline(proof)
            self.assertEqual(proof.retained_after_dispatch, [True])
            saved = queue_file((proof.output / "queue-before-close.pnq").read_bytes())
            self.assertEqual(saved["position"], 0)


if __name__ == "__main__":
    unittest.main()
