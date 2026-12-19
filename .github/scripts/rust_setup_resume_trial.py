"""Eight bounded native resume scenarios using the already signed D/E inputs."""
import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

import rust_candidate_trial as native
import rust_setup_trial as local
import rust_setup_resume_receipt as proof


class Fixture:
    def __init__(self, files):
        self.files, self.rows, self.lock = files, [], threading.Lock()
        self.stop = threading.Event()
        self.attempts = {name: 0 for name in proof.CASES}
        for field in ("started", "release_first", "second", "release_second", "resumed", "finish"):
            setattr(self, field, {name: threading.Event() for name in proof.CASES})
        fixture = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_): pass

            def setup(self):
                super().setup()
                self.connection.settimeout(5)

            def do_GET(self):
                match = re.fullmatch(r"/([a-z-]+)/portable\.zip(\.key|\.pnup4|\.sig)?", self.path)
                if not match or match[1] not in fixture.attempts:
                    self.send_error(404); return
                name, suffix = match[1], match[2] or ""
                with fixture.lock:
                    if suffix == ".key": fixture.attempts[name] += 1
                    attempt = fixture.attempts[name]
                slot = "A" if name == "identity" and attempt == 2 else "B"
                raw = fixture.files[slot][suffix]
                status, content_range, length, offset = 200, None, len(raw), 0
                requested = self.headers.get("Range")
                if attempt == 2 and not suffix:
                    valid = re.fullmatch(r"bytes=([1-9][0-9]*)-", requested or "")
                    if valid and int(valid[1]) < len(raw):
                        offset = int(valid[1])
                        if name != "restart":
                            status, length = 206, len(raw) - offset
                            start = offset + (1 if name == "bad-range" else 0)
                            content_range = f"bytes {start}-{len(raw) - 1}/{len(raw)}"
                    else:
                        status, length = 400, 1
                row = dict(case=name, attempt=attempt, suffix=suffix, path=self.path,
                    method=self.command, status=status, content_length=length,
                    content_range=content_range, content_encoding=None,
                    request_headers=dict(authorization=self.headers.get("Authorization"),
                        proxy_authorization=self.headers.get("Proxy-Authorization"), cookie=self.headers.get("Cookie"),
                        accept_encoding=self.headers.get("Accept-Encoding"), host=self.headers.get("Host"),
                        range=requested, if_range=self.headers.get("If-Range")),
                    body_bytes=0, body_sha256=proof.digest(b""))
                with fixture.lock:
                    row["index"] = len(fixture.rows); fixture.rows.append(row)
                if suffix == ".key" and attempt == 2:
                    fixture.second[name].set()
                    while not fixture.stop.is_set() and not fixture.release_second[name].wait(.05): pass
                self.send_response(status)
                self.send_header("Content-Length", str(length))
                self.send_header("Connection", "close")
                self.send_header("Set-Cookie", "resume-fixture=must-not-return")
                if content_range: self.send_header("Content-Range", content_range)
                self.end_headers(); self.close_connection = True
                sha = hashlib.sha256()

                def write(data):
                    self.wfile.write(data); self.wfile.flush(); sha.update(data)
                    with fixture.lock:
                        row["body_bytes"] += len(data); row["body_sha256"] = sha.hexdigest()

                try:
                    if suffix:
                        write(raw)
                    elif status == 400 or name == "bad-range" and attempt == 2:
                        write(b"x")
                    elif attempt == 1:
                        write(raw[:proof.PREFIX]); fixture.started[name].set()
                        at = proof.PREFIX
                        while not fixture.stop.is_set() and not fixture.release_first[name].wait(.2):
                            if name == "deadline": write(raw[at:at + 1]); at += 1
                    elif name == "stop":
                        write(raw[offset:offset + 4096]); fixture.resumed[name].set()
                        while not fixture.stop.is_set() and not fixture.finish[name].wait(.05): pass
                    else:
                        write(raw if status == 200 else raw[offset:])
                except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError, TimeoutError):
                    pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = False
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self): self.thread.start(); return self

    def url(self, name): return f"http://127.0.0.1:{self.port}/{name}/portable.zip"

    def count(self, name):
        with self.lock: return sum(row["case"] == name for row in self.rows)

    def __exit__(self, *_):
        self.stop.set()
        for field in ("release_first", "release_second", "finish"):
            for event in getattr(self, field).values(): event.set()
        self.server.shutdown(); self.server.server_close(); self.thread.join(timeout=3)
        proof.require(not self.thread.is_alive(), "resume fixture did not stop")


class ResumeProof(local.SetupProof):
    def __init__(self, args):
        proof.require(sys.platform == "win32", "resume proof needs actual Windows")
        self.args, self.output = args, args.output.resolve()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "proof paths must be new")
        self.output.mkdir(parents=True); self.work.mkdir()
        self.info, self.pin_document, self.packages, self.signatures = proof.fixture(args.fixture)
        self.pins = self.pin_document["slots"]
        shutil.copytree(args.fixture, self.output / "fixtures")
        self.record = dict(proof.CLAIMS, passed=False, setup_commit=args.commit,
            application_commits={slot: self.pins[slot]["commit"] for slot in "AB"}, helpers={}, test_logs={},
            source_manifest=[], outcomes=[], ui=[], wizard_captures=[], observations=[], captures=[],
            states=[], trials=[], clean_exits=[], profile_inventories=[])
        self.profile = self.work / "Selected-Profile"
        for name, raw in proof.common.fixture_files().items(): native.write_new(self.profile / name, raw)
        self.initial_profile = self.expected_profile = native.inventory(self.profile)
        self.Owned, self.View, self.sharing_denial = native.windows_api()
        self.Wizard = local.wizard_type()
        self.roots = {"main": self.work / "Resumed-E-Studio"}
        self.active_wizards, self.owned = [], []
        for name in ("ordinary", "internal"):
            self.record["helpers"][name] = self.file("helpers/setup-" + name + ".exe", getattr(args, name).read_bytes())
        self.record["compiler"] = self.file("helpers/rustc.txt", (args.helpers / "rustc.txt").read_bytes())
        self.record["compile"] = self.file("helpers/compile.json", (args.helpers / "compile.json").read_bytes())
        for name in ("ordinary-policy", "internal-policy"):
            self.record["test_logs"][name] = self.file("helpers/" + name + ".log", (args.helpers / (name + ".log")).read_bytes())
        for name in proof.SOURCE_FILES:
            raw = (proof.ROOT / name).read_bytes()
            proof.exact(raw, subprocess.check_output(["git", "show", args.commit + ":" + name], cwd=proof.ROOT), "source changed after checkout")
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, raw)))
        self.temp = Path(tempfile.gettempdir()).resolve()
        self.existing_stages = set(self.temp.glob("pianino-download-*"))
        self.save_profile("initial")

    def stages(self):
        values = set(self.temp.glob("pianino-download-*")) - self.existing_stages
        for path in values:
            proof.require(path.parent == self.temp and re.fullmatch(r"pianino-download-[0-9a-f]{32}", path.name)
                          and path.is_dir() and not path.is_symlink(), "unexpected stage identity")
        return sorted(values)

    def stage_files(self):
        folders = self.stages(); proof.exact(len(folders), 1, "one reviewed stage")
        return [dict(path=p.name, bytes=p.stat().st_size, sha256=proof.digest(p.read_bytes())) for p in sorted(folders[0].iterdir())]

    def owned_worker(self, view, event):
        view.wait(lambda: event.is_set() and view.message(view.hwnd, 0x8550, 0, 0) > 0, "blocked actual HTTP request and owned process", 10)
        pid = view.message(view.hwnd, 0x8550, 0, 0)
        child = self.Owned(pid, self.args.internal); self.owned.append(child)
        row = dict(pid=pid, before=child.poll(), wait_timeout_ms=5000)
        proof.exact(row["before"], None, "worker alive before explicit controller release")
        return child, row

    def ended(self, view, child, row):
        if "after" not in row:
            start = time.monotonic(); row["after"] = child.wait(timeout=5)
            row["wait_elapsed_ms"] = round((time.monotonic() - start) * 1000)
        row["reported_pid_after"] = view.message(view.hwnd, 0x8550, 0, 0)
        child.dispose()

    def ordinary(self, fixture):
        root = self.work / "Unconfigured"
        before = native.inventory(self.profile)
        view = self.wizard(root, ordinary=True)
        view.wait(lambda: view.enabled(202), "ordinary wizard idle")
        view.set(103, self.profile); view.set(101, fixture.url("ordinary")); view.click(202)
        view.wait(lambda: view.enabled(202) and "Доверенный издатель не задан" in view.text(302), "ordinary source trust refusal")
        self.ui(view, "ordinary", root)
        proof.require(not view.enabled(203) and not root.exists(), "ordinary enabled installation")
        view.close()
        result = subprocess.run([str(self.args.ordinary), "--supervise", "--download", fixture.url("ordinary"), str(root)],
                                capture_output=True, env=self.env(), timeout=5)
        proof.exact(result.returncode, 3, "ordinary helper refuses before handle/HTTP")
        self.record["outcomes"].append(dict(case="ordinary", requests=fixture.count("ordinary"),
            profile_before=before, profile_after=native.inventory(self.profile), root_before=False, root_after=root.exists(),
            stage_after=[p.name for p in self.stages()], helper_exit_code=result.returncode,
            helper_stdout=self.file("raw/ordinary-helper.stdout", result.stdout),
            helper_stderr=self.file("raw/ordinary-helper.stderr", result.stderr)))

    def scenario(self, fixture, name):
        root = self.roots["main"] if name == "range" else self.work / ("Resume-" + name)
        before = native.inventory(self.profile)
        view = self.wizard(root)
        view.wait(lambda: view.enabled(202), "resume wizard idle")
        view.set(103, self.profile); view.set(101, fixture.url(name))
        started = time.monotonic(); view.click(202)
        child, first = self.owned_worker(view, fixture.started[name])
        if name != "deadline": fixture.release_first[name].set()
        view.wait(lambda: view.enabled(202) and view.text(202) == "Продолжить", "recoverable owned positive prefix", 18)
        elapsed = round((time.monotonic() - started) * 1000)
        self.ended(view, child, first); fixture.release_first[name].set()
        folders = self.stages(); proof.exact(len(folders), 1, "one partial owned by living wizard")
        partial = dict(directory=folders[0].name, bytes=view.message(view.hwnd, 0x8551, 0, 0),
                       button=view.text(202), apply_enabled=view.enabled(203),
                       worker_pid=view.message(view.hwnd, 0x8550, 0, 0), files=sorted(p.name for p in folders[0].iterdir()))
        proof.require(partial["bytes"] > 0 and not partial["apply_enabled"] and not root.exists(), "partial cannot install")
        self.ui(view, name + "-partial", root, "setup-resume-partial.png" if name == "range" else None)
        outcome = dict(case=name, profile_before=before, root_before=root.exists(), partial=partial,
                       first_worker=first, first_elapsed_ms=elapsed)
        if name == "owner":
            target = folders[0] / "portable.zip.part"
            raw = b"Pianino resume owner guard: independent foreign file.\n"
            # The stage's canonical TEMP can be on a different volume from the
            # proof workspace. A replacement probe must reach the owned file,
            # not fail earlier because MoveFileEx cannot cross those volumes.
            with tempfile.TemporaryDirectory(prefix="pianino-resume-owner-", dir=folders[0].parent) as guard_dir:
                sentinel = Path(guard_dir) / "Independent-Sentinel.bin"
                native.write_new(sentinel, raw)
                outcome["sentinel_before"] = self.file("raw/owner-before.bin", sentinel.read_bytes())
                # Reuse the raw Win32 probe; CRT fopen loses the Win32 code.
                guards = [dict(operation="write-open", denied=True, **self.sharing_denial(target))]
                for operation in ("replace", "delete"):
                    try:
                        if operation == "replace": os.replace(sentinel, target)
                        else: target.unlink()
                    except OSError as error:
                        guards.append(dict(operation=operation, denied=True, winerror=getattr(error, "winerror", None)))
                    else: raise AssertionError("exclusive owned partial allowed " + operation)
                proof.exact(sentinel.read_bytes(), raw, "independent foreign file changed")
                outcome["owner_guard"] = guards
                outcome["sentinel_after"] = self.file("raw/owner-after.bin", sentinel.read_bytes())
            view.set(103, self.work / "Edited-Profile")
            proof.exact(view.message(view.hwnd, 0x8551, 0, 0), 0, "field edit retained a resumable object")
            proof.exact(self.stages(), [], "field edit did not release exclusive partial")
            proof.exact(view.text(202), "Проверить план", "field edit retained Continue")
            proof.require("Частичный файл удалён" in view.text(302), "field edit retained stale saved-byte message")
            outcome["edit_discards_partial"] = True
            self.ui(view, "owner-edited", root)
        else:
            view.click(202)
            child, second = self.owned_worker(view, fixture.second[name])
            fixture.release_second[name].set()
            if name == "stop":
                view.wait(lambda: fixture.resumed[name].is_set(), "actual resumed body before Stop", 10)
                proof.exact(child.poll(), None, "resume worker alive at Stop")
                wait = time.monotonic(); view.click(209)
                second["after"] = child.wait(timeout=5)
                second["wait_elapsed_ms"] = round((time.monotonic() - wait) * 1000)
                outcome["stop_clicked"] = True; fixture.finish[name].set()
            view.wait(lambda: view.enabled(202), "explicit retry completed", 18)
            self.ended(view, child, second); outcome["second_worker"] = second
            success = name in proof.SUCCESS
            proof.exact(view.enabled(203), success, "only complete validated ZIP creates a plan")
            proof.exact(view.message(view.hwnd, 0x8551, 0, 0), 0, "retry did not silently retain another partial")
            self.ui(view, name + ("-plan" if success else "-rejected"), root, "setup-resume-plan.png" if name == "range" else None)
            if success:
                outcome["stage_files"] = self.stage_files()
                if name == "range":
                    before_logs = self.logs("main", "first")
                    view.confirm(203, "Подтверждение плана")
                    outcome["confirmation"] = "accepted"
                    self.trial("resume-E", "main", "B", "first", "Accepted", view, before_logs)
                else:
                    view.confirm(203, "Подтверждение плана", yes=False)
                    proof.require(not root.exists() and view.enabled(203), "cancelled consent changed installation")
                    outcome["confirmation"] = "cancelled"
            else:
                proof.require("План не разрешён" in view.text(302) and not root.exists(), "bad resume was executable")
                proof.exact(self.stages(), [], "nonrecoverable retry/Stop retained partial")
        view.close()
        proof.exact(self.stages(), [], "closed wizard retained its stage")
        proof.exact(native.inventory(self.profile), before, "resume changed protected profile")
        outcome.update(requests=fixture.count(name), profile_after=native.inventory(self.profile),
                       root_after=root.exists(), stage_after=[p.name for p in self.stages()])
        self.record["outcomes"].append(outcome)

    def retained_download(self):
        root = self.roots["main"]; package = self.pins["B"]["portable_sha256"]
        release = root / "releases" / package
        proof.exact(sorted(p.name for p in release.iterdir()), sorted(proof.common.PAYLOAD_ORDER), "exact retained E files")
        rows = []
        for name in sorted(proof.common.PAYLOAD_ORDER):
            raw = (release / name).read_bytes()
            proof.exact(raw, self.packages["B"].files[name], "same already-tested E payload")
            rows.append(dict(path=name, **self.file("retained/" + name, raw)))
        proof.exact((root / "packages" / package / "portable.zip").read_bytes(), self.packages["B"].raw, "retained exact resumed ZIP")
        self.record["retained"] = dict(files=rows,
            identity=self.file("retained/setup.identity", (root / "setup.identity").read_bytes()),
            intent=self.file("retained/setup.intent", (root / "setup.intent").read_bytes()),
            launcher=self.file("retained/Pianino_Studio_Setup.exe", (root / "Pianino_Studio_Setup.exe").read_bytes()))

    def run(self):
        files = {}
        for slot in "AB":
            envelope = next(row for row in self.signatures["envelopes"] if row["name"] == slot)
            base = self.args.fixture / "signatures"
            files[slot] = {"": self.packages[slot].raw,
                ".key": proof.common.load_file(base, self.signatures["public"], 384),
                ".pnup4": proof.common.load_file(base, envelope["manifest"], 1024),
                ".sig": proof.common.load_file(base, envelope["signature"], 384)}
        server = Fixture(files); self.record["fixture_port"] = server.port
        try:
            with server:
                self.ordinary(server)
                for name in proof.CASES[1:]: self.scenario(server, name)
        finally:
            self.record["http_log"] = self.file("http-requests.json", (json.dumps(server.rows, indent=2) + "\n").encode())
        self.retained_download(); self.save_profile("final")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("fixture", "ordinary", "internal", "helpers", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args(); driver = ResumeProof(args)
    try:
        driver.run(); proof.require(not driver.cleanup(), "resume process cleanup failed")
        driver.record["passed"] = True
        path = driver.output / "rust-setup-resume-native.json"
        native.write_json(path, driver.record)
        result = proof.verify(path, args.commit)
        native.write_json(driver.output / "resume-check.json", result)
        print(json.dumps(result, sort_keys=True))
    except BaseException as error:
        driver.cleanup()
        driver.record.update(passed=False, failure_type=type(error).__name__, failure=str(error))
        native.write_json(driver.output / "rust-setup-resume-failed.json", driver.record)
        raise


if __name__ == "__main__": main()
