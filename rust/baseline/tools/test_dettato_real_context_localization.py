import contextlib
import io
from pathlib import Path
import tempfile
import unittest
import dettato_real_context_localization as p


class ScopeAlignmentTests(unittest.TestCase):
    def test_preserves_prior_failure_and_context_disagreement(self):
        old=[dict(on=i,pitch=60,segment=1,native_program=40,full_program=full)
             for i,full in enumerate((41,40,41,None,40))]
        new=[dict(x,context_program=ctx) for x,ctx in zip(old,(40,41,42,40,None))]
        row=p.align_scope(old,new)
        self.assertEqual(row["states"],{"full-disagreement-reproduced-by-context":1,
            "matches-full-only":1,"matches-neither":1,"unmatched-whole-source":1,"unmatched-context":1})
        self.assertFalse(row["context_release_stitch_verified"])
        self.assertFalse(row["automatic_program_relabeling"])

    def test_child_failure_keeps_bounded_actual_diagnostic(self):
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/"stderr.txt"
            path.write_bytes(b"x"*20000+b"actual exception")
            output=io.StringIO()
            with contextlib.redirect_stderr(output):
                with self.assertRaises(ValueError):
                    p.observed_process(dict(exit_code=1,timeout=False,wall_seconds=1.,peak_rss_kib=1),"child",path)
            self.assertIn("actual exception",output.getvalue())
            self.assertLess(len(output.getvalue()),16500)

    def test_wrong_note_or_missing_note_refused(self):
        old=[dict(on=.1,pitch=60,segment=1,native_program=40,full_program=41)]
        for new in ([],[dict(old[0],pitch=61,context_program=40)]):
            with self.assertRaises(ValueError):
                p.align_scope(old,new)


if __name__=="__main__":
    unittest.main()
