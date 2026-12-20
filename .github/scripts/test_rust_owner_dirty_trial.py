"""A concurrently appended trace must retry, never count as an observed ACK."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import rust_owner_dirty_trial as trial


class CancelTracePolling(unittest.TestCase):
    def test_append_during_real_bounded_read_is_pending_until_stable(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'owner.pnowner'
            path.write_bytes(b'prefix')
            original_fstat = trial.proof.contract.os.fstat
            appended = False
            def fstat_then_append(fd):
                nonlocal appended
                result = original_fstat(fd)
                if not appended:
                    with path.open('ab') as writer:
                        writer.write(b'-cancel-ack')
                    appended = True
                return result
            with patch.object(trial.proof.contract.os, 'fstat', side_effect=fstat_then_append):
                with patch.object(trial.proof.returned, 'prepared_trace') as parse:
                    self.assertIsNone(trial.acknowledged_cancel_trace(path, {'bound': True}))
                    parse.assert_not_called()
            with patch.object(trial.proof.returned, 'prepared_trace') as parse:
                self.assertEqual(trial.acknowledged_cancel_trace(path, {'bound': True}), b'prefix-cancel-ack')
                parse.assert_called_once_with(b'prefix-cancel-ack', {'bound': True}, complete=False)

    def test_changed_identity_retries_without_parsing(self):
        with patch.object(trial.proof.contract, 'bounded_file', side_effect=trial.proof.contract.CandidateError('input identity changed')):
            with patch.object(trial.proof.returned, 'prepared_trace') as parse:
                self.assertIsNone(trial.acknowledged_cancel_trace(Path('owner.pnowner'), {}))
                parse.assert_not_called()

    def test_regular_file_and_size_guard_remains_fatal(self):
        with patch.object(trial.proof.contract, 'bounded_file', side_effect=trial.proof.contract.CandidateError('expected bounded regular file')):
            with self.assertRaisesRegex(trial.proof.contract.CandidateError, 'bounded regular file'):
                trial.acknowledged_cancel_trace(Path('owner.pnowner'), {})

    def test_access_failure_remains_fatal(self):
        with patch.object(trial.proof.contract, 'bounded_file', side_effect=PermissionError('denied')):
            with self.assertRaises(PermissionError):
                trial.acknowledged_cancel_trace(Path('owner.pnowner'), {})

    def test_incomplete_or_wrong_trace_never_becomes_ack(self):
        with patch.object(trial.proof.contract, 'bounded_file', return_value=b'incomplete') as read:
            with patch.object(trial.proof.returned, 'prepared_trace', side_effect=ValueError('missing Cancel ACK')):
                self.assertIsNone(trial.acknowledged_cancel_trace(Path('owner.pnowner'), {}))
                read.assert_called_once_with(Path('owner.pnowner'), 65536)


if __name__ == '__main__':
    unittest.main()
