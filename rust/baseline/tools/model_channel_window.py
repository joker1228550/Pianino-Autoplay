"""Actual CNG-trusted channel metadata over public HTTPS, fail-closed download,
and real Windows manager controls. The immutable network fixture intentionally
serves an invalid ZIP; successful signed ZIP streaming is independently proved
by the same Rust staging routine with a test transport and the actual graph.
No production trust, no publication of new model weights.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import zipfile

from model_package_receipt import FIXTURE, MODEL, MODEL_HASH, receipt, IDS
import recognition_window as native
from model_package_window import ModelWindow
from browser_window import Win32

BASE = Path(__file__).resolve().parents[2]
MANIFEST = "cfd678c46a0127272812a118769a3f87ab03a90517b832c40638d33cb95fb425"
ANCHOR = "c427e65083aada226a97da938939f63f2dd8f3441553d88ec8d06bb7df750fcd"


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def make_zip(model, output):
    values = {name: (FIXTURE / name).read_bytes()
              for name in ("models.manifest", "publisher.rsa", "models.sig")}
    values.update({MODEL: model.read_bytes(),
                   "LICENSE.txt": (BASE/"crates/recognition/BasicPitch-Apache-2.0.txt").read_bytes(),
                   "NOTICE.txt": (BASE/"crates/recognition/NOTICE.md").read_bytes()})
    require(digest(values["models.manifest"]) == MANIFEST and
            digest(values["publisher.rsa"]) == ANCHOR and
            digest(values[MODEL]) == MODEL_HASH, "Fixture identity changed")
    with zipfile.ZipFile(output, "x") as archive:
        for name, value in sorted(values.items()):
            item = zipfile.ZipInfo(name)
            item.compress_type = zipfile.ZIP_STORED
            item.external_attr = 0o100644 << 16
            archive.writestr(item, value)
    print(json.dumps(dict(fixture_bytes=output.stat().st_size, sha256=digest(output.read_bytes()))))


def command(exe, args, success, env=None):
    p = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=90, env=env)
    require(p.returncode == (0 if success else 3),
            f"Unexpected command status: {p.returncode} {p.stderr[-1000:]!r}")
    return p.stdout.decode("utf-8").replace("\r\n","\n"), p.stderr.decode("utf-8").replace("\r\n","\n")


def read_offer(text):
    fields = dict(line.split("=",1) for line in text.splitlines())
    require(len(fields) == 8 and fields == dict(
        status="model-channel-verified", engine="basic-pitch", sequence="1",
        manifest=MANIFEST, files="3", bytes="244048", **{"archive.bytes":"unknown"},
        activation="none"), "Incorrect signed offer receipt")
    return fields


def download_failure(worker, target, sequence=1, manifest=MANIFEST):
    with subprocess.Popen([str(worker), "--models-channel-download-stdin",
                           "basic-pitch", str(sequence), manifest, str(target)],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as p:
        try:
            p.stdin.write(b"S")
            p.stdin.flush()
            p.wait(timeout=240)
            out, err = p.stdout.read(), p.stderr.read().decode("utf-8")
            require(p.returncode == 3 and not out and not target.exists(),
                    f"Invalid remote ZIP was accepted: {out!r}")
        finally:
            if p.poll() is None:
                p.kill()
                p.wait(timeout=10)
    require(not list(target.parent.glob(".pianino-link-*")), "Normal failure leaked private stage")
    return err


def proof(worker, ordinary, neon, bank, local_zip, output):
    output.mkdir(parents=True, exist_ok=False)
    # Environment variables in a running ordinary binary cannot configure a
    # compiled publisher or origin.
    env = dict(os.environ, PN_MODEL_ANCHOR=ANCHOR,
               PN_MODEL_CHANNEL="https://example.org/invalid-runtime-channel")
    out, err = command(ordinary, ["--models-channel-check","basic-pitch"], False, env)
    require(not out and "не настроен" in err, "Ordinary binary accepted runtime trust")
    out, err = command(worker, ["--models-channel-check","basic-pitch"], True)
    require(not err, "Signed HTTPS check emitted error")
    offer = read_offer(out)
    out, _ = command(worker, ["--models-channel-check","dettato-native"], False)
    require(not out, "Missing other engine accepted")
    bad = download_failure(worker, output/"bad.zip")
    require("link-progress=validate;" in bad and "link-progress=publish;" not in bad,
            "Invalid archive not checked before publication")
    stale = download_failure(worker, output/"stale.zip", sequence=2)
    require("link-progress=" not in stale, "Stale approval contacted ZIP")
    local, err = command(worker, ["--models-zip-plan",local_zip], True)
    require(not err and receipt(local.encode())["manifest"] == MANIFEST,
            "Existing signed ZIP fallback broke")
    # Exercise the ordinary owner/window, actual native controls, and the CI
    # substitution for the modal Save filename. No model is activated.
    target = output/"gui-bad.zip"
    host = native.HostedWindow(neon, bank, output/"profile", model_channel_target=target)
    ui = Win32()
    panel = None
    try:
        initial_model = host.text(104)
        host.click(127)
        def locate():
            nonlocal panel
            windows = ui.find(host.process, "Pianino.Neon.Models")
            if len(windows) == 1:
                panel = ModelWindow(host, windows[0])
                return all(native.child(panel.hwnd, ident) for ident in IDS)
            return False
        host.wait(locate, "actual models panel")
        require(not panel.enabled(119), "Download without explicit signed offer")
        panel.click(117)
        panel.wait(lambda: panel.enabled(119), "signed HTTPS offer", 60)
        require("basic-pitch" in panel.text(113) and "размер ZIP неизвестен" in panel.text(113),
                "Wrong native offer information")
        capture = panel.capture(output/"channel.png")
        capture["geometry"] = panel.geometry()
        panel.click(119)
        panel.wait(lambda: panel.enabled(117), "invalid ZIP refusal", 240)
        require(not target.exists() and not panel.enabled(106) and host.text(104)==initial_model,
                "Failed remote ZIP changed install/selection")
        panel.click(118)
        panel.wait(lambda: panel.enabled(117), "unavailable separate engine", 60)
        require(not panel.enabled(119), "Unverified second engine left download enabled")
        panel.set(101, local_zip)
        panel.click(103)
        panel.wait(lambda: panel.enabled(106), "existing local signed ZIP remains usable", 30)
        require(host.text(104)==initial_model and not host.row(), "Check activated model/queue")
        hwnd=panel.hwnd
        panel.click(114)
        host.wait(lambda: not ui.is_window(hwnd), "model manager close")
        host.close()
    finally:
        host.abort()
    result = dict(schema="pianino.model-channel.live.v1", signed_offer=offer,
                  actual_https=True, invalid_archive_refused=True, stale_offer_refused=True,
                  other_engine_missing_refused=True, runtime_trust_refused=True,
                  native_manager=True, local_signed_zip_fallback=True, capture=capture,
                  successful_remote_zip=False, production_publisher=False, activation=False)
    (output/"check.json").write_text(json.dumps(result, ensure_ascii=False, indent=2)+"\n",
                                     encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action",required=True)
    p = sub.add_parser("fixture")
    p.add_argument("model",type=Path)
    p.add_argument("zip",type=Path)
    p = sub.add_parser("proof")
    for name in ("worker","ordinary","neon","bank","zip","output"):
        p.add_argument(name,type=Path)
    a = parser.parse_args()
    if a.action == "fixture":
        make_zip(a.model.resolve(),a.zip.resolve())
    else:
        proof(*(getattr(a,n).resolve() for n in ("worker","ordinary","neon","bank","zip","output")))
