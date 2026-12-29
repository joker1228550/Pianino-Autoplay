#!/usr/bin/env python3
"""Actual hosted Verify / Export / Open proof for a cfg(test) writer fixture.

Usage: recognition_output_window.py EXE BANK FIXTURE_DIR OUTPUTDIR COMMIT
       --fixture-proof PRODUCER_JSON
One isolated --ci Studio, no inference, no models, no internal-state mutations.
Only cloned queues are deliberately changed after the real Verify completes.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import re
import shutil
import subprocess
import time

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from appearance_receipt import origin
from browser_window import Win32
from draft_transfer_inputs import inventory as font_inventory
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
import recognition_window as native
from recognition_output_receipt import (
    ACTIONS, ATTEMPT, CLASS, CONTROL_IDS, CORRUPT_NOTICE, FALSE_FLAGS, FRAMES,
    FULL_SHA, JOB, MAIN_CLASS, METRICS, MULTI_NOTICE, OUTCOME_SHA, PIANO_SHA,
    ROOT, SCHEMA, STAGES, STAGE_NOTICE, STALE_NOTICE, STEM, SUBDIR, canonical,
    detached, digest, expected_work, inventory, main_contract, panel_contract,
    row, selected_change, semantic, sources, tree_bytes, verify_report,
    worker_verified,
)

get_window = native.api("GetWindow", W.HWND, W.HWND, W.UINT)
control_id = native.api("GetDlgCtrlID", C.c_int, W.HWND)
draw_text = native.api("DrawTextW", C.c_int, W.HDC, W.LPCWSTR, C.c_int,
                       C.POINTER(W.RECT), W.UINT)


class Proof:
    def __init__(self, exe, bank, fixture, output, commit, producer, reader_commit=None, retained=None):
        self.exe, self.bank, self.fixture = (Path(v).resolve(strict=True) for v in (exe, bank, fixture))
        self.parent = Path(output).resolve(strict=True)
        self.output = self.parent / SUBDIR
        self.output.mkdir()
        self.worker = self.exe.with_name("pianino-profile.exe")
        self.fixture_exe = self.parent.parent / "bin/recognition-fixture-tests.exe"
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "recognition exact source commit required")
        self.started, self.waiting_for = time.monotonic(), "initialization"
        self.host, self.client, self.handle = None, None, None
        self.ui = Win32()
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, ci=True,
            main_window_bound=False, origin="focused-inputs", **dict.fromkeys(FALSE_FLAGS, False),
            output_path=str(self.output), exe_sha256=digest(self.exe.read_bytes()),
            worker_sha256=digest(self.worker.read_bytes()), bank_sha256=digest(self.bank.read_bytes()),
            source_files=[], commands=[], native_actions=[], observations=[], captures=[], copies=[],
            mutations=[], cleanup_errors=[], clean_exits=0)
        self.values = tree_bytes(self.fixture)
        require(self.values == canonical(), "native cfg(test) fixture bytes differ from exact pins")
        semantic(self.values)
        self.evidence["fixture_before"] = inventory(self.values)
        shutil.copytree(self.fixture, self.output / "fixture")
        for name, source in (("Multiport", "Multiport"), ("Corrupt", "Multiport"),
                             ("Stale", "Multiport"), ("Drums", "Drums")):
            shutil.copytree(self.fixture / source, self.output / "queues" / name)
        (self.output / "exports").mkdir()
        producer = Path(producer).resolve(strict=True)
        info = parse_json(producer.read_bytes())
        require(info.get("inventory") == self.evidence["fixture_before"], "fixture actual producer inventory differs")
        for key in ("compiler_artifacts", "stdout", "stderr"):
            descriptor = info[key]
            require(Path(descriptor["file"]).name == descriptor["file"], "fixture producer flat log path")
            path = producer.parent / descriptor["file"]
            raw = path.read_bytes()
            require(row(path.name, raw) == descriptor, "fixture producer log changed")
            (self.output / path.name).write_bytes(raw)
        (self.output / "fixture-producer.json").write_bytes(producer.read_bytes())
        self.evidence["fixture_producer"] = self.file_row(self.output / "fixture-producer.json")
        inputs_path = self.parent.parent / "inputs.json"
        inputs_raw = inputs_path.read_bytes()
        inputs = parse_json(inputs_raw)
        require(font_inventory(self.exe.parent / "fonts") == inputs.get("fonts")
                and digest((self.exe.parent / "WebView2Loader.dll").read_bytes()) == inputs.get("loader_sha256"),
                "recognition actual font/loader binding differs")
        (self.output / "focused-inputs.json").write_bytes(inputs_raw)
        self.evidence["focused_inputs"] = self.file_row(self.output / "focused-inputs.json")
        origin(self.output, self.evidence, self.exe, self.bank, commit)
        self.reader_commit, self.retained = reader_commit, retained
        if reader_commit is not None:
            require(retained is not None, 'separate reader requires exact retained package')
            self.evidence['reader_commit'] = reader_commit
            path = self.output / 'retained-product.json'
            path.write_bytes(Path(retained).read_bytes())
            self.evidence['retained_product'] = self.file_row(path)
        names = sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"],
            input="".join(f"{reader_commit or commit}:{name}\n" for name in names).encode(), cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted recognition proof source: " + name)
            size, cursor = int(header[2]), end + 1
            raw = stream[cursor:cursor + size]
            cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "recognition source changed: " + name)
            self.evidence["source_files"].append(row(name, raw))
        require(cursor == len(stream), "recognition exact source stream bound")

    def file_row(self, path):
        return row(path.relative_to(self.output).as_posix(), path.read_bytes())

    def owned(self):
        require(time.monotonic() - self.started < 235, "recognition native proof exceeded time bound")
        require(self.host is not None and self.host.process.poll() is None and self.host.main,
                "recognition Studio exited during proof")
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        require(self.ui.is_window(self.host.main) and self.ui.pid(self.host.main, C.byref(pid))
                and pid.value == self.host.process.pid and self.ui.class_name(self.host.main, klass, len(klass))
                and klass.value == MAIN_CLASS and self.ui.process_id(self.handle) == self.host.process.pid,
                "recognition retained Studio process/window changed")

    def wait(self, test, reason, seconds=15):
        self.waiting_for = reason
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.owned()
            if test():
                return
            time.sleep(.04)
        raise ValueError("recognition timeout: " + reason)

    def launch(self):
        profile = self.output / "profile"
        self.host = native.HostedWindow(self.exe, self.bank, profile, open_queue=False)
        self.handle = self.ui.open_process(0x00101000, False, self.host.process.pid)
        require(self.handle, "recognition cannot retain Studio process handle")
        self.owned()
        client, outer = W.RECT(), W.RECT()
        require(self.ui.get_client(self.host.main, C.byref(client)) and self.ui.get_rect(self.host.main, C.byref(outer)),
                "recognition main geometry absent")
        require(self.ui.set_pos(self.host.main, 0, 20, 20, 880 + outer.right - outer.left - client.right,
                               520 + outer.bottom - outer.top - client.bottom, 0x40), "recognition main resize failed")
        self.wait(lambda: self.host.logical_size() == (880, 520), "main actual 880x520 client")
        require(self.ui.get_dpi(self.host.main) == 96, "recognition focused proof expects hosted 96 DPI")
        image, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(self.ui.process_image(self.handle, 0, image, C.byref(size))
                and Path(image.value).resolve(strict=True) == self.exe, "recognition actual process image differs")
        self.evidence["process"] = dict(pid=self.host.process.pid, hwnd=int(self.host.main), ci=True,
            window_pid=self.host.process.pid, process_handle_pid=int(self.ui.process_id(self.handle)), window_class=MAIN_CLASS,
            image_path=image.value, image_sha256=digest(Path(image.value).read_bytes()),
            argv=[str(self.exe), "--ci", "--extended-keys", str(self.bank)], bank_path=str(self.bank), profile_path=str(profile))
        self.ui.foreground(self.host.main)
        self.waiting_for = "UIA client bootstrap"
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.waiting_for = "UIA Home ownership bind"
        self.client.call("home_bind", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.waiting_for = f"UIA Home snapshot {attempt}"
            response = self.client.call(f"home_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], self.host.process.pid)
                item = nodes.get("home.recognition", {})
                require(item.get("enabled") and not item.get("offscreen"), "recognition ordinary Home command unavailable")
                break
            time.sleep(.025)
        else:
            raise ValueError("recognition actual UIA Home snapshot did not settle")
        self.waiting_for = "UIA Home recognition invoke"
        self.client.call("home_recognition", "invoke", id="home.recognition")
        self.wait(self.host.locate, "actual hosted recognition page")
        windows = self.ui.find(self.host.process, CLASS)
        require(windows == [self.host.hwnd], "recognition ambiguous or foreign hosted page")
        self.client.finish()
        self.client = None
        self.evidence["client_stderr"] = self.file_row(self.output / "accessibility-client-stderr.txt")
        self.first_panel = int(self.host.hwnd)

    def read_main(self):
        self.owned()
        return dict(metrics={str(k): self.host.metric(k) for k in METRICS}, phase=self.host.state(),
                    source_sha256=self.host.source_hash(), alive=self.host.process.poll() is None,
                    dirty=self.host.message(self.host.main, 0x816a, 18),
                    revision=self.host.message(self.host.main, 0x816a, 19))

    def read_panel(self):
        self.owned()
        require(self.host.hwnd and self.host.hwnd == self.first_panel and self.ui.visible(self.host.hwnd),
                "recognition hosted page changed")
        geometry, point = self.host.geometry(), W.POINT()
        require(native.client_to_screen(self.host.hwnd, C.byref(point)), "recognition native client origin")
        ids, hwnd = [], get_window(self.host.hwnd, 5)
        while hwnd:
            require(len(ids) < 40, "recognition direct-child bound")
            ids.append(control_id(hwnd))
            hwnd = get_window(hwnd, 2)
        require(sorted(ids) == list(CONTROL_IDS), "recognition real direct children differ")
        controls = {}
        for ident in CONTROL_IDS:
            hwnd, pid, rect, klass = self.host.control(ident), W.DWORD(), W.RECT(), C.create_unicode_buffer(128)
            require(self.ui.pid(hwnd, C.byref(pid)) and pid.value == self.host.process.pid
                    and control_id(hwnd) == ident and self.ui.get_rect(hwnd, C.byref(rect))
                    and self.ui.class_name(hwnd, klass, len(klass)), "recognition native child identity changed")
            controls[str(ident)] = dict(hwnd=int(hwnd), pid=pid.value, **{"class": klass.value},
                visible=bool(self.ui.visible(hwnd)), enabled=bool(self.ui.enabled(hwnd)), text=self.host.text(ident),
                rect=[rect.left - point.x, rect.top - point.y, rect.right - point.x, rect.bottom - point.y])
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        require(self.ui.pid(self.host.hwnd, C.byref(pid)) and self.ui.class_name(self.host.hwnd, klass, len(klass)),
                "recognition panel readback failed")
        status = controls["117"]
        font = self.host.message(self.host.control(117), 0x31)
        logfont = C.create_string_buffer(92)
        require(font and native.get_object(font, 92, logfont) == 92, "recognition actual status font missing")
        local_font = native.create_font(logfont)
        require(local_font, "recognition status font recreation failed")
        dc = native.create_dc(None)
        if not dc:
            native.delete_object(local_font)
            raise ValueError("recognition status measurement DC failed")
        old = native.select_object(dc, local_font)
        try:
            measured = W.RECT(0, 0, status["rect"][2] - status["rect"][0], 0)
            require(old and draw_text(dc, status["text"], len(status["text"]), C.byref(measured), 0xC10),
                    "recognition wrapped status measurement failed")
            status["measured"] = [measured.right, measured.bottom]
        finally:
            if old:
                native.select_object(dc, old)
            native.delete_dc(dc)
            native.delete_object(local_font)
        return dict(hwnd=int(self.host.hwnd), pid=pid.value, owner_hwnd=int(get_window(self.host.hwnd, 4) or 0),
                    **{"class": klass.value}, caption=self.ui.text(self.host.hwnd), visible=bool(self.ui.visible(self.host.hwnd)),
                    geometry=geometry, child_inventory=sorted(ids), controls=controls,
                    list_count=self.host.message(self.host.control(108), 0x018b),
                    selection=self.host.message(self.host.control(108), 0x0188), row=self.host.row())

    def action(self, ident, target=None):
        self.owned()
        ordinal = len(self.evidence["native_actions"]) + 1
        require(ordinal <= len(ACTIONS) and ACTIONS[ordinal - 1] == (ident, target), "recognition action order changed")
        hwnd = self.host.control(ident)
        require(self.host.enabled(ident), "recognition actual control disabled: " + str(ident))
        value = str(self.output / ("queues" if ident == 101 else "exports") / target) if target else None
        record = dict(ordinal=ordinal, id=ident, pid=self.host.process.pid, hwnd=int(hwnd),
                      message=0x000c if target else 0x00f5, enabled_before=True, value=value)
        # One user edit/click only. Waits above/below only read live state.
        self.evidence["native_actions"].append(record)
        if target:
            self.host.set(ident, value)
        else:
            self.host.click(ident)

    def observe(self, stage):
        require(stage == STAGES[len(self.evidence["observations"])], "recognition observation order changed")
        index = STAGES.index(stage)
        count = 0 if index <= 2 else 1 if index == 3 else 2
        self.wait(lambda: self.host.text(117) == STAGE_NOTICE[index]
                  and self.host.metric(692) == count and not self.host.metric(690) and not self.host.metric(691), stage)
        panel, main = self.read_panel(), self.read_main()
        record = dict(stage=stage, action_count=len(self.evidence["native_actions"]), panel=panel, main=main)
        self.evidence["observations"].append(record)
        panel_contract(panel, stage, self.evidence["process"])
        main_contract(main, count)
        if stage in FRAMES:
            target = self.output / (stage + ".png")
            if stage == "second_open":
                self.wait(lambda: native.foreground_window() == self.host.main, "actual result foreground")
                captured = self.host.capture_studio(target)
                captured.update(direct=self.file_row(self.host.direct_frame),
                                submitted=self.file_row(self.host.submitted_frame))
                hwnd = self.host.main
            else:
                captured = self.host.capture(target)
                hwnd = self.host.hwnd
            captured.update(bytes=target.stat().st_size, stage=stage, pid=self.host.process.pid, hwnd=int(hwnd))
            self.evidence["captures"].append(captured)

    def connect(self, name):
        self.action(101, name)
        self.action(102)
        self.observe(name.lower() + "_connected" if name != "Multiport" else "multi_connected")

    def verify(self, name):
        self.action(114)
        self.observe(name.lower() + "_verified" if name != "Multiport" else "multi_verified")

    def collect_copy(self, number):
        base = self.output / "queues/Multiport"
        staged = tree_bytes(base / "studio-results" / STEM)
        require(staged == detached(self.values), "recognition staged exact V2 bundle differs")
        self.evidence["staging_after_" + ("first" if number == 1 else "second")] = inventory(staged)
        working = base / "studio-projects" / STEM
        require(sorted(p.name for p in working.iterdir()) == [f"open-{n:08}" for n in range(1, number + 1)],
                "recognition Open did not create exactly one independent copy")
        for n in range(1, number + 1):
            require(tree_bytes(working / f"open-{n:08}") == staged, "recognition working copy changed")
        self.evidence["copies"].append(dict(open=number,
            directory="Multiport/studio-projects/" + STEM + f"/open-{number:08}",
            files=inventory(staged), installed=self.host.metric(692), source_sha256=self.host.source_hash()))

    def corrupt(self):
        queue = self.output / "queues/Corrupt"
        require(tree_bytes(queue) == {k.removeprefix("Multiport/"): v for k, v in self.values.items()
                                     if k.startswith("Multiport/")}, "corrupt queue baseline differs")
        (queue / ATTEMPT / "studio.mid").write_bytes(b"damaged")
        self.evidence["mutations"].append(dict(queue="Corrupt", after_stage="corrupt_verified", before_action=11,
            files=[row(ATTEMPT + "studio.mid", b"damaged")],
            full_sha256=digest((queue / ATTEMPT / "transcription.mid").read_bytes())))

    def stale(self):
        queue = self.output / "queues/Stale"
        require(tree_bytes(queue) == {k.removeprefix("Multiport/"): v for k, v in self.values.items()
                                     if k.startswith("Multiport/")}, "stale queue baseline differs")
        changed, replaced = selected_change((queue / ATTEMPT / "studio.mid").read_bytes(),
                                            (queue / ATTEMPT / "outcome.manifest").read_bytes())
        (queue / ATTEMPT / "studio.mid").write_bytes(changed)
        (queue / ATTEMPT / "outcome.manifest").write_bytes(replaced)
        self.evidence["mutations"].append(dict(queue="Stale", after_stage="stale_verified", before_action=15,
            files=[row(ATTEMPT + "studio.mid", changed), row(ATTEMPT + "outcome.manifest", replaced)],
            full_sha256=digest((queue / ATTEMPT / "transcription.mid").read_bytes()),
            captured_outcome_sha256=OUTCOME_SHA, replacement_outcome_sha256=digest(replaced)))
        before = inventory(tree_bytes(queue))
        argv = [str(self.worker), "--recognition-check-result", str(queue), JOB, "1"]
        child = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            out, err = child.communicate(timeout=15)
        except BaseException:
            child.kill()
            child.communicate(timeout=5)
            raise
        stdout, stderr = self.output / "stale-check.stdout.log", self.output / "stale-check.stderr.log"
        stdout.write_bytes(out)
        stderr.write_bytes(err)
        self.evidence["stale_validity"] = dict(argv=argv, pid=child.pid, exit_code=child.returncode,
            worker_sha256=digest(self.worker.read_bytes()), stdout=self.file_row(stdout), stderr=self.file_row(stderr))
        require(child.returncode == 0 and err == b"" and before == inventory(tree_bytes(queue)),
                "replacement ordinary read-only validation failed or wrote data")
        worker_verified(out, replaced)

    def run(self):
        try:
            self.launch()
            self.connect("Multiport")
            self.verify("Multiport")
            self.action(115, "Multiport")
            self.action(116)
            self.observe("multi_exported")
            require(tree_bytes(self.output / "exports/Multiport") == detached(self.values), "actual full/selected export differs")
            self.action(124)
            self.observe("first_open")
            self.collect_copy(1)
            self.action(124)
            self.observe("second_open")
            self.collect_copy(2)
            self.connect("Corrupt")
            self.verify("Corrupt")
            self.corrupt()
            self.action(124)
            self.observe("corrupt_refused")
            self.connect("Stale")
            self.verify("Stale")
            self.stale()
            self.action(124)
            self.observe("stale_refused")
            self.connect("Drums")
            self.verify("Drums")
            self.action(115, "Drums")
            self.action(116)
            self.observe("drums_exported")
            self.host.close_queue()
            self.evidence["closed"] = dict(queue_hwnd=self.first_panel, queue_visible=bool(self.ui.visible(self.first_panel)),
                                           main_hwnd=int(self.host.main), main=self.read_main())
            self.host.close()
            self.evidence["exit"] = dict(pid=self.host.process.pid, code=self.host.process.returncode,
                handle_pid=int(self.ui.process_id(self.handle)), wait_result=int(self.ui.wait_process(self.handle, 0)))
            self.evidence["clean_exits"] = 1
            self.evidence["fixture_after"] = inventory(tree_bytes(self.fixture))
            self.evidence["queues_after"] = inventory(tree_bytes(self.output / "queues"))
            self.evidence["exports_after"] = inventory(tree_bytes(self.output / "exports"))
            require(tree_bytes(self.output / "queues") == expected_work(self.values), "native output/refusal durable effects differ")
            self.evidence["duration_ms"] = round((time.monotonic() - self.started) * 1000)
            self.evidence["passed"] = True
            result = verify_report(self.output, self.evidence, self.exe, self.bank, self.worker,
                                   self.evidence["commit"], fixture_exe=self.fixture_exe,
                                   reader_commit=self.reader_commit, retained=self.retained)
            (self.output / "readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        except BaseException as error:
            self.evidence["passed"] = False
            self.evidence["error"] = f"{type(error).__name__}: {error}"
            self.evidence["waiting_for"] = self.waiting_for
            if self.host is not None and self.host.process.poll() is None:
                try:
                    self.evidence["failure_main"] = self.read_main()
                    if self.host.hwnd:
                        self.evidence["failure_status"] = self.host.text(117)
                except Exception as state_error:
                    self.evidence["failure_readback_error"] = str(state_error)
            raise
        finally:
            if self.client is not None:
                try:
                    self.client.cleanup()
                except Exception as error:
                    self.evidence["cleanup_errors"].append(str(error))
            if self.host is not None and self.host.process.poll() is None:
                self.host.abort()
            if self.handle:
                self.ui.close_handle(self.handle)
            (self.output / "check.json").write_text(json.dumps(self.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "fixture", "output", "commit"):
        parser.add_argument(name)
    parser.add_argument("--fixture-proof", required=True)
    parser.add_argument("--reader-commit")
    parser.add_argument("--retained")
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.fixture, args.output, args.commit, args.fixture_proof,
                  args.reader_commit, args.retained)
    proof.run()
    print(json.dumps(dict(passed=True, evidence=str(proof.output), inference=False, ordinary_unsaved_guard=False)))


if __name__ == "__main__":
    main()
