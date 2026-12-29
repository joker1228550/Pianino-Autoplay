"""Model the accepted pre-picker boundary with exact production playback.rs.

This does not execute a native picker or the full document/shortcut route.
The source-bound document call site selects whether the model invokes the
actual cancellation helper before simulating the two borrowed callbacks.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--mode", choices=("before", "after"), required=True)
    parser.add_argument("--rustc", default="rustc")
    args = parser.parse_args()
    source = args.root.resolve() / "rust/crates/neon/src/win/playback.rs"
    document = source.with_name("document.rs")
    call = document.read_text().split("fn change(", 1)[1].split("pub(super) fn retarget", 1)[0]
    before = args.mode == "before"
    if before:
        assert "None => pick(hwnd, Dialog::Open)?," in call
        assert "playback::cancel_scrub" not in call
    else:
        guard = call.index("ready_to_change(app)?;")
        cancel = call.index("playback::cancel_scrub(hwnd, app);")
        picker = call.index("pick(hwnd, Dialog::Open)?")
        assert guard < cancel < picker
    model_path = Path(__file__).with_suffix(".rs")
    model = model_path.read_text()
    literal = str(source).replace("\\", "\\\\").replace('"', '\\"')
    model = model.replace("__PLAYBACK_SOURCE__", literal)
    with tempfile.TemporaryDirectory(prefix="pianino-scrub-picker-model-") as directory:
        temporary = Path(directory)
        harness = temporary / "model.rs"
        harness.write_text(model)
        # GetCapture is supplied by this host model. No Win32 DLL is loaded.
        subprocess.run(["ar", "cr", str(temporary / "libuser32.a")], check=True)
        command = [args.rustc, "--edition=2024", "-L", str(temporary), str(harness),
                   "-o", str(temporary / "model")]
        if not before:
            command.extend(["--cfg", "cancel_before_picker"])
        subprocess.run(command, check=True)
        result = subprocess.run([str(temporary / "model")], capture_output=True, text=True)
        report = dict(kind="host_pre_picker_model_exact_playback_source", native_executed=False,
                      native_picker_executed=False, full_document_route_executed=False,
                      mode=args.mode, pre_picker_cancel=not before,
                      source_sha256=digest(source), document_sha256=digest(document),
                      model_sha256=digest(model_path), driver_sha256=digest(Path(__file__)),
                      exit_code=result.returncode, observations=json.loads(result.stdout),
                      stderr=result.stderr)
        print(json.dumps(report, indent=2))
        return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
