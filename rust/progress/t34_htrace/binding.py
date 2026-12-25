"""Exact retained inputs for a diagnostic-only d780 handle trace."""
import hashlib
from pathlib import Path

REPOSITORY = "joker1228550/Pianino-Autoplay"
PRODUCT = "d780abf8f0649897f15066525c6dd5f758de0cf0"
RUN = 51748580040
ARTIFACT = 17833543362
ARTIFACT_NAME = "authority-strict-short-51748580040-1"
ARCHIVE_BYTES = 31091167
ARCHIVE_SHA = "75c1f970c49b9999bc51910bac74ed953023a96002e100e1896be41eb9aa2969"
EXE_SHA = "978f90deeaa5f9cf7d3628696d8f2b6c04d6e58d662d97ff2fe7ad5f849666de"
WORKER_SHA = "8394b1a796d21a8bd354fabd4dc0f26a2be03411fff3efc88d7745fdd2aea43a"
BANK_SHA = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
LOADER_SHA = "aab9cedc175f7c4173a864e4d8b5708ccde7a2bd5fd07ea7365e85944e6aaff3"
MIDI_SHA = "f1a54737b6b68650a7b27110043a0d8bf4c91d5274a5eea1c0ce07149c7fc403"
INPUTS_SHA = "258d5e156de5f7cb0b05b2767f29478c9f0aef6c2f9a676334be3fef3cd486ee"
TOOLS_COUNT = 340
TOOLS_SHA = "ebd410e8d90cacbe5af28b4eb1d6f1334d921b41eeaeba3d2db4e775c0b76857"
MAX_ARCHIVE_EXPANDED = 256 * 1024 * 1024
HARNESS_FILES = (
    ".github/workflows/pianino-t34-htrace.yml",
    ".github/workflows/pianino-t34-idle.yml",
    ".github/workflows/pianino-t34-module-identity.yml",
    "rust/progress/t34_htrace/.gitattributes",
    "rust/progress/t34_htrace/README.md",
    "rust/progress/t34_htrace/binding.py",
    "rust/progress/t34_htrace/capture.py",
    "rust/progress/t34_htrace/controller.py",
    "rust/progress/t34_htrace/failure.py",
    "rust/progress/t34_htrace/fixtures/after_client_exit.json",
    "rust/progress/t34_htrace/fixtures/after_client_exit.raw",
    "rust/progress/t34_htrace/idle.py",
    "rust/progress/t34_htrace/idle_capture.py",
    "rust/progress/t34_htrace/idle_receipt.py",
    "rust/progress/t34_htrace/module_capture.py",
    "rust/progress/t34_htrace/module_identity.py",
    "rust/progress/t34_htrace/module_receipt.py",
    "rust/progress/t34_htrace/prepare.py",
    "rust/progress/t34_htrace/protocol.py",
    "rust/progress/t34_htrace/receipt.py",
    "rust/progress/t34_htrace/stage_client.py",
    "rust/progress/t34_htrace/synthetic_helper.py",
    "rust/progress/t34_htrace/test_idle.py",
    "rust/progress/t34_htrace/test_module_identity.py",
    "rust/progress/t34_htrace/test_protocol.py",
    "rust/progress/t34_htrace/test_stage.py",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    value = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def harness_binding(repo):
    root = Path(repo)
    folder = root / "rust/progress/t34_htrace"
    observed = {p.relative_to(root).as_posix() for p in folder.rglob("*")
                if p.is_file() and "__pycache__" not in p.parts}
    expected = {name for name in HARNESS_FILES if name.startswith("rust/progress/t34_htrace/")}
    require(observed == expected, "diagnostic harness file inventory differs")
    files = []
    for name in HARNESS_FILES:
        path = root / name
        require(path.is_file() and not path.is_symlink(), "linked or missing diagnostic source")
        files.append({"file": name, "bytes": path.stat().st_size, "sha256": sha(path)})
    return {"schema": "pianino.t34-htrace-source.v2", "files": files}


def source_binding(repo):
    """Bind every existing Python/PowerShell helper, with original LF bytes."""
    value = hashlib.sha256()
    count = 0
    for path in sorted((Path(repo) / "rust/baseline/tools").iterdir(), key=lambda p: p.name):
        if path.is_file() and path.suffix in (".py", ".ps1"):
            require(not path.is_symlink(), "linked baseline tool")
            value.update(path.name.encode() + b"\0" + bytes.fromhex(sha(path)))
            count += 1
    require(count == TOOLS_COUNT and value.hexdigest() == TOOLS_SHA,
            "existing baseline helpers differ from exact d780")
    require(sha(Path(repo) / "rust/fixtures/neon-etude.mid") == MIDI_SHA,
            "existing original synthetic fixture differs")
    return {"files": count, "sha256": value.hexdigest(), "product_commit": PRODUCT}


def retained_binding(folder):
    import json

    root = Path(folder)
    require(sha(root / "inputs.json") == INPUTS_SHA, "retained input manifest changed")
    inputs = json.loads((root / "inputs.json").read_text(encoding="utf-8"))
    require(inputs["schema"] == "pianino.draft-transfer.focused-inputs.v1"
            and inputs["commit"] == PRODUCT, "wrong retained source identity")
    expected = {"exe_sha256": ("pianino-neon.exe", EXE_SHA),
                "worker_sha256": ("pianino-profile.exe", WORKER_SHA),
                "bank_sha256": ("piano.bin", BANK_SHA),
                "loader_sha256": ("WebView2Loader.dll", LOADER_SHA)}
    for key, (name, digest) in expected.items():
        path = root / "bin" / name
        require(path.is_file() and not path.is_symlink()
                and inputs[key] == digest == sha(path), "retained input changed: " + key)
    require(inputs["midi_sha256"] == MIDI_SHA, "retained fixture binding differs")
    fonts = inputs["fonts"]
    require(isinstance(fonts, dict) and len(fonts) == 7, "retained font set differs")
    for name, digest in fonts.items():
        require(Path(name).name == name and name not in (".", ".."), "invalid font name")
        path = root / "bin/fonts" / name
        require(path.is_file() and not path.is_symlink() and sha(path) == digest,
                "retained font changed")
    return {"run": RUN, "artifact": ARTIFACT, "archive_sha256": ARCHIVE_SHA,
            "product_commit": PRODUCT, "exe_sha256": EXE_SHA,
            "inputs_sha256": sha(root / "inputs.json")}
