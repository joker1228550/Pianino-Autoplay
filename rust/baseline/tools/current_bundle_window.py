#!/usr/bin/env python3
"""One public synthetic score through Full preview, Cancel, copy and collision.

All product actions use ordinary UIA controls. The only test substitutions are
folder-picker inputs and the explicitly labelled controlled software wrapper;
the producer, verifier, copier and application are actual production binaries.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from appearance_receipt import origin
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_transfer_inputs import inventory as font_inventory
from current_bundle_receipt import (ROOT, SCHEMA, SUBDIR, FLAGS, METRICS, FRAMES, STEPS,
    PROFILE, delivery, contract, software_fixture, controlled_package_pins,
    resource_fixture, expected_resources, profile_files, expected_profile, inventory,
    digest, sources, receipt, state_contract, selection_contract, verify, negative_controls)
from Release3187Package import rust_candidate


class Proof(NativeProof):
    def __init__(self, exe, bank, output, commit):
        self.exe, self.bank = (Path(path).resolve(strict=True) for path in (exe, bank))
        self.worker = self.exe.with_name("pianino-profile.exe").resolve(strict=True)
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR; self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "current bundle exact source commit")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.started, self.waiting_for, self.expected = time.monotonic(), "initialization", {}
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, clean_exits=0,
            main_window_bound=False, origin="focused-inputs", cleanup_errors=[],
            controlled_package_fixture=True, exe_sha256=digest(self.exe.read_bytes()),
            worker_sha256=digest(self.worker.read_bytes()), bank_sha256=digest(self.bank.read_bytes()),
            commands=[], observations=[], captures=[], source_files=[], cli=[], selection_barriers=[],
            opening_barrier=None, transition_barriers=[],
            **dict.fromkeys(FLAGS, False))
        raw = (parent.parent / "inputs.json").read_bytes(); inputs = parse_json(raw)
        self.retain(raw, "focused-inputs.json")
        self.evidence["focused_inputs"] = self.file_row("focused-inputs.json")
        require(font_inventory(self.exe.parent / "fonts") == inputs.get("fonts")
                and digest((self.exe.parent / "WebView2Loader.dll").read_bytes()) == inputs.get("loader_sha256"),
                "current bundle focused assets differ")
        origin(self.output, self.evidence, self.exe, self.bank, commit)
        names = sources(); request = "".join(f"{commit}:{name}\n" for name in names).encode()
        stream = subprocess.check_output(["git", "cat-file", "--batch"], input=request, cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor); header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted current bundle source: " + name)
            size = int(header[2]); cursor = end+1; raw = stream[cursor:cursor+size]; cursor += size+1
            require(raw == (ROOT/name).read_bytes(), "current bundle source differs from commit: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
        require(cursor == len(stream), "current bundle bounded source stream")

    def file_row(self, name):
        raw = (self.output/name).read_bytes()
        return dict(file=name, bytes=len(raw), sha256=digest(raw))

    def retain(self, raw, name):
        target = self.output/name
        require(not target.exists(), "current bundle duplicate evidence")
        target.write_bytes(raw)

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def invoke(self, label, identity):
        self.call(label, "invoke", id=identity)

    def invoke_revision(self, label, identity):
        # UIA Invoke posts work to the STA; an OK response is not completion.
        # Wait for the real product epoch before finding the next provider.
        # Never retry a mutating Invoke, or bypass UIA with a synthetic click.
        before = self.metric(857)
        self.invoke(label, identity)
        self.wait(lambda: self.metric(857) != before, "import revision after " + label, 10)
        after = self.metric(857)
        require(after == before + 1 and self.metric(852) == 0, "unexpected selection transition")
        return before, after

    def invoke_and_observe(self, label, identity, step):
        # Switching tabs or stock kind leaves busy/ready/done unchanged. Those
        # flags alone can be satisfied by the *old* tree after Invoke returns.
        before, after = self.invoke_revision(label, identity)
        self.observe(step)
        require(self.metric(857) == after, "transition changed during UIA observation")
        self.evidence["transition_barriers"].append(dict(action=label, before=before,
            after=after, command=self.evidence["observations"][-1]["command"]))

    def select_and_observe(self, label, identity, source, destination):
        before, after = self.invoke_revision(label, identity)
        for attempt in range(20):
            response = self.call(f"{label}_barrier_{attempt}", "snapshot")
            nodes = tree(response["result"], self.process.pid)
            try:
                selection_contract(nodes, source, destination)
                break
            except ValueError:
                if attempt == 19: raise
                time.sleep(.025)
        require(self.metric(857) == after, "selection changed during UIA observation")
        self.evidence["selection_barriers"].append(dict(action=label, before=before,
            after=after, command=len(self.evidence["commands"])))

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd, "current bundle Studio exited")
        pid = W.DWORD()
        require(self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
                and self.ui.is_window(self.hwnd), "current bundle owned HWND differs")

    def semantic_cli(self, label, args, published):
        argv = [str(self.worker), *map(str, args)]
        stdout, stderr = self.output/(label + ".stdout.log"), self.output/(label + ".stderr.log")
        started = time.monotonic()
        with stdout.open("xb") as out, stderr.open("xb") as err:
            process = subprocess.Popen(argv, cwd=self.worker.parent, stdin=subprocess.DEVNULL, stdout=out, stderr=err)
            try: code = process.wait(timeout=30)
            except BaseException:
                process.kill(); process.wait(timeout=5); raise
        self.evidence["cli"].append(dict(pid=process.pid, exit_code=code, mode=args[0], argv=argv,
            duration_ms=round((time.monotonic()-started)*1000), worker_sha256=self.evidence["worker_sha256"],
            stdout=self.file_row(stdout.name), stderr=self.file_row(stderr.name)))
        require(code == 0 and stderr.read_bytes() == b"", "current bundle production semantic command refused")
        receipt(stdout.read_bytes(), self.summary, published)

    def prepare(self, work):
        manifest, archive, pin, self.summary = expected_resources()
        source_zip = work / "synthetic.pianino.zip"; source_zip.write_bytes(archive)
        prepared = work / "Prepared"
        self.semantic_cli("producer", ["--prepare-current-bundle", source_zip, prepared], True)
        require(delivery.prepared_resources(prepared) == (manifest, archive)
                and source_zip.read_bytes() == archive, "current bundle producer changed public fixture")
        worker = self.worker.read_bytes()
        with controlled_package_pins():
            files = software_fixture.files_for(software_fixture.B, b"current-bundle-native-ui")
            files["pianino-profile.exe"] = worker
            build = contract.read_json(files["build.json"])
            build["recognition_worker_sha256"] = digest(worker)
            files["build.json"] = delivery.pin_prepared(delivery._json(build), prepared, worker)
            require(delivery.package_pin(files["build.json"]) == pin, "current bundle package pin derivation")
            software_fixture.refresh_sums(files)
            raw = software_fixture.zip_bytes(files)
            portable = contract.inspect_portable(raw, digest(raw), software_fixture.B)
            software = rust_candidate.candidate_bytes(portable, "full", 2)
            candidate_path = work / "controlled.candidate.zip"; candidate_path.write_bytes(software)
            self.source = work / "Full"
            self.evidence["wrapper"] = delivery.create("full", candidate_path, digest(software),
                software_fixture.B, self.source, resources=prepared)
            delivery.verify(self.source, digest(software), software_fixture.B, "full")
        # A separately owned real Studio receives only the derived data pin.
        # Controlled fixture main/font/bank identities are never advertised as
        # identities of the application whose UI is exercised below.
        binary = work / "bin"; binary.mkdir()
        for name in ("pianino-neon.exe", "pianino-profile.exe", "WebView2Loader.dll"):
            shutil.copyfile(self.exe.parent/name, binary/name)
        shutil.copytree(self.exe.parent/"fonts", binary/"fonts")
        # TemporaryDirectory may use a Windows 8.3 spelling. Keep both copied
        # paths canonical, just like the original binaries in __init__.
        self.exe = (binary / "pianino-neon.exe").resolve(strict=True)
        self.worker = (binary / "pianino-profile.exe").resolve(strict=True)
        build = delivery._json({"current_bundle": pin})
        (binary / "build.json").write_bytes(build)
        self.retain(build, "installed-build.json")
        self.evidence["installed_build"] = self.file_row("installed-build.json")
        self.semantic_cli("verifier", ["--verify-current-bundle", binary/"build.json",
            self.source/delivery.RESOURCE_DIRECTORY/delivery.MANIFEST,
            self.source/delivery.RESOURCE_DIRECTORY/delivery.ARCHIVE], False)
        self.local = work / "LocalAppData"
        for name, raw in profile_files().items():
            target = self.local/name; target.parent.mkdir(parents=True, exist_ok=True); target.write_bytes(raw)
        self.destination = work / "Destination"; self.destination.mkdir()
        self.evidence["source_before"] = inventory(self.source)
        self.evidence["profile_before"] = inventory(self.local)
        require(self.evidence["profile_before"] == expected_profile(), "current bundle active synthetic profile")
        shutil.copytree(self.source, self.output/"source")

    def launch(self, work):
        self.work = work
        self.prepare(work)
        profile = self.local/PROFILE
        env = {key:value for key,value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.local), APPDATA=str(work/"Roaming"),
            PIANINO_LIBRARY_DIR=str(profile/"Music"), PIANINO_RECOVERY_DIR=str(profile/"Versions"),
            PIANINO_DESKTOP_PROFILE=str(profile/"desktop-settings.v1"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_OLD_APP=str(self.source), PIANINO_STAGING=str(self.destination),
            PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"), PIANINO_CLIENT_FRAME=str(work/"submitted.bgra"))
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank)],
            cwd=self.exe.parent, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "current bundle Studio creation", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "current bundle ambiguous Studio")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1, "current bundle empty Home", 25)
        self.resize(); self.ui.foreground(self.hwnd); self.owned()
        handle = self.ui.open_process(0x1000, False, self.process.pid)
        require(handle, "current bundle owned process image unavailable")
        try:
            name, size = C.create_unicode_buffer(32768), W.DWORD(32768)
            queried = bool(self.ui.process_image(handle, 0, name, C.byref(size)))
            self.evidence["process_image_query"] = dict(query_ok=queried,
                expected=str(self.exe), observed=name.value)
            require(queried, "current bundle process image query failed")
            actual = Path(name.value).resolve(strict=True)
            self.evidence["process_image_query"]["canonical"] = str(actual)
            require(actual == self.exe, "current bundle actual process image differs")
            image_sha = digest(actual.read_bytes())
            require(image_sha == self.evidence["exe_sha256"], "current bundle process image bytes differ")
        finally: self.ui.close_handle(handle)
        self.evidence["process"] = dict(pid=self.process.pid, hwnd=int(self.hwnd), ci=True, image_sha256=image_sha)
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.call("home_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def observe(self, step):
        require(step in STEPS, "current bundle unexpected observation")
        ready = step.startswith("preview_") or step == "repeat_preview"
        expected = {850: int(step != "home"), 852: 0, 853: int(ready),
                    854: int(step == "copied"), 855: int(step == "collision")}
        self.wait(lambda: all(self.metric(key) == value for key,value in expected.items()),
                  "current bundle state " + step, 25, expected)
        self.owned()
        for attempt in range(20):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot")
            nodes = tree(response["result"], self.process.pid)
            try:
                state_contract(nodes, step, self.summary)
                break
            except ValueError:
                if attempt == 19: raise
                time.sleep(.025)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == values["70"] == 0, "current bundle opened music")
        row = dict(step=step, command=len(self.evidence["commands"]), pid=self.process.pid,
                   hwnd=int(self.hwnd), values=values, source=inventory(self.source),
                   profile=inventory(self.local), destination=inventory(self.destination))
        require(row["source"] == self.evidence["source_before"] and row["profile"] == self.evidence["profile_before"],
                "current bundle changed source or active profile")
        if STEPS.index(step) < STEPS.index("copied"):
            require(row["destination"] == {}, "current bundle wrote before explicit copy")
        require((self.exe.parent/"build.json").read_bytes() == (self.output/"installed-build.json").read_bytes(),
                "current bundle installed pin changed")
        self.evidence["observations"].append(row)
        if step in FRAMES:
            self.capture(step + ".png")
            self.evidence["captures"][-1].update(step=step, command=row["command"], pid=row["pid"],
                hwnd=row["hwnd"], bytes=(self.output/(step + ".png")).stat().st_size)

    def run(self, work):
        self.launch(work); self.observe("home")
        opening_before = self.metric(857)
        self.invoke("open_import", "home.import")
        self.wait(lambda: self.metric(850) == 1, "current bundle import page")
        opening_after = self.metric(857)
        require(opening_before == 0 and opening_after == opening_before + 1,
                "current bundle opening did not create its initial import revision")
        self.evidence["opening_barrier"] = dict(before=opening_before, after=opening_after,
                                               command=len(self.evidence["commands"]))
        self.invoke_and_observe("choose_stock", "import.stock", "historical_default")
        self.select_and_observe("choose_current", "import.stock.current", None, None)
        self.select_and_observe("select_source", "import.source", self.source, None)
        self.select_and_observe("select_destination", "import.destination", self.source, self.destination)
        self.observe("current_selected")
        self.invoke("preview_to_cancel", "import.proceed"); self.observe("preview_cancel")
        self.call("retain_copy_action", "keep", id="import.proceed", key="copy-action")
        self.invoke("cancel_preview", "import.back"); self.observe("cancelled")
        response = self.call("cancelled_action_is_stale", "retained", key="copy-action", allow_error=True)
        require(response.get("ok") is False and response.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "current bundle cancelled action remained valid")
        self.invoke_and_observe("choose_historical", "import.stock.historical", "historical_reset")
        self.select_and_observe("choose_current_again", "import.stock.current", None, self.destination)
        self.select_and_observe("reselect_source", "import.source", self.source, self.destination)
        self.observe("current_reselected")
        self.invoke("preview_to_copy", "import.proceed"); self.observe("preview_copy")
        self.invoke("create_copy", "import.proceed"); self.observe("copied")
        copied = inventory(self.destination)
        self.invoke("new_check", "import.proceed"); self.observe("repeat_selected")
        self.invoke("preview_existing", "import.proceed"); self.observe("repeat_preview")
        self.invoke("reject_existing", "import.proceed"); self.observe("collision")
        require(inventory(self.destination) == copied, "current bundle collision replaced files")
        self.client.finish(); pid = self.process.pid; self.close()
        self.evidence["process_exit"] = dict(pid=pid, code=0)
        self.evidence["source_after"] = inventory(self.source)
        self.evidence["profile_after"] = inventory(self.local)
        self.evidence["destination_after"] = inventory(self.destination)
        shutil.copytree(self.local, self.output/"profile")
        shutil.copytree(self.destination, self.output/"destination")
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"): parser.add_argument(name)
    args = parser.parse_args(); proof = Proof(args.exe, args.bank, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-current-") as directory:
        try: proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state(); raise
        finally:
            if proof.client is not None:
                try: proof.client.cleanup()
                except Exception as error: proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try: proof.process.kill(); proof.process.wait(timeout=10)
                except Exception as error: proof.evidence["cleanup_errors"].append(f"Studio: {type(error).__name__}: {error}")
            proof.evidence["duration_ms"] = round((time.monotonic()-proof.started)*1000)
            (proof.output/"check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    result = verify(proof.output, Path(args.exe), proof.bank, args.commit)
    result["negative_controls"] = negative_controls(proof.output, Path(args.exe), proof.bank, args.commit)
    (proof.output/"readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__": main()
