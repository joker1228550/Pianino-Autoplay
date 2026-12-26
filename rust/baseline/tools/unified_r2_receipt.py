"""Independent R2 UIA/PNG readback. This module never launches Windows code."""
from hashlib import sha256
from pathlib import Path
import struct

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import geometry, preview_contract, transcript, launch_contract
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
CAPTURES = (
    "r2-home-1280.png", "r2-studio-1280.png", "r2-studio-880.png", "r2-navigation-880.png",
    "r2-manual-1280.png", "r2-automatic-1280.png",
    "r2-assist-options.png", "r2-semi-1280.png", "r2-learning-1280.png", "r2-assessment-1280.png",
    "r2-profile-choice-1280.png", "r2-profile-applied-1280.png",
    "r2-finished-1280.png", "r2-saved-review-1280.png", "r2-exercise-1280.png",
)
FALSE_FLAGS = ("physical_input", "physical_sound", "physical_game", "full_tz_accepted",
               "production_acceptance", "forced_completion")
STEPS = (
    "home", "library", "studio", "studio-small", "studio-small-navigation", "manual-selected", "automatic-selected",
    "assist-choices", "assist-selected", "semi-selected", "settings-reopened", "settings-cancelled",
    "learning", "virtual-keyboard", "assessment", "profile-choice", "profile-confirmed", "learning-return", "semi-restored",
    "playing", "finished", "analysis", "analysis-saved", "saved-list", "saved-detail",
    "exercise-ready", "exercise-finished", "exercise-returned", "studio-returned",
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


def acceptance_flags(report):
    require(report.get("schema") == SCHEMA and report.get("execution_completed") is True
            and all(report.get(key) is False for key in FALSE_FLAGS),
            "R2 scope/completion/physical acceptance claim differs")


def actual_size(step, size):
    expected = [880, 520] if step.startswith("studio-small") else [1280, 720]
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


def prepared_preview(nodes, mode, ceiling, speed):
    # The R2 confirmation prepares only. First check its actual new caption;
    # reuse the unchanged C4 numeric/geometry oracle with that one known label
    # translated for its legacy Start caption. Retained evidence is untouched.
    require(nodes.get("1006", {}).get("name") == "Подготовить", "R2 choices must prepare without Start")
    normalized = dict(nodes)
    normalized["1006"] = dict(nodes["1006"], name="Начать")
    return preview_contract(normalized, mode, ceiling, speed)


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
    require(report.get("cleanup_errors") == [] and report.get("clean_exits") == 1
            and type(report.get("duration_ms")) is int and 0 < report["duration_ms"] <= 300000,
            "R2 process cleanup or execution bound failed")
    processes = report.get("processes", [])
    require(len(processes) == 1 and processes[0].get("label") == "r2", "R2 needs one owned ordinary process")
    launch_contract(processes[0], "Pianino_Studio.exe", "bank.bin")
    require(report.get("process_exits") == [dict(label="r2", pid=processes[0]["pid"], code=0)],
            "R2 normal process exit missing")
    snapshots, actions = transcript(root, report)
    observations = report.get("observations", [])
    require(tuple(row.get("step") for row in observations) == STEPS, "R2 route is incomplete or reordered")
    stages, states = {}, {}
    for row in observations:
        name = row["step"]
        require(row.get("command") in snapshots, "R2 observation has no actual UIA response")
        nodes, owner, kind, hwnd = snapshots[row["command"]]
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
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
    for name in ("studio", "automatic-selected", "studio-returned"):
        main_screen(states[name])
    main_screen(states["studio-small"], compact=True)
    for name in ("semi-selected", "semi-restored", "settings-cancelled"):
        main_screen(states[name], semi=True)
        selected_mode(states[name], MODES[1])
    mode_screen(states["manual-selected"], MODES[2])
    selected_mode(states["automatic-selected"], MODES[0])
    for name in ("learning", "virtual-keyboard", "learning-return"):
        visible(states[name], LEARNING)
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
        ("choose-manual", MODES[2]), ("choose-automatic", MODES[0]),
        ("open-learning", "navigation.learning"), ("choose-virtual-keyboard", "learning.keyboard"),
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
    )
    require(all((label, "invoke", identity) in actions for label, identity in needed_actions),
            "R2 ordinary user-action route is incomplete")
    confirmed = actions.index(("confirm-profile", "invoke", "calibration.profile.confirm"))
    started = actions.index(("assist-start", "invoke", "studio.play"))
    require(confirmed < started and not any(identity in ("studio.skill.setup", "1006")
                for _, _, identity in actions[confirmed+1:started]),
            "R2 Skill required reopening Options before the ordinary Start")
    file_rows = report.get("files", [])
    files = {row.get("file"): checked(root, row) for row in file_rows}
    require(len(files) == len(file_rows)
            and set(files) == {"original.mid", "source-after.mid", "saved-detail.pnreview", "returned-detail.pnreview",
                              "skill-profile.json", "skill-profile-after.json", "skill-picker.json"},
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
    require(detail and detail == files.get("returned-detail.pnreview"), "R2 changed saved details while preparing a repeat")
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
                assessment_entry=True, synthetic_skill_selection_applied=True, physical_skill_assessment=False,
                skill_fixture_sha256=SKILL_SHA256, human_note_ids=list(HUMAN_IDS), accompaniment_note_ids=[0, 2, 4, 6, 8],
                assist_explicit_start=True, saved_review_repeat_return=True,
                native_captures=len(captures), actual_processes=1, **dict.fromkeys(FALSE_FLAGS, False))
