"""Portable readback for the small native desktop preference scenario."""
from hashlib import sha256
from collections import Counter
import json
from pathlib import Path
import re
import struct
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SOURCE_FILES = (
    "rust/crates/neon/src/desktop_settings.rs",
    "rust/crates/neon/src/desktop_settings/disk.rs",
    "rust/crates/neon/src/desktop_settings/tests.rs",
    "rust/crates/neon/src/desktop_settings/legacy.rs",
    "rust/crates/neon/src/desktop_settings/legacy/tests.rs",
    "rust/crates/neon/src/desktop_settings/legacy_hud.rs",
    "rust/crates/neon/src/desktop_settings/legacy_hud/tests.rs",
    "rust/crates/neon/src/desktop_settings/native_hud.rs",
    "rust/crates/neon/src/hud.rs",
    "rust/crates/neon/src/hud/oracle_tests.rs",
    "rust/crates/neon/src/main.rs",
    "rust/crates/neon/src/win.rs",
    "rust/crates/neon/src/win/desktop_settings.rs",
    "rust/crates/neon/src/win/document.rs",
    "rust/crates/neon/src/win/accessibility/actions.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs",
    "rust/crates/neon/src/win/sound.rs",
    "rust/crates/neon/src/win/shortcuts.rs",
    "rust/crates/neon/src/win/notice_bridge.rs",
    "rust/crates/neon/src/canvas.rs",
    "rust/crates/neon/src/canvas/accessibility.rs",
    "rust/crates/neon/src/canvas/game/acapella.rs",
    "rust/crates/neon/src/canvas/hud_controls.rs",
    "rust/crates/neon/src/canvas/overlay.rs",
    "rust/crates/neon/src/canvas/overlay/ink.rs",
    "rust/crates/neon/src/canvas/music.rs",
    "rust/crates/neon/src/canvas/shortcuts.rs",
    "rust/crates/neon/src/canvas/source/notation.rs",
    "rust/crates/neon/src/canvas/sound.rs",
    "rust/crates/neon/src/midi_import_settings/tests.rs",
    "rust/crates/neon/src/preparation_settings/tests.rs",
    "rust/baseline/tools/legacy_hud_fixture.py",
    "rust/baseline/tools/legacy_hud_window.py",
    "rust/baseline/tools/legacy_hud_receipt.py",
    "rust/baseline/tools/desktop_settings_window.py",
    "rust/baseline/tools/desktop_settings_receipt.py",
    "rust/baseline/tools/browser_window.py",
    "rust/baseline/tools/browser_receipt.py",
)

SCHEMA = "pianino.desktop-settings.native.v1"
FRAMES = ("desktop-hud-draft.png", "desktop-output-remember.png",
          "desktop-output-disconnected.png", "desktop-settings-invalid-profile.png")
DEFAULT = {710:0, 711:0, 712:50, 713:45, 714:100, 715:245, 716:0, 717:65, 718:0}
EXPECTED = (
    ("defaults_no_activation", DEFAULT),
    ("hud_draft", {710:1, 712:55, 714:105, 715:235, 716:1}),
    ("hud_cancel", DEFAULT),
    ("hud_saved", {710:0, 711:0, 712:55, 716:1, 717:65}),
    ("picker_remember_draft", {720:1, 722:1, 717:65, 718:0}),
    ("picker_cancel", {720:0, 722:-1, 717:65, 718:0}),
    ("audio_save_refused", {720:1, 721:1, 717:65, 718:0}),
    ("audio_saved", {717:55, 718:1, 711:0, 712:55, 716:1}),
    ("same_profile_restart", {710:0, 711:0, 712:55, 716:1, 717:55, 718:1}),
    ("hud_save_refused", {710:1, 712:60, 719:1, 717:55, 718:1}),
    ("hud_error_cancel", {710:0, 712:55, 716:1, 717:55, 718:1, 719:0}),
    ("separate_profile_defaults", DEFAULT),
    ("missing_endpoint_preserved", {711:0, 717:55, 718:1, 712:55, 716:1}),
    ("missing_endpoint_visible", {722:3, 717:55, 718:1, 720:0}),
    ("corrupt_profile_visible", {710:0, 711:0, 717:65, 718:0, 719:1}),
)


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def checked_file(root, row, maximum):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and name not in (".", ".."), "invalid settings file path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= maximum, f"missing or large file: {name}")
    data = path.read_bytes()
    require(sha256(data).hexdigest() == row.get("sha256"), f"settings file hash differs: {name}")
    return data


def verify(path, exe, commit):
    """Verify observed states and retained bytes; return a package summary.

    `path` is desktop-settings-check.json or its containing directory. This
    validates a recorded software scenario, not devices or screen-reader UX.
    """
    path = Path(path)
    receipt = path if path.name == "desktop-settings-check.json" else path / "desktop-settings-check.json"
    root = receipt.parent
    require(receipt.is_file() and receipt.stat().st_size <= 128 * 1024, "settings receipt missing or too large")
    report = json.loads(receipt.read_bytes())
    executable = Path(exe)
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "settings source identity differs")
    require(report.get("exe_sha256") == sha256(executable.read_bytes()).hexdigest(), "settings executable differs")
    require(report.get("passed") is True and report.get("clean_exits") == 5, "native settings did not finish")
    require(all(report.get(k) is False for k in ("physical_input", "physical_sound", "physical_game"))
            and report.get("fixture_device_only") is True, "settings scope differs")
    observations = report.get("observations")
    require(isinstance(observations, list) and len(observations) == len(EXPECTED), "settings observations incomplete")
    count = 0
    for row, (name, expected) in zip(observations, EXPECTED):
        require(row.get("step") == name and row.get("frame") == 0 and row.get("audition") == 0, f"unexpected settings state: {name}")
        values = row.get("values", {})
        require(set(values) == {str(k) for k in range(710, 723)}
                and all(type(v) is int for v in values.values()), "settings metrics shape differs")
        for key, value in expected.items():
            require(values[str(key)] == value, f"settings metric {name}/{key} differs")
            count += 1
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(FRAMES), "settings capture inventory differs")
    for row in captures:
        data = checked_file(root, row, 4 * 1024 * 1024)
        width, height, rgb = png_pixels(data, frame_size=(880, 520))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(row.get("width") == width and row.get("height") == height and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes"
                and type(row.get("colors")) is int and row["colors"] == len(colors)
                and len(colors) >= 8 and sum(v for c, v in colors.items() if max(c) > 150) >= 100,
                "settings capture geometry/origin/pixels differ")
    files = report.get("files", [])
    names = ("desktop-settings-saved.v1", "desktop-settings-disconnected.v1", "desktop-settings-corrupt.v1")
    require([row.get("file") for row in files] == list(names), "settings profile inventory differs")
    values = [checked_file(root, row, 4096) for row in files]
    base = b"PNDESK4\0" + bytes([55, 45, 100, 245, 1, 55])
    native = bytes([0, 100, 100, 184, 11, 1, 0])
    for data, endpoint in zip(values[:2], (b"fixture-a", b"remembered-disconnected-endpoint")):
        require(data == base + struct.pack("<H", len(endpoint)) + native + endpoint, "retained preference values differ")
    require(values[2] == b"future settings schema", "damaged source was changed")
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "settings source manifest differs")
    for row in sources:
        source = ROOT / row["file"]
        require(source.is_file() and not source.is_symlink()
                and sha256(source.read_bytes()).hexdigest() == row.get("sha256"),
                f"settings source hash differs: {row['file']}")
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"],
                observations=len(observations), checked_values=count, captures=len(captures),
                profiles=len(files), clean_exits=5, passed=True,
                receipt_sha256=sha256(receipt.read_bytes()).hexdigest())
