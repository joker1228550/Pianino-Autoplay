"""Actual prepared-owner happy return: accept A, restart to B, rollback A.

Two separately published bridge Portable inputs are mandatory. The real Updates
page submits one explicit Restart; actual process exits, Job/journal completion
and a fresh owner snapshot precede applying B. Cancellation is covered by the
separate ordinary dirty-dialog proof. Native page abandonment before Grant is
an explicitly unproved timing case, never a required race in this happy route.
"""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time

import rust_candidate_trial as native
import rust_owner_handoff_trial as transport_native
import rust_owner_return_receipt as proof
import rust_setup_trial as setup_native


class ReturnProof(transport_native.OwnerProof):
    def __init__(self, args):
        proof.require(sys.platform == "win32", "prepared return requires actual Windows")
        self.args, self.output = args, args.output.resolve()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "new private proof directories required")
        self.pins_document, self.packages = proof.inputs(args.pins, args.a_zip, args.b_zip)
        self.pins = proof.pins_value(self.pins_document)
        self.signatures = proof.signatures(args.signatures, self.pins_document, self.packages, args.commit)
        self.output.mkdir(parents=True)
        self.work.mkdir()
        shutil.copytree(args.signatures, self.output / "signatures")
        self.record = dict(proof.CLAIMS, passed=False, proof_commit=args.commit, open_items=proof.OPEN_ITEMS,
            application_commits={s: p["commit"] for s, p in self.pins.items()}, inputs={}, artifact_origins={},
            source_manifest=[], cleanup_errors=[], states=[], application_observations=[], application_hwnds={},
            profile_inventories=[], storage=[], processes=[], process_observations=[], native_actions=[],
            setup_actions=[], panels=[], captures=[], ready={}, openings=[], accessibility=dict(commands=[]))
        self.record["pins"] = self.file("return-inputs.json", args.pins.read_bytes())
        self.sources = {}
        for slot, artifact_path in (("A", args.artifact_a), ("B", args.artifact_b)):
            raw = proof.contract.bounded_file(artifact_path, 16384)
            proof.artifact_origin(proof.common.parse_json(raw), self.pins[slot], args.commit)
            self.record["artifact_origins"][slot] = self.file("input-artifact-" + slot + ".json", raw)
            row = self.file("inputs/portable-" + slot + ".zip", self.packages[slot].raw)
            self.record["inputs"][slot] = row
            self.sources[slot] = self.output / row["file"]
            signed = next(r for r in self.signatures["envelopes"] if r["name"] == slot)
            for suffix, item in ((".key", self.signatures["public"]), (".pnup4", signed["manifest"]), (".sig", signed["signature"])):
                native.write_new(Path(str(self.sources[slot]) + suffix), proof.common.load_file(args.signatures, item, 16384))
        self.internal = args.internal.resolve(strict=True)
        self.record["helper"] = self.file("helpers/Pianino_Setup_Internal.exe", self.internal.read_bytes())
        self.record["helper_path"] = str(self.internal)
        self.record["compiler"] = self.file("helpers/rustc.txt", (args.helpers / "rustc.txt").read_bytes())
        self.record["compile"] = self.file("helpers/compile.json", (args.helpers / "compile.json").read_bytes())
        self.profile, self.root = self.work / "Selected-Profile", self.work / "Studio-Return"
        for name, raw in proof.setup.fixture_files().items():
            native.write_new(self.profile / name, raw)
        self.initial_profile = native.inventory(self.profile)
        self.roots = {"main": self.root}
        self.record.update(installation_root=str(self.root), selected_profile=str(self.profile))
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
        self.process_times = win.api("GetProcessTimes", W.BOOL, W.HANDLE,
            C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), dll=self.ui.kernel)
        self.owned_processes, self.wizard, self.app, self.client, self.panel = {}, None, None, None, None
        self.process, self.hwnd, self.active_helper = None, None, None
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
            proof.require(len(header) == 3 and header[1] == b"blob", "uncommitted prepared-return source: " + name)
            size = int(header[2]); cursor = end + 1
            content = raw[cursor:cursor + size]; cursor += size + 1
            proof.exact(content, (proof.ROOT / name).read_bytes(), "modified prepared-return source: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, content)))
        proof.exact(cursor, len(raw), "prepared-return source stream bound")

    def owned(self):
        proof.require(self.process is not None and self.process.poll() is None and self.hwnd, "owned Studio already exited")
        proof.require(time.monotonic() - self.started_at < 360, "prepared return exceeded six-minute total bound")
        C, W = self.win.C, self.win.W
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        proof.require(self.ui.is_window(self.hwnd) and self.ui.pid(self.hwnd, C.byref(pid))
            and pid.value == self.process.pid and self.ui.class_name(self.hwnd, klass, len(klass))
            and klass.value == proof.handoff.MAIN_CLASS and self.ui.process_id(self.process.handle) == self.process.pid,
            "Studio HWND/retained handle ownership changed")

    def wait(self, predicate, description, seconds=12):
        self.waiting_for = description
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.owned()
            proof.require(self.owned_processes["setup"].poll() is None
                          and self.owned_processes[self.active_helper].poll() is None, "owner/helper exited during a live operation")
            if predicate():
                return
            time.sleep(.025)
        raise ValueError("prepared-return wait timed out: " + description + "; bridge=" + repr(self.bridge()))

    def attach(self, mode, before, helper_role, studio_role, slot):
        path, helper_pid, pid = setup_native.SetupProof.started(self, self.wizard, "main", mode, before)
        proof.require(helper_role not in self.owned_processes and studio_role not in self.owned_processes,
                      "cannot replace an exact retained process handle")
        helper = self.Owned(helper_pid, self.internal)
        self.owned_processes[helper_role] = helper
        process = self.Owned(pid, self.root / "releases" / self.pins[slot]["portable_sha256"] / "Pianino_Studio.exe")
        self.owned_processes[studio_role] = process
        app = self.View(process)
        app.wait(app.locate, "actual owned Studio " + studio_role, 20)
        self.app, self.process, self.hwnd, self.active_helper = app, process, app.hwnd, helper_role
        self.record["application_hwnds"][studio_role] = int(app.hwnd)
        return path, helper, app

    def application_observation(self, label, app, slot):
        self.record["application_observations"].append(dict(step=label, slot=slot, pid=app.process.pid,
            client=app.geometry()["client"], **app.observe()))

    def process_snapshot(self, stage):
        self.record["process_observations"].append(dict(stage=stage, native_actions=len(self.record["native_actions"]),
            processes=[dict(role=role, pid=self.owned_processes[role].pid, exit_code=self.owned_processes[role].poll())
                       for role in proof.ROLES if role in self.owned_processes]))

    def storage(self, stage):
        entries = lambda name: sorted(p.name for p in (self.root / name).iterdir()) if (self.root / name).exists() else []
        self.record["storage"].append(dict(stage=stage, releases=entries("releases"), packages=entries("packages"), work=entries("work")))
        expected = sorted(self.pins[s]["portable_sha256"] for s in ("AB" if stage in proof.STORAGE_STAGES[5:] else "A"))
        proof.exact(entries("releases"), expected, "no early/unlisted release at " + stage)
        proof.exact(entries("packages"), expected, "no early/unlisted package at " + stage)
        proof.exact(entries("work"), [], "unfinished staging at " + stage)

    def setup_action(self, stage, control, title=None):
        self.wizard.wait(lambda: self.wizard.enabled(control), "explicit Setup choice " + stage)
        self.actual_window(self.wizard.hwnd, self.owned_processes["setup"])
        child = self.win.child(self.wizard.hwnd, control)
        row = dict(stage=stage, pid=self.wizard.process.pid, hwnd=int(self.wizard.hwnd), control_id=control,
                   control_hwnd=int(child), enabled=True, physical=False)
        self.record["setup_actions"].append(row)
        if title is None:
            self.wizard.click(control)
            return
        def inspect(dialog):
            owner = int(self.get_window(dialog, 4) or 0)
            proof.exact(owner, int(self.wizard.hwnd), "same Setup confirmation owner")
            choice = self.win.child(dialog, 6)
            proof.require(choice and self.ui.enabled(choice), "real confirmation Yes is unavailable")
            row["confirmation"] = dict(window=self.actual_window(dialog, self.owned_processes["setup"]),
                owner_hwnd=owner, geometry=self.wizard.geometry(dialog, True), choice=6, choice_hwnd=int(choice))
            return False  # Wizard posts the actual enabled native Yes once.
        self.wizard.confirm(control, title, inspect=inspect)

    def open_updates(self):
        from accessibility_window import Client
        from accessibility_receipt import tree
        from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
        # PowerShell plus the managed UIA probe can have a cold startup; this
        # budget ends before any user action. Every UIA request still has the
        # ordinary 12-second deadline and no action is retried.
        self.client = Client(self.output, self.record["accessibility"], startup_timeout=45)
        self.call("return_bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call("return_controls", "invoke", id="home.controls")
        self.wait(lambda: self.metric(120) == 1, "ordinary settings page")
        self.search_ready("return_controls_ready", editing=False)
        self.call("return_find", "invoke", id="controls.find")
        self.search_ready("return_find_ready", editing=True)
        self.call("return_query", "set-value", id="controls.find", text="обновления")
        self.wait(lambda: {k: self.metric(int(k)) for k in proof.handoff.SEARCH_VALUES} == proof.handoff.SEARCH_VALUES,
                  "unique Updates destination7")
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = self.call(f"return_first_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], self.process.pid)
                item = nodes.get("controls.open-updates", {})
                if (nodes.get("controls.find", {}).get("value") == "обновления" and item.get("name") == "Обновления"
                        and item.get("enabled") is True and item.get("offscreen") is False):
                    break
            time.sleep(.025)
        else:
            raise ValueError("prepared return search did not settle")
        query = len(self.record["accessibility"]["commands"])
        values = {k: self.metric(int(k)) for k in proof.handoff.SEARCH_VALUES}
        self.call("return_open_first", "invoke", id="controls.open-updates")
        invoked = len(self.record["accessibility"]["commands"])
        self.wait(lambda: bool(self.ui.find(self.process, proof.handoff.PANEL_CLASS)), "native prepared Updates page")
        windows = self.ui.find(self.process, proof.handoff.PANEL_CLASS)
        proof.exact(len(windows), 1, "single prepared Updates page")
        self.panel = self.Panel(self, windows[0])
        self.record["openings"].append(dict(panel_hwnd=int(windows[0]), query_command=query, invoke_command=invoked, search_values=values))
        self.panel.geometry()

    def observe_panel(self, stage, sent):
        expected = proof.bridge_values({k: dict(pid=v.pid) for k, v in self.owned_processes.items()}, sent)
        self.wait(lambda: self.bridge() == expected and self.panel.read()["values"] == proof.PANEL_VALUES
                  and self.panel.enabled(1007), "prepared owner ready " + stage)
        self.record["panels"].append(dict(stage=stage, native_actions=len(self.record["native_actions"]),
            panel=self.panel.read(), bridge=self.bridge(), setup=self.setup_window(),
            main_values={str(k): self.metric(k) for k in (0, 43, 120, 133, 139, 315)}))
        self.process_snapshot(stage)

    def ready(self, slot, log, app):
        proof.require(b"PNREADY1 " not in log.read_bytes(), "window creation invented Library readiness")
        app.library()
        app.wait(lambda: app.metric(190) == 1 and app.metric(191) == 1, "actual selected Library " + slot)
        self.wizard.wait(lambda: b"ACCEPTED\n" in log.read_bytes(), "actual PNREADY accepted " + slot)
        if slot == "B":
            self.wizard.wait(lambda: (self.root / "state/deployment-00000002.record").exists(), "B activated after actual Ready")
        frames = [line for line in log.read_bytes().splitlines(keepends=True) if line.startswith(b"PNREADY1 ")]
        proof.exact(len(frames), 1, "single actual first-start acknowledgement")
        self.record["ready"][slot] = self.file("raw/first-" + slot + ".ready", frames[0])

    def library_capture(self, filename, stage, app):
        row = app.capture(self.output / filename, "library-selected-one")
        row.update(bytes=(self.output / filename).stat().st_size, stage=stage, surface="studio",
                   pid=app.process.pid, hwnd=int(app.hwnd), capture="PrintWindow-owned-client")
        self.record["captures"].append(row)

    def bootstrap(self):
        self.wizard = self.Wizard(self.internal, self.env(), self.root)
        self.owned_processes["setup"] = self.Owned(self.wizard.process.pid, self.internal)
        self.record["setup_hwnd"] = int(self.wizard.hwnd)
        self.wizard.wait(lambda: self.wizard.enabled(202), "initial idle Setup")
        self.wizard.set(103, self.profile)
        self.wizard.plan(self.sources["A"])
        proof.require(not self.root.exists(), "initial planning wrote installation state")
        before = self.logs("main", "first")
        self.setup_action("accept-A", 203, "Подтверждение плана")
        log, helper, app = self.attach("first", before, "first_helper", "first_studio", "A")
        self.application_observation("first-home", app, "A")
        self.save_state("A-first-waiting")
        self.ready("A", log, app)
        self.application_observation("first-library", app, "A")
        self.save_state("A-first-ready")
        app.close()
        proof.exact(helper.wait(timeout=8), 0, "initial helper normal exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and not self.wizard.enabled(203), "A accepted without another plan")
        self.save_state("A-accepted")
        self.save_profile("A-accepted")
        self.storage("A-accepted")

    def publication_times(self):
        """Read actual creation times from handles for every new B object.

        Publishing uses create_new + write + rename. This preserves creation
        time, including work files written too early; helper start alone cannot
        establish that the first B write followed both old process exits.
        """
        C, W, kernel = self.win.C, self.win.W, self.ui.kernel
        class Info(C.Structure):
            _fields_ = [("attributes", W.DWORD), ("created", W.FILETIME), ("accessed", W.FILETIME),
                ("written", W.FILETIME), ("volume", W.DWORD), ("size_high", W.DWORD), ("size_low", W.DWORD),
                ("links", W.DWORD), ("index_high", W.DWORD), ("index_low", W.DWORD)]
        create = self.win.api("CreateFileW", W.HANDLE, W.LPCWSTR, W.DWORD, W.DWORD, C.c_void_p, W.DWORD, W.DWORD, W.HANDLE, dll=kernel)
        times = self.win.api("GetFileTime", W.BOOL, W.HANDLE, C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), dll=kernel)
        information = self.win.api("GetFileInformationByHandle", W.BOOL, W.HANDLE, C.POINTER(Info), dll=kernel)
        final_path = self.win.api("GetFinalPathNameByHandleW", W.DWORD, W.HANDLE, W.LPWSTR, W.DWORD, W.DWORD, dll=kernel)
        close = self.win.api("CloseHandle", W.BOOL, W.HANDLE, dll=kernel)
        directories, payloads = proof.birth_paths(self.packages["B"])
        prefix = "packages/" + self.pins["B"]["portable_sha256"]
        names = directories | payloads.keys() | {prefix + "/portable.zip" + suffix for suffix in ("", ".key", ".pnup4", ".sig")}
        rows = []
        for name in sorted(names):
            path = self.root / name
            # FILE_READ_ATTRIBUTES, share read/write/delete, OPEN_EXISTING,
            # BACKUP_SEMANTICS + OPEN_REPARSE_POINT; never writes or backdates.
            handle = create(str(path), 0x80, 7, None, 3, 0x02200000, None)
            proof.require(handle and handle != C.c_void_p(-1).value, "cannot open actual publication object " + name)
            try:
                created, accessed, written, info, text = W.FILETIME(), W.FILETIME(), W.FILETIME(), Info(), C.create_unicode_buffer(32768)
                proof.require(times(handle, C.byref(created), C.byref(accessed), C.byref(written))
                              and information(handle, C.byref(info)), "publication FILETIME unavailable")
                length = final_path(handle, text, len(text), 0)
                proof.require(0 < length < len(text) and not info.attributes & 0x400, "unsafe publication handle path")
                is_dir = bool(info.attributes & 0x10)
                rows.append(dict(path=name, actual_path=text.value, api="GetFileTime", directory=is_dir,
                    attributes=info.attributes, bytes=0 if is_dir else info.size_low | (info.size_high << 32),
                    created_100ns=created.dwLowDateTime | (created.dwHighDateTime << 32)))
            finally:
                proof.require(close(handle), "publication handle close failed")
        self.record["B_creation_times"] = rows

    def run(self):
        self.bootstrap()
        self.wizard.plan(self.sources["B"])
        self.save_state("B-planned")
        self.save_profile("B-planned")
        self.storage("B-planned")
        self.capture("owner-return-plan-B.png", "B-planned", "setup")
        before = self.logs("main", "launch-installed")
        self.setup_action("launch-prepared-A", 204)
        log, helper, app = self.attach("launch-installed", before, "helper", "studio", "A")
        self.record["studio_hwnd"] = int(app.hwnd)
        self.application_observation("owned-home", app, "A")
        self.save_state("A-owned-waiting")
        proof.require(b"PNREADY1 " not in log.read_bytes(), "accepted A launch invented a new trial")
        self.open_updates()
        self.observe_panel("prepared", 0)
        self.capture("owner-return-prepared.png", "prepared", "updates")
        self.save_profile("prepared")
        self.storage("prepared")

        self.save_state("A-before-return")
        self.save_profile("before-restart")
        self.storage("before-restart")
        self.process_snapshot("before-restart")
        self.client.finish()
        before_b = self.logs("main", "install-first")
        self.action("restart-explicit", "studio", self.panel.hwnd, "BM_CLICK", 1007)
        proof.exact(self.process.wait(timeout=12), 0, "actual accepted A normal close and post-drain Commit")
        proof.exact(helper.wait(timeout=8), 0, "actual A helper exit")
        self.process_snapshot("A-exited")
        self.panel = None

        log_b, helper_b, app_b = self.attach("install-first", before_b, "update_helper", "update_studio", "B")
        self.application_observation("update-home", app_b, "B")
        self.save_state("B-first-waiting")
        self.save_profile("B-first-waiting")
        self.storage("B-first-waiting")
        self.process_snapshot("B-live")
        self.publication_times()
        self.ready("B", log_b, app_b)
        self.application_observation("update-library", app_b, "B")
        self.save_state("B-first-ready")
        self.save_profile("B-first-ready")
        self.library_capture("owner-return-B-library.png", "B-first-ready", app_b)
        app_b.close()
        proof.exact(helper_b.wait(timeout=8), 0, "B startup helper normal exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and self.wizard.enabled(205)
                         and not self.wizard.enabled(203), "B accepted and retained Plan consumed once")
        self.process_snapshot("B-exited")
        self.save_state("B-accepted")
        self.save_profile("B-accepted")
        self.storage("B-accepted")

        self.setup_action("rollback-B", 205, "Подтверждение возврата")
        self.wizard.wait(lambda: (self.root / "state/deployment-00000003.record").exists(), "actual explicit rollback record")
        self.wizard.finish()
        self.save_state("rolled-back")
        self.save_profile("rolled-back")
        before_a = self.logs("main", "launch-installed")
        self.setup_action("launch-rollback-A", 204)
        log_a, helper_a, app_a = self.attach("launch-installed", before_a, "rollback_helper", "rollback_studio", "A")
        self.application_observation("rollback-home", app_a, "A")
        self.save_state("rollback-waiting")
        self.process_snapshot("rollback-live")
        app_a.library()
        app_a.wait(lambda: app_a.metric(190) == 1 and app_a.metric(191) == 1, "actual rollback Library")
        self.application_observation("rollback-library", app_a, "A")
        proof.require(b"PNREADY1 " not in log_a.read_bytes(), "accepted rollback forged another trial")
        self.library_capture("owner-return-rollback-A.png", "rollback-library", app_a)
        app_a.close()
        proof.exact(helper_a.wait(timeout=8), 0, "rollback helper normal exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and self.wizard.enabled(208)
                         and not self.wizard.enabled(203), "idle A after explicit rollback")
        self.process_snapshot("rollback-exited")
        self.save_state("rollback-finished")
        self.save_profile("rollback-finished")
        self.storage("rollback-finished")
        self.setup_action("close-setup", 208)
        proof.exact(self.wizard.process.wait(timeout=5), 0, "normal Setup close")
        proof.exact(self.owned_processes["setup"].wait(timeout=5), 0, "actual retained owner exit")
        self.process_snapshot("final")
        self.save_state("final")
        self.save_profile("final")
        self.retain()
        self.final_processes()

    def final_processes(self):
        C, W = self.win.C, self.win.W
        for role in proof.ROLES:
            process = self.owned_processes[role]
            created, exited, kernel, user = (W.FILETIME() for _ in range(4))
            proof.require(self.process_times(process.handle, C.byref(created), C.byref(exited), C.byref(kernel), C.byref(user)),
                          "actual retained process time read failed")
            stamp = lambda v: v.dwLowDateTime | (v.dwHighDateTime << 32)
            self.record["processes"].append(dict(role=role, pid=process.pid, handle_pid=int(self.ui.process_id(process.handle)),
                image_path=str(process.image), image_sha256=proof.digest(process.image.read_bytes()),
                created_100ns=stamp(created), exited_100ns=stamp(exited), exit_code=process.poll()))

    def retain(self):
        slots = {}
        for slot in "AB":
            package = self.packages[slot]
            actual = proof.common.retained_files(self.root / "releases" / package.sha256, package.files, package.schema)
            payloads = [dict(path=name, **self.file("retained/" + slot + "/" + name, actual[name]))
                        for name in sorted(proof.common.payload_order(package.files, package.schema))]
            source = self.root / "packages" / package.sha256 / "portable.zip"
            proof.exact(source.read_bytes(), package.raw, "actual retained original Portable " + slot)
            envelope = [dict(path="portable.zip", **self.record["inputs"][slot])]
            for suffix in (".key", ".pnup4", ".sig"):
                raw = Path(str(source) + suffix).read_bytes()
                proof.exact(raw, Path(str(self.sources[slot]) + suffix).read_bytes(), "retained exact original envelope")
                envelope.append(dict(path="portable.zip" + suffix, **self.file("retained/envelope-" + slot + "/portable.zip" + suffix, raw)))
            slots[slot] = dict(payloads=payloads, envelope=envelope)
        paths = sorted((self.root / "logs").iterdir())
        proof.exact([p.name for p in paths], sorted((*proof.LOG_NAMES, *proof.TRACE_NAMES)), "exact commands and owner traces only")
        logs, traces = [], []
        for path in paths:
            proof.require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 65536, "unsafe/oversized actual native log")
            row = dict(path=path.name, **self.file("logs/" + path.name, path.read_bytes()))
            (traces if path.suffix == ".pnowner" else logs).append(row)
        self.record["retained"] = dict(
            intent=self.file("roots/setup.intent", (self.root / "setup.intent").read_bytes()),
            identity=self.file("roots/setup.identity", (self.root / "setup.identity").read_bytes()),
            launcher=self.file("roots/Pianino_Studio_Setup.exe", (self.root / "Pianino_Studio_Setup.exe").read_bytes()),
            release_directories=sorted(p.name for p in (self.root / "releases").iterdir()),
            package_directories=sorted(p.name for p in (self.root / "packages").iterdir()), slots=slots, logs=logs, traces=traces)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "a-zip", "b-zip", "artifact-a", "artifact-b", "signatures", "internal", "helpers", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    proof.common.identity(args.commit, 40)
    trial = ReturnProof(args)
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
        native.write_json(trial.output / "rust-owner-return-native.json", trial.record)
    if error is not None:
        raise error
    proof.require(trial.record["passed"], "prepared-return cleanup failed")
    print(json.dumps(trial.record["readback"], ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
