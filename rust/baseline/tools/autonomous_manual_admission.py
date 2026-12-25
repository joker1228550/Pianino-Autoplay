#!/usr/bin/env python3
"""Normal ARM_MANUAL Panel admission against an owned Windows target.

The selected command handler and actual MessageBox buttons are exercised.
No physical click on the drawn ARM button, game, VAC or user profile is used.
"""
from __future__ import annotations

import argparse
import copy
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import time

import autonomous_manual_target as target
from autonomous_audio_lifetime import build, execute, git, sha

BASE = "5fb0a4fd22d6fdac032691855cc5b65967996361"
BASE_TREE = "a6799778fc2101033c8de1dc7176e646a9d6e51d"
TEST = "rust/crates/neon/src/win/game/acapella/manual_admission_tests.rs"
RUNNER = "rust/baseline/tools/autonomous_manual_admission.py"
WORKFLOW = ".github/workflows/pianino-manual-admission.yml"
CHANGED = {target.TEST: "M", TEST: "A", RUNNER: "A", WORKFLOW: "A"}
SOURCES = tuple(dict.fromkeys((*target.SOURCES, TEST, RUNNER, WORKFLOW,
    "rust/crates/neon/src/win/game/acapella/picker.rs",
    "rust/crates/neon/src/win/music.rs", "rust/crates/neon/src/shortcuts.rs")))
NAME = "win::game::acapella::controls::manual_target_tests::manual_admission_tests::native_manual_panel_admission_owned_target"
CAPTURE = "panel-partial-live-strip"
FINISHED = ("normal_panel_ci_false", "normal_target_picker",
    "consent_no_then_three_yes", "no_other_route_or_vocal_binding",
    "three_panel_jobs_clean", "retained_process_closed")
# stage, phase, credited notes, notes remaining in the current chord.
EXPECTED = (
    ("no_target_refused", "None", -1, -1),
    ("owned_target_selected", "None", -1, -1),
    ("consent_no_idle", "None", -1, -1),
    ("first_armed", "AwaitingStart", 0, 3),
    ("first_started", "Playing", 0, 3),
    ("first_partial", "Playing", 1, 2),
    ("first_paused", "Paused", 1, 2),
    ("first_resumed", "Playing", 1, 2),
    ("first_second_note", "Playing", 2, 1),
    ("hotkey_stop_clean", "Closed", 2, 1),
    ("second_armed_fresh", "AwaitingStart", 0, 3),
    ("second_partial", "Playing", 1, 2),
    ("panel_stop_clean", "Closed", 1, 2),
    ("third_armed_fresh", "AwaitingStart", 0, 3),
    ("third_resumed", "Playing", 0, 3),
    ("focus_loss_clean", "Closed", 0, 3),
)
FIELDS = ("stage", "focus", "target", "busy", "manual", "phase", "hits",
          "remaining", "visible", "foreground", "cleanup", "recovery",
          "panel_error", "runtime_error", "ui_owner")
require = target.require


def panels(text: str) -> list[dict]:
    rows = []
    for line in text.splitlines():
        values = line.split("\t")
        require(len(values) == len(FIELDS), "Malformed Panel observation")
        row = dict(zip(FIELDS, values, strict=True))
        for field in set(FIELDS) - {"stage", "phase", "recovery"}:
            row[field] = target.integer(row[field])
        rows.append(row)
    return rows


def validate_panels(rows: list[dict]) -> None:
    require([r["stage"] for r in rows] == [r[0] for r in EXPECTED],
            "Missing, repeated or reordered normal Panel boundary")
    owners = {r["ui_owner"] for r in rows}
    require(len(owners) == 1 and min(owners) > 0, "Panel owner changed during admission")
    for row, (stage, phase, hits, remaining) in zip(rows, EXPECTED, strict=True):
        active = phase not in {"None", "Closed"}
        closed = phase == "Closed"
        failed = stage == "focus_loss_clean"
        require((row["phase"], row["hits"], row["remaining"]) == (phase, hits, remaining),
                "Normal handler lost Guide progress or fresh admission: " + stage)
        require(row["target"] == int(stage != "no_target_refused"), "Target admission differs")
        require(row["busy"] == row["manual"] == row["visible"] == int(active),
                "Manual worker/Strip ownership differs from Panel lifecycle")
        require(row["cleanup"] == int(closed), "Panel did not join its closed worker")
        require(row["recovery"] == ("Unavailable" if active else "Ready"),
                "Lease is not exclusive while active or released after Stop")
        require(row["foreground"] == int(phase != "None" and not failed),
                "Consent/NOACTIVATE/focus-loss boundary differs")
        require(row["runtime_error"] == int(failed)
                and row["panel_error"] == int(failed or stage == "no_target_refused"),
                "Missing target/focus refusal or unexpected normal-route error")
        focus = 0x937 if stage == "owned_target_selected" else 0x939 if stage == "panel_stop_clean" else 0x954
        require(row["focus"] == focus, "Normal command handler did not retain its actual focus")


def validate_consents(texts: list[str], prompts: list[str], identity: dict) -> list[dict]:
    require(len(texts) == len(prompts) == 4, "Four real consent boundaries are required")
    rows = []
    for index, (text, prompt) in enumerate(zip(texts, prompts, strict=True)):
        values = list(map(target.integer, text.strip().split("\t")))
        require(len(values) == 13, "Malformed native consent identity")
        choice, clicked, owner, dialog, button, pid, tid, dialog_pid, dialog_tid, default, visible, valid, matched = values
        require(choice == clicked == (7 if index == 0 else 6), "Native consent decision differs")
        require(pid == dialog_pid == identity["controller_pid"] and tid == dialog_tid and tid > 0,
                "Dialog is not owned by the normal Panel thread/process")
        require(min(owner, dialog, button) > 0 and len({owner, dialog, button}) == 3
                and not ({owner, dialog, button} & {identity["target_hwnd"], identity["other_owned_hwnd"]}),
                "Consent HWND belongs to a target/foreign window")
        require(default == 7 and visible == valid == matched == 1,
                "Default No, visible own dialog, caption or exact target prompt not observed")
        label = f'Pianino owned Majestic manual target {identity["nonce"]} · PID {identity["target_pid"]}'
        require(label in prompt and all(fragment in prompt for fragment in (
            "правила сервера разрешают", "Pianino не отправляет нажатия",
            "не включает микрофон, MP3 или посадку", "При потере фокуса сеанс остановится",
            "Разрешить только этот сеанс?")), "Consent text lost its target or manual-route scope")
        rows.append(dict(choice=choice, clicked=clicked, owner_hwnd=owner, dialog_hwnd=dialog,
            button_hwnd=button, pid=pid, tid=tid, default_no=True, visible=True,
            native_button_message="BM_CLICK", target_bound_prompt=True))
    require(len({row["owner_hwnd"] for row in rows}) == 1, "Confirmation owner changed")
    return rows


def source_guards(root: Path) -> dict:
    require(git(root, "rev-parse", BASE + "^{tree}") == BASE_TREE, "Product B2 source identity differs")
    git(root, "merge-base", "--is-ancestor", BASE, "HEAD")
    require(not git(root, "status", "--porcelain", "--untracked-files=all"), "Proof source is dirty")
    changed = {}
    for line in git(root, "diff", "--name-status", BASE, "HEAD").splitlines():
        status, path = line.split("\t")
        require(path not in changed, "Repeated changed source path")
        changed[path] = status
    require(changed == CHANGED, "Proof exceeds the exact four test/runner/workflow paths")
    before = subprocess.check_output(["git", "-C", str(root), "show", BASE + ":" + target.TEST])
    marker = b"//! No game, profile helper, voice, PCM, endpoint or production CI bypass.\n"
    hook = b'#[path = "manual_admission_tests.rs"]\nmod manual_admission_tests;\n\n'
    require(before.count(marker) == 1
            and (root / target.TEST).read_bytes() == before.replace(marker, marker + hook),
            "Existing owned target/controller changed beyond the test-only module hook")
    test = (root / TEST).read_text(encoding="utf-8")
    require("Panel::open(" in test and "panel.command(self.0, false, ARM_MANUAL)" in test
            and "panel.command(owner.0, false, TARGET)" in test
            and "panel.command(owner.0, false, chosen)" in test,
            "Normal Panel, picker or manual handler path is missing")
    require("manual::Job::start" not in test and "authorized: true" not in test
            and not re.search(r"panel\.target\s*=", test), "Admission fixture bypasses the real handler")
    observer = test[test.index("fn native_class("):test.index("struct Owner(")]
    require("EnumThreadWindows" in observer and "SendMessageTimeoutW" in observer
            and "GetWindowTextW" not in observer
            and not re.search(r"\bSendMessageW\s*\(", observer)
            and re.search(r"PostMessageW\(button,\s*0xf5,\s*0,\s*0\)", observer),
            "Consent observation uses an unbounded read or bypasses the native button")
    return dict(target.source_guards(root), exact_four_proof_paths=changed,
        product_base=BASE, product_base_tree=BASE_TREE,
        original_owned_input_controller_unchanged=True, normal_panel_ci_false=True,
        normal_inventory_picker_and_native_consent=True, production_runtime_changed=False)


def validate_log(code: int, stdout: str, stderr: str) -> None:
    require(code == 0 and "panicked" not in stderr
            and "PN_MANUAL_PANEL_DIALOG_OBSERVER_FAILED" not in stderr,
            "Native normal Panel test failed")
    require(bool(re.search(r"(?m)^running 1 test\r?$", stdout))
            and bool(re.search(r"(?m)^test " + re.escape(NAME) + r" \.\.\. ok\r?$", stdout))
            and "test result: ok. 1 passed; 0 failed; 0 ignored;" in stdout,
            "Exactly one named native Panel test must pass")
    require(stderr.count("PN_MANUAL_PANEL_ADMISSION_COMPLETE\n") == 1,
            "Panel cleanup boundary was not reached")
    for stage, *_ in EXPECTED:
        require(stderr.count("PN_MANUAL_PANEL_STAGE " + stage + "\n") == 1,
                "Missing or repeated Panel stage " + stage)
    for index, choice in enumerate((7, 6, 6, 6)):
        require(stderr.count(f"PN_MANUAL_PANEL_CONSENT {index} {choice}\n") == 1,
                "Missing native consent boundary")
        for phase in ("BEFORE", "OBSERVED", "QUEUED", "RETURNED"):
            suffix = f" {choice}" if phase == "QUEUED" else ""
            require(stderr.count(f"PN_MANUAL_PANEL_DIALOG_{phase} {index}{suffix}\n") == 1,
                    "Missing or repeated raw native dialog phase " + phase)
    require(stderr.count("PN_MANUAL_LIVE_CAPTURE " + CAPTURE + "\n") == 1,
            "Actual live Strip pixels were not captured")


def run(root: Path, output: Path) -> dict:
    require(sys.platform == "win32", "Actual Windows execution is required")
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    report = dict(schema="pianino.manual-panel-admission.native.v1", passed=False,
        proof_commit=git(root, "rev-parse", "HEAD"), proof_tree=git(root, "rev-parse", "HEAD^{tree}"),
        product_base=BASE, product_base_tree=BASE_TREE, normal_panel_ci_false=True,
        scope="normal Panel handler and picker, native consent BM_CLICK, owned WindowInput/Guide/Stop",
        drawn_arm_button_mouse_click=False, physical_keyboard_acceptance=False,
        real_game_acceptance=False, physical_audio_acceptance=False, full_acceptance=False,
        profile_helper_present=False, audio_fixture_present=False,
        strict_t34_accepted=False, strict_t43_accepted=False)
    try:
        report["source_guards"] = source_guards(root)
        report["source_sha256"] = {path: sha(root / path) for path in SOURCES}
        report["rustc"] = subprocess.check_output(["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        require(report["rustc"].startswith("rustc 1.88.0 "), "Pinned Rust 1.88.0 is required")
        report["windows"] = platform.platform()
        executable = build(root, output.parent / (output.name + "-target"), logs, "manual-admission", "pianino-neon", True)
        runtime = output / "runtime"
        runtime.mkdir()
        actual = runtime / "native-manual-panel-tests.exe"
        shutil.copyfile(executable, actual)
        require(sha(actual) == sha(executable) and list(runtime.iterdir()) == [actual],
                "Manual admission runtime differs or includes a helper/audio file")
        report["executable_sha256"] = sha(actual)
        profile = output / "profile"
        profile.mkdir()
        fixture = output / "owned-target"
        env = {key: value for key, value in os.environ.items() if not key.startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(profile), APPDATA=str(profile), RUST_BACKTRACE="0",
                   PIANINO_MANUAL_NATIVE_DIR=str(fixture))
        started = time.monotonic()
        code, stdout, stderr = execute([str(actual), "--exact", NAME, "--ignored", "--nocapture", "--test-threads=1"],
            runtime, logs, "manual-panel-native", env, 90)
        report.update(exit_code=code, elapsed_seconds=time.monotonic() - started)
        validate_log(code, stdout, stderr)
        rows = panels((fixture / "panel.tsv").read_text(encoding="utf-8"))
        validate_panels(rows)
        report["panels"] = rows
        identity = target.validate_input(*((fixture / path).read_text(encoding="utf-8")
            for path in ("identity.tsv", "controller.tsv", "target.tsv")))
        require(identity["controller_edges"] == 22, "The three admitted sessions must have exactly 22 controller edges")
        report["input"] = identity
        texts = [(fixture / f"consent-{index}.tsv").read_text(encoding="utf-8") for index in range(4)]
        prompts = [(fixture / f"consent-{index}-prompt.txt").read_text(encoding="utf-8") for index in range(4)]
        report["consents"] = validate_consents(texts, prompts, identity)
        pick = (fixture / "picker.tsv").read_text(encoding="utf-8").strip().split("\t")
        require(len(pick) == 4 and 0x970 < int(pick[0]) <= 0x970 + 64
                and [int(pick[1]), int(pick[2])] == [identity["target_hwnd"], identity["target_pid"]]
                and pick[3].endswith(f'Pianino owned Majestic manual target {identity["nonce"]} · PID {identity["target_pid"]}'),
                "Normal picker did not select the exact retained owned target")
        report["picker"] = dict(command=int(pick[0]), hwnd=int(pick[1]), pid=int(pick[2]), label=pick[3])
        report["live_capture"] = target.validate_capture((fixture / (CAPTURE + ".bmp")).read_bytes(),
            (fixture / (CAPTURE + ".tsv")).read_text(encoding="utf-8"), identity["target_hwnd"])
        require((fixture / "completed.txt").read_text(encoding="utf-8").splitlines() == list(FINISHED),
                "Panel/lease/owned-target cleanup not confirmed")
        child_out = (fixture / "target.stdout.log").read_text(encoding="utf-8")
        child_err = (fixture / "target.stderr.log").read_text(encoding="utf-8")
        require("test " + target.CHILD + " ... ok" in child_out
                and "test result: ok. 1 passed; 0 failed; 0 ignored;" in child_out
                and "PN_MANUAL_OWNED_TARGET_CLOSED" in child_err and "panicked" not in child_err,
                "Owned target did not close normally")
        report["evidence_sha256"] = {str(path.relative_to(output)).replace("\\", "/"): sha(path)
            for path in sorted(output.rglob("*")) if path.is_file() and path != actual}
        report["passed"] = True
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def self_check() -> dict:
    rows = []
    for stage, phase, hits, remaining in EXPECTED:
        active = phase not in {"None", "Closed"}
        rows.append(dict(stage=stage, phase=phase, hits=hits, remaining=remaining,
            focus=0x937 if stage == "owned_target_selected" else 0x939 if stage == "panel_stop_clean" else 0x954,
            target=int(stage != "no_target_refused"), busy=int(active), manual=int(active), visible=int(active),
            foreground=int(phase != "None" and stage != "focus_loss_clean"), cleanup=int(phase == "Closed"),
            recovery="Unavailable" if active else "Ready", panel_error=int(stage in {"no_target_refused", "focus_loss_clean"}),
            runtime_error=int(stage == "focus_loss_clean"), ui_owner=9))
    validate_panels(panels("\n".join("\t".join(str(row[field]) for field in FIELDS) for row in rows)))
    controls = []
    for label, index, field, value in (
        ("missing target accepted", 0, "target", 1), ("consent No starts a worker", 2, "manual", 1),
        ("unjoined hotkey Stop", 9, "busy", 1), ("Panel Stop lost progress", 12, "hits", 0),
        ("repeated admission retains old hits", 10, "hits", 2), ("NOACTIVATE stole focus", 5, "foreground", 0),
        ("no exclusive lease", 3, "recovery", "Ready"), ("lease not released", 12, "recovery", "Unavailable"),
        ("no focus-loss error", 15, "runtime_error", 0), ("owner changed", 7, "ui_owner", 10),
        ("wrong command focus", 1, "focus", 0x954), ("hidden live Guide", 5, "visible", 0),
    ):
        invalid = copy.deepcopy(rows)
        invalid[index][field] = value
        try:
            validate_panels(invalid)
        except ValueError:
            controls.append(label)
        else:
            raise ValueError("Negative Panel control accepted: " + label)
    identity = dict(controller_pid=100, target_pid=200, target_hwnd=300, other_owned_hwnd=301, nonce="aabb")
    texts = [f"{choice}\t{choice}\t400\t500\t600\t100\t101\t100\t101\t7\t1\t1\t1" for choice in (7, 6, 6, 6)]
    prompt = "Pianino owned Majestic manual target aabb · PID 200\nправила сервера разрешают\nPianino не отправляет нажатия\nне включает микрофон, MP3 или посадку\nПри потере фокуса сеанс остановится\nРазрешить только этот сеанс?"
    prompts = [prompt] * 4
    validate_consents(texts, prompts, identity)
    for label, column, value in (("default Yes", 9, 6), ("foreign consent process", 7, 999),
                                ("target used as consent", 3, 300), ("hidden dialog", 10, 0),
                                ("No silently approved", 1, 6), ("wrong native caption", 11, 0)):
        invalid = texts.copy()
        fields = invalid[0].split("\t")
        fields[column] = str(value)
        invalid[0] = "\t".join(fields)
        try:
            validate_consents(invalid, prompts, identity)
        except ValueError:
            controls.append(label)
        else:
            raise ValueError("Negative consent control accepted: " + label)
    try:
        validate_consents(texts, [prompt.replace("aabb", "wrong")] + prompts[1:], identity)
    except ValueError:
        controls.append("wrong target in consent text")
    else:
        raise ValueError("Foreign target prompt accepted")
    stdout = f"running 1 test\ntest {NAME} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n"
    stderr = "".join("PN_MANUAL_PANEL_STAGE " + row[0] + "\n" for row in EXPECTED)
    stderr += "PN_MANUAL_PANEL_ADMISSION_COMPLETE\nPN_MANUAL_LIVE_CAPTURE " + CAPTURE + "\n"
    for index, choice in enumerate((7, 6, 6, 6)):
        stderr += f"PN_MANUAL_PANEL_CONSENT {index} {choice}\n"
        for phase in ("BEFORE", "OBSERVED", "QUEUED", "RETURNED"):
            suffix = f" {choice}" if phase == "QUEUED" else ""
            stderr += f"PN_MANUAL_PANEL_DIALOG_{phase} {index}{suffix}\n"
    validate_log(0, stdout, stderr)
    invalid_logs = []
    for phase in ("BEFORE", "OBSERVED", "QUEUED", "RETURNED"):
        suffix = " 7" if phase == "QUEUED" else ""
        invalid_logs.append(("missing raw dialog " + phase,
            stderr.replace(f"PN_MANUAL_PANEL_DIALOG_{phase} 0{suffix}\n", "", 1)))
    invalid_logs += [
        ("wrong native button queued", stderr.replace("DIALOG_QUEUED 1 6", "DIALOG_QUEUED 1 7")),
        ("observer failure hidden by test result", stderr + "PN_MANUAL_PANEL_DIALOG_OBSERVER_FAILED 1 timeout\n"),
    ]
    for label, invalid in invalid_logs:
        try:
            validate_log(0, stdout, invalid)
        except ValueError:
            controls.append(label)
        else:
            raise ValueError("Negative raw dialog control accepted: " + label)
    inherited = target.self_check()
    return dict(validator_self_check=True, negative_controls=controls,
        inherited_owned_target_negative_controls=inherited["negative_controls"],
        native_execution=False, native_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--self-check", action="store_true")
    parser.add_argument("--preflight", action="store_true")
    args = parser.parse_args()
    if args.self_check:
        print(json.dumps(self_check(), indent=2))
    elif args.preflight:
        if args.root is None:
            parser.error("--root is required")
        print(json.dumps(source_guards(args.root.resolve()), indent=2))
    else:
        if args.root is None or args.output is None:
            parser.error("--root and --output are required")
        print(json.dumps(run(args.root.resolve(), args.output.resolve()), indent=2))
