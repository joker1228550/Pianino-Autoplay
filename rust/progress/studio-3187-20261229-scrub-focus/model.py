"""Run exact playback.rs against a small host-side Win32 capture contract model.

No production source rewriting or native/Windows acceptance is claimed.
"""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", required=True, type=Path)
    parser.add_argument("--rustc", default="rustc")
    args = parser.parse_args()
    source = args.source.resolve()
    model = Path(__file__).with_suffix(".rs").read_text()
    literal = str(source).replace("\\", "\\\\").replace('"', '\\"')
    model = model.replace("__PLAYBACK_SOURCE__", literal)
    with tempfile.TemporaryDirectory(prefix="pianino-scrub-model-") as directory:
        root = Path(directory)
        harness = root / "model.rs"
        harness.write_text(model)
        # Candidate imports GetCapture from user32. The test executable owns
        # that symbol; an empty local archive satisfies the link declaration.
        subprocess.run(["ar", "cr", str(root / "libuser32.a")], check=True)
        subprocess.run(
            [args.rustc, "--edition=2024", "-L", str(root), str(harness),
             "-o", str(root / "model")],
            check=True,
        )
        run = subprocess.run([str(root / "model")], capture_output=True, text=True)
        report = {
            "source_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
            "kind": "host_contract_model_exact_production_source",
            "native_executed": False,
            "exit_code": run.returncode,
            "observations": json.loads(run.stdout),
            "stderr": run.stderr,
        }
        print(json.dumps(report, indent=2))
        return run.returncode


if __name__ == "__main__":
    raise SystemExit(main())
