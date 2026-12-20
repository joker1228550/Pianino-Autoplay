"""Drive the real opt-in Current/Studio channel against one loopback fixture.

The fixture binds before the separate internal-test Setup is compiled. Its URL
is a compile-time setting; no runtime trust/source override is introduced. Both
Studio payloads are unchanged successful Portable artifacts supplied by pins.
Only ordinary UI choices trigger checking, cancellation, staging and return.
"""
import argparse
import copy
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time

import rust_candidate_trial as native
import rust_owner_handoff_trial as owner_native
import rust_setup_trial as setup_native
import rust_update_channel_receipt as proof


class Fixture:
    """Own the listening socket, each original response and two bounded gates."""
    def __init__(self, bodies):
        self.bodies, self.rows, self.lock = bodies, [], threading.Lock()
        self.phase, self.stop = "ordinary", threading.Event()
        self.started = {name: threading.Event() for name in ("cancel", "aba-old")}
        self.release = {name: threading.Event() for name in self.started}
        self.finished = {name: threading.Event() for name in self.started}
        fixture = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def do_GET(self):
                match = re.fullmatch(r"/channel/portable\.zip(\.key|\.pnup4|\.sig)?", self.path)
                suffix = (match[1] or "") if match else None
                body = fixture.bodies[suffix] if suffix is not None else b"unlisted path"
                with fixture.lock:
                    phase = fixture.phase
                    row = dict(index=len(fixture.rows), phase=phase, path=self.path, method=self.command,
                        status=200 if match and self.command == "GET" else 404, content_length=len(body),
                        headers=dict(host=self.headers.get("Host"), authorization=self.headers.get("Authorization"),
                            proxy_authorization=self.headers.get("Proxy-Authorization"), cookie=self.headers.get("Cookie"),
                            range=self.headers.get("Range"), accept_encoding=self.headers.get("Accept-Encoding")),
                        body_bytes=0, body_sha256=proof.digest(b""), held=phase in fixture.started and suffix == "",
                        released=False, finished=False)
                    fixture.rows.append(row)
                self.send_response(row["status"])
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Connection", "close")
                self.send_header("Set-Cookie", "channel-fixture=must-not-return")
                self.end_headers()
                self.close_connection = True
                hashed = hashlib.sha256()

                def write(part):
                    self.wfile.write(part)
                    self.wfile.flush()
                    hashed.update(part)
                    with fixture.lock:
                        row["body_bytes"] += len(part)
                        row["body_sha256"] = hashed.hexdigest()

                try:
                    if row["held"]:
                        # A real visible partial download must advance past
                        # the initial zero-byte progress observation while
                        # leaving the original ZIP incomplete.
                        prefix = min(max(65536, len(body) // 10), len(body) - 1)
                        proof.require(prefix > 0, "held original ZIP needs a real prefix")
                        write(body[:prefix])
                        fixture.started[phase].set()
                        until = time.monotonic() + 15
                        while not fixture.stop.is_set() and not fixture.release[phase].wait(.025):
                            if time.monotonic() >= until:
                                raise TimeoutError("bounded loopback gate was not explicitly released")
                        with fixture.lock:
                            row["released"] = fixture.release[phase].is_set()
                        if not fixture.stop.is_set():
                            write(body[prefix:])
                    else:
                        write(body)
                except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                    pass
                finally:
                    with fixture.lock:
                        row["finished"] = True
                    if row["held"]:
                        fixture.finished[phase].set()

            do_POST = do_GET
            do_HEAD = do_GET

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = False
        self.port = self.server.server_address[1]
        self.url = f"http://127.0.0.1:{self.port}/channel/portable.zip"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def select(self, phase):
        proof.require(phase in proof.PHASES, "unknown bounded loopback phase")
        with self.lock:
            self.phase = phase
            return len(self.rows)

    def snapshot(self):
        with self.lock:
            return copy.deepcopy(self.rows)

    def count(self):
        with self.lock:
            return len(self.rows)

    def __exit__(self, *_):
        self.stop.set()
        for event in self.release.values():
            event.set()
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=3)
        proof.require(not self.thread.is_alive(), "loopback listener did not join")


class Driver(native.NativeProof):
    def __init__(self, args):
        proof.require(sys.platform == "win32", "update channel proof requires actual Windows")
        proof.common.identity(args.commit, 40)
        self.args, self.output = args, args.output.resolve()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "fresh private proof directories required")
        self.pins_document, self.packages = proof.inputs(args.pins, args.a_zip, args.b_zip)
        self.pins = proof.pins_value(self.pins_document)
        self.signatures = proof.signatures(args.signatures, self.pins_document, self.packages, args.commit)
        self.output.mkdir(parents=True)
        self.work.mkdir()
        shutil.copytree(args.signatures, self.output / "signatures")
        self.record = dict(proof.CLAIMS, passed=False, proof_commit=args.commit, source_manifest=[],
            artifact_origins={}, inputs={}, cases=[], helpers={}, cleanup_errors=[])
        self.record["pins"] = self.file("update-channel-inputs.json", args.pins.read_bytes())
        self.sources = {}
        for slot, artifact in (("A", args.artifact_a), ("B", args.artifact_b)):
            raw = proof.contract.bounded_file(artifact, 16384)
            proof.artifact_origin(proof.common.parse_json(raw), self.pins[slot], args.commit)
            self.record["artifact_origins"][slot] = self.file("artifact-" + slot + ".json", raw)
            self.record["inputs"][slot] = self.file("inputs/portable-" + slot + ".zip", self.packages[slot].raw)
            self.sources[slot] = self.output / self.record["inputs"][slot]["file"]
            signed = next(row for row in self.signatures["envelopes"] if row["name"] == slot)
            for suffix, row in ((".key", self.signatures["public"]), (".pnup4", signed["manifest"]), (".sig", signed["signature"])):
                native.write_new(Path(str(self.sources[slot]) + suffix), proof.common.load_file(args.signatures, row, 16384))
        self.freeze_sources()
        target = next(row for row in self.signatures["envelopes"] if row["name"] == "B")
        self.bodies = {"": self.packages["B"].raw,
            ".key": proof.common.load_file(args.signatures, self.signatures["public"], 384),
            ".pnup4": proof.common.load_file(args.signatures, target["manifest"], 1024),
            ".sig": proof.common.load_file(args.signatures, target["signature"], 384)}
        self.fixture, self.cases = Fixture(self.bodies), []

    def freeze_sources(self):
        names = proof.sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=proof.ROOT,
            input="".join(f"{self.args.commit}:{name}\n" for name in names).encode())
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            proof.require(len(header) == 3 and header[1] == b"blob", "uncommitted native channel source: " + name)
            size = int(header[2]); cursor = end + 1
            content = stream[cursor:cursor + size]; cursor += size + 1
            proof.exact(content, (proof.ROOT / name).read_bytes(), "source differs after exact checkout: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, content)))
        proof.exact(cursor, len(stream), "source snapshot stream bound")

    def compile(self):
        folder = self.work / "helpers"
        folder.mkdir()
        compiler = subprocess.run(["rustc", "-Vv"], cwd=proof.ROOT / "rust", capture_output=True, timeout=90)
        proof.exact(compiler.returncode, 0, "pinned Windows compiler available")
        proof.setup.compiler(compiler.stdout)
        self.record["compiler"] = self.file("helpers/rustc.txt", compiler.stdout)
        base_env = {k: v for k, v in os.environ.items() if not k.startswith(("PIANINO_", "PN_CURRENT_"))}
        anchor = proof.digest(self.bodies[".key"])
        rows = []
        for role in ("ordinary", "internal"):
            flags = ["current_setup"] + (["current_setup_test", "current_native_proof"] if role == "internal" else [])
            path = folder / ("Pianino_Setup_" + role + ".exe")
            argv = ["rustc", "--edition=2024", "-Dwarnings", "-Copt-level=2"]
            for flag in flags:
                argv.extend(["--cfg", flag])
            argv.extend(["../Release3187Upgrade/Current/supervisor.rs", "-o", str(path)])
            env = dict(base_env)
            if role == "internal":
                env.update(PN_CURRENT_ANCHOR=anchor, PN_CURRENT_CHANNEL=self.fixture.url)
            result = subprocess.run(argv, cwd=proof.ROOT / "rust", env=env, capture_output=True, timeout=150)
            log = self.file("helpers/compile-" + role + ".log", result.stdout + result.stderr)
            proof.exact(result.returncode, 0, "source-built " + role + " Setup")
            helper = self.file("helpers/" + path.name, path.read_bytes())
            self.record["helpers"][role] = helper
            rows.append(dict(role=role, argv=argv, cfg=flags, exit_code=result.returncode, log=log,
                anchor=anchor if role == "internal" else None, source=self.fixture.url if role == "internal" else None))
            setattr(self, role, path)
        self.record["compile"] = dict(schema="pianino.rust-update-channel.compile.v1", proof_commit=self.args.commit,
            listener_bound_before_compile=True, port=self.fixture.port, source=self.fixture.url, builds=rows)
        test_exe = folder / "Pianino_Channel_Tests.exe"
        test_argv = ["rustc", "--edition=2024", "-Dwarnings", "--test", "--cfg", "current_setup",
                     "--cfg", "current_setup_test", "--cfg", "current_native_proof",
                     "../Release3187Upgrade/Current/supervisor.rs", "-o", str(test_exe)]
        test_env = dict(base_env, PN_CURRENT_ANCHOR=anchor, PN_CURRENT_CHANNEL=self.fixture.url)
        compiled = subprocess.run(test_argv, cwd=proof.ROOT / "rust", env=test_env, capture_output=True, timeout=150)
        self.record["native_tests"] = dict(compile_argv=test_argv, compile_exit=compiled.returncode,
            compile_log=self.file("helpers/compile-tests.log", compiled.stdout + compiled.stderr), runs=[])
        proof.exact(compiled.returncode, 0, "source-built native channel test harness")
        self.record["native_tests"]["binary"] = self.file("helpers/Pianino_Channel_Tests.exe", test_exe.read_bytes())
        listed = subprocess.run([str(test_exe), "--list"], env=base_env, capture_output=True, timeout=20)
        self.record["native_tests"]["catalogue"] = dict(exit_code=listed.returncode,
            stdout=self.file("helpers/tests-list.stdout", listed.stdout), stderr=self.file("helpers/tests-list.stderr", listed.stderr))
        proof.exact(listed.returncode, 0, "actual cfg-expanded native test catalogue")
        for index, name in enumerate(proof.NATIVE_TESTS):
            argv = [str(test_exe), name, "--exact", "--nocapture", "--test-threads=1"]
            result = subprocess.run(argv, env=base_env, capture_output=True, timeout=30)
            self.record["native_tests"]["runs"].append(dict(name=name, argv=argv, exit_code=result.returncode,
                stdout=self.file(f"helpers/test-{index}.stdout", result.stdout), stderr=self.file(f"helpers/test-{index}.stderr", result.stderr)))
            proof.exact(result.returncode, 0, "actual focused native test " + name)

    def ordinary_refusal(self):
        # The ordinary PE sees an explicit test URL only as an ordinary CLI
        # download argument. Its empty compile-time anchor must stop it before
        # creating output or performing any loopback request.
        destination = self.work / "Ordinary-Refusal"
        env = {k: v for k, v in os.environ.items() if not k.startswith(("PIANINO_", "PN_CURRENT_"))}
        result = subprocess.run([str(self.ordinary), "--supervise", "--download", self.fixture.url, str(destination)],
                                env=env, capture_output=True, timeout=5)
        proof.require(result.returncode == 3 and not destination.exists() and self.fixture.count() == 0,
                      "ordinary helper must remain unconfigured and network-free")
        self.record["ordinary"] = dict(exit_code=result.returncode, output_exists=destination.exists(), requests=0,
            stdout=self.file("raw/ordinary.stdout", result.stdout), stderr=self.file("raw/ordinary.stderr", result.stderr))


class Case(native.NativeProof):
    def __init__(self, driver, name):
        self.driver, self.name = driver, name
        self.output = driver.output / "cases" / name
        self.output.mkdir(parents=True)
        self.work = driver.work / name
        self.work.mkdir()
        self.profile, self.root = self.work / "Selected-Profile", self.work / "Installed-Studio"
        self.pins, self.packages, self.internal = driver.pins, driver.packages, driver.internal
        self.sources, self.fixture = driver.sources, driver.fixture
        self.roots = {"main": self.root}
        self.record = dict(name=name, profile=str(self.profile), installation=str(self.root),
            states=[], profile_inventories=[], storage=[], processes=[], process_observations=[], native_actions=[],
            panels=[], captures=[], ready={}, application_observations=[], accessibility=dict(commands=[]), cleanup_errors=[])
        files = proof.setup.fixture_files()
        # Two deliberate synthetic inputs: absent preference is the real
        # Notify default; next-launch starts from a legacy Off preference.
        if name == "policy-return":
            files.pop(proof.PREFERENCE)
        for path, raw in files.items():
            native.write_new(self.profile / path, raw)
        self.initial_profile = {p: raw for p, raw in files.items() if p != proof.PREFERENCE}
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
        self.temp = Path(tempfile.gettempdir()).resolve()
        self.before_stages = set(self.temp.glob("pianino-download-*"))
        self.save_profile("initial")

    def file(self, name, data):
        # Case receipts are rooted at their own directory, including raw UIA
        # transcripts written by the established accessibility client.
        return super().file(name, data)

    def owned(self):
        proof.require(self.process is not None and self.process.poll() is None and self.hwnd,
                      "owned actual Studio has exited")
        proof.require(time.monotonic() - self.started_at < 300, "bounded native case exceeded five minutes")
        C, W = self.win.C, self.win.W
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        proof.require(self.ui.is_window(self.hwnd) and self.ui.pid(self.hwnd, C.byref(pid))
            and pid.value == self.process.pid and self.ui.class_name(self.hwnd, klass, len(klass))
            and klass.value == proof.handoff.MAIN_CLASS and self.ui.process_id(self.process.handle) == self.process.pid,
            "actual HWND/retained handle ownership changed")

    def wait(self, predicate, description, seconds=12):
        self.waiting_for = description
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            self.owned()
            proof.require(self.owned_processes[self.owner_role].poll() is None
                          and self.owned_processes[self.active_helper].poll() is None,
                          "owner/helper exited during live channel operation")
            if predicate():
                return
            time.sleep(.025)
        raise ValueError(description + "; channel=" + repr(self.channel()))

    metric = owner_native.OwnerProof.metric
    call = owner_native.OwnerProof.call
    search_ready = owner_native.OwnerProof.search_ready
    actual_window = owner_native.OwnerProof.actual_window
    cleanup = owner_native.OwnerProof.cleanup

    def open_updates(self):
        from accessibility_window import Client
        from accessibility_receipt import tree
        from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
        self.client = Client(self.output, self.record["accessibility"], startup_timeout=45)
        self.call("channel_bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call("channel_controls", "invoke", id="home.controls")
        self.wait(lambda: self.metric(120) == 1, "ordinary settings page")
        self.search_ready("channel_controls_ready", editing=False)
        self.call("channel_find", "invoke", id="controls.find")
        self.search_ready("channel_find_ready", editing=True)
        self.call("channel_query", "set-value", id="controls.find", text="обновления")
        self.wait(lambda: {k: self.metric(int(k)) for k in proof.handoff.SEARCH_VALUES} == proof.handoff.SEARCH_VALUES,
                  "ordinary unique Updates search result")
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = self.call(f"channel_search_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], self.process.pid)
                item = nodes.get("controls.open-updates", {})
                if (nodes.get("controls.find", {}).get("value") == "обновления" and item.get("name") == "Обновления"
                        and item.get("enabled") is True and item.get("offscreen") is False):
                    break
            time.sleep(.025)
        else:
            raise ValueError("owned Updates search did not settle")
        query = len(self.record["accessibility"]["commands"])
        values = {k: self.metric(int(k)) for k in proof.handoff.SEARCH_VALUES}
        self.call("channel_open", "invoke", id="controls.open-updates")
        invoked = len(self.record["accessibility"]["commands"])
        self.wait(lambda: bool(self.ui.find(self.process, proof.handoff.PANEL_CLASS)), "real Updates window")
        windows = self.ui.find(self.process, proof.handoff.PANEL_CLASS)
        proof.exact(len(windows), 1, "single owned Updates page")
        self.panel = self.Panel(self, windows[0])
        self.record["opening"] = dict(panel_hwnd=int(windows[0]), query_command=query,
            invoke_command=invoked, search_values=values)
        self.panel.geometry()

    def logs(self, root, mode):
        proof.exact(root, "main", "one installation in a case")
        return set((self.root / "logs").glob("*-" + mode + ".log"))

    def attach(self, mode, before, helper_role, studio_role, slot):
        path, helper_pid, pid = setup_native.SetupProof.started(self, self.wizard, "main", mode, before)
        proof.require(helper_role not in self.owned_processes and studio_role not in self.owned_processes,
                      "retained actual process identities cannot be replaced")
        helper = self.Owned(helper_pid, self.wizard.executable)
        process = self.Owned(pid, self.root / "releases" / self.pins[slot]["portable_sha256"] / "Pianino_Studio.exe")
        self.owned_processes[helper_role], self.owned_processes[studio_role] = helper, process
        app = self.View(process)
        app.wait(app.locate, "actual owned " + slot + " Studio", 20)
        self.app, self.process, self.hwnd = app, process, app.hwnd
        self.active_helper, self.active_studio = helper_role, studio_role
        return path, helper, app

    def save_profile(self, stage):
        actual = native.inventory(self.profile)
        protected = {name: value for name, value in actual.items() if name != proof.PREFERENCE}
        proof.exact(set(protected), set(self.initial_profile), "only update preferences may change")
        for name, raw in self.initial_profile.items():
            proof.exact((self.profile / name).read_bytes(), raw, "preserved synthetic profile " + name)
        rows = [dict(path=name, **self.file("profiles/" + stage + "/" + name, (self.profile / name).read_bytes())) for name in sorted(actual)]
        self.record["profile_inventories"].append(dict(stage=stage, files=rows))

    def save_state(self, stage):
        super().save_state(stage, self.root / "state")

    def stages(self):
        paths = sorted(set(self.temp.glob("pianino-download-*")) - self.before_stages)
        for path in paths:
            proof.require(path.parent == self.temp and path.is_dir() and not path.is_symlink()
                          and re.fullmatch(r"pianino-download-[0-9a-f]{32}", path.name), "owned stage path")
        return paths

    def storage(self, stage):
        values = lambda name: sorted(p.name for p in (self.root / name).iterdir()) if (self.root / name).exists() else []
        marker = self.root / proof.MARKER
        self.record["storage"].append(dict(stage=stage, releases=values("releases"), packages=values("packages"),
            work=values("work"), stage_directories=[p.name for p in self.stages()],
            marker=self.file("storage/" + stage + ".stage", marker.read_bytes()) if marker.exists() else None))

    def process_snapshot(self, stage):
        self.record["process_observations"].append(dict(stage=stage, actions=len(self.record["native_actions"]),
            processes=[dict(role=role, pid=process.pid, exit_code=process.poll()) for role, process in self.owned_processes.items()]))

    def action(self, label, control, selection=None):
        self.owned()
        child = self.panel.control(control)
        proof.require(self.ui.enabled(child), "actual update action is disabled: " + label)
        row = dict(ordinal=len(self.record["native_actions"]) + 1, label=label, pid=self.process.pid,
            hwnd=int(self.panel.hwnd), control_id=control, control_hwnd=int(child), enabled=True,
            text=self.ui.text(child), selection=selection, physical=False)
        self.record["native_actions"].append(row)
        if selection is None:
            row["message"] = "BM_CLICK"
            proof.require(self.win.post(child, 0xF5, 0, 0), "native button invocation failed")
        else:
            proof.require(control == 1001 and selection in (0, 1, 2), "only explicit policy combo selection")
            row["message"] = "CB_SETCURSEL/CBN_SELCHANGE"
            proof.exact(self.panel.message(child, 0x14E, selection), selection, "native selected combo item")
            proof.require(self.win.post(self.panel.hwnd, 0x111, (1 << 16) | control, int(child)), "native choice notification")

    def set_policy(self, label, mode, revision):
        self.action(label + "-select", 1001, mode)
        self.wait(lambda: self.panel.enabled(1003), "explicit policy Apply enabled")
        self.action(label + "-apply", 1003)
        path = self.profile / proof.PREFERENCE
        raw = b"PNUPREF2" + bytes((mode,)) + struct.pack("<Q", revision)
        self.wait(lambda: path.exists() and path.read_bytes() == raw, "actual policy revision saved")

    def ready(self, slot, log):
        proof.require(b"PNREADY1 " not in log.read_bytes(), "window alone cannot acknowledge startup")
        self.record["application_observations"].append(dict(stage=slot + "-home", pid=self.process.pid,
            slot=slot, hwnd=int(self.hwnd), client=self.app.geometry()["client"], **self.app.observe()))
        self.app.library()
        self.app.wait(lambda: self.app.metric(190) == 1 and self.app.metric(191) == 1, "real selected Library " + slot)
        self.record["application_observations"].append(dict(stage=slot + "-library", pid=self.process.pid,
            slot=slot, hwnd=int(self.hwnd), client=self.app.geometry()["client"], **self.app.observe()))
        self.wizard.wait(lambda: b"ACCEPTED\n" in log.read_bytes(), "actual selected Library startup acknowledgement")
        frames = [line for line in log.read_bytes().splitlines(keepends=True) if line.startswith(b"PNREADY1 ")]
        proof.exact(len(frames), 1, "one actual full startup acknowledgement")
        self.record["ready"][slot] = self.file("raw/" + slot + ".ready", frames[0])

    def bootstrap(self):
        self.wizard = self.Wizard(self.internal, self.env(), self.root)
        self.owned_processes["setup"] = self.Owned(self.wizard.process.pid, self.internal)
        self.owner_role = "setup"
        self.record["setup_hwnd"] = int(self.wizard.hwnd)
        self.wizard.wait(lambda: self.wizard.enabled(202), "initial Setup idle")
        self.wizard.set(103, self.profile)
        self.wizard.plan(self.sources["A"])
        proof.require(not self.root.exists(), "reviewed initial Plan cannot write installation")
        before = self.logs("main", "first")
        self.wizard.confirm(203, "Подтверждение плана")
        log, helper, app = self.attach("first", before, "first_helper", "first_studio", "A")
        self.save_state("A-first-waiting")
        self.ready("A", log)
        self.save_state("A-first-ready")
        app.close()
        proof.exact(helper.wait(timeout=8), 0, "actual first helper exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and not self.wizard.enabled(203), "accepted A installation")
        self.save_state("A-accepted")
        self.save_profile("A-accepted")
        self.storage("A-accepted")

    def owned_launch(self):
        before = self.logs("main", "launch-installed")
        self.wizard.click(204)
        log, helper, app = self.attach("launch-installed", before, "helper", "studio", "A")
        self.record["studio_hwnd"] = int(app.hwnd)
        self.save_state("A-live")
        self.process_snapshot("A-live")
        proof.require(b"PNREADY1 " not in log.read_bytes(), "accepted launch cannot invent another trial")
        self.open_updates()
        return helper

    def channel(self):
        self.owned()
        return {str(k): self.ui.message(self.hwnd, 0x8184, k) for k in range(17)}

    def settled(self, *, mode, epoch, offer, terminal=None):
        observed = self.channel()
        expected = {"0": 1, "1": 1, "2": epoch, "3": 0, "4": 0, "5": offer, "8": mode}
        if terminal is not None:
            expected["11"] = terminal
        return all(observed[key] == value for key, value in expected.items())

    def held_download(self, phase, pending):
        observed = self.channel()
        return (self.fixture.started[phase].is_set() and observed["3"] == pending
                and observed["14"] == len(self.packages["B"].raw)
                and 0 < observed["13"] < observed["14"])

    def trace(self):
        paths = sorted((self.root / "logs").glob("*-launch-installed.pnowner"))
        proof.exact(len(paths), 1, "one exact accepted A owner trace")
        for _ in range(40):
            raw = paths[0].read_bytes()
            proof.require(len(raw) <= proof.MAX_TRACE, "bounded actual channel trace")
            if raw.endswith(b"\n"):
                return raw
            self.owned()
            time.sleep(.025)
        raise ValueError("actual owner trace did not reach a complete line boundary")

    def observe(self, stage):
        observed = self.channel()
        self.record["panels"].append(dict(stage=stage, actions=len(self.record["native_actions"]),
            panel=self.panel.read(), channel=observed, http_count=self.fixture.count(),
            trace=self.file("traces/" + stage + ".pnowner", self.trace())))
        self.save_state(stage)
        self.save_profile(stage)
        self.storage(stage)
        self.process_snapshot(stage)
        return observed

    def idle_ticks(self, mode, epoch, stage):
        self.wait(lambda: self.settled(mode=mode, epoch=epoch, offer=0), "configured Off handshake and no pending work")
        before = self.observe(stage + "-before")
        requests = self.fixture.count()
        self.wait(lambda: self.channel()["9"] >= before["9"] + 8, "eight real scheduler opportunities under Off")
        proof.exact(self.fixture.count(), requests, "Off performed no loopback work")
        self.observe(stage + "-after")

    def policy_return(self):
        self.fixture.select("notify")
        self.bootstrap()
        helper = self.owned_launch()
        self.wait(lambda: self.settled(mode=1, epoch=1, offer=1, terminal=4), "default Notify metadata offer")
        self.observe("notify")
        self.capture("notify")

        self.fixture.select("off")
        self.set_policy("off", 2, 1)
        self.idle_ticks(2, 2, "off")

        self.fixture.select("manual-off")
        self.action("manual-off-check", 1002)
        self.wait(lambda: self.settled(mode=2, epoch=2, offer=1, terminal=4), "manual check allowed under Off")
        self.observe("manual-off")
        self.capture("manual-off")

        self.fixture.select("cancel")
        self.action("manual-off-fetch", 1006)
        self.wait(lambda: self.held_download("cancel", 5),
                  "original ZIP prefix received by explicit Fetch")
        self.observe("cancel-held")
        self.action("cancel-fetch", 1002)
        self.wait(lambda: self.settled(mode=2, epoch=2, offer=0, terminal=7) and not self.stages(),
                  "typed Cancel joined its worker and removed temporary stage")
        self.fixture.release["cancel"].set()
        self.wait(lambda: self.fixture.finished["cancel"].is_set(), "cancelled HTTP response has finished")
        self.observe("cancelled")

        self.fixture.select("aba-old")
        self.set_policy("automatic-old", 0, 2)
        self.wait(lambda: self.held_download("aba-old", 3),
                  "old Automatic request is held at actual ZIP bytes")
        self.observe("aba-held")

        self.fixture.select("aba-off")
        self.set_policy("aba-off", 2, 3)
        self.wait(lambda: self.settled(mode=2, epoch=4, offer=0, terminal=2) and not self.stages(),
                  "new Off revision retired old Automatic acquisition")
        self.observe("aba-off")

        self.fixture.select("aba-new")
        self.set_policy("automatic-new", 0, 4)
        self.wait(lambda: self.settled(mode=0, epoch=5, offer=3, terminal=6) and not self.stages(),
                  "new Automatic revision completed an inert stage")
        self.observe("staged")
        original = (self.root / proof.MARKER).read_bytes()
        self.capture("staged")
        self.fixture.release["aba-old"].set()
        self.wait(lambda: self.fixture.finished["aba-old"].is_set(), "late old response terminates")
        proof.exact((self.root / proof.MARKER).read_bytes(), original, "late old response cannot replace/delete new stage")
        self.observe("staged-late")

        self.fixture.select("restart")
        self.client.finish()
        before = self.logs("main", "install-first")
        self.action("restart-explicit", 1007)
        proof.exact(self.process.wait(timeout=15), 0, "actual Studio drained and exited before update")
        proof.exact(helper.wait(timeout=8), 0, "actual retained supervisor exited before update")
        self.process_snapshot("A-exited")
        self.panel = None
        self.accept_b(before)
        self.finish()

    def next_launch(self):
        self.fixture.select("off")
        self.bootstrap()
        invalid = b"PNUPSTG1\nexplicit malformed optional-stage fixture\n"
        native.write_new(self.root / proof.MARKER, invalid)
        self.record["invalid_optional"] = dict(
            raw=self.file("raw/invalid-optional.stage", invalid), created_after="A-accepted",
            removed_after="off-after", synthetic_negative_input=True)
        helper = self.owned_launch()
        self.idle_ticks(2, 1, "off")
        proof.exact((self.root / proof.MARKER).read_bytes(), invalid, "invalid optional input is retained through accepted A launch")
        (self.root / proof.MARKER).unlink()
        self.fixture.select("next-launch")
        self.set_policy("automatic-next", 0, 1)
        self.wait(lambda: self.settled(mode=0, epoch=2, offer=3, terminal=6) and not self.stages(),
                  "Automatic next-launch stage is complete")
        self.observe("next-staged")
        original = (self.root / proof.MARKER).read_bytes()
        self.capture("next-staged")
        self.client.finish()
        self.action("close-updates", 1004)
        self.wait(lambda: not self.ui.is_window(self.panel.hwnd), "ordinary Updates close")
        self.panel = None
        self.app.close()
        proof.exact(helper.wait(timeout=8), 0, "ordinary accepted A supervisor exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and not self.wizard.enabled(203), "ordinary owner remains on accepted A")
        self.save_state("ordinary-exited")
        self.save_profile("ordinary-exited")
        self.storage("ordinary-exited")
        self.process_snapshot("ordinary-exited")
        proof.exact((self.root / proof.MARKER).read_bytes(), original, "ordinary close preserves completed next-launch consent")
        self.close_setup()
        self.process_snapshot("owner-exited")

        before = self.logs("main", "install-first")
        count = self.fixture.count()
        launcher = self.root / "Pianino_Studio_Setup.exe"
        self.wizard = self.Wizard(launcher, self.env())
        self.owned_processes["next_setup"] = self.Owned(self.wizard.process.pid, launcher)
        self.owner_role = "next_setup"
        self.record["next_setup_hwnd"] = int(self.wizard.hwnd)
        self.record["retained_launch"] = dict(argv=[str(launcher)], pid=self.wizard.process.pid,
            prior_requests=count, explicit_plan_or_apply_action=False)
        self.accept_b(before)
        proof.exact(self.fixture.count(), count, "retained stage applies without another acquisition")
        self.finish()

    def capture(self, stage):
        self.ui.foreground(self.panel.hwnd)
        self.wait(lambda: self.ui.get_foreground() == self.panel.hwnd, "actual Updates foreground", 3)
        name = "frames/" + stage + ".png"
        (self.output / "frames").mkdir(exist_ok=True)
        before = self.panel.read()
        row = self.panel.capture(self.output / name)
        after = self.panel.read()
        # The poll counter intentionally advances. Geometry, native control
        # labels and enabled choices must remain the same through capture.
        proof.exact(after["controls"], before["controls"], "native labels changed during capture")
        row.update(file=name, bytes=(self.output / name).stat().st_size,
                   sha256=proof.digest((self.output / name).read_bytes()), stage=stage,
                   hwnd=int(self.panel.hwnd), pid=self.process.pid, capture="PrintWindow-owned-client")
        self.record["captures"].append(row)

    def publication_times(self):
        C, W, kernel = self.win.C, self.win.W, self.ui.kernel
        class Info(C.Structure):
            _fields_ = [("attributes", W.DWORD), ("created", W.FILETIME), ("accessed", W.FILETIME),
                ("written", W.FILETIME), ("volume", W.DWORD), ("size_high", W.DWORD), ("size_low", W.DWORD),
                ("links", W.DWORD), ("index_high", W.DWORD), ("index_low", W.DWORD)]
        create = self.win.api("CreateFileW", W.HANDLE, W.LPCWSTR, W.DWORD, W.DWORD, C.c_void_p, W.DWORD, W.DWORD, W.HANDLE, dll=kernel)
        times = self.win.api("GetFileTime", W.BOOL, W.HANDLE, C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), C.POINTER(W.FILETIME), dll=kernel)
        info = self.win.api("GetFileInformationByHandle", W.BOOL, W.HANDLE, C.POINTER(Info), dll=kernel)
        final_path = self.win.api("GetFinalPathNameByHandleW", W.DWORD, W.HANDLE, W.LPWSTR, W.DWORD, W.DWORD, dll=kernel)
        close = self.win.api("CloseHandle", W.BOOL, W.HANDLE, dll=kernel)
        package = self.packages["B"]
        prefix = "releases/" + package.sha256
        directories = {prefix, prefix + "/fonts"}
        names = directories | {prefix + "/" + name for name in package.files}
        rows = []
        for name in sorted(names):
            handle = create(str(self.root / name), 0x80, 7, None, 3, 0x02200000, None)
            proof.require(handle and handle != C.c_void_p(-1).value, "actual release object handle unavailable")
            try:
                created, accessed, written, actual, text = W.FILETIME(), W.FILETIME(), W.FILETIME(), Info(), C.create_unicode_buffer(32768)
                proof.require(times(handle, C.byref(created), C.byref(accessed), C.byref(written))
                              and info(handle, C.byref(actual)), "actual release creation time unavailable")
                length = final_path(handle, text, len(text), 0)
                proof.require(0 < length < len(text) and not actual.attributes & 0x400, "unsafe release publication object")
                is_dir = bool(actual.attributes & 0x10)
                rows.append(dict(path=name, actual_path=text.value, api="GetFileTime", directory=is_dir,
                    attributes=actual.attributes, bytes=0 if is_dir else actual.size_low | (actual.size_high << 32),
                    created_100ns=created.dwLowDateTime | (created.dwHighDateTime << 32)))
            finally:
                proof.require(close(handle), "release creation-time handle close failed")
        self.record["release_creation_times"] = rows

    def accept_b(self, before):
        log, helper, app = self.attach("install-first", before, "update_helper", "update_studio", "B")
        self.save_state("B-first-waiting")
        self.storage("B-first-waiting")
        self.process_snapshot("B-live")
        self.publication_times()
        self.ready("B", log)
        self.save_state("B-first-ready")
        app.close()
        proof.exact(helper.wait(timeout=8), 0, "actual B helper clean exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and self.wizard.enabled(205)
                         and not self.wizard.enabled(203), "B accepted exactly once")
        self.save_state("B-accepted")
        self.save_profile("B-accepted")
        self.storage("B-accepted")
        self.process_snapshot("B-accepted")

    def close_setup(self):
        self.wizard.click(208)
        proof.exact(self.wizard.process.wait(timeout=5), 0, "ordinary Setup close")
        proof.exact(self.owned_processes[self.owner_role].wait(timeout=5), 0, "retained actual owner exit")

    def finish(self):
        self.close_setup()
        self.save_state("final")
        self.save_profile("final")
        self.storage("final")
        self.process_snapshot("final")
        C, W = self.win.C, self.win.W
        for role, process in self.owned_processes.items():
            created, exited, kernel, user = (W.FILETIME() for _ in range(4))
            proof.require(self.process_times(process.handle, C.byref(created), C.byref(exited), C.byref(kernel), C.byref(user)),
                          "actual retained process times unavailable")
            stamp = lambda v: v.dwLowDateTime | (v.dwHighDateTime << 32)
            self.record["processes"].append(dict(role=role, pid=process.pid, handle_pid=int(self.ui.process_id(process.handle)),
                image_path=str(process.image), image_sha256=proof.digest(process.image.read_bytes()),
                created_100ns=stamp(created), exited_100ns=stamp(exited), exit_code=process.poll()))
        self.retain()

    def retain(self):
        packages, releases = [], []
        for slot in "AB":
            package = self.packages[slot]
            actual = proof.common.retained_files(self.root / "releases" / package.sha256, package.files, package.schema)
            payload = [dict(path=name, **self.file("retained/" + slot + "/" + name, actual[name])) for name in sorted(actual)]
            releases.append(dict(slot=slot, files=payload))
            files = []
            for suffix in ("", *proof.SIDECARS):
                path = "packages/" + package.sha256 + "/portable.zip" + suffix
                raw = (self.root / path).read_bytes()
                proof.exact(raw, Path(str(self.sources[slot]) + suffix).read_bytes(), "original retained envelope bytes")
                files.append(dict(path="portable.zip" + suffix, **self.file("retained/envelope-" + slot + "/portable.zip" + suffix, raw)))
            packages.append(dict(slot=slot, files=files))
        logs = []
        for path in sorted((self.root / "logs").iterdir()):
            proof.require(path.is_file() and not path.is_symlink() and path.stat().st_size <= proof.MAX_TRACE,
                          "bounded actual helper/channel trace")
            logs.append(dict(path=path.name, **self.file("logs/" + path.name, path.read_bytes())))
        self.record["retained"] = dict(packages=packages, releases=releases, logs=logs,
            intent=self.file("roots/setup.intent", (self.root / "setup.intent").read_bytes()),
            identity=self.file("roots/setup.identity", (self.root / "setup.identity").read_bytes()),
            launcher=self.file("roots/Pianino_Studio_Setup.exe", (self.root / "Pianino_Studio_Setup.exe").read_bytes()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "a-zip", "b-zip", "artifact-a", "artifact-b", "signatures", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    driver = Driver(args)
    failure = None
    try:
        with driver.fixture:
            driver.compile()
            driver.ordinary_refusal()
            for name in ("policy-return", "next-launch"):
                case = Case(driver, name)
                driver.cases.append(case)
                driver.record["cases"].append(dict(directory="cases/" + name, value=case.record))
                if name == "policy-return":
                    case.policy_return()
                else:
                    case.next_launch()
                proof.require(not case.cleanup(), "actual owned case cleanup failed")
        driver.record["http_requests"] = driver.file("http-requests.json",
            (json.dumps(driver.fixture.snapshot(), ensure_ascii=False, indent=2) + "\n").encode())
        driver.record["passed"] = True
        driver.record["readback"] = proof.verify_document(driver.output, driver.record, args.commit)
    except BaseException as error:
        failure = error
        driver.record.update(passed=False, failure_type=type(error).__name__, failure=str(error))
        for case in driver.cases:
            try:
                for path in sorted((case.root / "logs").glob("*")):
                    if path.is_file() and path.stat().st_size <= proof.MAX_TRACE:
                        target = case.output / "failure-logs" / path.name
                        if not target.exists():
                            native.write_new(target, path.read_bytes())
            except BaseException as retained:
                driver.record["cleanup_errors"].append(str(retained))
    finally:
        for case in driver.cases:
            driver.record["cleanup_errors"].extend(case.cleanup())
        if "http_requests" not in driver.record:
            driver.record["http_requests"] = driver.file("http-requests.json",
                (json.dumps(driver.fixture.snapshot(), ensure_ascii=False, indent=2) + "\n").encode())
        if driver.record["cleanup_errors"]:
            driver.record["passed"] = False
        native.write_json(driver.output / "rust-update-channel-native.json", driver.record)
    if failure is not None:
        raise failure
    proof.require(driver.record["passed"], "native update channel cleanup failed")
    print(json.dumps(driver.record["readback"], ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
