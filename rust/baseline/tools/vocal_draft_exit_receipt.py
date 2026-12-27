"""Independently read G02/G03 native draft choices and retained publication bytes."""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import struct
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS as PERSONAL_FLAGS, checked_binary, skill_bytes, source_tree
from vocal_library_receipt import (NAMES, ROOT, binding, button, check_binding, digest,
                                  source_binding as vocal_sources, stale)

SCHEMA = "pianino.vocal-draft-exit.native.v2"
FLAGS = (*PERSONAL_FLAGS, "transport_started", "voice_held", "user_profile_modified", "full_g02_accepted")
STEPS = ("home", "library", "studio", "more", "settings", "clean-return", "clean-reopened", "draft-both",
    "exit-both", "continued", "exit-again", "track-saved", "track-return", "track-reopened",
    "draft-second", "exit-second", "profile-saved", "profile-return", "restart-home", "restart-library",
    "restart-studio", "restart-more", "reopened", "final-draft", "final-exit", "final-track-saved", "final-return",
    "removal-settings", "removal-asked", "removal-cancelled", "removal-confirmation", "removal-draft", "removal-exit",
    "removal-discarded", "removal-restored", "removal-final-asked", "removal-final-draft", "removal-saved",
    "removed-home", "removed-library", "removed-studio", "removed-more", "removal-reopened")
PROMPTS = {"exit-both": (True, True, False), "exit-again": (True, True, False), "track-saved": (False, True, True),
    "exit-second": (True, True, False), "profile-saved": (True, False, True), "final-exit": (True, True, False),
    "final-track-saved": (False, True, True), "removal-exit": (True, False, False)}
REMOVALS = ("removal-asked", "removal-confirmation", "removal-final-asked")
CAPTURES = {"vocal-draft-exit-880x520.png": "exit-both", "vocal-draft-partial-save-880x520.png": "profile-saved",
    "vocal-binding-removal-880x520.png": "removal-asked"}
ACTIONS = (
    ("vocal-draft-bind", "bind", None), ("open-library", "invoke", "home.music"),
    ("open-song", "invoke", "library.song.43"), ("open-more", "invoke", "workspace.more"),
    ("open-settings", "invoke", "studio.performance"), ("clean-back", "invoke", "p09.back"),
    ("clean-reopen", "invoke", "game.acapella"), ("edit-volume", "invoke", "p09.volume-down"),
    ("edit-profile", "invoke", "p09.auto-seat"), ("ask-exit", "invoke", "p09.back"),
    ("keep-cancel-discard", "keep", "p09.exit-discard"), ("stale-cancel-discard", "retained-invoke", None),
    ("ask-exit-again", "invoke", "p09.back"), ("keep-split-discard", "keep", "p09.exit-discard"),
    ("save-binding-first", "invoke", "p09.save-track"), ("stale-split-discard", "retained-invoke", None),
    ("discard-profile", "invoke", "p09.exit-discard"), ("reopen-after-track", "invoke", "game.acapella"),
    ("second-edit-volume", "invoke", "p09.volume-down"), ("second-edit-profile", "invoke", "p09.auto-seat"),
    ("ask-second-exit", "invoke", "p09.back"), ("save-profile-first", "invoke", "p09.save-profile"),
    ("discard-binding", "invoke", "p09.exit-discard"), ("vocal-draft-restart-bind", "bind", None),
    ("restart-open-library", "invoke", "home.music"), ("restart-open-song", "invoke", "library.song.43"),
    ("restart-open-more", "invoke", "workspace.more"), ("restart-open-settings", "invoke", "studio.performance"),
    ("final-edit-volume", "invoke", "p09.volume-up"), ("final-edit-profile", "invoke", "p09.auto-seat"),
    ("ask-final-exit", "invoke", "p09.back"), ("final-save-binding", "invoke", "p09.save-track"),
    ("final-save-profile", "invoke", "p09.save-profile"), ("reopen-for-removal", "invoke", "game.acapella"),
    ("ask-removal", "invoke", "p09.remove"), ("keep-removal-confirm", "keep", "p09.remove-confirm"),
    ("stale-removal-confirm", "retained-invoke", None), ("ask-removal-again", "invoke", "p09.remove"),
    ("confirm-removal", "invoke", "p09.remove-confirm"), ("ask-removal-exit", "invoke", "p09.back"),
    ("discard-removal", "invoke", "p09.exit-discard"), ("reopen-discarded-removal", "invoke", "game.acapella"),
    ("ask-final-removal", "invoke", "p09.remove"), ("confirm-final-removal", "invoke", "p09.remove-confirm"),
    ("save-removal", "invoke", "p09.save-track"), ("vocal-removed-restart-bind", "bind", None),
    ("removed-open-library", "invoke", "home.music"), ("removed-open-song", "invoke", "library.song.43"),
    ("removed-open-more", "invoke", "workspace.more"), ("removed-open-settings", "invoke", "studio.performance"),
    ("client_quit", "quit", None),
)
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json", "synthetic.mp3",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json", "library-before.pnlib", "library-after.pnlib",
    *("binding-"+stage+".pnv" for stage in ("before", "first", "discarded", "reopened", "final")),
    *("profile-"+stage+".v1" for stage in ("first", "reopened", "final", "removed-reopened")))
EXTRA_SOURCES = (*("rust/crates/neon/src/" + name for name in ("win/game/acapella/draft_exit.rs",
    "win/game/acapella/binding_remove.rs", "win/workspace/performance.rs", "acapella/profile.rs", "acapella/launch.rs")),
    *("rust/baseline/tools/"+name for name in ("vocal_draft_exit_window.py", "vocal_draft_exit_receipt.py",
        "test_vocal_draft_exit_receipt.py", "unified_r2_receipt.py", "test_unified_r2_receipt.py")))


def source_binding(commit):
    rows = vocal_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT/name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit+":"+name], cwd=ROOT),
                    "uncommitted G02 draft source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def exit_surface(nodes, track, profile, after_save=False):
    expected = {"p09.save-track": ("Сохранить привязку", track),
        "p09.save-profile": ("Сохранить профиль", profile),
        "p09.exit-discard": ("Отбросить несохранённое и вернуться в Студию", True),
        "p09.exit-keep": ("Продолжить настройку без потери черновика", True)}
    for ident, (label, enabled) in expected.items():
        button(nodes, ident, enabled)
        require(nodes[ident].get("name") == label, "G02 draft action label differs")
    require(all(nodes[ident].get("focused") is (ident == "p09.exit-keep") for ident in expected),
            "G02 default choice must preserve both drafts")
    fields = {"title": "Сохранить изменения перед выходом?",
        "song": "Композиция: Original nine-note exercise",
        "binding": "Привязка вокала: " + ("есть несохранённые изменения" if track else "нет несохранённых изменений"),
        "profile": "Устройства и управление: " + ("есть несохранённые изменения" if profile else "нет несохранённых изменений"),
        "scope": "Каждая кнопка сохраняет свою часть. Уже сохранённые изменения останутся.",
        "status": ("Эта часть сохранена. Решите, сохранить или отбросить оставшиеся изменения." if after_save else
                   "Сохраните нужные изменения либо явно отбросьте оставшийся черновик.")}
    for ident, text in fields.items():
        row = nodes.get("p09.exit."+ident, {})
        require(row.get("name") == text and row.get("control_type") == 50020 and row.get("offscreen") is False
                and row.get("patterns") == [], "G02 draft change description differs: " + ident)
    require({ident for ident in nodes if ident.startswith("p09.")} ==
            set(expected) | {"p09.exit."+ident for ident in fields},
            "G02 exit exposes covered configuration or playback controls")


def removal_surface(nodes, path):
    labels = {"p09.remove-confirm": "Отвязать вокал в черновике этой композиции",
              "p09.remove-cancel": "Оставить текущую привязку без изменений"}
    for ident, label in labels.items():
        button(nodes, ident)
        require(nodes[ident].get("name") == label and nodes[ident].get("focused") is (ident == "p09.remove-cancel"),
                "G02 removal choice or safe default differs")
    fields = {"title": "Отвязать вокал от композиции?", "song": "Композиция: Original nine-note exercise",
        "file": "Вокальный файл: " + str(path),
        "scope": "Будет изменена только привязка этой композиции. Аудиофайл останется на месте.",
        "save": "Чтобы сохранить отвязку, нажмите «Сохранить привязку» после подтверждения.",
        "status": "Подтвердите отвязку только от выбранной композиции."}
    for ident, label in fields.items():
        node = nodes.get("p09.removal."+ident, {})
        require(node.get("name") == label and node.get("control_type") == 50020 and node.get("patterns") == []
                and node.get("offscreen") is False, "G02 removal owner/file/save scope differs: " + ident)
    require({ident for ident in nodes if ident.startswith("p09.")} ==
            set(labels) | {"p09.removal."+ident for ident in fields}, "G02 removal exposes covered controls")


def command_contract(commands):
    actual = [(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
              for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(actual == list(ACTIONS), "G02 explicit Save/Discard/Cancel route differs")


def profile_bytes(automatic):
    body = b"PNACAP01" + struct.pack("<5HBQBqH", 0x38, 0x12, 0x3c, 0x3d, 0x40, int(automatic), 250, 0, 0, 20) + bytes(8)
    return body + sha256(body).digest()


def published_bytes(files):
    before = files["binding-before.pnv"]
    check_binding(before, NAMES[0], files["synthetic.mp3"])
    body = bytearray(before[:-32]); body[88] = 68
    expected = bytes(body) + sha256(body).digest()
    require(all(files["binding-"+stage+".pnv"] == expected for stage in ("first", "discarded", "reopened")),
            "G02 partial Save/Discard/restart did not retain exactly the saved binding")
    require(files["binding-final.pnv"] == before, "G02 final explicit binding Save differs")
    require(files["profile-first.v1"] == files["profile-reopened.v1"] == profile_bytes(False)
            and files["profile-final.v1"] == files["profile-removed-reopened.v1"] == profile_bytes(True),
            "G02 separate profile publication or restart differs")


def storage_contract(rows, files, observations):
    require([row.get("step") for row in rows] == list(STEPS), "G02 retained storage inventory")
    identity = lambda data: dict(bytes=len(data), sha256=digest(data))
    library = identity(files["library-before.pnlib"])
    for row, observation in zip(rows, observations):
        index = STEPS.index(row["step"])
        binding_file = None if index >= STEPS.index("removal-saved") else (
            "binding-first.pnv" if STEPS.index("track-saved") <= index < STEPS.index("final-track-saved") else "binding-before.pnv")
        profile_file = "profile-final.v1" if index >= STEPS.index("final-return") else (
            "profile-first.v1" if index >= STEPS.index("profile-saved") else None)
        require(row.get("command") == observation["command"] and row.get("library") == library
                and row.get("binding") == (identity(files[binding_file]) if binding_file else None)
                and row.get("profile") == (identity(files[profile_file]) if profile_file else None),
                "G02 wrote a draft early, rolled back a committed part, or changed library ownership")


def final_storage(root, files):
    profile = Path(root) / "work/profile"
    records = profile / "Music/P09/vocals.v1"
    require(not list(records.glob("*.pnv")) and not list(records.glob("*.writing"))
            and (profile/"Music/P09/acapella.v1").read_bytes() == files["profile-removed-reopened.v1"]
            and (profile/"Music/music.pnlib").read_bytes() == files["library-before.pnlib"]
            and (profile/"Vocals"/NAMES[0]).read_bytes() == files["synthetic.mp3"],
            "G02 final retained directory contradicts the removal, saved profile, library or preserved audio")


def verify(root, commit):
    root = Path(root); report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("cleanup_errors") == [] and "failure" not in report
            and report.get("clean_exits") == 3 and all(report.get(key) is False for key in FLAGS)
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 180000,
            "G02 actual execution, deadline or acceptance scope")
    require(report.get("source_files") == source_binding(commit), "G02 exact source binding")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "G02 retained file inventory")
    require(files["synthetic.mp3"] == (ROOT/"rust/fixtures/p09/synthetic.mp3").read_bytes()
            and files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "G02 changed an input or library")
    published_bytes(files)
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "G02 executable/input binding")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners = report.get("processes", [])
    require(len(owners) == 3 and [row.get("label") for row in owners] == ["vocal-draft", "vocal-draft-restart", "vocal-removed-restart"]
            and len({row.get("pid") for row in owners}) == 3
            and report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in owners],
            "G02 owned process/restart exits")
    attempts = report.get("launch_attempts", [])
    require(len(attempts) == 3, "G02 startup attempt count")
    for owner, attempt in zip(owners, attempts):
        args = owner.get("args", [])
        require(len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe"
                and all(attempt.get(key) == owner[key] for key in ("label", "pid", "args"))
                and attempt.get("vocal_environment") == {"PIANINO_P09_NATIVE": "1"}
                and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "G02 ordinary native launch")
        for stream in ("stdout", "stderr"):
            name = owner["label"]+"-"+stream+".log"
            require(attempt.get(stream) == name and (root/name).is_file() and (root/name).stat().st_size <= 4*1024*1024,
                    "G02 bounded startup log")
    commands = report.get("commands", []); command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands)+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "G02 actual UIA transcript")
    snapshots, actions, kept, labels, current = {}, {}, {}, set(), None
    for ordinal, (command, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = command["label"], command["request"]
        require(command["ordinal"] == ordinal and label not in labels and command["response_bytes"] == len(line)
                and command["response_sha256"] == digest(line), "G02 command ordinal/response bytes")
        labels.add(label); op = request["op"]
        if op == "snapshot" and reply.get("ok") is False:
            stale(reply); continue
        if op == "retained-invoke":
            require(request.get("key") in kept, "G02 stale action lacks captured provider")
            stale(reply); actions[label] = ordinal; continue
        require(reply.get("ok") is True, "G02 native operation failed")
        result = reply.get("result")
        if op == "bind":
            current = next((row for row in owners if row["pid"] == request.get("pid") and row["hwnd"] == request.get("hwnd")), None)
            require(current is not None and result.get("process_id") == current["pid"]
                    and result.get("native_window_handle") == current["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "G02 bound another native owner")
        elif op == "snapshot":
            require(current is not None, "G02 snapshot before binding")
            nodes = tree(result, current["pid"])
            require(nodes["pianino.studio"]["native_window_handle"] == current["hwnd"], "G02 snapshot HWND differs")
            snapshots[ordinal] = (nodes, current)
        elif op == "keep":
            require(current is not None and request.get("id") in ("p09.exit-discard", "p09.remove-confirm") and request["key"] not in kept
                    and result.get("automation_id") == request["id"] and result.get("process_id") == current["pid"]
                    and result.get("retained_invoke") is True, "G02 retained wrong discard provider")
            kept[request["key"]] = result
        else:
            require(op in ("invoke", "quit") and current is not None and result is True, "G02 native action result")
        if op != "snapshot": actions[label] = ordinal
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "G02 observation inventory")
    rows = {row["step"]: row for row in observations}
    for row in observations:
        require(row["command"] in snapshots, "G02 observation lacks original native snapshot")
        nodes, owner = snapshots[row["command"]]
        require(all(row.get(key) == owner[key] for key in ("pid", "hwnd")) and row.get("process") == owner["label"]
                and row.get("kind") == "studio" and row.get("size") == [880, 520]
                and row.get("phase") in ("Ready", "Stopped") and row.get("frame") == row.get("audition") == 0
                and row.get("active") in (-1, 0) and row.get("target") in (-1, 0), "G02 owner or silent state")
        geometry(nodes, row["size"])
        if row["step"] not in ("home", "library", "restart-home", "restart-library", "removed-home", "removed-library"):
            require(row.get("source_id") == 43 and row.get("notes") == 9
                    and row.get("project_sha256") == digest(fixture_bytes())
                    and row.get("document_metrics") == {"18": 0, "19": 0}, "G02 source changed")
        if row["step"] in PROMPTS: exit_surface(nodes, *PROMPTS[row["step"]])
        if row["step"] in REMOVALS: removal_surface(nodes, binding(files["binding-before.pnv"])["path"])
    for step, dirty, automatic, attached in (("settings", False, True, True), ("clean-reopened", False, True, True), ("draft-both", True, False, True),
            ("continued", True, False, True), ("track-reopened", False, True, True), ("draft-second", True, False, True),
            ("reopened", False, False, True), ("final-draft", True, True, True), ("removal-settings", False, True, True),
            ("removal-cancelled", False, True, True), ("removal-draft", True, True, False), ("removal-restored", False, True, True),
            ("removal-final-draft", True, True, False), ("removal-saved", False, True, False), ("removal-reopened", False, True, False)):
        row = rows[step]; nodes = snapshots[row["command"]][0]
        require(row["vocal"]["129"] == 0 and row["vocal"]["130"] == int(attached)
                and row["vocal"]["138"] == int(dirty) and row["vocal"]["140"] == 0
                and nodes.get("p09.auto-seat", {}).get("name") == ("Автоматическая посадка включена" if automatic else "Ручная посадка")
                and "p09.exit.title" not in nodes and "p09.removal.title" not in nodes,
                "G02 resumed settings or draft state differs")
    for step in ("clean-return", "track-return", "profile-return", "final-return", "removal-discarded"):
        button(snapshots[rows[step]["command"]][0], "game.acapella")
    for before, action, after in (("draft-both", "ask-exit", "exit-both"), ("exit-again", "save-binding-first", "track-saved"),
            ("track-saved", "discard-profile", "track-return"), ("exit-second", "save-profile-first", "profile-saved"),
            ("profile-saved", "discard-binding", "profile-return"), ("final-exit", "final-save-binding", "final-track-saved"),
            ("final-track-saved", "final-save-profile", "final-return"),
            ("removal-confirmation", "confirm-removal", "removal-draft"),
            ("removal-exit", "discard-removal", "removal-discarded"),
            ("removal-final-asked", "confirm-final-removal", "removal-final-draft"),
            ("removal-final-draft", "save-removal", "removal-saved")):
        require(rows[before]["command"] < actions[action] < rows[after]["command"], "G02 Save/Discard event order")
    keys = report.get("owned_keys", [])
    require(len(keys) == 2, "G02 owned Escape inventory")
    for key, step, owner, before, after in ((keys[0], "cancel-exit", owners[0], "exit-both", "continued"),
            (keys[1], "cancel-removal", owners[1], "removal-asked", "removal-cancelled")):
        require(key.get("step") == step and key.get("key") == 27 and key.get("message") == 0x100
                and key.get("physical") is False and key.get("pid") == owner["pid"] and key.get("hwnd") == owner["hwnd"]
                and rows[before]["command"] <= key["command"] < rows[after]["command"],
                "G02 Escape did not belong to the actual confirmation")
    storage_contract(report.get("storage", []), files, observations)
    final_storage(root, files)
    inventory = report.get("audio_inventory", [])
    require(len(inventory) == 2 and [row.get("stage") for row in inventory] == ["before", "after"]
            and {key: value for key, value in inventory[0].items() if key != "stage"} ==
                {key: value for key, value in inventory[1].items() if key != "stage"}
            and inventory[0].get("bytes") == len(files["synthetic.mp3"])
            and inventory[0].get("sha256") == digest(files["synthetic.mp3"]), "G02 source audio changed")
    captures = report.get("captures", [])
    require(len(captures) == 3 and {row.get("file") for row in captures} == set(CAPTURES), "G02 capture inventory")
    for row in captures:
        state = rows[CAPTURES[row["file"]]]
        require(row.get("step") == state["step"] and row.get("command") == state["command"]
                and row.get("pid") == state["pid"] and row.get("capture_hwnd") == row.get("hwnd") == state["hwnd"]
                and row.get("width") == 880 and row.get("height") == 520 and row.get("dpi") == 96, "G02 capture owner")
        width, height, pixels = png_pixels(checked(root, row), (880, 520))
        require((width, height) == (880, 520) and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8,
                "G02 capture is blank")
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"],
        explicit_draft_exit=True, escape_preserves_both_drafts=True, stale_discard_refused=True,
        independent_save_and_partial_discard=True, saved_binding_and_profile_survive_restart=True,
        explicit_removal_before_draft=True, removed_binding_stays_removed_after_restart=True, source_audio_preserved=True,
        clean_exits=3, captures=3, physical_audio=False, full_g02_accepted=False, full_tz_accepted=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path); parser.add_argument("commit"); parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    encoded = json.dumps(verify(args.folder, args.commit), ensure_ascii=False, indent=2) + "\n"
    if args.output: args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")
