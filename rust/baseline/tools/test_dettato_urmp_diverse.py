"""Pinned catalogue selection tests: no network or real inference."""
import hashlib
import tempfile
import unittest
from pathlib import Path

from dettato_urmp_diverse import (candidates, members_for, select_piece, git_blob_hash,
                                  MAX_DIRECTORY_QUERIES)


def directory(name):
    return dict(type="directory",path=name)


def files(piece):
    number,title,*codes=piece.split("_")
    names=[f"Notes_{i}_{c}_{number}_{title}.txt" for i,c in enumerate(codes,1)]
    return [dict(type="file",path=piece+"/AuMix_"+piece+".wav",size=4000000,
                 lfs=dict(oid="a"*64,size=4000000))]+[
        dict(type="file",path=piece+"/"+n,size=100,oid="b"*40) for n in names]


class DiverseUrmpTests(unittest.TestCase):
    def test_selection_is_metadata_only(self):
        root=[directory(n) for n in ("01_Jupiter_vn_vc","02_Test_vn_fl","03_Three_vc_ob_cl",
                                     "04_Repeat_fl_fl","05_Sax_vn_sax","06_String_vn_va")]
        self.assertEqual(candidates(root),["03_Three_vc_ob_cl","02_Test_vn_fl"])
        def listing(p):
            return files(p) if p else root
        self.assertEqual(select_piece(listing)[0],"03_Three_vc_ob_cl")
        root.reverse()
        self.assertEqual(select_piece(listing)[0],"03_Three_vc_ob_cl")

    def test_incomplete_and_unpinned_rejected(self):
        p="03_Three_vc_ob_cl"
        self.assertIsNone(members_for(p,files(p)[:-1]))
        bad=files(p); bad[0]["lfs"]["oid"]="bad"
        self.assertIsNone(members_for(p,bad))
        bad=files(p); bad[1]["oid"]="bad"
        self.assertIsNone(members_for(p,bad))
        bad=files(p); bad[0]["size"]=100
        self.assertIsNone(members_for(p,bad))

    def test_bounded_failed_search(self):
        root=[directory(f"{n:02}_Test_vn_fl") for n in range(1,30)]
        calls=[]
        def listing(p):
            calls.append(p)
            return [] if p else root
        with self.assertRaisesRegex(ValueError,"bounded"):
            select_piece(listing)
        self.assertEqual(len(calls),MAX_DIRECTORY_QUERIES+1)

    def test_git_blob_hash(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/"note.txt"; p.write_bytes(b"abc")
            self.assertEqual(git_blob_hash(p),hashlib.sha1(b"blob 3\0abc").hexdigest())


if __name__=="__main__":
    unittest.main()
