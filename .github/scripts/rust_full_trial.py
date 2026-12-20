"""Actual owned Windows Full installation with exact previously tested apps.

The only source-built executables are the ordinary Setup and its explicitly
internal-test counterpart. All Studio/companion bytes come unchanged from two
successful independently pinned Portable artifacts. No personal music is used.
"""
import argparse
import io
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile

import rust_candidate_trial as native
import rust_setup_trial as wizard_tools
import rust_setup_uia
import rust_full_receipt as proof
import rust_full_capture

sys.path.insert(0, str(proof.ROOT / "Release3187Package"))
import full_distribution as full
import rust_candidate as candidate
import current_delivery as delivery


def wizard_editable(view):
    # HWND/control creation precedes the asynchronous initial store refresh.
    # Empty BODY can coexist briefly with enabled controls before start().
    return bool(view.text(302)) and not view.enabled(207) and all(
        view.enabled(control) for control in (101, 102, 103, 202))


def ordered_paths(root, paths):
    # WindowsPath ordering folds case; the portable evidence contract uses
    # exact, case-sensitive POSIX relative names on both operating systems.
    return sorted(paths, key=lambda path: path.relative_to(root).as_posix())


class FullProof:
    def __init__(self, args):
        proof.require(sys.platform == "win32", "actual native Full proof requires Windows")
        self.args, self.output = args, args.output.absolute()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "new owned proof directories required")
        self.output.mkdir(parents=True)
        self.work.mkdir()
        self.document, self.packages = proof.inputs(args.pins, {"A": args.a_zip, "B": args.b_zip})
        self.pins = proof.pins_value(self.document)
        self.signature_meta, self.anchor = proof.signatures(args.signatures, self.document, self.packages, args.commit)
        shutil.copytree(args.signatures, self.output / "signatures")
        self.record = dict(schema=proof.SCHEMA, proof_commit=args.commit, passed=False, **proof.FLAGS,
            source_manifest=[], inputs={}, artifacts={}, helpers={}, compile=[], trials=[], profiles=[],
            initial_logs=[], states=[], retained=[], ui=[], confirmations=[], wizard_captures=[], captures=[],
            uia=dict(commands=[]), music=dict(commands=[], observations=[], listings=[]))
        self.record["pins"] = self.file("pins.json", args.pins.read_bytes())
        self.record["fixture"] = self.file("inputs/full-fixture.json", (args.input / "full-fixture.json").read_bytes())
        for slot in "AB":
            self.record["inputs"][slot] = self.file(f"inputs/portable-{slot}.zip", self.packages[slot].raw)
            path = args.input / f"artifact-{slot}.json"
            proof.artifact_origin(proof.common.parse_json(path.read_bytes()), self.pins[slot], args.commit)
            self.record["artifacts"][slot] = self.file(f"inputs/artifact-{slot}.json", path.read_bytes())
        self.env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("PIANINO_", "PN_CURRENT_"))}
        self.wizards, self.owned = [], []
        self.roots = {name: self.work / ("Install-" + name) for name in ("new", "existing", "update", "race", "ordinary")}
        self.profiles = {name: self.work / ("Profile-" + name) for name in self.roots}
        for name, root in self.profiles.items():
            files = proof.setup.fixture_files() if name == "existing" else proof.SENTINELS
            for relative, data in files.items():
                native.write_new(root / relative, data)
        self.Wizard = wizard_tools.wizard_type()
        self.Owned, self.View, _ = native.windows_api()

    def file(self, name, raw):
        path = self.output / name
        if path.exists():
            proof.exact(path.read_bytes(), raw, "same retained evidence identity")
        else:
            native.write_new(path, raw)
        return dict(file=name, bytes=len(raw), sha256=proof.digest(raw))

    def blob(self, raw):
        return self.file("blobs/" + proof.digest(raw), raw)

    def snapshot(self, root, *, large=False, ignore=()):
        if not root.exists():
            return []
        rows = []
        for path in ordered_paths(root, root.rglob("*")):
            meta = path.lstat()
            proof.require(not path.is_symlink() and not getattr(meta, "st_file_attributes", 0) & 0x400,
                          "actual retained directory is redirected")
            if path.is_dir():
                continue
            relative = path.relative_to(root).as_posix()
            if relative in ignore:
                continue
            proof.require(path.is_file() and meta.st_size <= (128 << 20 if large else 2 << 20), "bounded actual snapshot")
            rows.append(dict(path=relative, **self.blob(path.read_bytes())))
        proof.require(len(rows) <= (128 if large else 32), "bounded actual snapshot count")
        return rows

    def profile(self, name, stage):
        self.record["profiles"].append(dict(stage=stage, files=self.snapshot(self.profiles[name])))

    def source_snapshot(self):
        # Read the exact commit, then compare it with the compilation checkout.
        result = subprocess.run(["git", "archive", "--format=tar", self.args.commit, "--", *proof.sources()],
            cwd=proof.ROOT, capture_output=True, timeout=60)
        proof.require(result.returncode == 0 and not result.stderr and len(result.stdout) <= 32 << 20,
                      "source-bound helper snapshot failed")
        with tarfile.open(fileobj=io.BytesIO(result.stdout), mode="r:") as archive:
            members = {row.name: row for row in archive.getmembers() if row.isfile()}
            proof.exact(set(members), set(proof.sources()), "exact helper source closure from committed Git")
            for name in proof.sources():
                raw = archive.extractfile(members[name]).read()
                proof.exact(raw, (proof.ROOT / name).read_bytes(), "checkout differs from exact source commit")
                self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, raw)))

    def compile(self):
        directory = self.work / "helpers"
        directory.mkdir()
        compiler = subprocess.run(["rustc", "-Vv"], cwd=proof.ROOT / "rust", capture_output=True, timeout=60)
        proof.exact(compiler.returncode, 0, "native pinned compiler")
        proof.setup.compiler(compiler.stdout)
        self.record["compiler"] = self.file("helpers/rustc.txt", compiler.stdout)
        for role in ("ordinary", "internal"):
            cfg = ["current_setup"] + (["current_setup_test", "current_native_proof"] if role == "internal" else [])
            executable = directory / f"Pianino_Setup_{role}.exe"
            argv = ["rustc", "--edition=2024", "-Dwarnings", "-Copt-level=2"]
            for flag in cfg:
                argv.extend(["--cfg", flag])
            argv.extend(["../Release3187Upgrade/Current/supervisor.rs", "-o", str(executable)])
            environment = dict(self.env)
            if role == "internal":
                environment["PN_CURRENT_ANCHOR"] = self.anchor
            result = subprocess.run(argv, cwd=proof.ROOT / "rust", env=environment, capture_output=True, timeout=180)
            row = dict(role=role, cfg=cfg, argv=argv, exit_code=result.returncode,
                anchor=self.anchor if role == "internal" else None,
                log=self.file(f"helpers/compile-{role}.log", result.stdout + result.stderr))
            self.record["compile"].append(row)
            proof.exact(result.returncode, 0, "native Setup compilation " + role)
            self.record["helpers"][role] = self.file(f"helpers/Pianino_Setup_{role}.exe", executable.read_bytes())
            setattr(self, role, executable)
        test = directory / "FullTests.exe"
        argv = ["rustc", "--edition=2024", "-Dwarnings", "--test", "--cfg", "current_setup", "--cfg",
                "current_setup_test", "../Release3187Upgrade/Current/supervisor.rs", "-o", str(test)]
        compiled = subprocess.run(argv, cwd=proof.ROOT / "rust", env=dict(self.env, PN_CURRENT_ANCHOR=self.anchor),
            capture_output=True, timeout=180)
        self.record["native_tests"] = dict(compile_exit_code=compiled.returncode,
            compile_log=self.file("helpers/compile-tests.log", compiled.stdout + compiled.stderr), runs=[])
        proof.exact(compiled.returncode, 0, "native Full contract test compilation")
        for index, name in enumerate(proof.INITIAL_TESTS):
            result = subprocess.run([str(test), name, "--exact", "--nocapture", "--test-threads=1"],
                env=self.env, capture_output=True, timeout=30)
            self.record["native_tests"]["runs"].append(dict(name=name, exit_code=result.returncode,
                stdout=self.file(f"helpers/initial-{index}.stdout", result.stdout), stderr=self.file(f"helpers/initial-{index}.stderr", result.stderr)))
            proof.exact(result.returncode, 0, "actual initial contract native test")

    def package(self):
        kit = self.work / "ordinary-kit"
        kit.mkdir()
        meta = dict(schema="pianino.rust-setup.kit.v1", setup_commit=self.args.commit,
            channel_configured=False, publisher_signature_verified=False, public_release=False,
            payload_included=False, runtime_trust_override=False)
        content = {full.SETUP: self.ordinary.read_bytes(), "README_RU.md": (proof.ROOT / "Release3187Upgrade/Current/SETUP_RU.md").read_bytes(),
                   "build.json": proof.contract.json_bytes(meta)}
        content["SHA256SUMS.txt"] = "".join(f"{proof.digest(content[name])}  {name}\n"
            for name in (full.SETUP, "README_RU.md", "build.json")).encode()
        for name, data in content.items():
            native.write_new(kit / name, data)
        a, b = (self.packages[slot] for slot in "AB")
        software = candidate.candidate_bytes(b, "full", self.pins["B"]["sequence"])
        update = candidate.candidate_bytes(b, "update", self.pins["B"]["sequence"], a, self.pins["A"]["sequence"])
        self.record["software_full"] = self.file("software/full.candidate.zip", software)
        self.record["software_update"] = self.file("software/update.candidate.zip", update)
        source = self.output / self.record["software_full"]["file"]
        package_path = self.output / "Pianino_Studio_Full_FIXTURE_UNCONFIGURED.zip"
        self.record["packaging_receipt"] = full.create(source, proof.digest(software), b.source_commit, kit,
            proof.digest(content[full.SETUP]), self.args.commit, self.args.input / "resources/current-bundle", package_path)
        raw = package_path.read_bytes()
        self.record["full"] = dict(file=package_path.name, bytes=len(raw), sha256=proof.digest(raw))
        repeated = self.work / "Full-repeated.zip"
        full.create(source, proof.digest(software), b.source_commit, kit, proof.digest(content[full.SETUP]),
            self.args.commit, self.args.input / "resources/current-bundle", repeated)
        proof.exact(repeated.read_bytes(), raw, "second deterministic Full creation")
        self.record["deterministic_repeat"] = dict(bytes=repeated.stat().st_size, sha256=proof.digest(repeated.read_bytes()))
        self.full_files, self.summary = proof.full_archive(raw, b, content[full.SETUP], self.args.commit)
        self.original = self.work / "Full-original"
        self.signed_full = self.work / "Full-internal-test-only"
        for root in (self.original, self.signed_full):
            for name, data in self.full_files.items():
                native.write_new(root / name, data)
        self.signed_sources = {"B": self.signed_full / "portable.zip", "A": self.work / "previous/portable.zip"}
        native.write_new(self.signed_sources["A"], a.raw)
        for slot in "AB":
            for suffix, name in ((".key", "setup-public.bin"), (".pnup4", f"setup-{slot}.manifest"), (".sig", f"setup-{slot}.sig")):
                native.write_new(Path(str(self.signed_sources[slot]) + suffix), (self.args.signatures / name).read_bytes())

    def copy_route(self):
        worker_dir = self.work / "exact-copy-companion"
        worker = worker_dir / "pianino-profile.exe"
        native.write_new(worker, self.packages["B"].files["pianino-profile.exe"])
        native.write_new(worker_dir / "build.json", self.packages["B"].files["build.json"])
        destination = self.work / "Copied-current"
        rows = {}
        for label, argv in (("preview", ["--preview-current-bundle", str(self.original)]),
            ("copy", ["--import-current-bundle", str(self.original), str(destination), self.summary["manifest_sha256"]])):
            result = subprocess.run([str(worker), *argv], env=self.env, stdin=subprocess.DEVNULL,
                capture_output=True, timeout=60)
            rows[label] = dict(exit_code=result.returncode, stdout=self.file(f"copy/{label}.stdout", result.stdout),
                stderr=self.file(f"copy/{label}.stderr", result.stderr))
            proof.exact(result.returncode, 0, "existing current-collection entry reads new Full")
        rows["files"] = self.snapshot(destination)
        self.record["copy_route"] = rows

    def ui(self, label, wizard, *, dialog=None, capture=False):
        self.uia.call(label + "_bind", "bind-dialog" if dialog else "bind", hwnd=dialog or wizard.hwnd,
            pid=wizard.process.pid, **({"owner": wizard.hwnd} if dialog else {}))
        geometry = wizard.geometry(dialog or wizard.hwnd, bool(dialog))
        self.uia.call(label + "_snapshot", "snapshot", ids=["6", "7"] if dialog else ["101", "102", "103", "203", "302"])
        self.record["ui"].append(dict(label=label, geometry=geometry, dialog=bool(dialog),
            status="" if dialog else wizard.text(302), apply_enabled=False if dialog else wizard.enabled(203)))
        if capture:
            image = wizard.capture(self.output / (label + ".png"), dialog or wizard.hwnd, bool(dialog))
            self.record["wizard_captures"].append(dict(label=label, dialog=bool(dialog), **image))

    def wizard(self, name, *, ordinary=False):
        executable = self.original / full.SETUP if ordinary else self.internal
        view = self.Wizard(executable, dict(self.env, LOCALAPPDATA=str(self.profiles[name])),
            None if ordinary else self.roots[name])
        self.wizards.append(view)
        view.full_case = name
        view.wait(lambda: wizard_editable(view), "initial setup refresh and editable fields")
        self.uia.call(name + "_edit_bind", "bind", hwnd=view.hwnd, pid=view.process.pid)
        if ordinary:
            proof.require(Path(view.text(101)).resolve() == (self.original / proof.SELECTOR).resolve(),
                          "ordinary Full did not prefill its sibling selector")
            self.record["ordinary_autoselected"] = view.text(101)
        self.uia.call(name + "_root", "set-value", id="102", value=str(self.roots[name]))
        self.uia.call(name + "_profile", "set-value", id="103", value=str(self.profiles[name]))
        return view

    def plan(self, label, view, source):
        self.uia.call(label + "_source_bind", "bind", hwnd=view.hwnd, pid=view.process.pid)
        self.uia.call(label + "_source", "set-value", id="101", value=str(source))
        self.uia.call(label + "_review", "invoke", id="202")
        view.wait(lambda: view.enabled(203) or "План не разрешён" in view.text(302), "actual reviewed Full plan", 40)
        proof.require(view.enabled(203), "actual plan refused: " + view.text(302))
        self.ui(label + "-plan", view, capture=label in ("new", "existing"))

    def confirm(self, label, view, yes=True):
        def inspect(dialog):
            self.ui(label + "-confirmation", view, dialog=dialog)
            self.record["confirmations"].append(dict(label=label, manager_pid=view.process.pid,
                dialog_pid=view.process.pid, dialog_hwnd=int(dialog), choice="yes" if yes else "no"))
            self.uia.call(label + "_choice", "invoke", id="6" if yes else "7")
            return True
        view.confirm(203, "Подтверждение плана", yes=yes, inspect=inspect)

    def started(self, view, root, mode, before):
        result = []
        def ready():
            logs = set((root / "logs").glob("*-" + mode + ".log")) - before
            proof.require(len(logs) <= 1, "only one helper may start per action")
            if not logs:
                proof.require("Действие не завершено" not in view.text(302), view.text(302))
                return False
            path = next(iter(logs))
            raw = path.read_bytes()
            proof.require(len(raw) <= 16384, "bounded actual helper log")
            header = re.match(rb"PNSETUP-COMMAND1 ([a-z-]+) ([1-9][0-9]*)\n", raw)
            child = re.search(rb"(?:\A|\n)STARTED ([1-9][0-9]*)\n", raw)
            if not header or not child:
                return False
            proof.exact(header[1].decode(), mode, "actual helper mode")
            result.extend([path, int(header[2]), int(child[1])])
            return True
        view.wait(ready, "actual owned Studio start", 150)
        return result

    def run_trial(self, label, name, slot, mode, count, view, before, scenario=None):
        root, package = self.roots[name], self.packages[slot]
        log, helper_pid, pid = self.started(view, root, mode, before)
        helper = self.Owned(helper_pid, view.executable)
        child = self.Owned(pid, root / "releases" / package.sha256 / "Pianino_Studio.exe")
        self.owned.extend([helper, child])
        app = self.View(child)
        app.wait(app.locate, "actual Studio home")
        home = dict(pid=pid, client=app.geometry()["client"], **app.observe())
        early = self.file(f"trials/{label}-before-library.log", log.read_bytes())
        proof.require(b"PNREADY1 " not in log.read_bytes(), "home alone must not synthesize Ready")
        app.library()
        app.wait(lambda: app.metric(190) == 1 and app.metric(191) == count, "actual first profile song count")
        library = dict(pid=pid, client=app.geometry()["client"], **app.observe())
        if label == "new":
            image = app.capture(self.output / "new-initial-library.png", "library-selected-one")
            image["bytes"] = (self.output / image["file"]).stat().st_size
            self.record["captures"].append(dict(label=label, pid=pid, **image))
        if mode != "launch-installed":
            view.wait(lambda: b"ACCEPTED\n" in log.read_bytes(), "actual child PNREADY1 acknowledgement", 40)
        if scenario is not None:
            scenario(app)
        app.close()
        proof.exact(helper.wait(timeout=10), 0, "owned helper completed")
        view.finish()
        self.record["trials"].append(dict(label=label, root=name, manager=view.full_case,
            slot=slot, mode=mode, pid=pid, helper_pid=helper_pid,
            manager_pid=view.process.pid, helper_exit_code=helper.poll(), child_exit_code=child.poll(),
            image_sha256=proof.digest(child.image.read_bytes()), helper_image_sha256=proof.digest(helper.image.read_bytes()), home=home, library=library,
            before_library=early, log=self.file(f"trials/{label}.log", log.read_bytes())))
        helper.dispose(); child.dispose()

    def music_action(self, app, label, *, point=None, key=None):
        proof.require((point is None) != (key is None), "one actual native action required")
        proof.exact(app.geometry()["client"], [960, 600], "actual music action geometry")
        if point is not None:
            x, y = point
            replies = [app.message(app.hwnd, 0x201, 1, (y << 16) | x),
                       app.message(app.hwnd, 0x202, 0, (y << 16) | x)]
            action = dict(kind="click", point=list(point))
        else:
            replies = [app.message(app.hwnd, 0x100, key, 1),
                       app.message(app.hwnd, 0x101, key, (1 << 31) | (1 << 30) | 1)]
            action = dict(kind="key", key=key)
        commands = self.record["music"]["commands"]
        commands.append(dict(ordinal=len(commands) + 1, label=label, pid=app.process.pid,
            hwnd=int(app.hwnd), client=[960, 600], replies=replies, **action))

    def music_observe(self, app, step, *, capture=False, marked=False):
        values = {str(key): app.metric(key) for key in proof.music.METRICS}
        self.record["music"]["observations"].append(dict(step=step, pid=app.process.pid, hwnd=int(app.hwnd),
            client=app.geometry()["client"], after_command=len(self.record["music"]["commands"]), values=values))
        if capture:
            import recognition_window as win
            native.capture_tools._owner(app, win)
            before = native.capture_tools._geometry(app, win)
            path = self.output / (step + ".png")
            image = rust_full_capture.capture(app, win, path, marked)
            proof.exact(native.capture_tools._geometry(app, win), before, "saved-trash capture geometry changed")
            native.capture_tools._owner(app, win)
            checked = proof.music.png(path.read_bytes(), marked)
            for key in ("colors", "palette", "regions"):
                proof.exact(image[key], checked[key], "independent saved-trash raster " + key)
            self.record["captures"].append(dict(label=step, pid=app.process.pid, hwnd=int(app.hwnd),
                bytes=path.stat().st_size, scene="saved-trash", marked=marked, **{**image, **checked}))

    def music_ready(self, app, tab=0, count=2):
        app.wait(lambda: app.metric(600) == 1 and app.metric(601) == tab and app.metric(602) == 2
                 and app.metric(604) == count and app.metric(618) == 1, "actual saved music origin ready")
        proof.exact(app.metric(603), 0, "saved music origin read failed")

    def restore_music(self, app, repeat=False):
        prefix = "r2" if repeat else "r1"
        act = lambda label, **args: self.music_action(app, prefix + "-" + label, **args)
        obs = lambda step, **args: self.music_observe(app, prefix + "-" + step, **args)
        act("actions", point=(800, 130))
        act("saved", point=(640, 130))
        self.music_ready(app)
        obs("reopened-b" if repeat else "trash-initial")
        if repeat:
            self.profile("new", "new-reopened")
            act("read-last", key=0x23)
            obs("reopened-c", capture=True)
        act("queue", point=(300, 94))
        self.music_ready(app, 1, 1)
        obs("queue-inactive")
        act("trash", point=(100, 94))
        self.music_ready(app)
        act("first", key=0x24)
        act("mark-first", key=32)
        obs("selected-b")
        act("last", key=0x23)
        act("mark-last", key=32)
        obs("selected-both")
        act("plan-repeat" if repeat else "plan-cancel", point=(800, 552))
        app.wait(lambda: app.metric(602) == 4 and app.metric(619) == 1, "explicit two-ID restore review")
        obs("confirm-repeat" if repeat else "confirm-cancel", capture=True, marked=True)
        if not repeat:
            self.profile("new", "new-before-cancel")
            act("cancel", key=27)
            self.music_ready(app)
            obs("cancelled")
            self.profile("new", "new-cancelled")
            act("plan-restore", point=(800, 552))
            app.wait(lambda: app.metric(602) == 4 and app.metric(619) == 1, "review after cancellation")
            obs("confirm-restore")
        act("confirm", key=13)
        app.wait(lambda: app.metric(602) == 2 and app.metric(621) == 1 and app.metric(620) == 0,
                 "explicit native restoration completed")
        proof.exact(app.metric(603), 0, "native restoration error")
        obs("retry-completed" if repeat else "restored")
        if not repeat:
            act("read-first", key=0x24)
            obs("restored-b")
            act("read-last", key=0x23)
            obs("restored-c", capture=True)
        act("back", key=27)
        app.wait(lambda: app.metric(600) == 0 and app.metric(191) == 3, "restored library has three active rows")

    def music_list(self, stage):
        worker = self.roots["new"] / "releases" / self.packages["B"].sha256 / "pianino-profile.exe"
        argv = [str(worker), "--list-music-trash", str(self.profiles["new"])]
        result = subprocess.run(argv, env=self.env, stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
        proof.exact(result.returncode, 0, "installed companion reads embedded music origin")
        self.record["music"]["listings"].append(dict(stage=stage, argv=argv,
            image_sha256=proof.digest(worker.read_bytes()), exit_code=result.returncode,
            stdout=self.file("music/" + stage + ".stdout", result.stdout),
            stderr=self.file("music/" + stage + ".stderr", result.stderr)))

    def music_reopens(self):
        self.music_list("initial")
        for repeat, label, count, stage in ((False, "reopen-restore", 1, "new-restored"),
                                         (True, "reopen-restored", 3, "new-retried")):
            root = self.roots["new"]
            before = set((root / "logs").glob("*-launch-installed.log"))
            view = self.Wizard(root / "Pianino_Studio_Setup.exe",
                               dict(self.env, LOCALAPPDATA=str(self.profiles["new"])))
            view.full_case = label
            self.wizards.append(view)
            self.run_trial(label, "new", "B", "launch-installed", count, view, before,
                           lambda app: self.restore_music(app, repeat))
            view.close()
            self.profile("new", stage)
            self.music_list("retried" if repeat else "restored")

    def run(self):
        self.source_snapshot()
        self.compile()
        self.package()
        self.copy_route()
        self.uia = rust_setup_uia.Client(self.output, self.record["uia"])
        self.profile("ordinary", "ordinary-before")
        view = self.wizard("ordinary", ordinary=True)
        self.uia.call("ordinary_review", "invoke", id="202")
        view.wait(lambda: "Доверенный издатель не задан" in view.text(302), "ordinary Full remains unconfigured")
        self.ui("ordinary-refused", view, capture=True)
        self.record["ordinary_installation_exists"] = self.roots["ordinary"].exists()
        proof.require(not self.roots["ordinary"].exists() and not view.enabled(203), "ordinary test authority leaked")
        view.close()
        self.profile("ordinary", "ordinary-after")

        for name, count in (("new", 1), ("existing", 1)):
            self.profile(name, name + "-before")
            view = self.wizard(name)
            self.plan(name, view, self.signed_full / proof.SELECTOR)
            if name == "new":
                self.confirm("new-cancel", view, False)
                self.record["cancelled_installation_exists"] = self.roots[name].exists()
                proof.require(not self.roots[name].exists(), "cancelled native confirmation changed installation")
            before = set((self.roots[name] / "logs").glob("*-first.log"))
            self.confirm(name, view)
            self.run_trial(name, name, "B", "first", count, view, before)
            view.close()
            self.profile(name, name + "-after")
            if name == "new":
                self.music_reopens()

        self.profile("update", "update-before")
        view = self.wizard("update")
        for slot, mode in (("A", "first"), ("B", "install-first")):
            label = "update-" + slot
            # B is the exact Portable next to Full resources, selected as an
            # ordinary software update. Those resources must not seed Music.
            self.plan(label, view, self.signed_sources[slot])
            before = set((self.roots["update"] / "logs").glob("*-" + mode + ".log"))
            self.confirm(label, view)
            self.run_trial(label, "update", slot, mode, 0, view, before)
            self.profile("update", "update-after-" + slot)
        view.close()

        self.profile("race", "race-before")
        view = self.wizard("race")
        self.plan("race", view, self.signed_full / proof.SELECTOR)
        native.write_new(self.profiles["race"] / proof.RACE_FILE, proof.RACE_BYTES)
        self.confirm("race", view)
        view.wait(lambda: "Действие не завершено" in view.text(302), "changed target refuses seed", 40)
        self.ui("race-failed", view, capture=True)
        self.record["race_studio_logs"] = [p.name for p in (self.roots["race"] / "logs").glob("*-first.log")]
        view.close()
        self.profile("race", "race-after")
        for name in ("new", "existing", "update", "race"):
            root = self.roots[name]
            logs = [dict(path=path.name, **self.file(f"initial/{name}/{path.name}", path.read_bytes()))
                    for path in sorted((root / "logs").glob("*-initial-music.log"))]
            self.record["initial_logs"].append(dict(root=name, files=logs))
            self.record["states"].append(dict(root=name, files=self.snapshot(root / "state", ignore=("selection.lock",))))
            slots = "AB" if name == "update" else "B"
            self.record["retained"].append(dict(root=name,
                profile_path=str(self.profiles[name]),
                intent=self.blob((root / "setup.intent").read_bytes()),
                identity=self.blob((root / "setup.identity").read_bytes()),
                launcher=self.blob((root / "Pianino_Studio_Setup.exe").read_bytes()),
                releases={slot: self.snapshot(root / "releases" / self.packages[slot].sha256, large=True) for slot in slots},
                packages={slot: [dict(path=filename, **self.blob((root / "packages" / self.packages[slot].sha256 / filename).read_bytes()))
                    for filename in ("portable.zip", "portable.zip.key", "portable.zip.pnup4", "portable.zip.sig")] for slot in slots},
                resources=self.snapshot(root / "packages" / self.packages["B"].sha256 / "initial-music")))
        self.record["wizard_exits"] = [dict(root=view.full_case, pid=view.process.pid, exit_code=view.process.poll()) for view in self.wizards]
        self.uia.finish()
        self.record["passed"] = True
        proof.verify_document(self.output, self.record, self.args.commit)
        native.write_json(self.output / "rust-full-native.json", self.record)

    def cleanup(self):
        if hasattr(self, "uia") and self.uia.process.poll() is None:
            self.uia.cleanup()
        for view in self.wizards:
            if view.process.poll() is None:
                view.process.kill()
                view.process.wait(timeout=10)
        for process in self.owned:
            if process.handle:
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=10)
                process.dispose()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "a-zip", "b-zip", "input", "signatures", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    run = FullProof(args)
    try:
        run.run()
    except BaseException as error:
        run.record.update(passed=False, error=dict(type=type(error).__name__, message=str(error)))
        native.write_json(run.output / "rust-full-failed.json", run.record)
        raise
    finally:
        run.cleanup()


if __name__ == "__main__":
    main()
