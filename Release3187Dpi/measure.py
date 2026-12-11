"""Second Windows host for the exact native candidate. Does not start a live game."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

HERE = Path(__file__).resolve().parent
APP = "Tower Unite Instrument Autoplayer.exe"
TREE = "626b22b281f45403a6f9b6cfe652e9d298faa209f9df7149c14bf156a8058e12"
RUNTIME_SET = "301073f5ebef6ac6e5daebbfb27508dad5b61ee460e00893578c3332c21ced33"
MANIFEST = "786a5e79d8ce51eddfbc4be5f7124164254d943f34f6bf4c1fff56c0809b6a53"
CONFIG = "6dc7674281a2a8da7c8d71bfda77448db70c3fcca9c19d2d85dc8c479c25b710"
WINDOWS = {"PerformanceSetup3187", "NeonNotificationSettings3187", "PerformanceCalibration3187",
           "PerformancePlayLocal3187", "PerformanceHistory3187"}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read(path):
    return json.loads(path.read_bytes().decode("utf-8-sig"))


def run():
    require(os.name == "nt" and os.environ.get("GITHUB_ACTIONS") == "true", "Hosted Windows required")
    root = Path(os.environ["RUNNER_TEMP"]) / "pianino3187"
    safe = root / "Safe"
    runtime = root / "Runtime"
    facts = read(safe / "scale-host.json")
    require(facts["host_125_available"] is True and facts["fresh_window_dpi"] == facts["fresh_graphics_dpi"] == 120,
            "Windows did not expose 120 DPI")
    identity = read(root / "Evidence/Build/runtime-identity.json")
    files = identity["files"]
    require(identity["version"] == "3.18.7.0" and len(files) == 26 and
            read(root / "Evidence/source-identity.json")["candidate_tree_sha256"] == TREE and
            sha(json.dumps(files, sort_keys=True).encode()) == RUNTIME_SET, "Different native build")

    def verify():
        require(all(sha((runtime / name).read_bytes()) == digest for name, digest in files.items()),
                "Runtime bytes changed")

    verify()
    manifest = re.findall(rb"<assembly[\s>][\s\S]{1,16000}?</assembly>", (runtime / APP).read_bytes())
    require(len(manifest) == 1 and sha(manifest[0]) == MANIFEST, "Application manifest mismatch")
    config = (runtime / (APP + ".config")).read_bytes()
    require(sha(config) == CONFIG, "Application config mismatch")
    manifest_file = root / "production.manifest"
    manifest_file.write_bytes(manifest[0])
    compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    host = runtime / "MeasuredHost.exe"
    subprocess.run([compiler, "/nologo", "/langversion:5", "/platform:anycpu", "/target:exe",
                    "/r:System.Core.dll", "/r:System.Drawing.dll", "/r:System.Windows.Forms.dll",
                    "/r:System.Web.Extensions.dll", "/win32manifest:"+str(manifest_file),
                    "/out:"+str(host), HERE / "MeasuredHost.cs"], check=True, timeout=60)
    require(manifest[0] in host.read_bytes(), "Host lacks the production manifest")
    host.with_suffix(".exe.config").write_bytes(config)

    profile = root / "PrivateDpiProfile"
    env = os.environ.copy()
    for key in ("PROFILE_ROOT", "SETTINGS_PROFILE", "PLAYLIST_PROFILE", "LOGS_PROFILE", "BROWSER_PROFILE", "LEGACY_SONGS"):
        directory = profile / key
        directory.mkdir(parents=True)
        env["PIANINO_"+key] = str(directory)
    env["PIANINO_OFFLINE_METADATA"] = "1"
    env["PIANINO_NEON3180_SCREENSHOTS"] = str(safe)
    settings = profile / "SETTINGS_PROFILE"
    (settings / "updates").mkdir()
    (settings / "updates/channel.json").write_text('{"SchemaVersion":1,"Mode":2,"ChannelOrigin":"official"}')
    (settings / "workspace").mkdir()
    (settings / "workspace/interface.json").write_text(
        '{"TextScalePercent":100,"Compact":false,"MusicalOverview":true,"GuideDismissed":false}')
    samples = safe / "measured-windows.json"
    process = subprocess.run([host, samples], cwd=profile, env=env, timeout=210, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT)
    verify()
    log = process.stdout.decode("utf-8-sig", errors="replace")
    for line in log.splitlines():
        if line.startswith(("RESULT:", "GEOMETRY3187", "FAIL ", "FAIL:")):
            print(line[:500])
    results = re.findall(r"^RESULT: (\d+) checks, (\d+) failures\.$", log.replace("\r",""), re.M)
    measurements = read(samples)
    measured = {m["window"] for m in measurements}
    valid_dpi = measured == WINDOWS and all(m["native_dpi"] == m["graphics_x"] == m["graphics_y"] == 120
                                            for m in measurements)
    images = {p.name: sha(p.read_bytes()) for p in sorted(safe.glob("performance3187-*.png"))}
    checks = int(results[0][0]) if len(results) == 1 else 0
    passed = (process.returncode == 0 and checks >= 174 and results[0][1] == "0" and valid_dpi and len(images) == 28)
    report = dict(schema="pianino-performance-dpi3187-v1", passed=passed, measured_120=valid_dpi,
                  source_tree_sha256=TREE, runtime_files=files, screenshots_sha256=images,
                  results=results, exit_code=process.returncode, live_game=False, physical_input=False,
                  publication_ready=False)
    (safe / "dpi-report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("Measured windows", sorted(measured), "screenshots", len(images), "suite exit", process.returncode)
    require(passed, "DPI observations, suite or captures incomplete")


if __name__ == "__main__":
    run()
