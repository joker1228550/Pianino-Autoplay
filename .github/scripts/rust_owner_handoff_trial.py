"""Exercise the first private owner channel with one actual Portable C.

Accept C through its real Library Ready handshake, then launch that accepted
version without an update offer. The ordinary Updates button shows the same
Setup twice, around the real Setup busy-close/No dialog. Normal Studio close
must finish its helper and clear the launch intent without applying anything.
"""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time

import rust_candidate_trial as native
import rust_owner_handoff_receipt as proof
import rust_setup_trial as setup_native


class OwnerProof(native.NativeProof):
    def __init__(self, args):
        proof.require(sys.platform == "win32", "owner transport proof requires actual Windows")
        self.args, self.output = args, args.output.resolve()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "new owner proof directories required")
        self.output.mkdir(parents=True)
        self.work.mkdir()
        self.pins, self.package = proof.inputs(args.pins, args.c_zip)
        self.pin = proof.pins_value(self.pins)
        self.signatures = proof.signatures(args.signatures, self.pins, self.package, args.commit)
        shutil.copytree(args.signatures, self.output / "signatures")
        self.record = dict(proof.CLAIMS, passed=False, proof_commit=args.commit,
            application_commit=self.pin["commit"], source_manifest=[], cleanup_errors=[],
            states=[], application_observations=[], profile_inventories=[], processes=[],
            process_observations=[], native_actions=[], panels=[], captures=[],
            accessibility=dict(commands=[]))
        self.record["pins"] = self.file("owner-inputs.json", args.pins.read_bytes())
        artifact_raw = proof.contract.bounded_file(args.artifact_receipt, 16384)
        proof.artifact_origin(proof.common.parse_json(artifact_raw), self.pin, args.commit)
        self.record["artifact_origin"] = self.file("input-artifact.json", artifact_raw)
        self.record["portable"] = self.file("inputs/portable-C.zip", self.package.raw)
        self.source = self.output / self.record["portable"]["file"]
        signed = self.signatures["envelopes"][0]
        for suffix, row in ((".key", self.signatures["public"]), (".pnup4", signed["manifest"]), (".sig", signed["signature"])):
            native.write_new(Path(str(self.source) + suffix), proof.common.load_file(args.signatures, row, 16384))
        self.internal = args.internal.resolve(strict=True)
        self.record["helper"] = self.file("helpers/Pianino_Setup_Internal.exe", self.internal.read_bytes())
        self.record["helper_path"] = str(self.internal)
        self.record["compiler"] = self.file("helpers/rustc.txt", (args.helpers / "rustc.txt").read_bytes())
        self.record["compile"] = self.file("helpers/compile.json", (args.helpers / "compile.json").read_bytes())
        self.profile = self.work / "Selected-Profile"
        for name, raw in proof.setup.fixture_files().items():
            native.write_new(self.profile / name, raw)
        self.initial_profile = native.inventory(self.profile)
        self.root = self.work / "Studio-C"
        self.roots = {"main": self.root}
        self.record["installation_root"] = str(self.root)
        self.record["selected_profile"] = str(self.profile)
        self.freeze_sources()
        self.Owned, self.View, _ = native.windows_api()
        self.Wizard = setup_native.wizard_type()
        sys.path.insert(0, str(proof.ROOT / "rust/baseline/tools"))
        import recognition_window as win
        from browser_window import Win32
        from update_settings_window import Panel
        self.win, self.ui, self.Panel = win, Win32(), Panel
        C, W = win.C, win.W
        self.get_window = win.api("GetWindow", W.HWND, W.HWND, W.UINT)
        self.iconic = win.api("IsIconic", W.BOOL, W.HWND)
        self.show_window = win.api("ShowWindow", W.BOOL, W.HWND, C.c_int)
        self.process_times = win.api("GetProcessTimes", W.BOOL, W.HANDLE,
            C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), dll=self.ui.kernel)
        self.owned_processes, self.wizard, self.app, self.client, self.panel = {}, None, None, None, None
        self.process, self.hwnd = None, None
        self.started_at, self.waiting_for = time.monotonic(), "initialization"
        self.save_profile("initial")

    def freeze_sources(self):
        names = proof.sources()
        raw = subprocess.check_output(["git", "cat-file", "--batch"], cwd=proof.ROOT,
            input="".join(f"{self.args.commit}:{name}\n" for name in names).encode())
        cursor = 0
        for name in names:
            end = raw.index(b"\n", cursor)
            header = raw[cursor:end].split()
            proof.require(len(header) == 3 and header[1] == b"blob", "uncommitted owner source: " + name)
            size = int(header[2]); cursor = end + 1
            content = raw[cursor:cursor + size]; cursor += size + 1
            proof.exact(content, (proof.ROOT / name).read_bytes(), "modified owner source: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, content)))
        proof.exact(cursor, len(raw), "owner source stream bound")

    def save_profile(self, stage):
        current = native.inventory(self.profile)
        files = [dict(path=name, **self.file(f"profiles/{stage}/{name}", (self.profile / name).read_bytes()))
                 for name in sorted(current)]
        self.record["profile_inventories"].append(dict(stage=stage, files=files))
        proof.exact(current, self.initial_profile, "nine-file profile bytes " + stage)

    def save_state(self, stage):
        super().save_state(stage, self.root / "state")

    def logs(self, root, mode):
        proof.exact(root, "main", "single owner root")
        return set((self.root / "logs").glob("*-" + mode + ".log"))

    def attach(self, mode, before, first=False):
        path, helper_pid, pid = setup_native.SetupProof.started(self, self.wizard, "main", mode, before)
        helper = self.Owned(helper_pid, self.internal)
        self.owned_processes["first_helper" if first else "helper"] = helper
        process = self.Owned(pid, self.root / "releases" / self.pin["portable_sha256"] / "Pianino_Studio.exe")
        self.owned_processes["first_studio" if first else "studio"] = process
        app = self.View(process)
        app.wait(app.locate, "real owned Studio", 20)
        return path, helper, app

    def application_observation(self, label, app):
        self.record["application_observations"].append(dict(step=label, slot="C", pid=app.process.pid,
            client=app.geometry()["client"], **app.observe()))

    def owned(self):
        proof.require(self.process is not None and self.process.poll() is None and self.hwnd,
                      "owned Studio already exited")
        proof.require(time.monotonic() - self.started_at < 240, "owner proof exceeded its total bound")
        C, W = self.win.C, self.win.W
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        proof.require(self.ui.is_window(self.hwnd) and self.ui.pid(self.hwnd, C.byref(pid))
            and pid.value == self.process.pid and self.ui.class_name(self.hwnd, klass, len(klass))
            and klass.value == proof.MAIN_CLASS and self.ui.process_id(self.process.handle) == self.process.pid,
            "owner proof Studio HWND/retained handle changed")

    def metric(self, key):
        self.owned()
        return self.ui.message(self.hwnd, 0x8152, key)

    def bridge(self):
        self.owned()
        return {str(k): self.ui.message(self.hwnd, 0x8183, k) for k in range(12)}

    def wait(self, predicate, description, seconds=12):
        self.waiting_for = description
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.owned()
            proof.require(self.owned_processes["setup"].poll() is None
                          and self.owned_processes["helper"].poll() is None,
                          "owner/helper exited while Studio still running")
            if predicate():
                return
            time.sleep(.05)
        raise ValueError("owner wait timed out: " + description + "; bridge=" + repr(self.bridge()))

    def process_snapshot(self, stage):
        self.record["process_observations"].append(dict(stage=stage, native_actions=len(self.record["native_actions"]),
            processes=[dict(role=role, pid=self.owned_processes[role].pid, exit_code=self.owned_processes[role].poll())
                       for role in ("setup", "helper", "studio")]))

    def actual_window(self, hwnd, process):
        C, W = self.win.C, self.win.W
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        proof.require(process.poll() is None and self.ui.is_window(hwnd)
                      and self.ui.pid(hwnd, C.byref(pid)) and pid.value == process.pid
                      and self.ui.class_name(hwnd, klass, len(klass)), "actual owned window disappeared")
        return dict(hwnd=int(hwnd), pid=pid.value, **{"class": klass.value}, caption=self.ui.text(hwnd),
                    visible=bool(self.ui.visible(hwnd)), iconic=bool(self.iconic(hwnd)), enabled=bool(self.ui.enabled(hwnd)))

    def setup_window(self):
        result = self.actual_window(self.wizard.hwnd, self.owned_processes["setup"])
        result["controls"] = {str(k): self.wizard.enabled(k) for k in (203, 204, 208, 209)}
        return result

    def observe_panel(self, stage, sent):
        expected = proof.bridge_values({k: dict(pid=v.pid) for k, v in self.owned_processes.items()}, sent)
        self.wait(lambda: self.bridge() == expected and self.panel.read()["values"] == proof.PANEL_VALUES
                  and self.panel.enabled(1005), "received attached owner state " + stage)
        self.record["panels"].append(dict(stage=stage, native_actions=len(self.record["native_actions"]),
            panel=self.panel.read(), bridge=self.bridge(), setup=self.setup_window(),
            main_values={str(k): self.metric(k) for k in (0, 43, 120, 133, 139, 315)}))
        self.process_snapshot(stage)

    def call(self, label, op, **kwargs):
        self.owned()
        self.waiting_for = label
        return self.client.call(label, op, **kwargs)

    def open_updates(self):
        from accessibility_window import Client
        from accessibility_receipt import tree
        from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
        self.client = Client(self.output, self.record["accessibility"])
        self.call("owner_bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call("owner_controls", "invoke", id="home.controls")
        self.wait(lambda: self.metric(120) == 1, "ordinary settings page")
        self.search_ready("owner_controls_ready", editing=False)
        self.call("owner_find", "invoke", id="controls.find")
        self.search_ready("owner_find_ready", editing=True)
        self.call("owner_query", "set-value", id="controls.find", text="обновления")
        self.wait(lambda: {k: self.metric(int(k)) for k in proof.SEARCH_VALUES} == proof.SEARCH_VALUES,
                  "ordinary unique Updates search result7")
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = self.call(f"owner_search_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], self.process.pid)
                item = nodes.get("controls.open-updates", {})
                if (nodes.get("controls.find", {}).get("value") == "обновления" and item.get("name") == "Обновления"
                        and item.get("enabled") is True and item.get("offscreen") is False):
                    break
            time.sleep(.025)
        else:
            raise ValueError("owned settings search did not settle")
        query = len(self.record["accessibility"]["commands"])
        values = {k: self.metric(int(k)) for k in proof.SEARCH_VALUES}
        self.call("owner_open", "invoke", id="controls.open-updates")
        invoked = len(self.record["accessibility"]["commands"])
        self.wait(lambda: bool(self.ui.find(self.process, proof.PANEL_CLASS)), "real native Updates window")
        windows = self.ui.find(self.process, proof.PANEL_CLASS)
        proof.exact(len(windows), 1, "single Updates page")
        self.panel = self.Panel(self, windows[0])
        self.record["opening"] = dict(panel_hwnd=int(windows[0]), query_command=query,
                                      invoke_command=invoked, search_values=values)
        self.panel.geometry()

    def search_ready(self, label, *, editing):
        from accessibility_receipt import tree
        from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            reply = self.call(f"{label}_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(reply) and proof.search_control_ready(tree(reply["result"], self.process.pid), editing):
                return
            time.sleep(.025)
        raise ValueError("owned settings action did not become ready: " + label)

    def action(self, label, role, handle, message, control=None):
        process = self.owned_processes[role]
        self.actual_window(handle, process)
        row = dict(ordinal=len(self.record["native_actions"]) + 1, label=label,
                   pid=process.pid, hwnd=int(handle), message=message, control_id=control, physical=False)
        child = None
        if control is not None:
            child = self.win.child(handle, control)
            C, W = self.win.C, self.win.W
            pid = W.DWORD()
            proof.require(child and self.ui.pid(child, C.byref(pid)) and pid.value == process.pid
                          and self.ui.enabled(child), "owned native action control absent/disabled")
            row.update(control_hwnd=int(child), enabled=True)
        self.record["native_actions"].append(row)
        if message == "ShowWindow/SW_MINIMIZE":
            self.show_window(handle, 6)
            self.wait(lambda: bool(self.iconic(handle)), "owned Setup minimized")
            row["iconic_after"] = True
        elif message == "WM_CLOSE":
            proof.require(self.win.post(handle, 0x10, 0, 0), "ordinary owned close message failed")
        elif message == "BM_CLICK":
            proof.require(child is not None and self.win.post(child, 0xF5, 0, 0), "actual native button click failed")
        else:
            raise ValueError("unrecognized owner proof action")

    def capture(self, filename, stage, surface, dialog=None):
        if surface == "updates":
            self.ui.foreground(self.panel.hwnd)
            self.wait(lambda: self.ui.get_foreground() == self.panel.hwnd, "actual Updates foreground", 3)
            before = self.panel.read()
            row = self.panel.capture(self.output / filename)
            proof.exact(self.panel.read(), before, "Updates changed during actual capture")
            row.update(hwnd=int(self.panel.hwnd), pid=self.process.pid,
                       capture="PrintWindow-owned-client")
        else:
            handle = dialog or self.wizard.hwnd
            row = self.wizard.capture(self.output / filename, hwnd=handle, dialog=surface == "dialog")
            row["hwnd"] = int(handle)
        row.update(bytes=(self.output / filename).stat().st_size, stage=stage, surface=surface)
        self.record["captures"].append(row)

    def bootstrap(self):
        self.wizard = self.Wizard(self.internal, self.env(), self.root)
        self.owned_processes["setup"] = self.Owned(self.wizard.process.pid, self.internal)
        self.record["setup_hwnd"] = int(self.wizard.hwnd)
        self.wizard.wait(lambda: self.wizard.enabled(202), "initial Setup idle")
        self.wizard.set(103, self.profile)
        self.wizard.plan(self.source)
        proof.require(not self.root.exists(), "planning wrote installation state")
        before = self.logs("main", "first")
        self.wizard.confirm(203, "Подтверждение плана")
        log, helper, app = self.attach("first", before, first=True)
        self.application_observation("first-home", app)
        self.save_state("first-waiting")
        proof.require(b"PNREADY1 " not in log.read_bytes(), "window creation invented readiness")
        app.library()
        app.wait(lambda: app.metric(190) == 1 and app.metric(191) == 1, "first actual Library index")
        self.application_observation("first-library", app)
        self.wizard.wait(lambda: b"ACCEPTED\n" in log.read_bytes(), "actual first PNREADY accepted")
        frames = [line for line in log.read_bytes().splitlines(keepends=True) if line.startswith(b"PNREADY1 ")]
        proof.exact(len(frames), 1, "single actual startup acknowledgement")
        self.record["ready"] = self.file("raw/first-C.ready", frames[0])
        self.save_state("first-ready")
        app.close()
        proof.exact(helper.wait(timeout=8), 0, "initial helper normal exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and not self.wizard.enabled(203), "accepted C without a prepared plan")
        self.save_state("accepted")
        self.save_profile("accepted")

    def run(self):
        self.bootstrap()
        before = self.logs("main", "launch-installed")
        self.wizard.click(204)
        log, helper, self.app = self.attach("launch-installed", before)
        self.process, self.hwnd = self.app.process, self.app.hwnd
        self.record["studio_hwnd"] = int(self.hwnd)
        self.application_observation("launch-home", self.app)
        self.save_state("launch-waiting")
        self.process_snapshot("launch")
        proof.require(b"PNREADY1 " not in log.read_bytes(), "accepted launch forged a new Ready")
        self.open_updates()
        self.observe_panel("attached", 0)
        self.capture("owner-updates-attached.png", "attached", "updates")

        self.action("minimize-first", "setup", self.wizard.hwnd, "ShowWindow/SW_MINIMIZE")
        self.action("show-first", "studio", self.panel.hwnd, "BM_CLICK", 1005)
        self.wait(lambda: not self.iconic(self.wizard.hwnd) and self.ui.visible(self.wizard.hwnd), "first actual Setup Show")
        self.observe_panel("shown-first", 1)
        self.capture("owner-setup-shown.png", "shown-first", "setup")
        self.save_profile("shown-first")

        self.action("close-setup", "setup", self.wizard.hwnd, "WM_CLOSE")
        self.wait(lambda: self.wizard.dialog("Остановить действие") is not None, "actual busy-close confirmation")
        dialog = self.wizard.dialog("Остановить действие")
        proof.exact(int(self.get_window(dialog, 4) or 0), int(self.wizard.hwnd), "close dialog owned by same Setup")
        self.record["dialog"] = dict(window=self.actual_window(dialog, self.owned_processes["setup"]),
            owner_hwnd=int(self.get_window(dialog, 4) or 0), geometry=self.wizard.geometry(dialog, True),
            buttons={str(k): self.ui.text(self.win.child(dialog, k)) for k in (6, 7)},
            native_actions=len(self.record["native_actions"]))
        self.process_snapshot("close-dialog")
        self.capture("owner-setup-close-no.png", "close-dialog", "dialog", dialog)
        self.action("cancel-setup-close", "setup", dialog, "BM_CLICK", 7)
        self.wait(lambda: not self.ui.is_window(dialog) and self.wizard.dialog("Остановить действие") is None, "real Setup No returned")
        self.record["dialog_closed_after_no"] = True
        self.observe_panel("close-cancelled", 1)
        self.save_state("close-cancelled")
        self.save_profile("close-cancelled")

        self.action("minimize-second", "setup", self.wizard.hwnd, "ShowWindow/SW_MINIMIZE")
        self.action("show-second", "studio", self.panel.hwnd, "BM_CLICK", 1005)
        self.wait(lambda: not self.iconic(self.wizard.hwnd) and self.ui.visible(self.wizard.hwnd), "second actual Setup Show")
        self.observe_panel("shown-second", 2)
        self.capture("owner-setup-shown-again.png", "shown-second", "setup")
        self.save_profile("shown-second")

        panel = self.panel.hwnd
        self.action("close-updates", "studio", panel, "BM_CLICK", 1004)
        self.wait(lambda: not self.ui.is_window(panel) and not self.ui.find(self.process, proof.PANEL_CLASS), "normal Updates Cancel")
        self.panel = None
        self.process_snapshot("updates-closed")
        self.client.finish()
        self.action("close-studio", "studio", self.hwnd, "WM_CLOSE")
        proof.exact(self.process.wait(timeout=8), 0, "normal owned Studio exit")
        self.process_snapshot("studio-exited")
        proof.exact(helper.wait(timeout=8), 0, "actual owner helper exit")
        self.process_snapshot("helper-exited")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and self.wizard.enabled(208)
                         and not self.wizard.enabled(203) and not self.wizard.enabled(209), "same Setup idle without applying")
        self.process_snapshot("setup-idle")
        self.save_state("launch-finished")
        self.save_profile("launch-finished")
        self.action("close-owner", "setup", self.wizard.hwnd, "BM_CLICK", 208)
        proof.exact(self.wizard.process.wait(timeout=5), 0, "normal final Setup close")
        proof.exact(self.owned_processes["setup"].wait(timeout=5), 0, "retained owner handle signalled")
        self.process_snapshot("setup-closed")
        self.save_state("final")
        self.save_profile("final")
        self.retain()
        self.final_processes()

    def final_processes(self):
        C, W = self.win.C, self.win.W
        for role in ("setup", "first_helper", "first_studio", "helper", "studio"):
            process = self.owned_processes[role]
            created, exited, kernel, user = (W.FILETIME() for _ in range(4))
            proof.require(self.process_times(process.handle, C.byref(created), C.byref(exited), C.byref(kernel), C.byref(user)),
                          "GetProcessTimes on exact retained handle failed")
            stamp = lambda v: v.dwLowDateTime | (v.dwHighDateTime << 32)
            self.record["processes"].append(dict(role=role, pid=process.pid, handle_pid=int(self.ui.process_id(process.handle)),
                image_path=str(process.image), image_sha256=proof.digest(process.image.read_bytes()),
                created_100ns=stamp(created), exited_100ns=stamp(exited), exit_code=process.poll()))

    def retain(self):
        root, package = self.root, self.pin["portable_sha256"]
        releases = sorted(p.name for p in (root / "releases").iterdir())
        packages = sorted(p.name for p in (root / "packages").iterdir())
        proof.exact(releases, [package], "no unexpected release directory")
        proof.exact(packages, [package], "no unexpected package directory")
        actual = proof.common.retained_files(root / "releases" / package, self.package.files, self.package.schema)
        payloads = [dict(path=name, **self.file("retained/C/" + name, actual[name]))
                    for name in sorted(proof.common.payload_order(self.package.files, self.package.schema))]
        source = root / "packages" / package / "portable.zip"
        proof.exact(source.read_bytes(), self.package.raw, "actual retained Portable bytes")
        envelope = [dict(path="portable.zip", **self.record["portable"])]
        for suffix in (".key", ".pnup4", ".sig"):
            raw = Path(str(source) + suffix).read_bytes()
            proof.exact(raw, Path(str(self.source) + suffix).read_bytes(), "actual retained original signature")
            envelope.append(dict(path="portable.zip" + suffix, **self.file("retained/envelope/portable.zip" + suffix, raw)))
        paths = sorted((root / "logs").iterdir())
        expected = ["00000000-first.log", "00000000-install-init.log", "00000000-launch-installed.log", "00000000-launch-installed.pnowner"]
        proof.exact([p.name for p in paths], expected, "three native commands and one owner trace only")
        logs, trace = [], None
        for path in paths:
            proof.require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 65536, "bounded actual owner log")
            row = dict(path=path.name, **self.file("logs/" + path.name, path.read_bytes()))
            if path.suffix == ".pnowner": trace = row
            else: logs.append(row)
        self.record["retained"] = dict(
            intent=self.file("roots/setup.intent", (root / "setup.intent").read_bytes()),
            identity=self.file("roots/setup.identity", (root / "setup.identity").read_bytes()),
            launcher=self.file("roots/Pianino_Studio_Setup.exe", (root / "Pianino_Studio_Setup.exe").read_bytes()),
            release_directories=releases, package_directories=packages,
            payloads=payloads, envelope=envelope, logs=logs, trace=trace)

    def failure_evidence(self):
        self.record["waiting_for"] = self.waiting_for
        try:
            if self.process is not None and self.process.poll() is None and self.hwnd:
                self.record["failure_bridge"] = self.bridge()
                if self.panel is not None and self.ui.is_window(self.panel.hwnd):
                    self.record["failure_panel"] = self.panel.read()
            if self.wizard is not None and self.wizard.process.poll() is None:
                self.record["failure_setup"] = self.setup_window()
        except Exception as error:
            self.record["failure_readback_error"] = str(error)
        files = []
        for path in sorted((self.root / "logs").glob("*")):
            if path.is_file() and not path.is_symlink() and path.stat().st_size <= 65536:
                files.append(dict(path=path.name, **self.file("failure-logs/" + path.name, path.read_bytes())))
        self.record["failure_logs"] = files

    def cleanup(self):
        errors = []
        if self.client is not None:
            try: self.client.cleanup()
            except BaseException as error: errors.append(str(error))
        if self.wizard is not None and self.wizard.process.poll() is None:
            try:
                self.wizard.process.kill()
                self.wizard.process.wait(timeout=5)
            except BaseException as error: errors.append(str(error))
        for process in self.owned_processes.values():
            if not process.handle:
                continue
            try:
                if process.poll() is None: process.wait(timeout=5)
                process.dispose()
            except BaseException as error:
                errors.append(str(error))
                try: process.kill(); process.wait(timeout=5); process.dispose()
                except BaseException as nested: errors.append(str(nested))
        self.record["cleanup_errors"].extend(errors)
        return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "c-zip", "artifact-receipt", "signatures", "internal", "helpers", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    proof.common.identity(args.commit, 40)
    trial = OwnerProof(args)
    error = None
    try:
        trial.run()
        trial.record["passed"] = True
        trial.record["readback"] = proof.verify_document(trial.output, trial.record, args.commit)
    except BaseException as caught:
        error = caught
        trial.record.update(passed=False, failure=str(caught))
        try: trial.failure_evidence()
        except BaseException as nested: trial.record["failure_retention_error"] = str(nested)
    finally:
        if trial.cleanup(): trial.record["passed"] = False
        native.write_json(trial.output / "rust-owner-handoff-native.json", trial.record)
    if error is not None:
        raise error
    proof.require(trial.record["passed"], "owner proof cleanup failed")
    print(json.dumps(trial.record["readback"], ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
