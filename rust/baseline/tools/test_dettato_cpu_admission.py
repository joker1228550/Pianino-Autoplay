import copy
import hashlib
from pathlib import Path
import struct
import tempfile
import unittest

from dettato_cpu_admission import host_gate, package_gate, review, verify_queue
from dettato_cpu_preflight import inventory
from dettato_eval import LOCK, pinned_files
from dettato_specialized_queue import compare_receipts
from test_dettato_cross_platform import host_report, source_proof
from test_dettato_specialized_queue import row as queue_row


def pe(tag):
    b=bytearray(128)
    b[:2]=b"MZ"
    struct.pack_into("<I",b,60,64)
    b[64:68]=b"PE\0\0"
    struct.pack_into("<H",b,68,0x8664)
    struct.pack_into("<H",b,88,0x20b)
    b[-1]=tag
    return bytes(b)


def process(platform,seconds):
    metric="windows-peak-working-set" if platform=="windows" else "linux-gnu-time-max-rss"
    return dict(exit_code=0,timeout=False,wall_seconds=seconds,peak_rss_kib=10000,
                peak_memory_metric=metric,peak_memory_final_read=True)


def host(platform):
    r=host_report(platform=="windows")
    for case in r["results"]:
        case["builds"]["generic"]["process"]=process(platform,100.)
        case["builds"]["avx2-no-fma"]["process"]=process(platform,60.)
        case["comparison"].update(wall_speedup=100./60.,rss_ratio=1.,
                                  peak_memory_complete=True)
    return r


def inputs(path):
    a,b=path/"pianino-profile.exe",path/"pianino-profile-avx2.exe"
    a.write_bytes(pe(1)); b.write_bytes(pe(2))
    manifest=inventory(a,b)
    (path/"dettato-cpu-package.manifest").write_bytes(manifest)
    pin=hashlib.sha256(manifest).hexdigest()
    x,y=(hashlib.sha256(p.read_bytes()).hexdigest() for p in (a,b))
    # Host IDs and worker IDs are independent actual binaries.
    linux,windows=host("linux"),host("windows")
    g,s=windows["builds"]["generic"],windows["builds"]["avx2-no-fma"]
    base=queue_row(x,g,"c"*64); special=queue_row(y,s,"d"*64)
    for r in (base,special):
        r["checkpoint_hashes"]["dettato-checkpoints.manifest"]=r["checkpoint_hashes"].pop("manifest")
    combined=compare_receipts(base,special,x,g,y,s)
    combined.update(schema="pianino-dettato-specialized-queue-v1",passed=True,
                    portable_resume_of_specialized_refused=True,portable_queue_unchanged=True,
                    actual_specialized_worker_executed=True,automatic_dispatch_changed=False,
                    promoted=False,real_recordings_accepted=False,release_accepted=False)
    combined["route_receipts"]=[]
    for mode,attempt,n in (("checkpoint",1,"0"),("resume",2,"1")):
        combined["route_receipts"].append(dict(mode=mode,attempt=attempt,
            receipt={"status":"verified-plan","package.sha256":pin,
            "worker.file":b.name,"worker.sha256":y,"cpu.target":"avx2-no-fma","cpu.avx2":"true",
            "segments.available":n,"trust":"caller-pinned-sha256","writes":"none","activation":"none"}))
    dual=dict(schema="pianino-dettato-cpu-plan-probe-v1",worker_sha256=x,
              selected_target="avx2-no-fma",package_fixture_sha256=pin)
    for key in ("passed","missing_resume_refused","stale_attempt_refused",
        "bad_manifest_pin_refused","tampered_worker_refused","queue_bytes_unchanged",
        "cpu_avx2","optimized_worker_inventory_tested","optimized_worker_tamper_refused"):
        dual[key]=True
    for key in ("portable_selected","optimized_worker_executed","optimized_worker_tested",
                "activation","production_dispatch_changed","release_accepted"):
        dual[key]=False
    isolation=dict(schema="pianino-dettato-cpu-checkpoint-isolation-v1",generic_worker_sha256=x,
        special_worker_sha256=y,portable_verified=True,specialized_inventory_verified=True,
        specialized_resume_refused=True,checkpoint_bytes_unchanged=True,
        production_dispatch_changed=False,promoted=False)
    weights=dict(verified=True,model_lock_sha256=LOCK,
        files=[dict(model=n,revision=r,file=f,bytes=s,sha256=h)
               for n,r,f,s,h in pinned_files()])
    return ["1"*40,"2"*40,linux,windows,source_proof(),source_proof(),
            base,special,combined,dual,isolation,weights]


class AdmissionTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path=Path(self.tmp.name)
        self.args=inputs(self.path)

    def test_valid_queue_does_not_override_historical_or_source_commit_failure(self):
        r=review(*self.args,package=self.path)
        self.assertTrue(r["queue"]["passed"])
        self.assertTrue(r["package"]["bytes_verified"])
        self.assertIn("different_source_commits",r["candidate_evidence_blockers"])
        self.assertIn("windows_historical_pass_missing_or_failed",r["candidate_evidence_blockers"])
        self.assertIn("cross_platform_midi_mismatch",r["candidate_evidence_blockers"])
        self.assertFalse(r["automatic_dispatch_allowed"])
        self.assertFalse(r["release_accepted"])

    def test_refuse_worker_substitution(self):
        args=copy.deepcopy(self.args)
        args[8]["route_receipts"][1]["receipt"]["worker.sha256"]="f"*64
        with self.assertRaises(ValueError):
            review(*args)
        args=copy.deepcopy(self.args)
        args[3]["builds"]["generic"]="f"*64
        with self.assertRaises(ValueError):
            review(*args)

    def test_refuse_tampered_package_and_missing_manifest(self):
        p=self.path/"pianino-profile-avx2.exe"
        p.write_bytes(pe(3))
        with self.assertRaises(ValueError):
            review(*self.args,package=self.path)
        p.write_bytes(pe(2))
        (self.path/"dettato-cpu-package.manifest").unlink()
        with self.assertRaises(ValueError):
            review(*self.args,package=self.path)

    def test_invented_performance_refused(self):
        args=copy.deepcopy(self.args)
        args[3]["results"][0]["comparison"]["wall_speedup"]=50.
        with self.assertRaises(ValueError):
            review(*args)

    def test_wrong_model_or_checkpoint_identity_refused(self):
        args=copy.deepcopy(self.args)
        args[11]["files"][0]["sha256"]="f"*64
        with self.assertRaises(ValueError):
            review(*args)
        args=copy.deepcopy(self.args)
        args[7]["checkpoint_hashes"]=copy.deepcopy(args[6]["checkpoint_hashes"])
        with self.assertRaises(ValueError):
            review(*args)

    def test_missing_package_is_explicit_blocker(self):
        r=review(*self.args)
        self.assertIn("exact_package_bytes_not_supplied",r["candidate_evidence_blockers"])
        self.assertFalse(r["candidate_evidence_complete"])


if __name__=="__main__":
    unittest.main()
