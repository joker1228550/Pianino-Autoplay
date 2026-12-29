import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import urllib.error

import dettato_distinct_download as d


class RetryContract(unittest.TestCase):
    def test_transient_partial_then_exact_success(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "model"
            partial = target.with_suffix(".partial")
            data = b"pinned model fixture"
            checksum = hashlib.sha256(data).hexdigest()
            calls = []

            def fetch(url, path, size, expected):
                calls.append(url)
                self.assertFalse(partial.exists())
                if len(calls) < 3:
                    partial.write_bytes(b"partial")
                    raise urllib.error.HTTPError(url, 504, "timeout", None, None)
                path.write_bytes(data)

            with patch.object(d.ev, "fetch_file", side_effect=fetch), patch.object(d.time, "sleep") as delay:
                d.fetch_retry("https://example.invalid/model", target, len(data), checksum)
            self.assertEqual(len(calls), 3)
            self.assertEqual(delay.call_count, 2)
            self.assertEqual(target.read_bytes(), data)
            self.assertFalse(partial.exists())

    def test_no_retry_integrity_or_permanent_http_failure(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "model"
            for error in (ValueError("pin mismatch"),
                          urllib.error.HTTPError("https://example.invalid", 403, "refused", None, None)):
                with patch.object(d.ev, "fetch_file", side_effect=error) as fetch, patch.object(d.time, "sleep") as delay:
                    with self.assertRaises(type(error)):
                        d.fetch_retry("https://example.invalid", target, 1, "0"*64)
                    self.assertEqual(fetch.call_count, 1)
                    delay.assert_not_called()

    def test_three_attempt_bound_and_preserve_preexisting_partial(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "model"
            partial = target.with_suffix(".partial")
            with patch.object(d.ev, "fetch_file", side_effect=TimeoutError()) as fetch, patch.object(d.time, "sleep"):
                with self.assertRaises(TimeoutError):
                    d.fetch_retry("https://example.invalid", target, 1, "0"*64)
                self.assertEqual(fetch.call_count, 3)
            partial.write_bytes(b"not owned by this attempt")
            with patch.object(d.ev, "fetch_file") as fetch:
                with self.assertRaises(ValueError):
                    d.fetch_retry("https://example.invalid", target, 1, "0"*64)
                fetch.assert_not_called()
            self.assertEqual(partial.read_bytes(), b"not owned by this attempt")


if __name__ == "__main__":
    unittest.main()
