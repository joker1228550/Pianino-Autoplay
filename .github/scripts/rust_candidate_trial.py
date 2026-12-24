"""Small real Windows proof for the current, unsigned Rust software candidate.

Runs only the pinned two Portable programs and the source-built native test
helpers. No user playlist, model, physical input/output, pressure or lessons.
"""
import argparse
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import threading
import time

import rust_candidate_capture as capture_tools
import rust_candidate_receipt as proof


def write_new(path, raw):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("xb") as stream:
        stream.write(raw)


def write_json(path, value):
    write_new(path, (json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False) + "\n").encode("utf-8"))


def inventory(root):
    rows = {}
    for path in sorted(root.rglob("*")):
        if path.is_dir():
            continue
        meta = path.lstat()
        proof.require(path.is_file() and not path.is_symlink()
                      and not getattr(meta, "st_file_attributes", 0) & 0x400
                      and meta.st_size <= proof.MAX_SMALL, "unexpected synthetic profile file")
        data = path.read_bytes()
        rows[path.relative_to(root).as_posix()] = dict(bytes=len(data), sha256=proof.digest(data))
    proof.require(len(rows) <= 24, "synthetic profile expanded unexpectedly")
    return rows


class Lines:
    """Capture the actual helper pipe without an unbounded blocking readline."""
    def __init__(self, stream):
        self.records, self.queue, self.error = [], queue.Queue(), None

        def read():
            try:
                total = 0
                while True:
                    line = stream.readline(1025)
                    if not line:
                        break
                    total += len(line)
                    proof.require(len(line) <= 1024 and line.endswith(b"\n") and total <= 8192,
                                  "native helper pipe exceeded its bound")
                    line.decode("ascii")
                    self.records.append(line)
                    self.queue.put(line)
            except BaseException as error:
                self.error = error
            finally:
                self.queue.put(None)

        self.thread = threading.Thread(target=read, daemon=True)
        self.thread.start()

    def next(self, seconds=12):
        try:
            value = self.queue.get(timeout=seconds)
        except queue.Empty as error:
            raise ValueError("native helper did not produce its expected bounded frame") from error
        if self.error:
            raise self.error
        proof.require(value is not None, "native helper ended before its expected frame")
        return value.decode("ascii").rstrip("\r\n")

    def finish(self):
        self.thread.join(timeout=5)
        proof.require(not self.thread.is_alive(), "native helper pipe remained open")
        if self.error:
            raise self.error
        return b"".join(self.records)


def windows_api():
    sys.path.insert(0, str(proof.ROOT / "rust/baseline/tools"))
    import recognition_window as win
    C, W = win.C, win.W
    kernel = C.WinDLL("kernel32", use_last_error=True)
    open_process = win.api("OpenProcess", W.HANDLE, W.DWORD, W.BOOL, W.DWORD, dll=kernel)
    wait = win.api("WaitForSingleObject", W.DWORD, W.HANDLE, W.DWORD, dll=kernel)
    exit_code = win.api("GetExitCodeProcess", W.BOOL, W.HANDLE, C.POINTER(W.DWORD), dll=kernel)
    terminate = win.api("TerminateProcess", W.BOOL, W.HANDLE, W.UINT, dll=kernel)
    close = win.api("CloseHandle", W.BOOL, W.HANDLE, dll=kernel)
    create_file = win.api("CreateFileW", W.HANDLE, W.LPCWSTR, W.DWORD, W.DWORD,
                          C.c_void_p, W.DWORD, W.DWORD, W.HANDLE, dll=kernel)
    query_path = win.api("QueryFullProcessImageNameW", W.BOOL, W.HANDLE, W.DWORD,
                         W.LPWSTR, C.POINTER(W.DWORD), dll=kernel)

    def sharing_denial(path, name=None, directory=False):
        # Allow every sharing mode ourselves: a refusal must come from the
        # verifier's retained lease denying file writes or directory deletion.
        # CRT fopen maps the Win32 failure to errno and loses this raw code.
        access, sharing, disposition = (0x10000 if directory else 0xC0000000), 7, 3
        flags = 0x02000000 if directory else 0x80
        C.set_last_error(0)
        handle = create_file(str(path), access, sharing, None, disposition, flags, None)
        error = C.get_last_error()
        invalid = C.c_void_p(-1).value
        if handle not in (None, invalid):
            proof.require(close(handle), "cannot close unexpected successful write probe")
            raise ValueError("staged bytes can change while verified: " + path.name)
        proof.require(handle == invalid and error == 32,
                      f"CreateFileW sharing denial differs for {path.name}: Win32 {error}")
        row = dict(file=path.name if name is None else name, proof_api="CreateFileW", desired_access=access,
                   share_mode=sharing, creation_disposition=disposition, winerror=error)
        if directory:
            row["flags_and_attributes"] = flags
        return row

    class Owned:
        def __init__(self, pid, expected):
            self.pid, self.returncode = pid, None
            self.handle = open_process(0x00101001, False, pid)
            proof.require(self.handle, "cannot retain the reported child process")
            size, buffer = W.DWORD(32768), C.create_unicode_buffer(32768)
            proof.require(query_path(self.handle, 0, buffer, C.byref(size)), "cannot read child executable identity")
            self.image = Path(buffer.value)
            proof.require(self.image.resolve() == expected.resolve(), "reported PID belongs to another executable")

        def poll(self):
            status = wait(self.handle, 0)
            if status == 258:
                return None
            proof.require(status == 0, "cannot observe owned child state")
            value = W.DWORD()
            proof.require(exit_code(self.handle, C.byref(value)), "cannot read child exit code")
            self.returncode = value.value
            return self.returncode

        def wait(self, timeout=8):
            proof.require(wait(self.handle, int(timeout * 1000)) == 0, "owned child did not exit")
            return self.poll()

        def kill(self):
            if self.poll() is None:
                C.set_last_error(0)
                stopped = terminate(self.handle, 91)
                error = C.get_last_error()
                if not stopped:
                    # The helper's Job may already be terminating this exact
                    # retained process. Access denied is not success by itself.
                    if error == 5 and wait(self.handle, 5000) == 0:
                        self.poll()
                        return
                    raise ValueError(f"cannot stop our synthetic trial child: Win32 {error}")

        def dispose(self):
            if self.handle:
                close(self.handle)
                self.handle = None

    class View(win.Window):
        def __init__(self, process, instrumented=True):
            proof.require(win.set_dpi(C.c_void_p(-4)), "cannot use physical client coordinates")
            self.process, self.hwnd, self.layout_dpi = process, None, None
            self.instrumented = instrumented
            self.fitted = False

        def locate(self):
            found = []

            @win.ENUM
            def visit(hwnd, _):
                pid, name = W.DWORD(), C.create_unicode_buffer(128)
                win.window_pid(hwnd, C.byref(pid))
                win.class_name(hwnd, name, len(name))
                if pid.value == self.process.pid and win.is_visible(hwnd) and name.value == "Pianino.Neon.Preview.M1":
                    found.append(hwnd)
                return True

            win.enum_windows(visit, 0)
            proof.require(len(found) <= 1, "multiple main windows for one owned PID")
            if found:
                self.hwnd = found[0]
                if not self.fitted:
                    capture_tools.fit(self, win)
                    self.fitted = True
            return self.studio_ready() if self.instrumented else self.hwnd is not None

        def metric(self, key, index=0):
            proof.require(self.instrumented, "ordinary application has no CI metric contract")
            return self.message(self.hwnd, 0x8152, key, index)

        def geometry(self):
            rect = W.RECT()
            proof.require(win.get_client(self.hwnd, C.byref(rect)) and win.get_dpi(self.hwnd) == 96,
                          "unexpected native client DPI")
            return dict(client=[rect.right, rect.bottom], dpi=96)

        def capture(self, path, scene):
            return capture_tools.capture(self, win, path, scene)

        def library(self):
            width, height = self.geometry()["client"]
            point = ((height // 2 + 90) << 16) | (width // 2 - 240)
            self.message(self.hwnd, 0x201, 1, point)
            self.message(self.hwnd, 0x202, 0, point)

        def observe(self):
            return dict(home=self.metric(315), notes=self.metric(70), frame=self.metric(0),
                        audio=self.metric(43), library_open=self.metric(190),
                        library_count=self.metric(191), library_rows=self.metric(192),
                        library_marked=self.metric(193), library_current=self.metric(194),
                        binding_error=self.metric(129),
                        bindings=[self.metric(122, i) for i in range(3)])

        def close(self):
            if self.process.poll() is None:
                proof.require(win.post(self.hwnd, 0x0010, 0, 0), "owned main window refused close")
                self.process.wait(timeout=8)
            proof.require(self.process.returncode == 0, "main window did not close cleanly")

    return Owned, View, sharing_denial


class NativeProof:
    def __init__(self, args):
        proof.require(sys.platform == "win32", "the native candidate proof requires Windows")
        self.args = args
        self.output = args.output.resolve()
        proof.require(not self.output.exists(), "proof output must be a new directory")
        self.output.mkdir(parents=True)
        self.work = self.output / "private-fixture"
        self.work.mkdir()
        self.packages = proof.package_inputs(dict(previous_full=args.previous_full, full=args.full, update=args.update))
        self.signatures = proof.verify_signatures(args.signatures, self.packages, args.commit)
        self.anchor = self.signatures["public"]["sha256"]
        self.signing = self.output / "signatures"
        shutil.copytree(args.signatures, self.signing)
        self.slots = {}
        self.portables = {}
        for slot, role in (("A", "previous_full"), ("B", "full")):
            value = self.packages[role].portable
            folder = self.work / ("Studio-" + slot)
            folder.mkdir()
            for name, raw in value.files.items():
                write_new(folder / name, raw)
            archive = self.work / ("portable-" + slot + ".zip")
            write_new(archive, value.raw)
            self.slots[slot], self.portables[slot] = folder, archive
        self.profile = self.work / "Profile"
        for name, raw in proof.fixture_files().items():
            write_new(self.profile / name, raw)
        self.initial_profile = inventory(self.profile)
        self.expected_profile = self.initial_profile
        self.Owned, self.View, self.sharing_denial = windows_api()
        self.record = dict(schema="pianino.rust-candidate.native.v1", commit=args.commit,
                           application_inputs=proof.APP_PINS, packages=proof.package_rows(self.packages),
                           observations=[], commands=[], trials=[], captures=[], states=[], clean_exits=[],
                           profile_inventories=[], helper_crashes=[], mutations=[], lease_denials=[],
                           synthetic_profile=True, profile_songs=1, migration_claimed=False,
                           physical_input=False, physical_audio=False, inference=False,
                           user_playlist_used=False, outer_packages_signed=False,
                           publisher_signature_verified=False, production_installer=False,
                           application_ci_mode=True, ordinary_helper_verified=False,
                           release_accepted=False, passed=False)
        if self.packages["full"].portable.schema == proof.CURRENT_SCHEMA:
            self.record["directory_lease_denials"] = []
        self.serial = 0
        self.save_profile("initial")

    def file(self, name, data):
        path = self.output / name
        write_new(path, data)
        return dict(file=name, bytes=len(data), sha256=proof.digest(data))

    def env(self, **extra):
        values = {k: v for k, v in os.environ.items() if not k.startswith(("PIANINO_", "PN_CURRENT_"))}
        values.update(LOCALAPPDATA=str(self.profile), APPDATA=str(self.profile),
                      PIANINO_LIBRARY_DIR=str(self.profile / proof.PROFILE / "Music"), **extra)
        return values

    def envelope(self, slot):
        return [self.signing / "rust-candidate-public.bin", self.signing / f"rust-candidate-{slot}.manifest",
                self.signing / f"rust-candidate-{slot}.sig", self.portables[slot]]

    def trial_command(self, mode, journal, slot="B", helper=None, profile=None):
        return [helper or self.args.helper, mode, journal, profile or self.profile, self.slots[slot],
                *self.envelope(slot), str(proof.APP_PINS[slot]["sequence"] - 1)]

    def pair_command(self, mode, journal):
        a, b = self.envelope("A"), self.envelope("B")
        return [self.args.helper, mode, journal, self.profile, a[0], self.slots["A"], *a[1:],
                self.slots["B"], *b[1:]]

    def command(self, label, argv, expected=0, stdin=b"", env=None):
        result = subprocess.run([str(value) for value in argv], input=stdin, capture_output=True,
                                env=env or self.env(), timeout=20)
        row = dict(label=label, argv=[str(value) for value in argv], exit_code=result.returncode,
                   stdout=self.file(f"raw/{label}.stdout", result.stdout),
                   stderr=self.file(f"raw/{label}.stderr", result.stderr))
        self.record["commands"].append(row)
        proof.require(result.returncode == expected, f"{label}: exit {result.returncode}, expected {expected}")
        return result.stdout.decode("ascii").strip()

    def save_profile(self, stage):
        current = inventory(self.profile)
        rows = []
        for name in current:
            rows.append(dict(path=name, **self.file(f"profiles/{stage}/{name}", (self.profile / name).read_bytes())))
        self.record["profile_inventories"].append(dict(stage=stage, files=rows))
        expected = self.expected_profile
        try:
            protected = {name: current[name] for name in self.initial_profile if name in current}
            proof.exact(protected, self.initial_profile, "five protected synthetic profile files")
            if stage == "ordinary-full":
                added = current.keys() - self.initial_profile.keys()
                proof.require(len(added) == 1, "ordinary startup must create exactly one typed journal")
                name = next(iter(added))
                child = self.record["trials"][-1]
                proof.require(child["label"] == "ordinary-full" and child["child_exit_code"] == 0,
                              "ordinary journal has no completed real child")
                metadata = proof.ordinary_diagnostic(name, (self.profile / name).read_bytes(), child["pid"])
                row = next(row for row in rows if row["path"] == name)
                self.record["ordinary_diagnostic"] = dict(row, **metadata)
                expected = {**self.initial_profile, name: current[name]}
            proof.exact(current, expected, "protected synthetic profile " + stage)
        except Exception as error:
            difference = dict(stage=stage,
                reason=str(error),
                added={name: current[name] for name in current.keys() - expected.keys()},
                missing={name: expected[name] for name in expected.keys() - current.keys()},
                changed={name: dict(before=expected[name], after=current[name])
                         for name in current.keys() & expected.keys() if current[name] != expected[name]})
            self.record["profile_difference"] = difference
            write_json(self.output / "rust-candidate-profile-difference.json", difference)
            raise ValueError("protected synthetic profile differs: " + json.dumps(difference, sort_keys=True)) from error
        self.expected_profile = expected

    def save_state(self, stage, journal):
        files = []
        for path in sorted(journal.iterdir()):
            if path.name == "selection.lock":
                continue
            proof.require(path.is_file() and path.stat().st_size <= 1024, "unexpected updater journal file")
            files.append(dict(path=path.name, **self.file(f"states/{stage}/{path.name}", path.read_bytes())))
        self.record["states"].append(dict(stage=stage, files=files))

    def observe(self, step, view, slot, capture=None):
        value = view.observe()
        self.record["observations"].append(dict(step=step, slot=slot, pid=view.process.pid,
                                                client=view.geometry()["client"], **value))
        if capture:
            proof.exact([value[k] for k in ("library_open", "library_count", "library_rows",
                                            "library_marked", "library_current")],
                        [1, 1, 1, 1, 0], "explicit selected-one library capture scene")
            image = view.capture(self.output / capture, "library-selected-one")
            image["bytes"] = (self.output / capture).stat().st_size
            self.record["captures"].append(dict(step=step, pid=view.process.pid,
                                                capture="PrintWindow-owned-client", **image))
        return value

    def finish_owned(self, label, manager, child, lines, journal, primary):
        """Reap the owned Job before fallback; never hide the original failure."""
        errors = []

        def attempt(name, operation):
            try:
                return operation()
            except Exception as error:
                errors.append(f"{name}: {type(error).__name__}: {error}")
                return None

        if manager.poll() is None:
            attempt("stop helper", manager.kill)
            attempt("wait helper", lambda: manager.wait(timeout=5))
        if child is not None:
            if attempt("query owned child", child.poll) is None:
                # KILL_ON_JOB_CLOSE is asynchronous. Give that actual retained
                # handle its bounded wait before requesting another termination.
                try:
                    child.wait(timeout=5)
                except Exception:
                    attempt("stop remaining owned child", child.kill)
                    attempt("wait remaining owned child", lambda: child.wait(timeout=5))
            attempt("close owned process handle", child.dispose)
        if primary is not None or errors:
            row = dict(label=label, helper_pid=manager.pid, helper_exit_code=manager.poll(),
                       child_pid=child.pid if child else None,
                       child_exit_code=child.returncode if child else None,
                       primary_type=type(primary).__name__ if primary else None,
                       primary_error=str(primary) if primary else None, cleanup_errors=errors)
            self.record.setdefault("process_failures", []).append(row)
            lines.thread.join(timeout=5)
            if lines.thread.is_alive() or lines.error:
                row["stdout_capture_error"] = str(lines.error or "helper pipe remains open")
            attempt("save failed stdout", lambda: row.update(stdout=self.file(
                f"raw/failure-{label}.stdout", b"".join(lines.records))))
            if manager.poll() is not None:
                attempt("save failed stderr", lambda: row.update(stderr=self.file(
                    f"raw/failure-{label}.stderr", manager.stderr.read(8193))))
            attempt("save failed native state", lambda: self.save_state("failed-" + label, journal))
        if primary is None and errors:
            raise ValueError("owned process cleanup failed: " + "; ".join(errors))

    def verifier(self):
        for slot in ("A", "B"):
            packet = self.packages["previous_full" if slot == "A" else "full"].portable
            seq = proof.APP_PINS[slot]["sequence"]
            expected = f"VERIFIED {seq} {packet.source_commit} {packet.sha256}"
            for row in self.signatures["envelopes"]:
                if row["slot"] != slot:
                    continue
                command = [self.args.verifier, self.anchor, self.signing / "rust-candidate-public.bin",
                           self.signing / row["manifest"]["file"], self.signing / row["signature"]["file"],
                           self.portables[slot], str(seq - 1)]
                valid = row["policy"] == "valid"
                value = self.command("verify-" + row["name"], command, 0 if valid else 3)
                proof.require(value == (expected if valid else ""), "native envelope policy result differs")
            original = self.envelope(slot)
            base = [self.args.verifier, self.anchor, *original, str(seq - 1)]
            for label, command in (
                    ("same-sequence", [*base[:-1], str(seq)]),
                    ("older-sequence", [*base[:-1], str(seq + 1)]),
                    ("wrong-package", [*base[:-2], self.portables["B" if slot == "A" else "A"], base[-1]]),
                    ("swapped-signature", [*base[:4], self.envelope("B" if slot == "A" else "A")[2], *base[5:]])):
                proof.require(self.command(f"verify-{slot}-{label}", command, 3) == "", "bad native envelope accepted")
            for label, at in (("changed-payload", 3), ("changed-signature", 4), ("changed-public", 2)):
                data = Path(base[at]).read_bytes()
                changed = bytes([data[0] ^ 1]) + data[1:]
                saved = self.file(f"invalid/{slot}-{label}.bin", changed)
                command = list(base)
                command[at] = self.output / saved["file"]
                proof.require(self.command(f"verify-{slot}-{label}", command, 3) == "", "tampered proof accepted")
        folder = self.work / "Altered-stage"
        folder.mkdir()
        portable = self.packages["full"].portable
        files = portable.files
        order = proof.payload_order(files, portable.schema)
        for name, data in files.items():
            write_new(folder / name, data)
        args = [self.args.verifier, "--hold", folder, self.anchor, *self.envelope("B"),
                str(proof.APP_PINS["B"]["sequence"] - 1)]
        expected = proof.verified_line("B")
        proof.require(self.command("stage-valid-before", args, stdin=b"\1") == expected, "valid stage rejected")
        for name in order:
            original = files[name]
            changed = bytes([original[0] ^ 1]) + original[1:]
            target = folder / name
            target.write_bytes(changed)
            label = proof.stage_mutation_label(name)
            try:
                proof.require(self.command(label, args, 3, b"\1") == "", "mutated staged file accepted")
                self.record["mutations"].append(dict(label=label, file=name, operation="flip-first-byte",
                                                     before_sha256=proof.digest(original), after_sha256=proof.digest(changed)))
            finally:
                target.write_bytes(original)
        for name in ("WebView2Loader.dll", "THIRD_PARTY_NOTICES.txt"):
            target = folder / name
            target.unlink()
            label = "stage-missing-" + name.replace(".", "-")
            try:
                proof.require(self.command(label, args, 3, b"\1") == "", "missing staged file accepted")
                self.record["mutations"].append(dict(label=label, file=name, operation="remove",
                                                     before_sha256=proof.digest(files[name]), after_sha256=None))
            finally:
                write_new(target, files[name])
        write_new(folder / "untracked.txt", b"synthetic extra file\n")
        proof.require(self.command("stage-unexpected-file", args, 3, b"\1") == "", "untracked stage member accepted")
        (folder / "untracked.txt").unlink()
        proof.require(self.command("stage-valid-after", args, stdin=b"\1") == expected, "restored stage rejected")
        # The independent native guard must actually retain Windows leases.
        args[2] = self.slots["B"]
        with subprocess.Popen([str(a) for a in args], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=self.env()) as guard:
            lines = Lines(guard.stdout)
            try:
                proof.require(lines.next() == expected, "native read lease unavailable")
                self.record["lease_denials"].append(self.sharing_denial(self.portables["B"]))
                for name in order:
                    self.record["lease_denials"].append(self.sharing_denial(self.slots["B"] / name, name=name))
                if portable.schema == proof.CURRENT_SCHEMA:
                    for target, name in ((self.slots["B"], "Studio-B"),
                                         (self.slots["B"] / "fonts", "Studio-B/fonts")):
                        self.record["directory_lease_denials"].append(
                            self.sharing_denial(target, name=name, directory=True))
                guard.stdin.write(b"\1")
                guard.stdin.flush()
                proof.require(guard.wait(timeout=5) == 0, "read lease helper did not close")
                stdout = lines.finish()
                stderr = guard.stderr.read(8193)
                self.record["commands"].append(dict(label="stage-held-leases", argv=[str(a) for a in args],
                    exit_code=guard.returncode, stdout=self.file("raw/stage-held-leases.stdout", stdout),
                    stderr=self.file("raw/stage-held-leases.stderr", stderr)))
            finally:
                if guard.poll() is None:
                    guard.kill()
                    guard.wait(timeout=5)

    def full_start(self):
        clean = self.work / "Clean-full-profile"
        clean.mkdir()
        env = self.env()
        env.update(LOCALAPPDATA=str(clean), APPDATA=str(clean),
                   PIANINO_LIBRARY_DIR=str(clean / proof.PROFILE / "Music"))
        exe = self.slots["B"] / "Pianino_Studio.exe"
        with subprocess.Popen([str(exe), "--ci"], cwd=exe.parent, env=env,
                              stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE) as child:
            view = self.View(child)
            try:
                view.wait(view.locate, "clean Full startup")
                self.observe("full-home", view, "B")
                view.close()
                stdout, stderr = child.communicate(timeout=5)
                proof.require(stdout == b"", "ordinary Full startup emitted a trial acknowledgement")
                self.record["clean_exits"].append(dict(label="full-start", slot="B", pid=child.pid, code=child.returncode))
                self.record["commands"].append(dict(label="full-start", argv=[str(exe), "--ci"], exit_code=child.returncode,
                    stdout=self.file("raw/full-start.stdout", stdout), stderr=self.file("raw/full-start.stderr", stderr)))
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)

    def trial(self, label, journal, slot, mode="first", acknowledge=True, terminal="Accepted",
              capture=None, delayed=False, replay=None, profile=None, corrupted=None):
        command = self.trial_command(mode, journal, slot, profile=profile)
        child = None
        with subprocess.Popen([str(a) for a in command], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=self.env()) as manager:
            lines = Lines(manager.stdout)
            try:
                seq = proof.APP_PINS[slot]["sequence"]
                expected = f"VERIFIED {seq} {proof.APP_PINS[slot]['commit']} {proof.APP_PINS[slot]['portable_sha256']}"
                proof.require(lines.next() == expected, "trial signed identity differs")
                started = lines.next().split()
                proof.require(len(started) == 2 and started[0] == "STARTED" and started[1].isdigit(), "missing real trial PID")
                child = self.Owned(int(started[1]), self.slots[slot] / "Pianino_Studio.exe")
                view = self.View(child)
                view.wait(view.locate, label + " visible main window")
                self.observe(label + "-home", view, slot)
                proof.require(len(lines.records) == 2, "HWND creation alone acknowledged the trial")
                self.save_state(label + "-waiting", journal)
                duplicate = self.command(label + "-duplicate", command, 3)
                proof.require(not duplicate, "duplicate live trial produced output")
                if replay is not None:
                    manager.stdin.write(replay)
                    manager.stdin.flush()
                    view.message(view.hwnd, 0, 0, 0)
                idle_ns = 0
                if delayed:
                    begin = time.monotonic_ns()
                    while time.monotonic_ns() - begin < 32_000_000_000:
                        proof.require(child.poll() is None and manager.poll() is None and len(lines.records) == 2,
                                      "live idle trial was accepted or failed before a user action")
                        view.message(view.hwnd, 0, 0, 0)
                        time.sleep(.2)
                    idle_ns = time.monotonic_ns() - begin
                frame = b""
                if acknowledge or corrupted:
                    view.library()
                    if corrupted == "index":
                        proof.require(view.metric(190) == 0, "corrupted index opened")
                    else:
                        view.wait(lambda: view.metric(190) == 1 and view.metric(191) == 1, label + " real library")
                    self.observe(label + "-library", view, slot, capture)
                if acknowledge:
                    reply = lines.next()
                    parts = reply.split()
                    proof.require(len(parts) == 7 and parts[0] == "PNREADY1"
                                  and parts[1] == proof.APP_PINS[slot]["portable_sha256"]
                                  and parts[2] == str(child.pid) and parts[4:] == ["profile", "index", "library-open"],
                                  "actual child acknowledgement differs")
                    proof.identity(parts[3], 32)
                    frame = next(raw for raw in lines.records if raw.startswith(b"PNREADY1 "))
                    proof.require(lines.next() == "ACCEPTED", "native helper did not accept the actual response")
                    view.close()
                    code = 0
                    self.record["clean_exits"].append(dict(label=label, slot=slot, pid=child.pid, code=code))
                else:
                    proof.require(len(lines.records) == 2, "invalid or unrequested action acknowledged the trial")
                    child.kill()
                    code = child.wait(timeout=5)
                    proof.require(code != 0, "early-exit control did not interrupt the real child")
                    proof.require(lines.next() == terminal, "wrong native early-exit route")
                proof.require(lines.next() == f"EXIT {code}", "helper and owned child exit codes differ")
                proof.require(manager.wait(timeout=8) == 0, "native supervisor did not finish")
                stdout = lines.finish()
                stderr = manager.stderr.read(8193)
                proof.require(not stderr, "unexpected supervisor diagnostic")
                row = dict(label=label, slot=slot, mode=mode, pid=child.pid, helper_pid=manager.pid,
                           argv=[str(a) for a in command],
                           image_sha256=proof.digest(child.image.read_bytes()), terminal=terminal,
                           child_exit_code=code, helper_exit_code=manager.returncode, idle_before_action_ns=idle_ns,
                           application_ci_mode=True, metrics_observed=True,
                           foreign_stdin_sha256=proof.digest(replay) if replay else None,
                           stdout=self.file(f"raw/{label}.stdout", stdout),
                           stderr=self.file(f"raw/{label}.stderr", stderr))
                if frame:
                    row["ready"] = self.file(f"raw/{label}.ready", frame)
                self.record["trials"].append(row)
            finally:
                self.finish_owned(label, manager, child, lines, journal, sys.exc_info()[1])
        self.save_state(label + "-finished", journal)
        return frame

    def ordinary(self):
        journal = self.work / "Ordinary-full"
        journal.mkdir()
        command = self.trial_command("first", journal, "B", helper=self.args.ordinary_helper)
        child = None
        with subprocess.Popen([str(a) for a in command], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=self.env()) as manager:
            lines = Lines(manager.stdout)
            try:
                expected = proof.verified_line("B")
                proof.require(lines.next() == expected, "ordinary Full signature differs")
                started = lines.next().split()
                proof.require(len(started) == 2 and started[0] == "STARTED" and started[1].isdigit(), "ordinary child PID missing")
                child = self.Owned(int(started[1]), self.slots["B"] / "Pianino_Studio.exe")
                view = self.View(child, instrumented=False)
                view.wait(view.locate, "ordinary Full visible HWND")
                proof.require(len(lines.records) == 2, "ordinary HWND alone acknowledged startup")
                capture = view.capture(self.output / proof.FRAME_NAMES[0], "home")
                capture["bytes"] = (self.output / proof.FRAME_NAMES[0]).stat().st_size
                self.record["captures"].append(dict(step="ordinary-full-home", pid=child.pid,
                    capture="PrintWindow-owned-client", **capture))
                self.save_state("ordinary-full-waiting", journal)
                view.library()
                ready = lines.next()
                parts = ready.split()
                proof.require(len(parts) == 7 and parts[:3] == ["PNREADY1", proof.APP_PINS["B"]["portable_sha256"], str(child.pid)]
                              and parts[4:] == ["profile", "index", "library-open"], "ordinary real library receipt differs")
                proof.identity(parts[3], 32)
                proof.require(lines.next() == "ACCEPTED", "ordinary Full was not acknowledged")
                frame = next(raw for raw in lines.records if raw.startswith(b"PNREADY1 "))
                view.close()
                proof.require(lines.next() == "EXIT 0" and manager.wait(timeout=8) == 0, "ordinary Full did not exit cleanly")
                stderr = manager.stderr.read(8193)
                proof.require(not stderr, "ordinary supervisor emitted errors")
                self.record["trials"].append(dict(label="ordinary-full", slot="B", mode="first",
                    argv=[str(a) for a in command],
                    pid=child.pid, helper_pid=manager.pid, image_sha256=proof.digest(child.image.read_bytes()),
                    terminal="Accepted", child_exit_code=0, helper_exit_code=0, idle_before_action_ns=0,
                    foreign_stdin_sha256=None, application_ci_mode=False, metrics_observed=False,
                    stdout=self.file("raw/ordinary-full.stdout", lines.finish()),
                    stderr=self.file("raw/ordinary-full.stderr", stderr), ready=self.file("raw/ordinary-full.ready", frame)))
                self.record["ordinary_helper_verified"] = True
                self.record["clean_exits"].append(dict(label="ordinary-full", slot="B", pid=child.pid, code=0))
            finally:
                self.finish_owned("ordinary-full", manager, child, lines, journal, sys.exc_info()[1])
        self.save_state("ordinary-full-finished", journal)
        self.save_profile("ordinary-full")

    def pair(self, label, mode, journal, slot):
        output = self.command(label, self.pair_command(mode, journal)).splitlines()
        expected = [f"VERIFIED {proof.APP_PINS[s]['sequence']} {proof.APP_PINS[s]['commit']} {proof.APP_PINS[s]['portable_sha256']}"
                    for s in ("A", "B")]
        expected.append(f"SELECTED {slot} {proof.APP_PINS[slot]['portable_sha256']}")
        proof.exact(output, expected, "authenticated selection")
        self.save_state(label, journal)

    def selected(self, label, journal, slot, capture=None):
        command = self.pair_command("launch-selected", journal)
        child = None
        with subprocess.Popen([str(a) for a in command], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=self.env()) as manager:
            lines = Lines(manager.stdout)
            try:
                for name in ("A", "B"):
                    pin = proof.APP_PINS[name]
                    proof.require(lines.next() == f"VERIFIED {pin['sequence']} {pin['commit']} {pin['portable_sha256']}",
                                  "selected package identity differs")
                proof.require(lines.next() == f"SELECTED {slot} {proof.APP_PINS[slot]['portable_sha256']}",
                              "native helper selected another package")
                started = lines.next().split()
                proof.require(len(started) == 2 and started[0] == "STARTED" and started[1].isdigit(), "selected PID missing")
                child = self.Owned(int(started[1]), self.slots[slot] / "Pianino_Studio.exe")
                view = self.View(child)
                view.wait(view.locate, label + " main window")
                view.library()
                view.wait(lambda: view.metric(190) == 1 and view.metric(191) == 1, label + " actual library")
                self.observe(label + "-library", view, slot, capture)
                self.save_state(label + "-waiting", journal)
                proof.require(len(lines.records) == 4, "accepted relaunch emitted a new acknowledgement")
                view.close()
                proof.require(lines.next() == "EXIT 0" and manager.wait(timeout=8) == 0, "selected application did not close cleanly")
                stderr = manager.stderr.read(8193)
                proof.require(not stderr, "selected launcher diagnostic")
                self.record["trials"].append(dict(label=label, slot=slot, mode="launch-selected", pid=child.pid,
                    argv=[str(a) for a in command],
                    helper_pid=manager.pid, image_sha256=proof.digest(child.image.read_bytes()),
                    terminal="PreviouslyAccepted", child_exit_code=0, helper_exit_code=0,
                    idle_before_action_ns=0, foreign_stdin_sha256=None, application_ci_mode=True,
                    metrics_observed=True, stdout=self.file(f"raw/{label}.stdout", lines.finish()),
                    stderr=self.file(f"raw/{label}.stderr", stderr)))
                self.record["clean_exits"].append(dict(label=label, slot=slot, pid=child.pid, code=0))
            finally:
                self.finish_owned(label, manager, child, lines, journal, sys.exc_info()[1])
        self.save_state(label + "-finished", journal)

    def recover(self, label, journal, expected):
        value = self.command(label, self.trial_command("recover", journal)).splitlines()
        proof.exact(value, [proof.verified_line("B"), expected], "recovery route")

    def crash(self, phase):
        journal = self.work / ("Crash-" + phase)
        journal.mkdir()
        command = self.trial_command("first", journal, helper=self.args.fault_helper)
        child = None
        with subprocess.Popen([str(a) for a in command], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=self.env(PN_CURRENT_STOP=phase)) as manager:
            lines = Lines(manager.stdout)
            try:
                proof.require(lines.next() == proof.verified_line("B"), "fault package identity differs")
                started = None
                if phase == "resumed":
                    started = lines.next().split()
                    proof.require(len(started) == 2 and started[0] == "STARTED", "resumed child missing")
                paused = lines.next().split()
                proof.require(len(paused) == 3 and paused[:2] == ["PAUSED", phase] and paused[2].isdigit(),
                              "fault helper did not reach its actual process boundary")
                pid = int(paused[2])
                if started:
                    proof.require(started[1] == paused[2], "fault child identity changed")
                child = self.Owned(pid, self.slots["B"] / "Pianino_Studio.exe")
                proof.require(child.poll() is None, "fault child already exited")
                if phase == "resumed":
                    view = self.View(child)
                    view.wait(view.locate, "resumed child before helper interruption")
                    self.observe("crash-resumed-home", view, "B")
                self.save_state("crash-" + phase + "-pending", journal)
                interrupted_at = time.monotonic_ns()
                manager.kill()
                manager.wait(timeout=5)
                code = child.wait(timeout=5)
                elapsed = time.monotonic_ns() - interrupted_at
                proof.require(manager.returncode != 0, "fault helper was not interrupted")
                self.record["helper_crashes"].append(dict(phase=phase, helper_pid=manager.pid, child_pid=pid,
                    argv=[str(a) for a in command],
                    helper_exit_code=manager.returncode, child_exit_code=code, child_signalled=True,
                    child_alive_before_helper_loss=True, child_exit_observed_ns=elapsed,
                    image_sha256=proof.digest(child.image.read_bytes()),
                    stdout=self.file(f"raw/crash-{phase}.stdout", lines.finish()),
                    stderr=self.file(f"raw/crash-{phase}.stderr", manager.stderr.read(8193))))
            finally:
                self.finish_owned("crash-" + phase, manager, child, lines, journal, sys.exc_info()[1])
        expected = "Trial" if phase == "prepid" else "RetryManually"
        self.recover("crash-" + phase + "-recover", journal, expected)
        self.save_state("crash-" + phase + "-recovered", journal)
        self.recover("crash-" + phase + "-recover-again", journal, expected)
        if phase in ("prepid", "resumed"):
            self.trial("crash-" + phase + "-retry", journal, "B",
                       mode="first" if phase == "prepid" else "manual-retry")
        self.save_profile("crash-" + phase)

    def run(self):
        self.verifier()
        self.full_start()
        self.ordinary()
        main = self.work / "Install-history"
        main.mkdir()
        self.trial("previous-trial", main, "A")
        self.pair("initial-selection", "select", main, "A")
        response = self.trial("update-trial", main, "B", delayed=True, capture=proof.FRAME_NAMES[1])
        self.pair("candidate-selection", "select", main, "B")
        self.selected("selected-candidate", main, "B")
        self.pair("manual-rollback", "rollback", main, "A")
        self.selected("rollback", main, "A", proof.FRAME_NAMES[2])
        self.pair("rollback-retained", "select", main, "A")
        self.save_profile("updated-and-rolled-back")
        failures = self.work / "Early-exits"
        failures.mkdir()
        self.trial("failures-previous", failures, "A")
        self.trial("early-exit-first", failures, "B", acknowledge=False, terminal="RetryManually", replay=response)
        self.recover("early-exit-first-recover", failures, "RetryManually")
        self.command("automatic-retry-refused", self.trial_command("first", failures), 3)
        self.trial("early-exit-manual-retry", failures, "B", mode="manual-retry",
                   acknowledge=False, terminal="Previous", replay=response)
        self.recover("two-exits-recover", failures, "Previous")
        self.command("third-trial-refused", self.trial_command("manual-retry", failures), 3)
        self.pair("two-exits-selection", "select", failures, "A")
        self.selected("automatic-fallback", failures, "A")
        self.save_profile("two-exits")
        for kind, relative in (("index", proof.PROFILE + "/Music/music.pnlib"),
                               ("keys", proof.PROFILE + "/shortcuts.v1")):
            journal = self.work / ("Damaged-" + kind)
            journal.mkdir()
            path = self.profile / relative
            original = path.read_bytes()
            path.write_bytes(original[:-1])
            try:
                self.trial("bad-" + kind, journal, "B", acknowledge=False,
                           terminal="RetryManually", corrupted=kind)
                proof.require(path.read_bytes() == original[:-1], "application overwrote damaged profile data")
            finally:
                path.write_bytes(original)
        self.save_profile("damaged-state-refused")
        for phase in ("prepid", "recorded", "resumed"):
            self.crash(phase)
        self.save_profile("finished")
        for slot, role in (("A", "previous_full"), ("B", "full")):
            expected = self.packages[role].portable
            proof.require(self.portables[slot].read_bytes() == expected.raw, "original Portable changed")
            proof.retained_files(self.slots[slot], expected.files, expected.schema)
        self.record["packages_unchanged"] = True
        self.record["passed"] = True
        return self.record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("previous-full", "full", "update", "signatures", "helper", "ordinary-helper",
                 "verifier", "fault-helper", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--application-pins", type=Path)
    args = parser.parse_args()
    proof.identity(args.commit, 40)
    if args.application_pins is not None:
        proof.configure_application_pins(args.application_pins, args.commit)
    proof.require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=proof.ROOT).decode().strip() == args.commit,
                  "native proof checkout differs from the requested source")
    for name in ("previous_full", "full", "update", "signatures", "helper", "ordinary_helper", "verifier", "fault_helper", "output"):
        setattr(args, name, getattr(args, name).resolve())
    controller = NativeProof(args)
    try:
        record = controller.run()
        record["helpers"] = {}
        for name, attribute, cfg in (("normal", "ordinary_helper", []),
                                      ("instrumented", "helper", ["current_native_proof"]),
                                      ("fault", "fault_helper", ["current_native_proof", "current_trial_fault"]),
                                      ("verifier", "verifier", [])):
            path = getattr(args, attribute)
            raw = path.read_bytes()
            proof.require(raw.startswith(b"MZ") and 1000 < len(raw) < 32 * 1024 * 1024, "helper is not a bounded native PE")
            record["helpers"][name] = dict(file=path.name, bytes=len(raw), sha256=proof.digest(raw), cfg=cfg)
        compiler = args.helper.parent / "rustc.txt"
        record["compiler"] = controller.file("rust-candidate-rustc.txt", compiler.read_bytes())
        record["source_manifest"] = []
        for name in proof.SOURCE_FILES:
            raw = (proof.ROOT / name).read_bytes()
            frozen = subprocess.check_output(["git", "show", args.commit + ":" + name], cwd=proof.ROOT)
            proof.require(raw == frozen, "source changed after checkout: " + name)
            record["source_manifest"].append(dict(path=name, **controller.file("source/" + name, raw)))
        target = args.output / "rust-candidate-check.json"
        write_json(target, record)
        summary = proof.verify(target, dict(previous_full=args.previous_full, full=args.full, update=args.update), args.commit)
        write_json(args.output / "rust-candidate-summary.json", summary)
        print("RUST_CANDIDATE_NATIVE_PASS " + json.dumps(summary, ensure_ascii=False, sort_keys=True), flush=True)
    except BaseException as error:
        failure = dict(controller.record, passed=False, failure=str(error), failure_type=type(error).__name__)
        write_json(args.output / "rust-candidate-failure.json", failure)
        raise
    finally:
        # Only our new, bounded synthetic work directory, after child cleanup.
        # Preserve all exported raw evidence; do not upload duplicate binaries.
        primary = sys.exc_info()[1]
        try:
            shutil.rmtree(controller.work)
        except Exception as error:
            if primary is None:
                raise
            diagnostic = dict(primary_type=type(primary).__name__, primary_error=str(primary),
                              cleanup_type=type(error).__name__, cleanup_error=str(error))
            try:
                write_json(args.output / "rust-candidate-cleanup-failure.json", diagnostic)
            except Exception as write_error:
                print("Could not save cleanup diagnostic: " + str(write_error), file=sys.stderr)


if __name__ == "__main__":
    main()
