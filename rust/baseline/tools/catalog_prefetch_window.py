#!/usr/bin/env python3
"""Owned native catalog fixture; no network or physical audio."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct
import sys
import tempfile
import time

from browser_window import Win32
from browser_receipt import png_pixels, require
from desktop_settings_window import Proof as NativeProof

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / ".github/scripts"))
from c15_catalog_inputs import CI_BANK_FIXTURE, fixture_environment  # noqa: E402

SCHEMA = "pianino.catalog.prefetch.native.v2"
KEYS = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16, 18, 20, 39, 88, 89, 90, 91, 92, 93, 94, 95, 96)


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit, ci_bank_fixture=None):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        # DesktopSettings' launcher drops inherited PIANINO_* variables.
        # Forward only an explicit, byte-verified synthetic-bank permission.
        self.bank_environment = fixture_environment(self.bank, ci_bank_fixture)
        self.output = Path(output).resolve(strict=True) / "prefetch"
        self.output.mkdir()
        self.ui, self.process, self.hwnd = Win32(), None, None
        self.waiting_for, self.expected = "startup", {}
        self.evidence = dict(schema=SCHEMA, commit=commit, exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
                             bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
                             midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
                             ci_bank_fixture=ci_bank_fixture,
                             captures=[], observations=[], clean_exits=0, physical_audio=False,
                             live_network=False, passed=False)

    def catalog(self, key):
        return self.ui.message(self.hwnd, 0x8165, key)

    def act(self, key):
        require(self.ui.message(self.hwnd, 0x8164, key) == 1, f"catalog action {key}")

    def observe_catalog(self, step, **expected):
        try:
            self.wait(lambda: all(self.catalog(int(k[1:])) == v for k,v in expected.items()), step, 12)
        except Exception:
            self.evidence["failed_step"] = step
            self.evidence["expected"] = expected
            self.evidence["actual"] = {str(k): self.catalog(k) for k in KEYS}
            print(json.dumps(self.evidence, sort_keys=True), flush=True)
            raise
        values = {str(k): self.catalog(k) for k in KEYS}
        require(all(values[k[1:]] == v for k,v in expected.items()), "native observation changed")
        self.evidence["observations"].append(dict(step=step, values=values))

    def doc(self):
        return struct.pack("<8I", *(self.catalog(i) & 0xffffffff for i in range(48,56))).hex()

    def run_catalog(self, work):
        fixture = work / "fetch"
        fixture.mkdir()
        def page(ids, next_page):
            body = '<div class="sequences-list">' + "".join(
                f'<div class="sequence-card"><a href="/{i}">Fixture composition {i}</a></div>'
                for i in ids) + '</div>'
            if next_page:
                body += f'<a rel="next" href="/sequences?page={next_page}">Next</a>'
            return body.encode()
        for index, ids, next_page in [(1,[318701,318702],2),(2,[318703],3),(3,[318704],None)]:
            data = page(ids,next_page)
            name = f"online-sequencer-page-{index}.html"
            (fixture/name).write_bytes(data)
            (self.output/name).write_bytes(data)
        vp = Path(__file__).resolve().parents[2] / "crates/neon/src/catalog_fetch/fixtures/virtual-piano.json"
        (fixture / "virtual-piano.json").write_bytes(vp.read_bytes())
        (self.output / "virtual-piano.json").write_bytes(vp.read_bytes())
        profile = work / "catalog-profile"
        self.extra_environment = dict(PIANINO_CATALOG_FIXTURE=str(fixture),
                                      PIANINO_CATALOG_PAGED_FIXTURE="1",
                                      PIANINO_CATALOG_PROFILE=str(profile), **self.bank_environment)
        self.launch(work, work/"desktop-settings.v1")
        initial = self.doc()
        initial_player = self.metric(43)
        self.act(0)
        self.act(2)
        self.act(19)
        for ch in "fixture":
            self.ui.message(self.hwnd,0x102,ord(ch),1)
        self.act(6)
        self.observe_catalog("first", k92=1,k39=318701,k2=2,k3=0,k93=1,k5=1,k4=0)
        self.act(101)
        self.observe_catalog("selected", k39=318702,k92=1,k3=0)
        self.capture("catalog-page1.png")
        self.observe_catalog("passive-admitted", k88=0,k89=2,k94=1,k95=1,k39=318702,k92=1,k3=0,k5=1)
        time.sleep(.9)
        self.observe_catalog("no-chain", k94=1,k89=2,k95=1,k92=1,k39=318702,k93=1)
        # History is keyed by search, not page; explicit navigation updates
        # that one entry, while passive prefetch never changes it.
        self.act(10)
        self.observe_catalog("cached-page2", k92=2,k39=318703,k3=0,k91=1,k93=1,k5=1)
        self.capture("catalog-page2.png")
        self.observe_catalog("passive-third-running", k88=1,k94=2,k92=2,k3=0)
        self.act(10)
        self.observe_catalog("promoted-page3", k92=3,k39=318704,k3=0,k93=1,k94=2,k95=1,k96=1,k5=1)
        self.capture("catalog-page3.png")
        self.act(11)
        self.observe_catalog("cached-return", k92=2,k39=318703,k91=1,k93=1,k5=1)
        self.act(19)
        self.ui.message(self.hwnd,0x102,ord("x"),1)
        self.act(6)
        self.observe_catalog("new-query", k92=1,k39=318701,k93=2,k3=0,k5=2,k89=4)
        self.observe_catalog("passive-new-running", k88=1,k94=3,k92=1,k3=0)
        self.act(19)
        self.ui.message(self.hwnd,0x102,ord("y"),1)
        self.observe_catalog("cancelled-joined", k88=0,k90=0,k89=4,k94=3,k95=1,k93=2,k96=1,k5=2,k92=1,k39=318701,k3=0)
        history = profile / "catalog-history.bin"
        (self.output / "history-os-before.bin").write_bytes(history.read_bytes())
        self.act(3)
        self.act(101)
        self.capture("catalog-history-restore.png")
        self.act(45)
        self.observe_catalog("restored-os", k1=1,k6=0,k7=1,k8=4,k9=3,k10=2,k11=7,k92=2,
            k16=0,k2=0,k39=0,k3=0,k93=2,k94=3,k89=4,k5=2,k88=0,k90=0,k91=0)
        time.sleep(.9)
        self.observe_catalog("restored-os-idle", k1=1,k16=0,k2=0,k93=2,k94=3,k89=4,k5=2,k88=0,k90=0)
        (self.output / "history-os-after.bin").write_bytes(history.read_bytes())
        self.act(6)
        self.observe_catalog("restored-os-searched", k6=0,k10=2,k16=1,k2=1,k39=318703,k3=0,k93=3,k5=2)
        self.act(8)
        self.act(19)
        for ch in "fixture":
            self.ui.message(self.hwnd,0x102,ord(ch),1)
        self.act(6)
        self.observe_catalog("vp-searched", k6=6,k10=1,k11=7,k16=1,k2=2,k3=0,k93=4,k94=3,k89=5,k5=3)
        (self.output / "history-vp-before.bin").write_bytes(history.read_bytes())
        self.act(3)
        self.act(45)
        self.observe_catalog("restored-vp", k1=1,k6=6,k7=1,k8=1,k9=1,k10=1,k11=7,k16=0,k2=0,
            k3=0,k93=4,k94=3,k89=5,k5=3,k88=0,k90=0,k91=0)
        time.sleep(.9)
        self.observe_catalog("restored-vp-idle", k1=1,k16=0,k2=0,k93=4,k94=3,k89=5,k5=3,k88=0,k90=0)
        (self.output / "history-vp-after.bin").write_bytes(history.read_bytes())
        self.act(3)
        self.act(6)
        self.observe_catalog("history-vp-searched", k6=6,k10=1,k11=7,k16=1,k2=2,k3=0,k93=5,k94=3,k89=5,k5=3)
        require(self.doc()==initial and self.metric(43)==initial_player==0, "catalog changed active studio/audio")
        self.evidence["document_preserved"]=True
        self.evidence["studio_sha256"]=initial
        self.act(13)
        self.wait(lambda:self.catalog(0)==0,"close catalog")
        self.close()
        self.evidence["passed"]=True
        for item in self.evidence["captures"]:
            data=(self.output/item["file"]).read_bytes()
            require(sha256(data).hexdigest()==item["sha256"],"capture identity differs")
            png_pixels(data, (880,520))
        print(json.dumps(self.evidence,sort_keys=True))


def main():
    p=argparse.ArgumentParser()
    for name in ("exe","bank","midi","output"):
        p.add_argument(name,type=Path)
    p.add_argument("commit")
    p.add_argument("--ci-bank-fixture", choices=(CI_BANK_FIXTURE,))
    a=p.parse_args()
    proof=Proof(a.exe,a.bank,a.midi,a.output,a.commit,a.ci_bank_fixture)
    try:
        with tempfile.TemporaryDirectory(prefix="pn-native-prefetch-") as tmp:
            try:
                proof.run_catalog(Path(tmp))
            finally:
                if proof.process is not None and proof.process.poll() is None:
                    proof.process.kill()
                    proof.process.wait(timeout=10)
    finally:
        (proof.output/"check.json").write_text(json.dumps(proof.evidence,indent=2)+"\n",encoding="utf-8")


if __name__=="__main__":
    main()
