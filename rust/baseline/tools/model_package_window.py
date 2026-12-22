#!/usr/bin/env python3
"""Real offline signed model install/check/repair and ordinary native Use route.

Run on Windows with a separately compiled fixture-trusted Studio/companion and
an ordinary unconfigured companion. No inference, network download or user data.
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
import time
import zipfile

from accessibility_receipt import require
from accessibility_window import Client
from browser_window import Win32
import recognition_window as native
from model_package_receipt import (
    CASES, ENGINE, FALSE_FLAGS, FIXTURE, IDS, MODEL, ROOT, SCHEMA, SELECTED,
    corrupt, digest, fixture_metadata, installed, inventory, package_bytes,
    receipt, row, sources, tree, verify,
)

get_window = native.api("GetWindow", W.HWND, W.HWND, W.UINT)
get_id = native.api("GetDlgCtrlID", C.c_int, W.HWND)


class ModelWindow(native.Window):
    def __init__(self, host, hwnd):
        self.hwnd, self.process = hwnd, host.process
        self.layout_dpi, self.clicks = None, 0

    def geometry(self):
        client, origin = W.RECT(), W.POINT()
        require(native.get_client(self.hwnd, C.byref(client))
                and native.client_to_screen(self.hwnd, C.byref(origin)), "model native client absent")
        require(native.get_dpi(self.hwnd) == 96 and (client.right, client.bottom) == (760, 570),
                "model focused gate requires actual 96 DPI")
        rectangles = []
        for ident in IDS:
            rect = W.RECT()
            require(native.get_rect(self.control(ident), C.byref(rect)), "model native child absent")
            x, y, r, b = rect.left - origin.x, rect.top - origin.y, rect.right - origin.x, rect.bottom - origin.y
            require(0 <= x < r <= client.right and 0 <= y < b <= client.bottom,
                    "model native child outside client")
            for a, c, d, e in rectangles:
                require(max(x, a) >= min(r, d) or max(y, c) >= min(b, e), "overlapping model native children")
            rectangles.append((x, y, r, b))
        return dict(client=[client.right, client.bottom], dpi=96, controls=len(IDS), overlaps=0)


class Proof:
    def __init__(self, exe, ordinary, bank, model, output, commit):
        self.exe, self.ordinary, self.bank, self.model = (Path(p).resolve(strict=True)
                                                       for p in (exe, ordinary, bank, model))
        self.worker = self.exe.with_name("pianino-profile.exe")
        self.output = Path(output).resolve(strict=True) / "models"
        self.output.mkdir()
        (self.output / "cli").mkdir()
        (self.output / "ui").mkdir()
        self.ui = Win32()
        self.host = self.panel = self.client = None
        self.handle = None
        self.started = time.monotonic()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "model proof exact commit required")
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, fixture_trust_only=True,
            **dict.fromkeys(FALSE_FLAGS, False), exe_sha256=digest(self.exe.read_bytes()),
            worker_sha256=digest(self.worker.read_bytes()), ordinary_worker_sha256=digest(self.ordinary.read_bytes()),
            bank_sha256=digest(self.bank.read_bytes()), source_files=[], cli_runs=[], observations=[],
            native_actions=[], captures=[], commands=[], cleanup_errors=[])
        names = sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT, timeout=20,
            input="".join(f"{commit}:{name}\n" for name in names).encode())
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted model proof source: " + name)
            size, cursor = int(header[2]), end + 1
            raw = stream[cursor:cursor + size]
            cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "model proof source changed: " + name)
            self.evidence["source_files"].append(row(name, raw))
        require(cursor == len(stream), "model proof source stream bound")
        self.package = self.output / "package"
        self.package.mkdir()
        values = dict(fixture_metadata(), **{
            MODEL: self.model.read_bytes(),
            "LICENSE.txt": (ROOT / "rust/crates/recognition/BasicPitch-Apache-2.0.txt").read_bytes(),
            "NOTICE.txt": (ROOT / "rust/crates/recognition/NOTICE.md").read_bytes(),
        })
        for name, raw in values.items():
            (self.package / name).write_bytes(raw)
        self.values = package_bytes(self.package)
        self.evidence["test_anchor"] = digest(self.values["publisher.rsa"])
        self.evidence["package_before"] = inventory(self.values)
        self.plan_hash = digest(self.values["models.manifest"])
        self.evidence["archives"] = {}

    def archive(self, label, values, compression):
        target = self.output / (label + ".zip")
        with zipfile.ZipFile(target, "x") as output:
            for name, raw in sorted(values.items()):
                item = zipfile.ZipInfo(name)
                item.compress_type = compression
                item.external_attr = 0o100644 << 16
                output.writestr(item, raw)
        self.evidence["archives"][label] = self.file_row(target)
        return target

    def file_row(self, path):
        return row(path.relative_to(self.output).as_posix(), path.read_bytes())

    def bounded(self):
        require(time.monotonic() - self.started < 235, "model native proof exceeded four-minute bound")

    def run_case(self, label, args, success, ordinary=False, env=None):
        self.bounded()
        require(CASES[len(self.evidence["cli_runs"])] == (label, success), "model CLI case order")
        exe = self.ordinary if ordinary else self.worker
        started = time.monotonic()
        result = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=20, env=env)
        require(len(result.stdout) <= 128 * 1024 and len(result.stderr) <= 256 * 1024, "model CLI output bound")
        base = self.output / "cli" / f"{len(self.evidence['cli_runs']) + 1:02}-{label}"
        out, err = base.with_suffix(".stdout"), base.with_suffix(".stderr")
        out.write_bytes(result.stdout)
        err.write_bytes(result.stderr)
        self.evidence["cli_runs"].append(dict(label=label, success=success, args=list(map(str, args)),
            exit_code=result.returncode, duration_ms=int((time.monotonic() - started) * 1000),
            stdout=self.file_row(out), stderr=self.file_row(err), binary_sha256=digest(exe.read_bytes())))
        require(result.returncode == (0 if success else 3), f"model CLI {label}: {result.stderr.decode('utf-8', 'replace')}")
        if success:
            receipt(result.stdout)
        return result

    def cli(self):
        base = self.output / "cli"
        cancel = base / "cancel-request"
        self.run_case("ordinary_plan", ["--models-plan", self.package], False, ordinary=True)
        env = os.environ.copy()
        env["PN_MODEL_ANCHOR"] = self.evidence["test_anchor"]
        self.run_case("ordinary_runtime_anchor", ["--models-install", self.package, base / "ordinary-install",
            self.plan_hash, cancel], False, ordinary=True, env=env)
        self.run_case("plan", ["--models-plan", self.package], True)
        first, second = base / "installed-a", base / "installed-b"
        args = ["--models-install", self.package, first, self.plan_hash, cancel]
        self.run_case("install", args, True)
        require(tree(first) == installed(self.values), "model initial generation differs")
        self.run_case("check", ["--models-check", first], True)
        self.run_case("duplicate", args, False)
        require(tree(first) == installed(self.values), "collision changed existing model")
        self.run_case("stale", ["--models-install", self.package, base / "stale", "0" * 64, cancel], False)
        for label in ("signature", "payload", "extra"):
            changed = base / ("source-" + label)
            shutil.copytree(self.package, changed)
            if label == "extra":
                (changed / "unlisted.txt").write_bytes(b"unlisted\n")
            else:
                path = changed / ("models.sig" if label == "signature" else MODEL)
                data = bytearray(path.read_bytes())
                data[11] ^= 1
                path.write_bytes(data)
            self.run_case(label, ["--models-plan", changed], False)
        cancel.write_bytes(b"cancel\n")
        self.run_case("cancel", ["--models-install", self.package, base / "cancelled", self.plan_hash, cancel], False)
        require(cancel.read_bytes() == b"cancel\n", "cancel marker changed")
        cancel.unlink()
        (first / MODEL).write_bytes(corrupt(installed(self.values))[MODEL])
        self.run_case("corrupt", ["--models-check", first], False)
        self.run_case("repair", ["--models-repair", first, self.package, second, self.plan_hash, cancel], True)
        self.run_case("recheck", ["--models-check", second], True)
        require(tree(first) == corrupt(installed(self.values)) and tree(second) == installed(self.values),
                "repair replaced old generation or published wrong bytes")
        self.zip_cli()

    def zip_cli(self):
        self.zip_store = self.archive("store", self.values, zipfile.ZIP_STORED)
        self.zip_deflate = self.archive("deflate", self.values, zipfile.ZIP_DEFLATED)
        store_hash, deflate_hash = (digest(p.read_bytes()) for p in (self.zip_store, self.zip_deflate))
        require(store_hash != deflate_hash, "ZIP recompression fixture must differ")
        base = self.output / "cli"
        cancel = base / "zip-cancel-request"
        first, second, third = (base / name for name in ("zip-a", "zip-b", "zip-c"))
        self.run_case("zip_ordinary", ["--models-zip-plan", self.zip_deflate], False, ordinary=True)
        self.run_case("zip_plan_store", ["--models-zip-plan", self.zip_store], True)
        self.run_case("zip_plan_deflate", ["--models-zip-plan", self.zip_deflate], True)
        self.run_case("zip_stale", ["--models-zip-install", self.zip_store, base / "zip-stale",
            self.plan_hash, "0" * 64, cancel], False)
        self.run_case("zip_repacked", ["--models-zip-install", self.zip_deflate, base / "zip-repacked",
            self.plan_hash, store_hash, cancel], False)
        for label in ("signature", "payload", "extra", "traversal"):
            values = dict(self.values)
            if label in ("signature", "payload"):
                name = "models.sig" if label == "signature" else MODEL
                raw = bytearray(values[name]); raw[11] ^= 1; values[name] = bytes(raw)
            else:
                values["extra.txt" if label == "extra" else "../escaped.txt"] = b"not permitted\n"
            changed = self.archive(label, values, zipfile.ZIP_DEFLATED)
            self.run_case("zip_" + label, ["--models-zip-plan", changed], False)
        cancel.write_bytes(b"cancel\n")
        self.run_case("zip_cancel", ["--models-zip-install", self.zip_deflate, base / "zip-cancelled",
            self.plan_hash, deflate_hash, cancel], False)
        require(cancel.read_bytes() == b"cancel\n", "ZIP cancellation marker changed")
        cancel.unlink()
        args = ["--models-zip-install", self.zip_store, first, self.plan_hash, store_hash, cancel]
        self.run_case("zip_install_store", args, True)
        self.run_case("zip_check_store", ["--models-check", first], True)
        self.run_case("zip_install_deflate", ["--models-zip-install", self.zip_deflate, second,
            self.plan_hash, deflate_hash, cancel], True)
        self.run_case("zip_duplicate", args, False)
        require(tree(first) == tree(second) == installed(self.values), "STORE/DEFLATE installation differs")
        (first / MODEL).write_bytes(corrupt(installed(self.values))[MODEL])
        self.run_case("zip_corrupt", ["--models-check", first], False)
        self.run_case("zip_repair", ["--models-zip-repair", first, self.zip_deflate, third,
            self.plan_hash, deflate_hash, cancel], True)
        self.run_case("zip_recheck", ["--models-check", third], True)
        require(tree(first) == corrupt(installed(self.values))
                and tree(second) == tree(third) == installed(self.values), "ZIP repair changed the old generation")

    def owned(self):
        self.bounded()
        require(self.host and self.host.process.poll() is None and self.host.main,
                "model Studio exited during native proof")
        require(self.ui.process_id(self.handle) == self.host.process.pid, "model Studio retained process changed")

    def wait(self, test, label, seconds=15):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.owned()
            if test():
                return
            time.sleep(.04)
        detail = self.panel.text(113) if self.panel else ""
        raise ValueError("model native timeout: " + label + ": " + detail)

    def launch(self):
        self.host = native.HostedWindow(self.exe, self.bank, self.output / "profile", open_queue=False)
        self.handle = self.ui.open_process(0x00101000, False, self.host.process.pid)
        require(self.handle, "model Studio process handle absent")
        image, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(self.ui.process_image(self.handle, 0, image, C.byref(size))
                and Path(image.value).resolve(strict=True) == self.exe, "model Studio image differs")
        self.evidence["process"] = dict(pid=self.host.process.pid, hwnd=int(self.host.main),
            window_class="Pianino.Neon.Preview.M1", image_path=image.value,
            image_sha256=digest(Path(image.value).read_bytes()))
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.client.call("home_bind", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
        self.client.call("home_recognition", "invoke", id="home.recognition")
        self.wait(self.host.locate, "ordinary Home recognition command")
        self.evidence["recognition_hwnd"] = int(self.host.hwnd)
        self.client.call("recognition_bind", "bind-native-settings", hwnd=int(self.host.hwnd), pid=self.host.process.pid)
        self.client.call("open_models", "invoke", id="127")
        def locate():
            windows = self.ui.find(self.host.process, "Pianino.Neon.Models")
            if len(windows) == 1:
                self.panel = ModelWindow(self.host, windows[0])
                return all(native.child(self.panel.hwnd, ident) for ident in IDS)
            return False
        self.wait(locate, "model panel through ordinary recognition control")
        self.client.call("model_bind", "bind-native-settings", hwnd=int(self.panel.hwnd), pid=self.host.process.pid)

    def action(self, ident, value=None):
        self.owned()
        require(self.panel.enabled(ident), "model UI control disabled: " + str(ident))
        self.evidence["native_actions"].append(dict(id=ident, value=str(value) if value is not None else None,
            pid=self.host.process.pid, hwnd=int(self.panel.control(ident)),
            operation="set-value" if value is not None else "invoke"))
        if value is not None:
            self.client.call(f"model_action_{len(self.evidence['native_actions'])}", "set-value", id=str(ident), text=str(value))
        else:
            self.client.call(f"model_action_{len(self.evidence['native_actions'])}", "invoke", id=str(ident))

    def observe(self, stage):
        self.owned()
        geo = self.panel.geometry()
        ids, hwnd = [], get_window(self.panel.hwnd, 5)
        while hwnd:
            require(len(ids) < 32, "model native child bound")
            ids.append(get_id(hwnd))
            hwnd = get_window(hwnd, 2)
        require(sorted(ids) == list(IDS), "model native control inventory differs")
        origin = W.POINT()
        require(native.client_to_screen(self.panel.hwnd, C.byref(origin)), "model client origin absent")
        controls = {}
        for ident in IDS:
            hwnd, pid, rect, name = self.panel.control(ident), W.DWORD(), W.RECT(), C.create_unicode_buffer(128)
            require(self.ui.pid(hwnd, C.byref(pid)) and self.ui.get_rect(hwnd, C.byref(rect))
                    and self.ui.class_name(hwnd, name, len(name)), "model control ownership absent")
            controls[str(ident)] = dict(pid=pid.value, hwnd=int(hwnd), **{"class": name.value},
                visible=bool(self.ui.visible(hwnd)), enabled=bool(self.ui.enabled(hwnd)), text=self.panel.text(ident),
                rect=[rect.left - origin.x, rect.top - origin.y, rect.right - origin.x, rect.bottom - origin.y])
        self.evidence["observations"].append(dict(stage=stage, pid=self.host.process.pid,
            hwnd=int(self.panel.hwnd), **{"class": "Pianino.Neon.Models"}, ids=sorted(ids),
            owner_hwnd=int(get_window(self.panel.hwnd, 4)), owner_enabled=bool(self.ui.enabled(self.host.hwnd)),
            queue_count=self.host.message(self.host.control(108), 0x018b),
            selected_model=self.host.text(104), client=geo["client"], controls=controls))
        if stage in ("planned", "reselected"):
            path = self.output / (stage + ".png")
            captured = self.panel.capture(path)
            self.evidence["captures"].append(dict(stage=stage, file=self.file_row(path),
                size=[captured["width"], captured["height"]], colors=captured["colors"],
                pid=self.host.process.pid, hwnd=int(self.panel.hwnd)))

    def native(self):
        self.launch()
        first, second = self.output / "ui/installed-a", self.output / "ui/installed-b"
        self.action(101, self.zip_deflate)
        self.action(103)
        self.wait(lambda: self.panel.enabled(106), "signed package plan")
        self.observe("planned")
        self.action(104, first)
        self.action(106)
        self.wait(lambda: self.panel.enabled(111) and self.panel.text(107) == str(first), "new model install")
        require(tree(first) == installed(self.values), "native install bytes differ")
        self.observe("installed")
        self.action(111)
        self.wait(lambda: self.panel.text(113) == SELECTED and self.panel.enabled(111), "explicit model Use")
        self.observe("selected")
        (first / MODEL).write_bytes(corrupt(installed(self.values))[MODEL])
        self.action(109)
        self.wait(lambda: self.panel.enabled(109) and not self.panel.enabled(111), "corrupt model refusal")
        self.observe("corrupt")
        self.action(104, second)
        self.action(110)
        self.wait(lambda: self.panel.enabled(111) and self.panel.text(107) == str(second), "separate repaired model")
        self.observe("repaired")
        self.action(111)
        self.wait(lambda: self.panel.text(113) == SELECTED and self.panel.enabled(111), "explicit repaired model Use")
        self.observe("reselected")
        # A failed rollback must preserve b. Restoring the original exact
        # signed bytes lets the ordinary companion re-authenticate a.
        require(self.panel.enabled(116), "Previous verified generation not retained")
        self.action(116)
        self.wait(lambda: self.panel.enabled(116) and
                  self.panel.text(113).startswith("Возврат отклонён."),
                  "damaged previous model refused")
        self.observe("rollback-refused")
        (first / MODEL).write_bytes(self.values[MODEL])
        self.action(116)
        self.wait(lambda: self.panel.text(113) == "Предыдущая модель выбрана. Анализ не запущен."
                  and self.panel.enabled(116) and self.panel.text(107) == str(first),
                  "explicit verified rollback")
        self.observe("rolled-back")
        self.action(116)
        self.wait(lambda: self.panel.text(113) == "Предыдущая модель выбрана. Анализ не запущен."
                  and self.panel.enabled(116) and self.panel.text(107) == str(second),
                  "explicit return to second generation")
        self.observe("returned")
        require(tree(first) == tree(second) == installed(self.values), "Rollback changed signed bytes")
        # Keep historical negative fixture inventory for the independent reader.
        (first / MODEL).write_bytes(corrupt(installed(self.values))[MODEL])
        panel = self.panel.hwnd
        self.action(114)
        self.wait(lambda: not self.ui.is_window(panel), "model panel clean close")
        self.evidence["owner_reenabled"] = bool(self.ui.enabled(self.host.hwnd))
        self.evidence["queue_count_after"] = self.host.message(self.host.control(108), 0x018b)
        self.client.finish()
        self.client = None
        self.evidence["uia_transcript"] = self.file_row(self.output / "accessibility-client-transcript.jsonl")
        self.evidence["uia_stderr"] = self.file_row(self.output / "accessibility-client-stderr.txt")
        self.host.close()
        self.evidence["process_exit"] = self.host.process.returncode

    def run(self):
        try:
            self.cli()
            self.native()
            self.evidence["package_after"] = inventory(tree(self.package))
            self.evidence["passed"] = True
            verify(self.evidence, self.output, self.exe.parent, self.ordinary, self.evidence["commit"])
        except BaseException as error:
            self.evidence["passed"] = False
            self.evidence["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            if self.client:
                self.client.cleanup()
            if self.host:
                self.host.abort()
            if self.handle:
                self.ui.close_handle(self.handle)
            (self.output / "check.json").write_text(json.dumps(self.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        return dict(schema=SCHEMA, passed=True, cli_cases=len(self.evidence["cli_runs"]),
                    native_observations=len(self.evidence["observations"]), production_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "ordinary", "bank", "model", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(Proof(args.exe, args.ordinary, args.bank, args.model, args.output, args.commit).run(), sort_keys=True))
