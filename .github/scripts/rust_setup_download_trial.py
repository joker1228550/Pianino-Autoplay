"""Actual native manual download -> reviewed plan -> explicit install proof.

All HTTP requests go to a fixed, recorded 127.0.0.1 fixture. The isolated child
is the new source-built setup EXE; the C/D application payloads are unchanged.
"""
import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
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
import rust_setup_download_receipt as proof


class Fixture:
    def __init__(self, files):
        self.files, self.rows, self.lock = files, [], threading.Lock()
        self.stop = threading.Event()
        self.started = {name: threading.Event() for name in proof.CASES}
        self.finish = {name: threading.Event() for name in proof.CASES}
        fixture = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def do_GET(self):
                match = re.fullmatch(r"/([a-z-]+)/portable\.zip(\.key|\.pnup4|\.sig)?", self.path)
                if not match or match[1] not in fixture.started:
                    self.send_error(404)
                    return
                name, suffix = match[1], match[2] or ""
                raw = fixture.files[suffix]
                if (name, suffix) in (("bad-key", ".key"), ("bad-signature", ".sig"), ("wrong-hash", "")):
                    raw = bytes([raw[0] ^ 1]) + raw[1:]
                status = 302 if name == "redirect" else 401 if name == "auth" else 200
                length = 1025 if name == "oversized-manifest" and suffix == ".pnup4" else len(raw) + (1 if name == "wrong-length" and not suffix else 0)
                encoding = "gzip" if name == "encoded" else None
                row = dict(case=name, suffix=suffix, path=self.path, method=self.command,
                    status=status, content_length=length, content_encoding=encoding,
                    request_headers=dict(authorization=self.headers.get("Authorization"),
                        proxy_authorization=self.headers.get("Proxy-Authorization"),
                        cookie=self.headers.get("Cookie"), accept_encoding=self.headers.get("Accept-Encoding"),
                        host=self.headers.get("Host")),
                    body_bytes=0, body_sha256=proof.digest(b""))
                with fixture.lock:
                    row["index"] = len(fixture.rows)
                    fixture.rows.append(row)
                self.send_response(status)
                self.send_header("Content-Length", str(length))
                self.send_header("Connection", "close")
                self.send_header("Set-Cookie", "pianino-fixture=must-not-return")
                if name == "redirect": self.send_header("Location", "/apply/portable.zip.key")
                if name == "auth": self.send_header("WWW-Authenticate", 'Basic realm="fixture"')
                if encoding: self.send_header("Content-Encoding", encoding)
                self.end_headers()
                self.close_connection = True
                hashed = hashlib.sha256()

                def write(data):
                    self.wfile.write(data)
                    self.wfile.flush()
                    hashed.update(data)
                    with fixture.lock:
                        row["body_bytes"] += len(data)
                        row["body_sha256"] = hashed.hexdigest()

                try:
                    if not suffix:
                        fixture.started[name].set()
                    if name in ("cancel", "deadline") and not suffix:
                        write(b"x")
                        while not fixture.stop.is_set() and not fixture.finish[name].wait(.2):
                            if name == "deadline": write(b"x")
                    elif name == "truncated" and not suffix:
                        write(raw[:1024])
                    elif name == "wrong-length" and not suffix:
                        write(b"x")
                    else:
                        write(raw)
                except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                    pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = False
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def url(self, name):
        return f"http://127.0.0.1:{self.port}/{name}/portable.zip"

    def count(self, name):
        with self.lock:
            return sum(row["case"] == name for row in self.rows)

    def __exit__(self, *_):
        self.stop.set()
        for value in self.finish.values(): value.set()
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=3)
        proof.require(not self.thread.is_alive(), "loopback fixture did not stop")


class DownloadProof(local.SetupProof):
    def __init__(self, args):
        proof.require(sys.platform == "win32", "download UI proof needs actual Windows")
        self.args, self.output = args, args.output.resolve()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "native proof output must be new")
        self.output.mkdir(parents=True)
        self.work.mkdir()
        self.info, self.pin_document, self.packages, self.signatures = proof.fixture(args.fixture)
        self.pins = self.pin_document["slots"]
        shutil.copytree(args.fixture, self.output / "fixtures")
        self.record = dict(proof.CLAIMS, passed=False, setup_commit=args.commit,
            application_commits={s: self.pins[s]["commit"] for s in "AB"}, helpers={}, test_logs={},
            source_manifest=[], outcomes=[], ui=[], wizard_captures=[], observations=[], captures=[],
            states=[], trials=[], clean_exits=[], profile_inventories=[])
        self.profile = self.work / "Selected-Profile"
        for name, raw in proof.common.fixture_files().items(): native.write_new(self.profile / name, raw)
        self.initial_profile = self.expected_profile = native.inventory(self.profile)
        self.Owned, self.View, self.sharing_denial = native.windows_api()
        self.Wizard = local.wizard_type()
        self.roots = {"main": self.work / "Downloaded-Studio"}
        self.active_wizards, self.owned = [], []
        for name in ("ordinary", "internal"):
            self.record["helpers"][name] = self.file("helpers/setup-" + name + ".exe", getattr(args, name).read_bytes())
        self.record["compiler"] = self.file("helpers/rustc.txt", (args.helpers / "rustc.txt").read_bytes())
        self.record["compile"] = self.file("helpers/compile.json", (args.helpers / "compile.json").read_bytes())
        for name in ("ordinary-policy", "internal-policy"):
            self.record["test_logs"][name] = self.file("helpers/" + name + ".log", (args.helpers / (name + ".log")).read_bytes())
        for name in proof.SOURCE_FILES:
            raw = (proof.ROOT / name).read_bytes()
            frozen = subprocess.check_output(["git", "show", args.commit + ":" + name], cwd=proof.ROOT)
            proof.exact(raw, frozen, "download source changed after checkout: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, raw)))
        self.temp = Path(tempfile.gettempdir()).resolve()
        self.existing_stages = set(self.temp.glob("pianino-download-*"))
        self.save_profile("initial")

    def stages(self):
        values = set(self.temp.glob("pianino-download-*")) - self.existing_stages
        for path in values:
            proof.require(path.parent == self.temp and re.fullmatch(r"pianino-download-[0-9a-f]{32}", path.name)
                          and path.is_dir() and not path.is_symlink(), "unexpected native staging identity")
        return sorted(values)

    def stage_files(self):
        folders = self.stages()
        proof.require(len(folders) == 1, "reviewed plan does not own exactly one stage")
        return [dict(path=p.name, bytes=p.stat().st_size, sha256=proof.digest(p.read_bytes()))
                for p in sorted(folders[0].iterdir())]

    def idle(self, view):
        view.wait(lambda: view.enabled(202), "download wizard idle")

    def negative(self, fixture, name, ordinary=False):
        root = self.work / ("Rejected-" + name)
        before = native.inventory(self.profile)
        view = self.wizard(root, ordinary=ordinary)
        self.idle(view)
        view.set(103, self.profile)
        url = fixture.url(name)
        if name == "invalid-url": url = url.replace("127.0.0.1", "localhost")
        view.set(101, url)
        start = time.monotonic()
        view.click(202)
        owned = None
        if name in ("cancel", "deadline"):
            view.wait(lambda: fixture.started[name].is_set() and view.message(view.hwnd, 0x8550, 0, 0) > 0,
                      "actual blocked HTTP request and owned native worker", 10)
            pid = view.message(view.hwnd, 0x8550, 0, 0)
            child = self.Owned(pid, self.args.internal)
            self.owned.append(child)
            owned = dict(pid=pid, before=child.poll(), wait_timeout_ms=5000)
            proof.require(owned["before"] is None, "download worker exited before interruption")
            if name == "cancel":
                wait = time.monotonic()
                view.click(209)
                owned["after"] = child.wait(timeout=5)
                owned["wait_elapsed_ms"] = round((time.monotonic() - wait) * 1000)
                fixture.finish[name].set()
        view.wait(lambda: view.enabled(202) and "План не разрешён" in view.text(302), "refused native download plan", 18)
        elapsed = round((time.monotonic() - start) * 1000)
        if owned is not None:
            if name == "deadline":
                wait = time.monotonic()
                owned["after"] = child.wait(timeout=5)
                owned["wait_elapsed_ms"] = round((time.monotonic() - wait) * 1000)
            owned["reported_pid_after"] = view.message(view.hwnd, 0x8550, 0, 0)
            fixture.finish[name].set()
            child.dispose()
        self.ui(view, name, root, "setup-download-unconfigured.png" if ordinary else None)
        proof.require(not view.enabled(203) and not root.exists(), "refused download exposed installation")
        proof.exact(native.inventory(self.profile), before, "negative acquisition changed profile")
        retained_partial = None
        if name == "truncated":
            folders = self.stages()
            proof.exact(len(folders), 1, "recoverable positive prefix has one owned stage")
            proof.exact(view.text(202), "Продолжить", "recoverable download needs explicit retry")
            proof.exact(view.message(view.hwnd, 0x8551, 0, 0), 1024, "retained actual prefix bytes")
            retained_partial = dict(directory=folders[0].name, bytes=1024,
                plan_button=view.text(202), worker_pid=view.message(view.hwnd, 0x8550, 0, 0))
        else:
            proof.exact(self.stages(), [], "nonrecoverable acquisition left a partial stage")
        view.close()
        proof.exact(self.stages(), [], "closing wizard retained its partial stage")
        outcome = dict(case=name, requests=fixture.count(name), profile_before=before,
                       profile_after=native.inventory(self.profile), root_exists=root.exists(),
                       stage_after=[p.name for p in self.stages()], elapsed_ms=elapsed)
        if owned is not None: outcome["worker"] = owned
        if retained_partial is not None: outcome["retained_partial_before_close"] = retained_partial
        self.record["outcomes"].append(outcome)

    def ordinary_helper(self, fixture):
        before = native.inventory(self.profile)
        root = self.work / "Ordinary-Helper-Destination"
        result = subprocess.run([str(self.args.ordinary), "--supervise", "--download",
            fixture.url("ordinary-helper"), str(root)], capture_output=True, env=self.env(), timeout=5)
        proof.require(result.returncode == 3 and not root.exists(), "ordinary helper bypassed trust")
        self.record["outcomes"].append(dict(case="ordinary-helper", requests=fixture.count("ordinary-helper"),
            profile_before=before, profile_after=native.inventory(self.profile), root_exists=root.exists(),
            stage_after=[p.name for p in self.stages()], exit_code=result.returncode,
            stdout=self.file("raw/ordinary-helper.stdout", result.stdout),
            stderr=self.file("raw/ordinary-helper.stderr", result.stderr)))

    def positive(self, fixture, name):
        root = self.roots["main"] if name == "apply" else self.work / "Reviewed-Only"
        before = native.inventory(self.profile)
        view = self.wizard(root)
        self.idle(view)
        view.set(103, self.profile)
        view.plan(fixture.url(name))
        self.ui(view, name, root, "setup-download-reviewed.png" if name == "review" else None)
        proof.require(not root.exists(), "acquisition/plan created an installation")
        outcome = dict(case=name, requests=fixture.count(name), profile_before=before,
                       root_exists=root.exists(), stage_files=self.stage_files())
        if name == "review":
            view.confirm(203, "Подтверждение плана", yes=False)
            proof.require(not root.exists() and view.enabled(203), "cancelled confirmation changed installation")
            outcome["confirmation_cancelled"] = True
            view.set(101, fixture.url("apply"))
            proof.require(not view.enabled(203), "edited URL retained stale download consent")
            outcome["edit_invalidates"] = True
        else:
            before_logs = self.logs("main", "first")
            view.confirm(203, "Подтверждение плана")
            outcome["confirmation_accepted"] = True
            self.trial("download-A", "main", "A", "first", "Accepted", view, before_logs)
        proof.exact(native.inventory(self.profile), before, "download route changed protected profile")
        proof.exact(self.stages(), [], "completed or invalidated plan retained temporary files")
        outcome.update(profile_after=native.inventory(self.profile), stage_after=[p.name for p in self.stages()])
        self.record["outcomes"].append(outcome)
        view.close()

    def retained_download(self):
        root = self.roots["main"]
        release = root / "releases" / self.pins["A"]["portable_sha256"]
        rows = []
        proof.exact(sorted(p.name for p in release.iterdir()), sorted(proof.common.PAYLOAD_ORDER), "downloaded retained eight-file set")
        for name in sorted(proof.common.PAYLOAD_ORDER):
            raw = (release / name).read_bytes()
            proof.exact(raw, self.packages["A"].files[name], "downloaded installed bytes")
            rows.append(dict(path=name, **self.file("retained/" + name, raw)))
        retained = root / "packages" / self.pins["A"]["portable_sha256"] / "portable.zip"
        proof.exact(retained.read_bytes(), self.packages["A"].raw, "retained exact downloaded archive")
        self.record["retained"] = dict(files=rows,
            identity=self.file("retained/setup.identity", (root / "setup.identity").read_bytes()),
            intent=self.file("retained/setup.intent", (root / "setup.intent").read_bytes()),
            launcher=self.file("retained/Pianino_Studio_Setup.exe", (root / "Pianino_Studio_Setup.exe").read_bytes()))

    def run(self):
        envelope = next(row for row in self.signatures["envelopes"] if row["name"] == "A")
        base = self.args.fixture / "signatures"
        files = {"": self.packages["A"].raw,
                 ".key": proof.common.load_file(base, self.signatures["public"], 384),
                 ".pnup4": proof.common.load_file(base, envelope["manifest"], 1024),
                 ".sig": proof.common.load_file(base, envelope["signature"], 384)}
        server = Fixture(files)
        self.record["fixture_port"] = server.port
        try:
            with server:
                self.negative(server, "ordinary", ordinary=True)
                self.ordinary_helper(server)
                for name in proof.NEGATIVE: self.negative(server, name)
                self.positive(server, "review")
                self.positive(server, "apply")
        finally:
            self.record["http_log"] = self.file("http-requests.json",
                (json.dumps(server.rows, indent=2) + "\n").encode())
        self.retained_download()
        self.save_profile("final")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("fixture", "ordinary", "internal", "helpers", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    driver = DownloadProof(args)
    try:
        driver.run()
        proof.require(not driver.cleanup(), "download worker/app cleanup failed")
        driver.record["passed"] = True
        path = driver.output / "rust-setup-download-native.json"
        native.write_json(path, driver.record)
        result = proof.verify(path, args.commit)
        native.write_json(driver.output / "download-check.json", result)
        print(json.dumps(result, sort_keys=True))
    except BaseException as error:
        driver.cleanup()
        driver.record.update(passed=False, failure_type=type(error).__name__, failure=str(error))
        native.write_json(driver.output / "rust-setup-download-failed.json", driver.record)
        raise


if __name__ == "__main__":
    main()
