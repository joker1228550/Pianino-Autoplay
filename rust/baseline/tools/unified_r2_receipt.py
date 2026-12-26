"""Independent R2 UIA/PNG readback. This module never launches Windows code."""
from hashlib import sha256
from pathlib import Path, PureWindowsPath
import re
import struct

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import (LEVELS as ASSIST_LEVELS, MODES as ASSIST_MODES, SPEEDS,
                                  geometry, transcript, launch_contract)
from attempt_review_receipt import fixture_bytes, fixture_plan, decode_detail
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.unified-r2.native.v1"
SKILL_FILE = "rust/baseline/fixtures/unified-r2-skill.json"
SKILL_SHA256 = "1711f3bee20f32795b19800876c8ced864c25a6577d0c893a4389844fc5a495f"
SKILL_ORIGIN = dict(kind="synthetic_profile_fixture", source_commit="706fba1d903b14a6625b0e4c093715c40c825356",
    path="rust/progress/Studio-3187-20261216-skills.json", profile="stable",
    source_sha256="00627540e8e9f4e0ce021494f8573dd1cb64445a5fed4a30f9635895554787b8",
    derived_limits=dict(NotesPerSecond=1, RepeatGapMs=1000),
    physical_measurement=False)
HIT_TIMES = (496, 1696, 2896)
HUMAN_IDS = (1, 3, 5, 7)
NAVIGATION = {
    "navigation.studio": "Студия", "navigation.learning": "Обучение",
    "navigation.midi_catalog": "Каталог MIDI", "navigation.note_catalog": "Каталог нот",
    "navigation.import": "Импорт", "navigation.recognition": "Аудио → MIDI",
    "navigation.settings": "Настройки", "navigation.help": "Помощь",
}
MODES = ("studio.mode.automatic", "studio.mode.semi", "studio.mode.manual")
LEARNING = ("learning.assess", "learning.assist", "learning.review", "learning.input",
            "learning.song", "learning.keyboard")
LEARNING_TABS = {
    "learning.tab.profile": "Мой профиль", "learning.tab.exercises": "Упражнения",
    "learning.tab.review": "Разбор", "learning.tab.history": "История и рекорды",
}
CAPTURES = (
    "r2-home-1280.png", "r2-studio-1280.png", "r2-studio-880.png", "r2-navigation-880.png",
    "r2-manual-unmapped-1280.png", "r2-manual-1280.png", "r2-automatic-1280.png",
    "r2-assist-options.png", "r2-semi-1280.png", "r2-learning-1280.png", "r2-learning-880.png",
    "r2-learning-profile-1280.png", "r2-learning-review-1280.png", "r2-learning-history-1280.png",
    "r2-assessment-1280.png",
    "r2-profile-choice-1280.png", "r2-profile-applied-1280.png",
    "r2-finished-1280.png", "r2-saved-review-1280.png", "r2-exercise-1280.png",
    "r2-inline-playing-1280.png", "r2-inline-stopped-1280.png",
    "r2-restart-assist-options.png", "r2-restart-prepared-1280.png",
)
FALSE_FLAGS = ("physical_input", "physical_sound", "physical_game", "full_tz_accepted",
               "production_acceptance", "forced_completion")
STEPS = (
    "home", "library", "studio", "studio-small", "studio-small-navigation",
    "manual-unmapped", "manual-layout-learning", "manual-layout-virtual", "manual-layout-studio",
    "manual-selected", "automatic-selected", "restore-layout-learning", "restore-layout-studio", "automatic-restored",
    "assist-choices", "assist-selected", "semi-selected", "settings-reopened", "settings-cancelled",
    "learning", "learning-small", "learning-profile", "learning-review", "learning-history", "learning-exercises",
    "virtual-keyboard", "assessment", "profile-choice", "profile-confirmed", "learning-return", "semi-restored",
    "playing", "finished", "analysis", "analysis-saved", "saved-list", "saved-detail",
    "exercise-ready", "exercise-finished", "exercise-returned", "studio-returned",
    "retake-automatic", "retake-restored", "retake-choices", "retake-prepared",
    "inline-learning", "inline-ready", "inline-playing", "inline-stopped", "inline-returned",
    "restart-home", "restart-library", "restart-studio", "restart-learning", "restart-virtual-keyboard",
    "restart-studio-return", "restart-choices", "restart-prepared",
)


def visible(nodes, identities):
    for identity in identities:
        node = nodes.get(identity)
        require(isinstance(node, dict) and node.get("offscreen") is False
                and node.get("bounds_empty") is False, "R2 visible action missing: " + identity)


def navigation(nodes):
    found = {key for key in nodes if key.startswith("navigation.") and key != "navigation.menu"}
    require(found == set(NAVIGATION), "R2 must expose the eight approved navigation destinations")
    visible(nodes, NAVIGATION)
    require(sum(nodes[identity].get("selected") is True for identity in NAVIGATION) == 1,
            "R2 navigation must identify one actual current destination")
    for identity, label in NAVIGATION.items():
        selected = nodes[identity].get("selected")
        require(type(selected) is bool and nodes[identity].get("name") == label + (" · выбран" if selected else ""),
                "R2 navigation label/selection differs: " + identity)


def main_screen(nodes, *, semi=False, compact=False):
    if compact:
        visible(nodes, ("navigation.menu",))
        require(nodes["navigation.menu"].get("name") == "Разделы", "R2 compact navigation entry differs")
    else:
        navigation(nodes)
    visible(nodes, (*MODES, "studio.learn.fragment", "studio.play", "studio.pause", "studio.stop"))
    if semi:
        visible(nodes, ("studio.skill.assess", "studio.skill.setup", "studio.skill.review"))


def selected_mode(nodes, selected):
    require(selected in MODES, "Unknown R2 mode")
    for identity in MODES:
        require(nodes.get(identity, {}).get("selected") is (identity == selected),
                "R2 actual selected mode differs: " + identity)


def mode_screen(nodes, mode):
    if mode == MODES[2]:
        # Manual play has its own canvas, without autoplay transport controls.
        navigation(nodes)
        visible(nodes, MODES)
    else:
        main_screen(nodes, semi=mode == MODES[1])
    selected_mode(nodes, mode)


def manual_unmapped(nodes):
    mode_screen(nodes, MODES[0])
    visible(nodes, ("screen.status",))
    require(nodes["screen.status"].get("name") == "Для ноты нет клавиши. Проверьте раскладку",
            "R2 Manual must explain the unmapped source note and retain Automatic")


def manual_refusal_preserves_source(before, after):
    require(before.get("phase") == after.get("phase") == "Ready"
            and type(after.get("keyboard_virtual")) is int and after["keyboard_virtual"] == 0
            and after.get("values", {}).get("981") == 0
            and all(after.get("values", {}).get(key) == before.get("values", {}).get(key)
                    for key in ("0", "43", "70", "286"))
            and after.get("values", {}).get("70") == 9
            and after.get("values", {}).get("286") == 43
            and all(after.get("review", {}).get(key) == before.get("review", {}).get(key) == 0
                    for key in ("18", "19")),
            "R2 unmapped Manual refusal replaced, edited or started the original source")


def learning_screen(nodes, tab="exercises", *, compact=False):
    if compact:
        visible(nodes, ("navigation.menu",))
    else:
        navigation(nodes)
    visible(nodes, (*LEARNING, *LEARNING_TABS))
    selected = "learning.tab." + tab
    require(selected in LEARNING_TABS, "Unknown R2 learning tab")
    for identity in LEARNING_TABS:
        require(nodes[identity].get("selected") is (identity == selected),
                "R2 learning tabs do not identify the actual page: " + identity)
    if tab == "exercises":
        visible(nodes, ("learning.exercise.choose", "learning.exercise.start", "learning.exercise.pause",
                        "learning.exercise.stop", "learning.exercise.hand", "learning.exercise.speed",
                        "learning.exercise.target", "learning.exercise.count"))
    elif tab == "history":
        visible(nodes, ("learning.history.open",))


def acceptance_flags(report):
    require(report.get("schema") == SCHEMA and report.get("execution_completed") is True
            and all(report.get(key) is False for key in FALSE_FLAGS),
            "R2 scope/completion/physical acceptance claim differs")


def actual_size(step, size):
    expected = [880, 520] if step.startswith(("studio-small", "learning-small")) else [1280, 720]
    require(size == expected, "R2 actual client size differs: " + step)


def review_ready(training, current_page, busy, requested_page=None):
    """Require settled Training, or its documented absence before preparation.

    The ordinary R2 Home/automatic/manual routes do not create a Training.
    WM_APP 0x816a consequently returns -1 for its page and busy selectors.
    That absence must not be confused with a busy/missing prepared Session.
    """
    if any(type(value) is not int for value in (training, current_page, busy)):
        return False
    if requested_page is not None and (type(requested_page) is not int or not 0 <= requested_page <= 4):
        return False
    if training == 0:
        return requested_page is None and current_page == busy == -1
    return (training == 1 and busy == 0 and 0 <= current_page <= 4
            and (requested_page is None or current_page == requested_page))


def prepared_preview(nodes, mode, ceiling, speed, *, measured=False):
    require(all(str(i) in nodes for i in (1001, 1003, 1004, 1005, 1006, 1007)), "R2 native controls missing")
    require(nodes["1001"].get("selection_names") == [ASSIST_MODES[mode]]
            and nodes["1003"].get("selection_names") == [SPEEDS[speed]],
            "R2 native difficulty/speed selection differs")
    adaptive = mode == 5
    if adaptive:
        require("1002" in nodes and nodes["1002"]["enabled"] and not nodes["1002"]["offscreen"]
                and nodes["1002"].get("selection_names") == [ASSIST_LEVELS[ceiling]],
                "R2 native ceiling selection differs")
    elif "1002" in nodes:
        require(not nodes["1002"]["enabled"] and nodes["1002"]["offscreen"],
                "R2 fixed mode exposed an editable ceiling")
    match = re.fullmatch(r"На старте: ваша партия (\d+) из (\d+) нот \((\d+\.\d)%\); сопровождение (\d+) \((\d+\.\d)%\)\.",
                         nodes["1004"]["name"])
    require(match is not None, "R2 initial ownership preview missing")
    human, total, automatic = (int(match[index]) for index in (1, 2, 4))
    expected_human = len(HUMAN_IDS) if measured else (4 if (ceiling if adaptive else mode) == 0 else 8)
    require(total == 9 and human == expected_human and automatic == total-human
            and match[3] == f"{human*100/total:.1f}" and match[5] == f"{automatic*100/total:.1f}",
            "R2 preview counts or source-note percentages differ")
    require(nodes["1006"]["enabled"] and nodes["1006"]["name"] == "Подготовить"
            and nodes["1007"]["enabled"] and nodes["1007"]["name"] == "Отмена",
            "R2 choices must prepare without Start")
    geometry(nodes)
    return dict(human=human, total=total, accompaniment=automatic)


def persisted_preferences(raw):
    profile = skill_fixture()
    require(len(raw) == 16 + len(profile) and raw[:8] == b"PNASST1\0"
            and raw[8:12] == bytes((3, 0, 100, 1))
            and struct.unpack_from("<I", raw, 12)[0] == len(profile) and raw[16:] == profile,
            "R2 persisted Assist choices or confirmed Skill bytes differ")


def skill_fixture():
    raw = (ROOT / SKILL_FILE).read_bytes()
    require(sha256(raw).hexdigest() == SKILL_SHA256, "R2 synthetic Skill fixture changed")
    return raw


def skill_input_digest(profile):
    # Independent PNREVIEW1 semantic input encoding for the confirmed fixture.
    data = bytearray(b"Pianino.AttemptInput.v1\0\1")
    white = b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM"
    position = -1
    for pitch in range(128):
        present = 36 <= pitch <= 96
        data.append(int(present))
        if present:
            shift = int(pitch % 12 in (1, 3, 6, 8, 10))
            if not shift:
                position += 1
            data.extend(struct.pack("<iii", white[position], shift, position))
    data.extend(struct.pack("<qQB", 0, 0, 1))
    identity = bytearray(b"Pianino.SkillIdentity.v1\0")
    identity.extend(struct.pack("<3diI", profile["NotesPerSecond"], profile["RepeatGapMs"],
                                profile["TimingOffsetMs"], profile["MaxTravel"], profile["ChordKeys"]))
    verified = sorted({(int(text.split(":")[0]), sum(1 << int(key) for key in text.split(":")[1].split(",")))
                       for text in profile["VerifiedChords"]})
    identity.extend(struct.pack("<I", len(verified)))
    for mode, keys in verified:
        identity.extend(struct.pack("<i", mode) + keys.to_bytes(16, "little"))
    data.extend(struct.pack("<I", len(identity)) + identity)
    return sha256(data).digest()


def short_attempt(detail, strikes, owner):
    snapshot = detail["snapshot"]
    events = snapshot["events"]
    profile = parse_json(skill_fixture())
    expected = fixture_plan()
    expected["offset_ms"] = profile["TimingOffsetMs"]
    expected["ceiling"] = expected["level"] = 3
    expected["phrases"][0]["level"] = 3
    for target in expected["targets"]:
        target["human"] = target["id"] in HUMAN_IDS
    require(detail["context"]["source"] == sha256(fixture_bytes()).digest()
            and detail["context"]["input"] == skill_input_digest(profile)
            and snapshot["plan"] == expected and snapshot["outcome"] == 1
            and len(events) == 4, "R2 saved take differs from the original short exercise")
    require([event["attack_id"] for event in events] == list(HUMAN_IDS)
            and all(event["grade"] < 3 and event["actual_pitch"] == 60 for event in events[:3])
            and events[3]["grade"] == 3,
            "R2 saved take did not retain three owned hits and one miss")
    require(len(strikes) == len(HIT_TIMES), "R2 owned input count differs")
    for event, strike, planned in zip(events, strikes, HIT_TIMES):
        require(strike.get("pid") == owner["pid"] and strike.get("hwnd") == owner["hwnd"]
                and strike.get("physical") is False and strike.get("planned_ms") == planned
                and strike.get("message") == "WM_KEYDOWN/WM_KEYUP"
                and strike.get("key") == 0x54 and strike.get("scan") == 20
                and strike.get("keydown_lparam") == 1 | (20 << 16)
                and strike.get("keyup_lparam") == 1 | (20 << 16) | (1 << 30) | (1 << 31),
                "R2 keyboard event is not the recorded owned Virtual Piano key")
        before, after = strike.get("before_frame"), strike.get("after_frame")
        require(type(before) is int and type(after) is int and 0 <= before <= after
                and before <= event["actual_frame"] <= after,
                "R2 saved attack time differs from the actual owned input")


def verify(root, portable, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    acceptance_flags(report)
    require(report.get("commit") == commit
            and report.get("exe_sha256") == sha256(portable.files["Pianino_Studio.exe"]).hexdigest()
            and report.get("bank_sha256") == sha256(portable.files["bank.bin"]).hexdigest(),
            "R2 observed executable/source differs from delivered Portable")
    require(report.get("cleanup_errors") == [] and report.get("clean_exits") == 2
            and type(report.get("duration_ms")) is int and 0 < report["duration_ms"] <= 300000,
            "R2 process cleanup or execution bound failed")
    processes = report.get("processes", [])
    require([p.get("label") for p in processes] == ["r2", "r2-restart"], "R2 needs the original and restarted ordinary process")
    for process in processes:
        launch_contract(process, "Pianino_Studio.exe", "bank.bin")
    environment = processes[0].get("profile_environment")
    require(isinstance(environment, dict)
            and set(environment) == {"LOCALAPPDATA", "APPDATA", "PIANINO_ASSIST_PROFILE", "PIANINO_PRACTICE_DIR", "PIANINO_LIBRARY_DIR"}
            and all(type(value) is str and PureWindowsPath(value).is_absolute() for value in environment.values())
            and PureWindowsPath(environment["PIANINO_ASSIST_PROFILE"]).name == "assist-settings.v1"
            and processes[1].get("profile_environment") == environment,
            "R2 restart used different or implicit profile roots")
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], code=0) for p in processes],
            "R2 normal process exit missing")
    snapshots, actions = transcript(root, report)
    observations = report.get("observations", [])
    require(tuple(row.get("step") for row in observations) == STEPS, "R2 route is incomplete or reordered")
    stages, states = {}, {}
    for row in observations:
        name = row["step"]
        require(row.get("command") in snapshots, "R2 observation has no actual UIA response")
        nodes, owner, kind, hwnd = snapshots[row["command"]]
        require(row.get("process") == owner["label"] and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("kind") == kind, "R2 snapshot owner differs")
        if kind == "panel":
            require(row.get("panel_hwnd") == hwnd and row.get("panel_owner") == owner["hwnd"]
                    and row.get("parent_enabled") is False, "R2 native panel is not modal to the observed owner")
        actual_size(name, row.get("size"))
        require(review_ready(row.get("values", {}).get("981"),
                             row.get("review", {}).get("0"), row.get("review", {}).get("1")),
                "R2 observation has a missing, busy or inconsistent Training: " + name)
        geometry(nodes, row.get("size") if kind == "studio" else None)
        stages[name], states[name] = row, nodes
    for name in ("home", "learning", "learning-return", "studio-small-navigation"):
        navigation(states[name])
    visible(states["home"], ("home.music",))
    visible(states["library"], ("library.song.43",))
    for name in ("studio", "automatic-selected", "automatic-restored", "manual-layout-studio", "studio-returned"):
        main_screen(states[name])
    main_screen(states["studio-small"], compact=True)
    for name in ("semi-selected", "semi-restored", "settings-cancelled"):
        main_screen(states[name], semi=True)
        selected_mode(states[name], MODES[1])
    mode_screen(states["manual-selected"], MODES[2])
    selected_mode(states["automatic-selected"], MODES[0])
    selected_mode(states["automatic-restored"], MODES[0])
    manual_unmapped(states["manual-unmapped"])
    manual_refusal_preserves_source(stages["studio"], stages["manual-unmapped"])
    for name in ("studio", "manual-unmapped", "manual-layout-learning", "restore-layout-studio", "automatic-restored",
                 "semi-selected", "settings-cancelled", "learning", "restart-home", "restart-learning"):
        require(type(stages[name].get("keyboard_virtual")) is int and stages[name]["keyboard_virtual"] == 0,
                "R2 expected the original Studio keyboard layout: " + name)
    for name in ("manual-layout-virtual", "manual-layout-studio", "manual-selected", "automatic-selected",
                 "restore-layout-learning", "virtual-keyboard", "semi-restored", "restart-virtual-keyboard",
                 "restart-studio-return", "restart-prepared"):
        require(type(stages[name].get("keyboard_virtual")) is int and stages[name]["keyboard_virtual"] == 1,
                "R2 compatible Virtual keyboard was not selected through the ordinary UI: " + name)
    for name in ("learning", "learning-exercises", "virtual-keyboard", "learning-return",
                 "manual-layout-learning", "manual-layout-virtual", "restore-layout-learning", "restore-layout-studio"):
        learning_screen(states[name])
    learning_screen(states["learning-small"], compact=True)
    for tab in ("profile", "review", "history"):
        learning_screen(states["learning-" + tab], tab)
    visible(states["assessment"], ("calibration.back", "calibration.profile.choose"))
    require(stages["assessment"].get("skill", {}).get("400") == 1,
            "R2 assessment entry did not open the real skill-test Ready state")
    visible(states["profile-choice"], ("calibration.profile.confirm",))
    require(stages["profile-choice"]["skill"].get("400") == 5
            and stages["profile-choice"]["skill"].get("404") == -1
            and stages["profile-confirmed"]["skill"].get("400") == 0
            and stages["profile-confirmed"]["skill"].get("404") == 20125
            and stages["semi-restored"]["skill"].get("404") == 20125,
            "R2 selected Skill was auto-applied, not confirmed, or lost on return")
    # Opening the document, choosing a mode or entering learning must not play.
    for name in STEPS[:STEPS.index("playing")]:
        require(stages[name]["values"].get("0") == 0 and stages[name]["values"].get("43") == 0
                and stages[name]["phase"] != "Playing", "R2 navigation started audio: " + name)
    prepared_preview(states["assist-choices"], 2, 2, 3)
    prepared_preview(states["assist-selected"], 5, 3, 3)
    prepared_preview(states["settings-reopened"], 5, 3, 3)
    for name in ("retake-choices", "restart-choices"):
        prepared_preview(states[name], 5, 3, 3, measured=True)
    for name in ("retake-automatic", "restart-studio", "restart-studio-return"):
        mode_screen(states[name], MODES[0])
    visible(states["restart-home"], ("home.music",))
    visible(states["restart-library"], ("library.song.43",))
    for name in ("restart-learning", "restart-virtual-keyboard"):
        learning_screen(states[name])
    for name in ("retake-prepared", "restart-prepared"):
        mode_screen(states[name], MODES[1])
        require(stages[name]["values"].get("0") == 0 and stages[name]["values"].get("43") == 0
                and stages[name]["values"].get("57") == 20125 and stages[name]["values"].get("8") == 4
                and stages[name]["values"].get("20") == 0
                and stages[name]["skill"].get("404") == 20125 and stages[name]["phase"] == "Ready",
                "R2 next preparation lost the stored measured profile or started playback: " + name)
    mode_screen(states["retake-restored"], MODES[1])
    require(stages["retake-restored"]["phase"] == "Finished"
            and all(stages["retake-restored"]["values"].get(key) == stages["finished"]["values"].get(key)
                    for key in ("0", "1", "2", "3", "7", "8", "20", "57")),
            "R2 mode return replaced the original immutable attempt before explicit new preparation")
    for name in ("inline-learning", "inline-ready", "inline-playing", "inline-stopped"):
        learning_screen(states[name])
    require(stages["inline-ready"]["phase"] == "Ready"
            and stages["inline-ready"]["values"].get("0") == 0
            and stages["inline-playing"]["phase"] == "Playing"
            and stages["inline-stopped"]["phase"] == "Stopped"
            and states["inline-ready"]["learning.exercise.start"].get("enabled") is True
            and states["inline-playing"]["learning.exercise.stop"].get("enabled") is True
            and states["inline-stopped"].get("learning.back", {}).get("enabled") is True,
            "R2 inline exercise did not execute explicit Start/Stop")
    mode_screen(states["inline-returned"], MODES[1])
    require(stages["inline-returned"]["phase"] == "Ready"
            and all(stages["inline-returned"]["values"].get(key) == stages["retake-prepared"]["values"].get(key)
                    for key in ("0", "1", "2", "3", "7", "8", "20", "43", "57")),
            "R2 inline exercise replaced or relabelled the source session on return")
    for name in STEPS[STEPS.index("restart-home"):]:
        require(stages[name]["values"].get("0") == 0 and stages[name]["values"].get("43") == 0
                and stages[name]["phase"] == "Ready", "R2 profile restart started playback: " + name)
    require(stages["playing"]["phase"] == "Playing" and stages["finished"]["phase"] == "Finished",
            "R2 explicit Assist Start did not execute the short owned fixture")
    for name in ("playing", "finished", "exercise-finished", "exercise-returned"):
        require(stages[name]["values"].get("57") == 20125 and stages[name]["skill"].get("404") == 20125,
                "R2 confirmed Skill was not applied/preserved in the actual Session: " + name)
    require(all(stages["finished"]["values"].get(key) == value
                for key, value in {"1": 3, "2": 0, "7": 1, "20": 4, "29": 0}.items()),
            "R2 actual Assist counters differ from the short owned exercise")
    require(stages["exercise-ready"]["phase"] == "Ready"
            and stages["exercise-ready"]["review"].get("0") == 4
            and stages["exercise-ready"]["values"].get("0") == 0
            and stages["exercise-ready"]["values"].get("57") == -(1 << 63)
            and stages["exercise-ready"]["skill"].get("404") == 20125
            and stages["exercise-ready"]["review"].get("15", 0) > 0
            and stages["exercise-finished"]["phase"] == "Finished"
            and stages["exercise-returned"]["review"].get("0") == 2
            and stages["exercise-returned"]["review"].get("15") == 0
            and all(stages["exercise-returned"]["values"].get(key) == stages["finished"]["values"].get(key)
                    for key in ("0", "1", "2", "3", "7", "8", "20")),
            "R2 saved review exercise/Return route missing")
    needed_actions = (
        ("open-library", "home.music"), ("open-song", "library.song.43"),
        ("open-compact-navigation", "navigation.menu"), ("close-compact-navigation", "navigation.menu"),
        ("try-unmapped-manual", MODES[2]), ("manual-layout-learning", "navigation.learning"),
        ("manual-layout-virtual", "learning.keyboard"), ("manual-layout-studio", "navigation.studio"),
        ("choose-manual", MODES[2]), ("choose-automatic", MODES[0]),
        ("restore-layout-learning", "navigation.learning"), ("restore-layout-studio", "learning.keyboard"),
        ("restore-layout-return", "navigation.studio"),
        ("open-learning", "navigation.learning"), ("choose-virtual-keyboard", "learning.keyboard"),
        ("learning-profile", "learning.tab.profile"), ("learning-review", "learning.tab.review"),
        ("learning-history", "learning.tab.history"), ("learning-exercises", "learning.tab.exercises"),
        ("open-assessment", "learning.assess"), ("open-profile", "calibration.profile.choose"),
        ("confirm-profile", "calibration.profile.confirm"),
        ("assessment-to-learning", "navigation.learning"), ("learning-to-studio", "navigation.studio"),
        ("choose-semi", MODES[1]), ("open-assist-settings", "studio.skill.setup"),
        ("assist-prepare", "1006"), ("cancel-settings", "1007"),
        ("assist-start", "studio.play"), ("open-analysis", "studio.skill.review"),
        ("save-review", "review.save"), ("open-saved", "review.saved"),
        ("open-detail", "review.open"), ("prepare-exercise", "review.repeat"),
        ("start-exercise", "lesson.command.13"),
        ("return-exercise", "review.return"), ("return-studio", "navigation.studio"),
        ("retake-automatic", MODES[0]), ("retake-semi", MODES[1]),
        ("retake-settings", "studio.skill.setup"), ("retake-prepare", "1006"),
        ("inline-learning", "navigation.learning"), ("inline-choose", "learning.exercise.choose"),
        ("inline-start", "learning.exercise.start"), ("inline-stop", "learning.exercise.stop"),
        ("inline-return", "learning.back"),
        ("restart-library", "home.music"), ("restart-song", "library.song.43"),
        ("restart-learning", "navigation.learning"), ("restart-virtual-keyboard", "learning.keyboard"),
        ("restart-studio", "navigation.studio"), ("restart-semi", MODES[1]), ("restart-prepare", "1006"),
    )
    require(all((label, "invoke", identity) in actions for label, identity in needed_actions),
            "R2 ordinary user-action route is incomplete")
    layout_actions = ("try-unmapped-manual", "manual-layout-learning", "manual-layout-virtual", "manual-layout-studio",
                      "choose-manual", "choose-automatic", "restore-layout-learning", "restore-layout-studio",
                      "restore-layout-return", "choose-semi")
    layout_order = [next(i for i, action in enumerate(actions) if action[0] == label) for label in layout_actions]
    require(layout_order == sorted(set(layout_order)), "R2 keyboard selection bypassed the ordinary Manual refusal route")
    confirmed = actions.index(("confirm-profile", "invoke", "calibration.profile.confirm"))
    started = actions.index(("assist-start", "invoke", "studio.play"))
    require(confirmed < started and not any(identity in ("studio.skill.setup", "1006")
                for _, _, identity in actions[confirmed+1:started]),
            "R2 Skill required reopening Options before the ordinary Start")
    file_rows = report.get("files", [])
    files = {row.get("file"): checked(root, row) for row in file_rows}
    require(len(files) == len(file_rows)
            and set(files) == {"original.mid", "source-after.mid", "saved-detail.pnreview", "returned-detail.pnreview",
                              "skill-profile.json", "skill-profile-after.json", "skill-picker.json",
                              "assist-before-restart.v1", "assist-after-restart.v1", "restart-detail.pnreview"},
            "R2 retained source/review inventory differs")
    require(report.get("skill_fixture") == SKILL_ORIGIN
            and files["skill-profile.json"] == files["skill-profile-after.json"] == skill_fixture(),
            "R2 synthetic Skill origin/data changed or was represented as physical measurement")
    picker = parse_json(files["skill-picker.json"])
    require(picker.get("pid") == processes[0]["pid"] and picker.get("hwnd") == processes[0]["hwnd"]
            and all(picker.get(key) is True for key in ("system_dialog", "owner_verified", "names_verified"))
            and picker.get("folder") is False and picker.get("cancelled") is False
            and picker.get("file_count") == 1 and picker.get("command") == 1
            and type(picker.get("elapsed_ms")) is int and 0 < picker["elapsed_ms"] <= 35000,
            "R2 profile was not chosen through the actual owned system picker")
    require(files.get("original.mid") == fixture_bytes() == files.get("source-after.mid"),
            "R2 changed its original fixture")
    detail = files.get("saved-detail.pnreview")
    require(detail and detail == files.get("returned-detail.pnreview") == files.get("restart-detail.pnreview"),
            "R2 changed saved details while preparing a repeat or a new session")
    require(files["assist-before-restart.v1"] == files["assist-after-restart.v1"],
            "R2 restart changed the persisted Assist profile")
    persisted_preferences(files["assist-before-restart.v1"])
    short_attempt(decode_detail(detail), report.get("strikes", []), processes[0])
    captures = report.get("captures", [])
    require(tuple(row.get("file") for row in captures) == CAPTURES, "R2 actual frame inventory differs")
    for row in captures:
        raw = checked(root, row)
        size = row.get("width"), row.get("height")
        require(all(type(v) is int and 0 < v <= 1600 for v in size), "R2 capture bounds")
        width, height, pixels = png_pixels(raw, size)
        require(len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8, "R2 native frame is blank")
        stage = stages.get(row.get("step"))
        require(stage and row.get("command") == stage["command"] and row.get("pid") == stage["pid"]
                and row.get("hwnd") == stage["hwnd"] and row.get("kind") == stage["kind"],
                "R2 frame is not bound to observed native state")
        expected = stage["panel_size"] if stage["kind"] == "panel" else stage["size"]
        require([width, height] == expected, "R2 actual frame size differs")
    return dict(schema="pianino.unified-r2.native-readback.v1", passed=True, commit=commit,
                ordinary_start=True, navigation_destinations=8, modes_visible=3, learning_entry=True,
                manual_layout_refusal_preserves_source=True, compatible_manual_layout_selected=True,
                learning_tabs=4, compact_learning_client=[880, 520],
                assessment_entry=True, synthetic_skill_selection_applied=True, physical_skill_assessment=False,
                skill_fixture_sha256=SKILL_SHA256, human_note_ids=list(HUMAN_IDS), accompaniment_note_ids=[0, 2, 4, 6, 8],
                assist_explicit_start=True, saved_review_repeat_return=True,
                persisted_choices_and_skill=True, restart_without_playback=True,
                inline_learning_start_stop_return=True,
                native_captures=len(captures), actual_processes=2, **dict.fromkeys(FALSE_FLAGS, False))
