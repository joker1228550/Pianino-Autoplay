#!/usr/bin/env python3
"""Same exact binary, owned native WM_PRINTCLIENT, reference/cached rail.
Measure process CPU (not wall time alone), keep all samples, and compare
rail pixels. This is a bounded idle repaint workload, not physical game QA.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import statistics
import tempfile
import time

from browser_receipt import require
from browser_window import Win32
from desktop_settings_window import Proof as NativeProof
from portable_mixed_soak import Resources

FRAMES = 40

class Proof(NativeProof):
    def __init__(self, exe, bank, midi, commit):
        self.exe, self.bank, self.midi = [Path(p).resolve(strict=True) for p in (exe, bank, midi)]
        self.ui, self.process, self.hwnd = Win32(), None, None
        self.waiting_for, self.expected = "startup", {}
        self.evidence = dict(schema="pianino.workspace.rail-measure.v1", commit=commit,
                             exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
                             midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
                             passed=False, samples=[], groups=[], clean_exits=0,
                             physical_game=False, physical_audio=False,
                             frames_per_sample=FRAMES,
                             includes_native_readback_io=True)

    def raw_frame(self):
        # Dib::write_frame intentionally uses File::create_new. Delete only
        # our own disposable previous captures, never loosen that guard.
        direct, submitted = self.work / "direct.bgra", self.work / "submitted.bgra"
        direct.unlink(missing_ok=True)
        submitted.unlink(missing_ok=True)
        require(self.ui.message(self.hwnd, 0x815a) == 1,
                "owner WM_PRINTCLIENT capture refused")
        raw = direct.read_bytes()
        require(raw == submitted.read_bytes(),
                "destination and source frame disagree")
        require(len(raw) == self.size[0] * self.size[1] * 4, "frame dimensions differ")
        return raw

    def rail_hash(self, raw, size):
        w, h = size
        side = self.metric(1052)
        require(0 < side < w, "native sidebar geometry unavailable")
        return sha256(b"".join(raw[y*w*4:(y*w+side)*4] for y in range(h))).hexdigest()

    def case(self, work, size, reference):
        work.mkdir()
        self.extra_environment = {"PIANINO_WORKSPACE_PREVIEW": "1",
                                  "PIANINO_CATALOG_OFFLINE": "1"}
        if reference:
            self.extra_environment["PIANINO_WORKSPACE_RAIL_REFERENCE"] = "1"
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.launch(work, profile)
        self.resize(*size)
        self.ui.foreground(self.hwnd)
        handle = self.ui.open_process(0x1410, False, self.process.pid)
        require(handle and self.ui.process_id(handle) == self.process.pid,
                "cannot measure exact owned Studio")
        try:
            resources = Resources(handle)
            # Warm DIB, fonts and semantic key; no playback or metadata work.
            self.wait(lambda: self.metric(979) == 0 and self.metric(690) == 0,
                      "settled loaded score")
            self.raw_frame()
            initial_hash = self.rail_hash(self.raw_frame(), size)
            before = resources.sample()
            draws = self.metric(1050)
            reuses = self.metric(1051)
            started = time.perf_counter()
            raw = None
            for _ in range(FRAMES):
                raw = self.raw_frame()
            elapsed = time.perf_counter() - started
            after = resources.sample()
            draw_count = self.metric(1050) - draws
            reuse_count = self.metric(1051) - reuses
            final_hash = self.rail_hash(raw, size)
            require(initial_hash == final_hash, "unchanged rail pixels drifted")
            frames = FRAMES
            require(draw_count >= frames if reference else draw_count == 0,
                    "reference/cached raster count differs")
            require(reuse_count == 0 if reference else reuse_count >= frames,
                    "reference/cached reuse count differs")
            require(self.metric(0) == 0 and self.metric(43) == 0 and self.metric(979) == 0,
                    "measurement started playback")
            require(after["cpu_100ns"] >= before["cpu_100ns"], "CPU counter went backwards")
            row = dict(size=list(size), reference=reference, frames=frames,
                       before=before, after=after,
                       cpu_ms=(after["cpu_100ns"] - before["cpu_100ns"]) / 10000,
                       wall_ms=round(elapsed*1000, 3), rasterizations=draw_count,
                       reuses=reuse_count, rail_sha256=final_hash)
            self.evidence["samples"].append(row)
            if not reference:
                # A real transport state changes the semantic key, and therefore
                # the cached pixels. No artificial invalidate-only pass.
                self.key(0x71)
                self.wait(lambda: self.metric(979) == 2, "clocked local playback")
                playing_draws = self.metric(1050)
                playing = self.rail_hash(self.raw_frame(), size)
                require(playing != final_hash and playing_draws >= draws,
                        "playing state retained the ready rail")
                self.key(0x73)
                self.wait(lambda: self.metric(979) == 4 and self.metric(0) == 0,
                          "local playback stops")
                stopped = self.rail_hash(self.raw_frame(), size)
                require(stopped != playing and self.metric(1050) > draws,
                        "stopped state retained playing rail")
                row["state_invalidation"] = dict(playing_sha256=playing, stopped_sha256=stopped)
            self.close()
        finally:
            self.ui.close_handle(handle)
            if self.process is not None and self.process.poll() is None:
                self.process.kill()
                self.process.wait(timeout=10)

    def run(self, work):
        # Reverse order on the second pair to reduce warm-machine order bias.
        for size in ((1440, 810), (880, 520)):
            rows = []
            for i, reference in enumerate((True, False, False, True)):
                self.case(work / f"{size[0]}-{i}", size, reference)
                rows.append(self.evidence["samples"][-1])
            require(len({row["rail_sha256"] for row in rows}) == 1,
                    "optimized/reference native rail pixels differ")
            before = statistics.median(row["cpu_ms"] for row in rows if row["reference"])
            after = statistics.median(row["cpu_ms"] for row in rows if not row["reference"])
            require(before > 0, "CPU measurement resolution insufficient")
            self.evidence["groups"].append(dict(size=list(size), reference_cpu_ms=before,
                cached_cpu_ms=after, relative_cpu_reduction=(before-after)/before,
                exact_pixels=True, reference_rasterizations=sum(r["rasterizations"] for r in rows if r["reference"]),
                cached_rasterizations=sum(r["rasterizations"] for r in rows if not r["reference"])))
        self.evidence["passed"] = True


def main():
    p = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        p.add_argument(name)
    args = p.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.commit)
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pn-workspace-render-") as directory:
        try:
            proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["last_step"] = proof.waiting_for
            raise
        finally:
            output.write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            print("PN_WORKSPACE_RAIL_MEASURE", json.dumps(proof.evidence["groups"], ensure_ascii=False))

if __name__ == "__main__":
    main()
