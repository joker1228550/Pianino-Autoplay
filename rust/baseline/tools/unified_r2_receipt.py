"""Independent R2 UIA/PNG readback. This module never launches Windows code."""
from hashlib import sha256
import math
from pathlib import Path, PureWindowsPath
import re
import struct

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import (LEVELS as ASSIST_LEVELS, MODES as ASSIST_MODES, SPEEDS,
                                  PANEL_CLASS, choice_contract, geometry, native_controls,
                                  owned_transcript, launch_contract)
from attempt_review_receipt import fixture_bytes, fixture_plan, decode_detail, ranking_bytes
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
OFFER_FILE = "rust/fixtures/assist-next-level.hex"
OFFER_SHA256 = "37b4ec9ff223e18410e75f4b526302ba3f5be7bc23826e830b410d3bad1bfe9a"
OFFER_HIT_TIMES = (496, 2616, 4736, 6856)
NAVIGATION = {
    "navigation.studio": "Студия", "navigation.learning": "Обучение",
    "navigation.midi_catalog": "Каталог MIDI", "navigation.note_catalog": "Каталог нот",
    "navigation.import": "Импорт", "navigation.recognition": "Аудио → MIDI",
    "navigation.settings": "Настройки", "navigation.help": "Помощь",
}
MODES = ("studio.mode.automatic", "studio.mode.semi", "studio.mode.manual")
EARNED_STUDIO_STAGES = ("offer-2-finished", "offer-2-returned", "earned-offer-cancelled")
HEADER_CONTROLS = {
    "workspace.sound": "Звук", "workspace.controls": "Управление",
    "workspace.notifications": "Уведомления",
}
HEADER_STAGES = dict.fromkeys((
    "home", "studio", "studio-small", "learning", "learning-wide", "learning-small",
    "learning-profile", "learning-review", "learning-history", "learning-exercises",
    "inline-ready", "restart-home", "restart-studio", "offer-home", "offer-studio",
    "header-sound-returned", "header-controls-returned", "header-notifications", "header-notifications-returned",
), True)
HEADER_STAGES.update(dict.fromkeys(("playing", "inline-playing", "offer-1-playing", "offer-2-playing"), False))
HEADER_PRESERVED_KEYS = ("0", "1", "2", "3", "5", "7", "8", "20", "29", "43", "57", "70", "286", "981")
GAME_STAGES = {
    "game-before": "studio", "game-menu": "menu", "game-direct-settings": "settings",
    "game-review": "review", "game-settings": "settings", "game-review-returned": "review",
    "game-studio-returned": "studio",
}
GAME_ACTIONS = (
    ("game-open-menu", "workspace.more", "game-menu"),
    ("game-open-settings", "studio.performance", "game-direct-settings"),
    ("game-direct-back", "p09.back", "game-review"),
    ("game-reopen-settings", "game.acapella", "game-settings"),
    ("game-settings-back", "p09.back", "game-review-returned"),
    ("game-return-studio", "game.back", "game-studio-returned"),
)
GAME_METRICS = (100, 101, 105, 106, 107, 108, 109, 110, 111, 119, 125, 126, 127,
                129, 130, 131, 132, 134, 135, 136, 137, 138, 139, 140, 141, 142,
                143, 144, 145, 146, 152, 153, 154)
GAME_PROFILE_KEYS = ("134", "135", "136", "137", "143", "152")
GAME_PROFILE_FILES = ("desktop-settings.v1", "shortcuts.v1", "preparation-settings.v1", "keyboard-timing-settings.v1")
GAME_ASSIST_CLASS = "Pianino.Neon.Assist.Game"
GAME_ASSIST_CHOICES = {
    "game-assist-ready": (5, 3),
    **{f"game-assist-fixed-{level}": (level, level) for level in range(5)},
    "game-assist-adaptive": (5, 3), "game-assist-ceiling": (5, 0),
    "game-assist-reopened": (5, 3),
}
GAME_ASSIST_STAGES = (
    "game-assist-menu", "game-assist-review", "game-assist-ready", *(f"game-assist-fixed-{level}" for level in range(5)),
    "game-assist-adaptive", "game-assist-ceiling", "game-assist-cancelled",
    "game-assist-reopen-menu", "game-assist-reopened", "game-assist-returned",
)
ASSISTANCE_STAGES = dict.fromkeys((
    "home", "studio", "studio-small", "manual-selected", "automatic-selected", "automatic-restored",
    "learning", "learning-small", "learning-wide", "retake-automatic", "offer-home", "offer-studio",
), (None, False))
ASSISTANCE_STAGES.update(dict.fromkeys(("semi-selected", "settings-cancelled"), (3, False)))
ASSISTANCE_STAGES.update(dict.fromkeys((
    "semi-restored", "playing", "finished", "studio-returned", "retake-restored", "retake-prepared",
    "inline-returned", "restart-prepared", "offer-ready", "offer-1-playing", "offer-1-finished",
    "offer-1-returned", "offer-2-playing", "offer-2-finished", "offer-2-returned", "earned-offer-cancelled",
), (3, True)))
ASSISTANCE_STAGES["earned-offer-prepared"] = (4, True)
ASSISTANCE_STAGES.update(dict.fromkeys(("game-assist-menu", "game-assist-cancelled",
                                      "game-assist-reopen-menu", "game-assist-returned"), (3, True)))
LEARNING = ("learning.assess", "learning.assist", "learning.review", "learning.input",
            "learning.song", "learning.keyboard")
LEARNING_TABS = {
    "learning.tab.profile": "Мой профиль", "learning.tab.exercises": "Упражнения",
    "learning.tab.review": "Разбор", "learning.tab.history": "История и рекорды",
}
LEARNING_REASONS = {
    "learning.reason.title": "Почему этот фрагмент",
    "learning.reason.line.0": "Фрагмент выбран вами.",
    "learning.reason.line.1": "После исполнения появятся ошибки.",
    "learning.reason.line.2": "Два успешных повтора повышают темп.",
}
CAPTURES = (
    "r2-home-1280.png", "r2-studio-1280.png", "r2-header-sound-1280.png", "r2-header-controls-1280.png",
    "r2-game-review-1280.png", "r2-game-settings-1280.png",
    "r2-studio-880.png", "r2-navigation-880.png",
    "r2-manual-unmapped-1280.png", "r2-manual-1280.png", "r2-automatic-1280.png",
    "r2-assist-options.png", "r2-semi-1280.png", "r2-learning-1280.png", "r2-learning-wide.png", "r2-learning-880.png",
    "r2-learning-profile-1280.png", "r2-learning-review-1280.png", "r2-learning-history-1280.png",
    "r2-assessment-1280.png",
    "r2-profile-choice-1280.png", "r2-profile-applied-1280.png",
    "r2-game-assist-review-1280.png", "r2-game-assist-preparation.png", "r2-game-assist-adaptive.png",
    "r2-finished-1280.png", "r2-saved-review-1280.png", "r2-exercise-1280.png",
    "r2-inline-playing-1280.png", "r2-inline-stopped-1280.png",
    "r2-restart-assist-options.png", "r2-restart-prepared-1280.png",
    "r2-earned-offer-1280.png", "r2-earned-offer-preview.png", "r2-earned-offer-prepared-1280.png",
)
FALSE_FLAGS = ("physical_input", "physical_sound", "physical_game", "full_tz_accepted",
               "production_acceptance", "forced_completion")
STEPS = (
    "home", "library", "studio", "header-sound", "header-sound-returned", "header-controls", "header-controls-returned",
    "header-notifications", "header-notifications-returned", *GAME_STAGES, "studio-small", "studio-small-navigation",
    "manual-unmapped", "manual-layout-learning", "manual-layout-virtual", "manual-layout-studio",
    "manual-selected", "automatic-selected", "restore-layout-learning", "restore-layout-studio", "automatic-restored",
    "assist-choices", "assist-adaptive-ready", "assist-selected", "semi-selected", "settings-reopened", "settings-cancelled",
    "learning", "learning-wide", "learning-small", "learning-profile", "learning-review", "learning-history", "learning-exercises",
    "virtual-keyboard", "assessment", "profile-choice", "profile-confirmed", "learning-return", "semi-restored",
    *GAME_ASSIST_STAGES,
    "playing", "finished", "analysis", "analysis-saved", "saved-list", "saved-detail",
    "exercise-ready", "exercise-finished", "exercise-returned", "studio-returned",
    "retake-automatic", "retake-restored", "retake-choices", "retake-prepared",
    "inline-learning", "inline-ready", "inline-playing", "inline-stopped", "inline-returned",
    "restart-home", "restart-library", "restart-studio", "restart-learning", "restart-virtual-keyboard",
    "restart-studio-return", "restart-choices", "restart-prepared",
    "offer-home", "offer-library", "offer-studio", "offer-learning", "offer-virtual-keyboard",
    "offer-studio-return", "offer-choices", "offer-ready",
    "offer-1-playing", "offer-1-finished", "offer-1-analysis", "offer-1-saved", "offer-1-returned",
    "offer-2-playing", "offer-2-finished", "offer-2-analysis", "offer-2-saved", "offer-2-returned",
    "earned-offer-preview", "earned-offer-cancelled", "earned-offer-reopened", "earned-offer-prepared",
)


def visible(nodes, identities):
    for identity in identities:
        node = nodes.get(identity)
        require(isinstance(node, dict) and node.get("offscreen") is False
                and node.get("bounds_empty") is False, "R2 visible action missing: " + identity)


def workspace_header(nodes, *, interactive):
    visible(nodes, ("pianino.studio", *HEADER_CONTROLS))
    require(not {"studio.sound", "studio.controls"}.intersection(nodes),
            "R2 header exposed an undrawn legacy sound or controls action")
    root = nodes["pianino.studio"].get("bounds")
    require(isinstance(root, list) and len(root) == 4,
            "R2 common header lacks its actual client bounds")
    previous_right = root[0]
    for identity, label in HEADER_CONTROLS.items():
        node = nodes[identity]
        rect = node.get("bounds")
        top, height = (13, 38) if identity == "workspace.notifications" else (10, 40)
        require(node.get("name") == label and node.get("control_type") == 50000
                and 10000 in node.get("patterns", [])
                and node.get("enabled") is (True if identity == "workspace.notifications" else interactive),
                "R2 common header label, action pattern or readiness differs: " + identity)
        require(isinstance(rect, list) and len(rect) == 4 and all(type(value) in (int, float) for value in rect)
                and rect[1] == root[1] + top and rect[3] == height and rect[2] > 0
                and previous_right <= rect[0] and rect[0] + rect[2] <= root[0] + root[2],
                "R2 common header is outside its top row or overlaps another action: " + identity)
        previous_right = rect[0] + rect[2]


def header_pane(nodes, pane):
    require(pane in ("sound", "controls"), "Unknown R2 header pane")
    controls = ("sound.cancel", "sound.output", "sound.apply") if pane == "sound" else (
        "controls.cancel", "controls.save", "controls.find")
    visible(nodes, controls)
    cancel = nodes[pane + ".cancel"]
    require(cancel.get("name") == "Отмена" and cancel.get("enabled") is True
            and cancel.get("control_type") == 50000 and 10000 in cancel.get("patterns", []),
            "R2 header pane has no ordinary enabled Cancel action")


def header_preserves_ready(before, stage, *, sound_open):
    original, values = before.get("values", {}), stage.get("values", {})
    runtime, previous = stage.get("header_runtime", {}), before.get("header_runtime", {})
    require(before.get("phase") == stage.get("phase") == "Ready"
            and original.get("0") == original.get("43") == 0
            and all(type(original.get(key)) is int and values.get(key) == original[key]
                    for key in HEADER_PRESERVED_KEYS)
            and runtime.get("sound_open") == sound_open
            and type(runtime.get("sound_phase")) is int and runtime["sound_phase"] in (0, 4)
            and all(type(previous.get(key)) is int and runtime.get(key) == previous[key]
                    for key in ("volume", "remembered_output")),
            "R2 header view/Cancel changed its Ready source, saved output or started playback")


def header_notification_visit(visit, owner):
    require(isinstance(visit, dict), "R2 common bell has no actual owned-window visit")
    window = visit.get("opened", {})
    require(type(window.get("hwnd")) is int and window["hwnd"] > 0 and window["hwnd"] != owner["hwnd"]
            and window.get("pid") == owner["pid"] and window.get("owner") == owner["hwnd"]
            and type(window.get("thread")) is int and window["thread"] > 0
            and window.get("class_name") == "Pianino.Neon.Notifications.Center"
            and window.get("title") == "Pianino · Уведомления"
            and all(window.get(key) is True for key in ("visible", "enabled", "owner_enabled"))
            and window.get("client") == [640, 560] and window.get("dpi") == 96
            and visit.get("before_close") == window and visit.get("closed_hwnd") == window["hwnd"]
            and visit.get("close_message") == "WM_CLOSE" and visit.get("close_result") == 0
            and visit.get("visible_after") is False and visit.get("remaining_windows") == [],
            "R2 bell did not open and close the same visible owned notifications center")


def local_assist_tree(snapshot, pid):
    """Current local choices include all three personal-profile controls.

    C9 joined the personal Assist panel to R2. The earlier C4 panel reader has
    a smaller, intentionally immutable inventory and cannot read this window.
    Only the ceiling label (204) and ComboBox (1002) are conditional: the
    application hides both for fixed difficulty. This bounds the complete
    provider tree to 13-15 children; adaptive previews require the live ceiling.
    """
    nodes = native_controls(snapshot, pid,
        known={str(i) for i in (*range(201, 206), *range(1001, 1011))},
        optional={"204", "1002"}, combos={"1001", "1002", "1003"},
        buttons={"1006", "1007", "1009", "1010"})
    geometry(nodes)
    return nodes


def current_transcript(root, report):
    return owned_transcript(root, report, native_panels={
        PANEL_CLASS: (local_assist_tree, choice_contract),
        GAME_ASSIST_CLASS: (game_assist_tree, game_assist_choice),
    })


def game_assist_tree(snapshot, pid):
    return native_controls(snapshot, pid,
        known={str(i) for i in (*range(201, 209), *range(1101, 1112))},
        optional={"204", "1102"}, combos={"1101", "1102", "1103"},
        buttons={"1104", "1107", "1108", "1109", "1110", "1111"})


def game_assist_geometry(observed, nodes=None):
    require(isinstance(observed, dict) and observed.get("client") == [720, 510]
            and observed.get("dpi") == 96, "R2 game panel geometry is missing or differs")
    rectangles = [observed.get(key) for key in ("window_outer", "client_screen", "work_area")]
    require(all(isinstance(rect, list) and len(rect) == 4
                and all(type(value) is int for value in rect)
                and rect[0] < rect[2] and rect[1] < rect[3] for rect in rectangles),
            "R2 game panel lacks actual outer/client/work-area bounds")
    outer, client, work = rectangles

    def contains(container, inside):
        return (container[0] <= inside[0] < inside[2] <= container[2]
                and container[1] <= inside[1] < inside[3] <= container[3])

    require(contains(work, outer) and contains(outer, client)
            and [client[2] - client[0], client[3] - client[1]] == observed["client"],
            "R2 game panel extends outside its actual monitor work area")
    for node in (nodes or {}).values():
        if node.get("offscreen") is True:
            continue
        bounds = node.get("bounds")
        require(isinstance(bounds, list) and len(bounds) == 4
                and all(type(value) in (int, float) and math.isfinite(value) for value in bounds),
                "R2 game control lacks actual screen bounds")
        x, y, width, height = bounds
        require(width > 0 and height > 0 and contains(client, [x, y, x + width, y + height]),
                "R2 game control extends outside its actual owned client")


def game_assist_choice(result, control, index):
    require(control in ("1101", "1102") and type(index) is int,
            "R2 game proof cannot select a target or unknown native control")
    expected = ASSIST_MODES if control == "1101" else ASSIST_LEVELS
    require(0 <= index < len(expected) and result.get("api") == "ExpandCollapsePattern/SelectionItemPattern"
            and result.get("automation_id") == control and result.get("index") == index
            and result.get("items") == list(expected) and result.get("after") == [expected[index]],
            "R2 game choice is not an actual bounded native selection")


def game_assist_preview(nodes, *, mode, ceiling):
    require(mode in range(6) and ceiling in range(5), "Unknown R2 game Assist choice")
    required = ("201", "205", "206", "207", "1101", "1103", "1104", "1105", "1106", "1107", "1108", "1109", "1110", "1111")
    visible(nodes, required)
    require(nodes["201"].get("name") == "Полуавтоматически · игра"
            and nodes["205"].get("name") == "Темп исходной композиции: 100% · отсчёт перед началом: 3 с"
            and nodes["206"].get("name") == "Измеренный профиль · 1.0 нот/с · аккорд 3 · подтверждено 4 сочетаний"
            and nodes["1101"].get("selection_names") == [ASSIST_MODES[mode]]
            and nodes["1101"].get("enabled") is True,
            "R2 game source tempo, exact selected profile or six-choice difficulty differs")
    if mode == 5:
        visible(nodes, ("204", "1102"))
        require(nodes["1102"].get("enabled") is True
                and nodes["1102"].get("selection_names") == [ASSIST_LEVELS[ceiling]],
                "R2 game adaptive ceiling missing or differs")
    elif "1102" in nodes:
        require(nodes["1102"].get("offscreen") is True and nodes["1102"].get("enabled") is False,
                "R2 game fixed difficulty exposed an adaptive ceiling")
    # The original eight repeated upper attacks are 600ms apart. The 1000ms
    # measured repeat limit retains four at Hard/Expert; the slower nested
    # limits of Beginner/Easy/Medium retain two. The bass stays accompaniment.
    human = 2 if (ceiling if mode == 5 else mode) < 3 else 4
    automatic = 9 - human
    preview = f"На старте: ваша партия {human}/9 атак ({human*100/9:.1f}%); сопровождение {automatic} ({automatic*100/9:.1f}%)."
    require(nodes["1103"].get("selection_names") == ["Выберите конкретное окно"]
            and nodes["1103"].get("enabled") is True
            and nodes["1104"].get("name") == "Обновить" and nodes["1104"].get("enabled") is True
            and nodes["1105"].get("name") == preview
            and nodes["1106"].get("name") == "Предварительная проверка готова. В автоматической проверке игровой ввод отключён."
            and nodes["1107"].get("name") == "Разрешить сеанс" and nodes["1107"].get("enabled") is False
            and nodes["1108"].get("name") == "Стоп" and nodes["1108"].get("enabled") is False
            and nodes["1109"].get("name") == "Вернуться в студию" and nodes["1109"].get("enabled") is True
            and nodes["1110"].get("name") == "Сохранить игровой разбор" and nodes["1110"].get("enabled") is False
            and nodes["1111"].get("name") == "Повышение пока не предложено" and nodes["1111"].get("enabled") is False,
            "R2 game proof lacks real safe preview, retains a target or allows output")
    require(not any(control in nodes for control in ("1001", "1002", "1003", "1006")),
            "R2 game preview mixed local speed/preparation controls")
    geometry(nodes)


def game_assist_review(nodes, stage):
    """A real adaptation review is mandatory before its immutable acceptance."""
    game_navigation_screen(nodes, pane="review")
    visible(nodes, ("game.apply",))
    apply = nodes["game.apply"]
    require(apply.get("name") == "Применить адаптацию" and apply.get("control_type") == 50000
            and apply.get("enabled") is True and 10000 in apply.get("patterns", []),
            "R2 game Assist adaptation was not available for explicit Apply")
    runtime = stage.get("game_runtime", {})
    require(stage.get("kind") == "studio" and stage.get("phase") == "Ready"
            and stage.get("keyboard_virtual") == 1
            and stage.get("values", {}).get("0") == stage.get("values", {}).get("43") == 0
            and stage.get("values", {}).get("981") == 0
            and runtime.get("100") == runtime.get("101") == 1
            and all(runtime.get(str(key)) == 0 for key in (105, 106, 107, 108, 109, 110, 119, 126))
            and runtime.get("129") == -1,
            "R2 game Assist review started output or skipped its suspended local owner")


def game_assist_state(before, stage, *, choice=None):
    require(stage.get("phase") == before.get("phase") == "Ready"
            and stage.get("keyboard_virtual") == before.get("keyboard_virtual") == 1
            and isinstance(before.get("values"), dict) and stage.get("values") == before["values"]
            and isinstance(before.get("review"), dict) and stage.get("review") == before["review"]
            and isinstance(before.get("skill"), dict) and stage.get("skill") == before["skill"]
            and before["skill"].get("404") == 20125 and before["values"].get("0") == 0
            and before["values"].get("9") == 3 and before["values"].get("5") == 100,
            "R2 game preparation changed the retained local take, score, next profile or source")
    if choice is not None:
        mode, ceiling = choice
        human = 2 if ceiling < 3 else 4
        expected = dict(zip(map(str, range(1, 12)), (1, mode, ceiling, 100, human, 9-human, 0, 96, 0, 0, 0)))
        runtime = stage.get("game_assist_runtime")
        require(stage.get("kind") == "panel" and stage.get("panel_size") == [720, 510]
                and runtime == expected and all(type(value) is int for value in runtime.values()),
                "R2 game preview is not fresh, uses another mode/tempo, armed input or pending cleanup")


def game_assist_storage(visit, profile):
    require(isinstance(visit, dict) and set(visit) == {"before", "after"}
            and isinstance(visit["before"], dict) and visit["before"] == visit["after"],
            "R2 game preparation changed persistent source, profile, score or reviews")
    stored = visit["before"]
    require(set(stored) == {"settings", "assist", "p09_files", "source", "library", "practice_files"}
            and isinstance(stored["settings"], dict) and set(stored["settings"]) == set(GAME_PROFILE_FILES)
            and stored["p09_files"] == {} and isinstance(stored["practice_files"], dict)
            and len(stored["practice_files"]) <= 64,
            "R2 game preparation storage inventory differs")
    identity = lambda data: dict(bytes=len(data), sha256=sha256(data).hexdigest())
    require(stored["assist"] == identity(profile) and stored["source"] == identity(fixture_bytes())
            and isinstance(stored["library"], dict)
            and all(stored["practice_files"].get("Records/" + name) == identity(ranking_bytes())
                    for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak")),
            "R2 game preview changed the original fixture, measured preferences or existing records")
    for row in (*stored["settings"].values(), stored["assist"], stored["library"], *stored["practice_files"].values()):
        require(row is None or (isinstance(row, dict) and set(row) == {"bytes", "sha256"}
                and type(row["bytes"]) is int and 0 < row["bytes"] <= 1024 * 1024
                and type(row["sha256"]) is str and re.fullmatch(r"[0-9a-f]{64}", row["sha256"]) is not None),
                "R2 game preview stored file identity missing")


def game_assist_order(commands, stages):
    expected = [("game-assist-menu-open", "invoke", "workspace.more", "game-assist-menu"),
                ("game-assist-open", "invoke", "studio.performance", "game-assist-review"),
                ("game-assist-apply", "invoke", "game.apply", "game-assist-ready")]
    expected += [(f"game-assist-choose-{level}", "select-index", "1101", f"game-assist-fixed-{level}")
                 for level in range(5)]
    expected += [("game-assist-choose-adaptive", "select-index", "1101", "game-assist-adaptive"),
                 ("game-assist-choose-ceiling", "select-index", "1102", "game-assist-ceiling"),
                 ("game-assist-cancel", "invoke", "1109", "game-assist-cancelled"),
                 ("game-assist-reopen-menu", "invoke", "workspace.more", "game-assist-reopen-menu"),
                 ("game-assist-reopen", "invoke", "studio.performance", "game-assist-reopened"),
                 ("game-assist-return", "invoke", "1109", "game-assist-returned")]
    first, last = stages["semi-restored"]["command"], stages["game-assist-returned"]["command"]
    route = [command for command in commands if first < command["ordinal"] < last
             and command["request"].get("op") not in ("snapshot", "bind", "bind-native-settings")]
    require([(c.get("label"), c["request"].get("op"), c["request"].get("id")) for c in route]
            == [(label, op, control) for label, op, control, _ in expected],
            "R2 game preparation selected a target, armed or used a nonordinary action")
    previous = first
    for command, (_, _, _, step) in zip(route, expected):
        observed = stages[step]["command"]
        require(previous < command["ordinal"] < observed,
                "R2 game preparation action was not followed by its real visible state")
        if command["request"].get("op") == "select-index":
            choice = GAME_ASSIST_CHOICES[step]
            selected = choice[0] if command["request"].get("id") == "1101" else choice[1]
            require(type(command["request"].get("number")) is int
                    and command["request"]["number"] == selected,
                    "R2 game preparation selected a different difficulty than its observed stage")
        previous = observed


def game_navigation_screen(nodes, *, pane):
    require(pane in ("studio", "menu", "settings", "review"), "Unknown R2 game navigation page")
    if pane in ("studio", "menu"):
        mode_screen(nodes, MODES[0])
        require(not any(key.startswith(("game.", "p09.")) for key in nodes),
                "R2 game navigation did not return to the ordinary source Studio")
    if pane == "studio":
        return
    controls = ({"studio.performance": "Подготовка к игре"} if pane == "menu" else
                {"game.acapella": "Настроить игру и акапеллу", "game.inspect": "Что изменилось",
                 "game.back": "Назад в Студию"} if pane == "review" else
                {"p09.calibration": "Калибровка", "p09.live": "Запуск в игре", "p09.back": "Назад или отмена"})
    visible(nodes, ("pianino.studio", *controls))
    root = nodes["pianino.studio"].get("bounds")
    require(isinstance(root, list) and len(root) == 4, "R2 game page lacks actual client bounds")
    for identity, label in controls.items():
        node, rect = nodes[identity], nodes[identity].get("bounds")
        require(node.get("name") == label and node.get("control_type") == 50000
                and node.get("enabled") is True and 10000 in node.get("patterns", [])
                and isinstance(rect, list) and len(rect) == 4
                and all(type(value) in (int, float) for value in rect) and rect[2] > 0 and rect[3] > 0
                and root[0] <= rect[0] and root[1] + 64 <= rect[1]
                and rect[0] + rect[2] <= root[0] + root[2] and rect[1] + rect[3] <= root[1] + root[3],
                "R2 game action is hidden, disabled, above the content or outside the client: " + identity)
    if pane in ("review", "settings"):
        other = "p09." if pane == "review" else "game."
        require(not any(key.startswith(other) for key in nodes),
                "R2 game review and P09 settings exposed controls from another page")


def game_navigation_state(before, stage, *, pane):
    require(pane in ("studio", "menu", "settings", "review"), "Unknown R2 game navigation state")
    header_preserves_ready(before, stage, sound_open=0)
    original, values = before.get("values", {}), stage.get("values", {})
    runtime = stage.get("game_runtime", {})
    require(original.get("70") == 9 and original.get("286") == 43 and original.get("981") == 0
            and stage.get("keyboard_virtual") == before.get("keyboard_virtual") == 0
            and isinstance(before.get("skill"), dict) and stage.get("skill") == before["skill"]
            and isinstance(runtime, dict) and set(runtime) == {str(key) for key in GAME_METRICS}
            and all(type(value) is int for value in runtime.values()),
            "R2 game navigation changed its source, mapping, Training or selected Skill")
    expected = dict.fromkeys(("105", "106", "107", "108", "109", "110", "119", "126", "127"), 0)
    expected.update({"100": int(pane in ("settings", "review")), "101": int(pane in ("settings", "review")),
                     "111": 9, "125": -1})
    p09_keys = tuple(str(key) for key in GAME_METRICS if key >= 129)
    if pane == "settings":
        expected.update(dict.fromkeys(("129", "130", "131", "138", "140", "141", "142", "144", "145", "153", "154"), 0))
        # Fresh defaults differ from saved None before any user edit. This is
        # not a stored-profile mutation; both visits retain the same defaults.
        expected.update({"132": -1, "134": 0, "136": 20, "139": 1, "146": -1})
        require(all(runtime[key] >= 0 for key in GAME_PROFILE_KEYS), "R2 P09 default profile is unavailable")
    else:
        expected.update(dict.fromkeys(p09_keys, -1))
    require(all(runtime.get(key) == value for key, value in expected.items()) and values.get("43") == 0,
            "R2 game navigation applied a draft, changed pages, armed a target or started input/audio")


def game_navigation_storage(report):
    require(isinstance(report, dict) and set(report) == {"before", "after"}
            and isinstance(report["before"], dict) and report["before"] == report["after"],
            "R2 game navigation changed source, library or persistent profiles")
    original = report["before"]
    require(set(original) == {"settings", "assist", "p09_files", "source", "library"}
            and isinstance(original["settings"], dict) and set(original["settings"]) == set(GAME_PROFILE_FILES)
            and original["assist"] is None and original["p09_files"] == {},
            "R2 no-input game visit requires its original empty isolated Assist/P09 profiles")
    for row in (*original["settings"].values(), original["source"], original["library"]):
        require(row is None or (isinstance(row, dict) and set(row) == {"bytes", "sha256"}
                and type(row["bytes"]) is int and 0 < row["bytes"] <= 1024 * 1024
                and type(row["sha256"]) is str and re.fullmatch(r"[0-9a-f]{64}", row["sha256"]) is not None),
                "R2 game profile/source byte identity is missing")
    require(original["source"] == dict(bytes=len(fixture_bytes()), sha256=sha256(fixture_bytes()).hexdigest())
            and isinstance(original["library"], dict), "R2 game navigation changed the original synthetic source")


def game_navigation_order(commands, stages):
    first, last = stages["game-before"]["command"], stages["game-studio-returned"]["command"]
    route = [command for command in commands if first < command["ordinal"] < last
             and command["request"].get("op") != "snapshot"]
    require([(command.get("label"), command["request"].get("op"), command["request"].get("id"))
             for command in route] == [(label, "invoke", identity) for label, identity, _ in GAME_ACTIONS],
            "R2 game visit used a target, binding, arm, device, save or nonordinary action")
    previous = first
    for command, (_, _, step) in zip(route, GAME_ACTIONS):
        ordinal, observed = command["ordinal"], stages[step]["command"]
        require(previous < ordinal < observed, "R2 game action was not followed by its actual owned destination")
        previous = observed


def studio_assistance(nodes, *, level, measured):
    found = {key for key in nodes if key.startswith("studio.assistance.")}
    if level is None:
        require(not found, "R2 current Assist caption leaked into another mode or learning page")
        return
    require(level in (3, 4) and type(measured) is bool, "Unknown R2 assistance caption expectation")
    identities = ("studio.assistance.current", "studio.assistance.next-profile")
    visible(nodes, identities)
    selected_mode(nodes, MODES[1])
    name = "Сложный" if level == 3 else "Эксперт"
    labels = (f"Сейчас: по моему уровню · предел «{name}» · 100%",
              "Следующий профиль: измерен · 1.0 нот/с · аккорд 3" if measured else
              "Следующий профиль: базовый · без оценки")
    require(found == set(identities)
            and all(nodes[key].get("name") == label and nodes[key].get("control_type") == 50020
                    and nodes[key].get("patterns") == [] for key, label in zip(identities, labels)),
            "R2 current retained Assist and the next saved profile were relabelled or combined")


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


def result_action(nodes, *, earned_stage=None):
    if earned_stage is None:
        visible(nodes, ("studio.learn.fragment",))
        require("studio.assist.next-level" not in nodes,
                "R2 ordinary Studio replaced its learning action with an unearned offer")
        return
    require(earned_stage.get("step") in EARNED_STUDIO_STAGES
            and earned_stage.get("phase") == "Finished"
            and earned_stage.get("values", {}).get("10") == 4,
            "R2 offer action requires the exact earned Finished stage")
    visible(nodes, ("studio.assist.next-level",))
    require("studio.learn.fragment" not in nodes
            and nodes["studio.assist.next-level"].get("enabled") is True
            and nodes["studio.assist.next-level"].get("name") == "Показать «Эксперт»",
            "R2 earned Expert action is missing, disabled or overlaps the learning action")


def main_screen(nodes, *, semi=False, compact=False, earned_stage=None):
    if compact:
        visible(nodes, ("navigation.menu",))
        require(nodes["navigation.menu"].get("name") == "Разделы", "R2 compact navigation entry differs")
    else:
        navigation(nodes)
    visible(nodes, (*MODES, "studio.play", "studio.pause", "studio.stop"))
    require(earned_stage is None or semi, "R2 earned action requires the Semi result screen")
    result_action(nodes, earned_stage=earned_stage)
    if semi:
        visible(nodes, ("studio.skill.assess", "studio.skill.setup", "studio.skill.review"))


def selected_mode(nodes, selected):
    require(selected in MODES, "Unknown R2 mode")
    for identity in MODES:
        require(nodes.get(identity, {}).get("selected") is (identity == selected),
                "R2 actual selected mode differs: " + identity)


def mode_screen(nodes, mode, *, earned_stage=None):
    require(earned_stage is None or mode == MODES[1], "R2 earned action requires the actual Semi mode")
    if mode == MODES[2]:
        # Manual play has its own canvas, without autoplay transport controls.
        navigation(nodes)
        visible(nodes, MODES)
    else:
        main_screen(nodes, semi=mode == MODES[1], earned_stage=earned_stage)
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


def settled_native_choice(result):
    require(result.get("focused_before_expand") is True and result.get("after_collapse") is True
            and type(result.get("selection_reads")) is int and 2 <= result["selection_reads"] <= 202
            and type(result.get("selection_elapsed_ms")) is int and 0 <= result["selection_elapsed_ms"] <= 10000
            and result.get("before_collapse") == result.get("after")
            and isinstance(result.get("after"), list) and len(result["after"]) == 1,
            "R2 native choice lacks focused selection and fresh readback after Collapse")


def no_unearned_level_offer(nodes, stage):
    require(stage.get("phase") == "Finished" and stage.get("values", {}).get("10") == -1
            and "studio.assist.next-level" not in nodes,
            "R2 weak short attempt incorrectly offered a higher difficulty")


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


def learning_reasons(nodes, *, present):
    found = {key for key in nodes if key.startswith("learning.reason.")}
    if not present:
        require(not found, "R2 narrow layout exposed an undrawn side caption")
        return
    learning_screen(nodes)
    visible(nodes, LEARNING_REASONS)
    require(found == set(LEARNING_REASONS)
            and all(nodes[key].get("name") == text for key, text in LEARNING_REASONS.items()),
            "R2 wide learning reasons differ from the actual selected-fragment caption")


def display_mode(row):
    require(isinstance(row, dict) and type(row.get("public_bytes_hex")) is str
            and re.fullmatch(r"[0-9a-f]{440}", row["public_bytes_hex"]) is not None,
            "R2 display mode lacks its exact public Win32 bytes")
    raw = bytes.fromhex(row["public_bytes_hex"])
    require(struct.unpack_from("<HH", raw, 68) == (220, 0), "R2 display mode ABI/private data differs")
    values = dict(zip(("bpp", "width", "height", "display_flags", "frequency"), struct.unpack_from("<5I", raw, 168)))
    values.update(orientation=struct.unpack_from("<I", raw, 84)[0], fixed_output=struct.unpack_from("<I", raw, 88)[0],
                  position=list(struct.unpack_from("<ii", raw, 76)))
    require(all(row.get(key) == value for key, value in values.items()) and 0 < values["width"] <= 16384
            and 0 < values["height"] <= 16384, "R2 display mode labels differ from native bytes")
    return tuple(values[key] for key in ("width", "height", "bpp", "frequency", "orientation", "fixed_output", "display_flags")) + tuple(values["position"])


def wide_scope(report, owner, *, original_client=(1280, 720)):
    scope, restored = report.get("wide_learning"), report.get("wide_learning_restore")
    require(isinstance(scope, dict) and scope.get("schema") == "pianino-r2-display-v1"
            and type(scope.get("supported")) is bool and type(scope.get("changed")) is bool
            and type(scope.get("reason")) is str and 0 < len(scope["reason"]) <= 1000
            and isinstance(restored, dict) and restored.get("ok") is True and restored.get("errors") == [],
            "R2 wide desktop scope/restoration is missing or failed")
    modes, tests = scope.get("modes"), scope.get("test_results")
    require(isinstance(modes, list) and len(modes) <= 512 and isinstance(tests, list) and len(tests) <= 8,
            "R2 display enumeration/testing exceeded its bound")
    for index, mode in enumerate(modes):
        require(mode.get("index") == index, "R2 enumerated display indices differ")
        display_mode(mode)
    for attempt in tests:
        require(type(attempt.get("index")) is int and 0 <= attempt["index"] < len(modes)
                and type(attempt.get("result")) is int, "R2 display test is not a retained enumerated mode")
    original = scope.get("original")
    if original is not None:
        require(isinstance(original, dict) and original.get("window", {}).get("pid") == owner["pid"]
                and original["window"].get("hwnd") == owner["hwnd"]
                and original["window"].get("client") == list(original_client)
                and restored.get("display_matches_original") is True
                and display_mode(original["mode"]) == display_mode(restored.get("actual_mode")),
                "R2 display visit did not restore the actual original owned display")
    if not scope["supported"]:
        return False
    require(original is not None and scope.get("dpi") == 96 and restored.get("window_restored") is True,
            "R2 wide desktop is not a restored actual 96-DPI visit")
    actual_size("learning-wide", scope.get("client"))
    work, window = scope.get("work_area"), scope.get("window_outer")
    require(isinstance(work, list) and isinstance(window, list) and len(work) == len(window) == 4
            and all(type(value) is int for value in work + window)
            and work[0] <= window[0] < window[2] <= work[2] and work[1] <= window[1] < window[3] <= work[3],
            "R2 wide capture extends outside its actual monitor work area")
    actual = display_mode(scope.get("actual_mode"))
    if scope["changed"]:
        selected = scope.get("selected_mode")
        require(scope.get("change_authorized") is True and scope.get("enumeration_exhausted") is True
                and scope.get("change_result") == 0 and isinstance(selected, dict)
                and type(selected.get("index")) is int and 0 <= selected["index"] < len(modes)
                and selected == modes[selected["index"]]
                and any(test == dict(index=selected["index"], result=0) for test in tests)
                and actual == display_mode(selected) and selected["width"] <= 1920 and selected["height"] <= 1080
                and all(selected[key] == original["mode"][key] for key in ("bpp", "orientation", "fixed_output", "display_flags", "position")),
                "R2 wide display was not a tested, bounded supported temporary mode")
    else:
        require(actual == display_mode(original["mode"]) and scope.get("selected_mode") is None,
                "R2 wide display changed without a retained mode transition")
    return True


def acceptance_flags(report):
    require(report.get("schema") == SCHEMA and report.get("execution_completed") is True
            and all(report.get(key) is False for key in FALSE_FLAGS),
            "R2 scope/completion/physical acceptance claim differs")


def actual_size(step, size):
    if step == "learning-wide":
        require(isinstance(size, list) and len(size) == 2 and all(type(value) is int for value in size)
                and 1464 <= size[0] <= 1600 and 680 <= size[1] <= 900, "R2 actual wide client size differs")
        return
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


def offered_preview(nodes):
    visible(nodes, tuple(str(value) for value in (1001, 1002, 1003, 1004, 1005, 1006, 1007)))
    for control, text in (("1001", "Адаптивный"), ("1002", "Эксперт"), ("1003", "100%")):
        require(nodes[control].get("enabled") is False and nodes[control].get("selection_names") == [text],
                "R2 earned preview is not the locked exact proposed choice: " + control)
    require(nodes["1004"].get("name") == "«Эксперт»: ваша партия 4 → 8 нот. На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."
            and nodes["1006"].get("enabled") is True and nodes["1006"].get("name") == "Подготовить"
            and nodes["1007"].get("enabled") is True and nodes["1007"].get("name") == "Отмена",
            "R2 earned preview did not show the real larger party and separate Prepare/Cancel")
    geometry(nodes)


def persisted_preferences(raw, level=3):
    profile = skill_fixture()
    require(len(raw) == 16 + len(profile) and raw[:8] == b"PNASST1\0"
            and level in (3, 4) and raw[8:12] == bytes((level, 0, 100, 1))
            and struct.unpack_from("<I", raw, 12)[0] == len(profile) and raw[16:] == profile,
            "R2 persisted Assist choices or confirmed Skill bytes differ")


def skill_fixture():
    raw = (ROOT / SKILL_FILE).read_bytes()
    require(sha256(raw).hexdigest() == SKILL_SHA256, "R2 synthetic Skill fixture changed")
    return raw


def offer_fixture():
    raw = bytes.fromhex((ROOT / OFFER_FILE).read_text(encoding="ascii"))
    require(len(raw) == 136 and sha256(raw).hexdigest() == OFFER_SHA256,
            "R2 original measured next-level fixture changed")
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


def earned_attempt(detail, strikes, owner, take):
    snapshot, profile = detail["snapshot"], parse_json(skill_fixture())
    plan, events = snapshot["plan"], snapshot["events"]
    duration = 8020 * 441 // 10
    targets = [dict(id=0, pitch=36, start=0, end=duration, human=False)]
    targets.extend(dict(id=index + 1, pitch=60, start=(500 + 1060 * index) * 441 // 10,
                        end=(600 + 1060 * index) * 441 // 10, human=index + 1 in HUMAN_IDS) for index in range(8))
    require(detail["context"]["source"] == bytes.fromhex(OFFER_SHA256)
            and detail["context"]["input"] == skill_input_digest(profile)
            and all(plan.get(key) == value for key, value in dict(source_duration=duration, start=0, end=duration,
                speed=100, ceiling=3, level=3, mode=1, virtual_keys=False, hints=True,
                offset_ms=20.125, timing_identity=0, targets=targets, mapping=list(range(9))).items())
            and snapshot["outcome"] == 1 and len(events) == 4
            and [event["attack_id"] for event in events] == list(HUMAN_IDS)
            and all(event["grade"] == 0 and event["actual_pitch"] == event["expected_pitch"] == 60 for event in events),
            "R2 earned recommendation did not follow a real clean measured Hard attempt")
    require(len(strikes) == 4, "R2 earned attempt owned input count differs")
    for event, strike, planned in zip(events, strikes, OFFER_HIT_TIMES):
        require(strike.get("take") == take and strike.get("pid") == owner["pid"] and strike.get("hwnd") == owner["hwnd"]
                and strike.get("physical") is False and strike.get("planned_ms") == planned
                and strike.get("message") == "WM_KEYDOWN/WM_KEYUP" and strike.get("key") == 0x54 and strike.get("scan") == 20
                and strike.get("keydown_lparam") == 1 | (20 << 16)
                and strike.get("keyup_lparam") == 1 | (20 << 16) | (1 << 30) | (1 << 31)
                and type(strike.get("before_frame")) is int and type(strike.get("after_frame")) is int
                and 0 <= strike["before_frame"] <= event["actual_frame"] <= strike["after_frame"],
                "R2 earned attempt was not made by the recorded owned input")


def verify(root, portable, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    acceptance_flags(report)
    require(report.get("commit") == commit
            and report.get("exe_sha256") == sha256(portable.files["Pianino_Studio.exe"]).hexdigest()
            and report.get("bank_sha256") == sha256(portable.files["bank.bin"]).hexdigest(),
            "R2 observed executable/source differs from delivered Portable")
    require(report.get("cleanup_errors") == [] and report.get("clean_exits") == 3
            and type(report.get("duration_ms")) is int and 0 < report["duration_ms"] <= 300000,
            "R2 process cleanup or execution bound failed")
    processes = report.get("processes", [])
    require([p.get("label") for p in processes] == ["r2", "r2-restart", "r2-offer"],
            "R2 needs the original, restarted and separate earned-offer ordinary processes")
    for process in processes:
        launch_contract(process, "Pianino_Studio.exe", "bank.bin")
    environment = processes[0].get("profile_environment")
    require(isinstance(environment, dict)
            and set(environment) == {"LOCALAPPDATA", "APPDATA", "PIANINO_ASSIST_PROFILE", "PIANINO_PRACTICE_DIR", "PIANINO_LIBRARY_DIR"}
            and all(type(value) is str and PureWindowsPath(value).is_absolute() for value in environment.values())
            and PureWindowsPath(environment["PIANINO_ASSIST_PROFILE"]).name == "assist-settings.v1"
            and processes[1].get("profile_environment") == environment,
            "R2 restart used different or implicit profile roots")
    offer_environment = processes[2].get("profile_environment")
    require(isinstance(offer_environment, dict) and set(offer_environment) == set(environment)
            and all(type(value) is str and PureWindowsPath(value).is_absolute() for value in offer_environment.values())
            and offer_environment["PIANINO_ASSIST_PROFILE"] == environment["PIANINO_ASSIST_PROFILE"]
            and all(offer_environment[key] != environment[key] for key in ("LOCALAPPDATA", "APPDATA", "PIANINO_PRACTICE_DIR", "PIANINO_LIBRARY_DIR")),
            "R2 earned offer did not use the confirmed profile and separate ordinary source/history roots")
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], code=0) for p in processes],
            "R2 normal process exit missing")
    wide = wide_scope(report, processes[0])
    snapshots, actions = current_transcript(root, report)
    replies = (parse_json(line) for line in checked(root, report["transcript"]).splitlines()[1:])
    for command, response in zip(report["commands"], replies):
        if command["request"].get("op") == "select-index":
            settled_native_choice(response["result"])
    observations = report.get("observations", [])
    expected_steps = tuple(step for step in STEPS if wide or step != "learning-wide")
    require(tuple(row.get("step") for row in observations) == expected_steps, "R2 route is incomplete or reordered")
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
    for name, interactive in HEADER_STAGES.items():
        if name in stages:
            workspace_header(states[name], interactive=interactive)
    for name, (level, measured) in ASSISTANCE_STAGES.items():
        if name in stages:
            studio_assistance(states[name], level=level, measured=measured)
            if level is not None:
                require(stages[name]["values"].get("9") == level and stages[name]["values"].get("5") == 100,
                        "R2 assistance caption differs from the retained Session difficulty/speed")
    for pane in ("sound", "controls"):
        header_pane(states["header-" + pane], pane)
    for name in ("header-sound", "header-sound-returned", "header-controls", "header-controls-returned",
                 "header-notifications", "header-notifications-returned"):
        header_preserves_ready(stages["studio"], stages[name], sound_open=int(name == "header-sound"))
        if name.endswith("-returned") or name == "header-notifications":
            mode_screen(states[name], MODES[0])
    header_notification_visit(report.get("header_notifications"), processes[0])
    profiles = report.get("header_profiles", {})
    require(set(profiles.get("before", {})) == {"desktop-settings.v1", "shortcuts.v1"}
            and profiles["before"] == profiles.get("after"), "R2 header viewing changed saved settings")
    for profile in profiles["before"].values():
        require(profile is None or (isinstance(profile, dict) and type(profile.get("bytes")) is int
                and 0 <= profile["bytes"] <= 1024 * 1024 and type(profile.get("sha256")) is str
                and re.fullmatch(r"[0-9a-f]{64}", profile["sha256"]) is not None),
                "R2 header settings snapshot lacks the original byte identity")
    for name, pane in GAME_STAGES.items():
        game_navigation_screen(states[name], pane=pane)
        game_navigation_state(stages["studio"], stages[name], pane=pane)
    require(stages["game-direct-settings"]["game_runtime"] == stages["game-settings"]["game_runtime"],
            "R2 ordinary P09 Back/reopen changed the unsaved default profile or admitted a target")
    game_navigation_storage(report.get("game_navigation_storage"))
    game_navigation_order(report["commands"], stages)
    for name in GAME_ASSIST_STAGES:
        if name == "game-assist-review":
            game_assist_review(states[name], stages[name])
            continue
        choice = GAME_ASSIST_CHOICES.get(name)
        game_assist_state(stages["semi-restored"], stages[name], choice=choice)
        if choice is not None:
            game_assist_preview(states[name], mode=choice[0], ceiling=choice[1])
            game_assist_geometry(stages[name].get("panel_geometry"), states[name])
        else:
            mode_screen(states[name], MODES[1])
            if name.endswith("menu"):
                visible(states[name], ("studio.performance",))
                action = states[name]["studio.performance"]
                require(action.get("name") == "Игровой Assist" and action.get("enabled") is True
                        and action.get("control_type") == 50000 and 10000 in action.get("patterns", []),
                        "R2 game Assist lacks its actual ordinary Studio entry")
    game_assist_order(report["commands"], stages)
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
    learning_reasons(states["learning"], present=False)
    learning_reasons(states["learning-small"], present=False)
    if wide:
        learning_reasons(states["learning-wide"], present=True)
        require(stages["learning-wide"]["size"] == report["wide_learning"]["client"], "R2 wide frame lost its measured client identity")
        left, top, width, height = states["learning-wide"]["pianino.studio"]["bounds"]
        outer = report["wide_learning"]["window_outer"]
        require(outer[0] <= left and outer[1] <= top and left + width <= outer[2] and top + height <= outer[3],
                "R2 wide UIA client differs from the window retained inside its monitor")
    for tab in ("profile", "review", "history"):
        learning_screen(states["learning-" + tab], tab)
    visible(states["assessment"], ("learning.assessment.cancel", "learning.assessment.open-profile"))
    require(stages["assessment"].get("skill", {}).get("400") == 1,
            "R2 assessment entry did not open the real skill-test Ready state")
    visible(states["profile-choice"], ("learning.assessment.apply-profile",))
    require(stages["profile-choice"]["skill"].get("400") == 5
            and stages["profile-choice"]["skill"].get("404") == -1
            and stages["profile-confirmed"]["skill"].get("400") == 0
            and stages["profile-confirmed"]["skill"].get("404") == 20125
            and stages["semi-restored"]["skill"].get("404") == 20125,
            "R2 selected Skill was auto-applied, not confirmed, or lost on return")
    # Opening the document, choosing a mode or entering learning must not play.
    for name in expected_steps[:expected_steps.index("playing")]:
        require(stages[name]["values"].get("0") == 0 and stages[name]["values"].get("43") == 0
                and stages[name]["phase"] != "Playing", "R2 navigation started audio: " + name)
    prepared_preview(states["assist-choices"], 2, 2, 3)
    prepared_preview(states["assist-adaptive-ready"], 5, 2, 3)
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
                and stages[name]["values"].get("57") == -(1 << 63) and stages[name]["values"].get("8") == 4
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
    for name in expected_steps[expected_steps.index("restart-home"):expected_steps.index("offer-home")]:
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
    # This exact short take has 3/4 hits, below the earned-offer threshold.
    # It must not pretend to prove a positive recommendation or new plan.
    no_unearned_level_offer(states["finished"], stages["finished"])
    visible(states["offer-home"], ("home.music",))
    visible(states["offer-library"], ("library.song.44",))
    for name in ("offer-studio", "offer-studio-return"):
        mode_screen(states[name], MODES[0])
    for name in ("offer-learning", "offer-virtual-keyboard"):
        learning_screen(states[name])
    prepared_preview(states["offer-choices"], 5, 3, 3, measured=True)
    for name in expected_steps[expected_steps.index("offer-home"):expected_steps.index("offer-1-playing")]:
        require(stages[name]["phase"] == "Ready" and stages[name]["values"].get("0") == 0
                and stages[name]["values"].get("43") == 0, "R2 earned-offer source preparation started playback: " + name)
    require(stages["offer-ready"]["values"].get("8") == 4
            and stages["offer-ready"]["values"].get("20") == 0 and stages["offer-ready"]["values"].get("57") == -(1 << 63)
            and stages["offer-ready"]["skill"].get("404") == 20125,
            "R2 earned-offer source did not start with the same measured Hard party")
    for take in (1, 2):
        require(stages[f"offer-{take}-playing"]["phase"] == "Playing", "R2 strong repeat never started")
        for suffix in ("finished", "returned"):
            stage = stages[f"offer-{take}-{suffix}"]
            require(stage["phase"] == "Finished" and stage.get("keyboard_virtual") == 1
                    and all(stage["values"].get(key) == value for key, value in
                            {"1": 4, "2": 0, "7": 0, "8": 4, "9": 3, "11": 3, "20": 4,
                             "29": 0, "43": 0, "57": 20125, "70": 9, "286": 44}.items())
                    and stage["skill"].get("404") == 20125,
                    "R2 higher level was not earned by a complete clean repeat of the measured source")
    no_unearned_level_offer(states["offer-1-finished"], stages["offer-1-finished"])
    for name in ("offer-ready", "offer-1-playing", "offer-1-finished", "offer-1-returned", "offer-2-playing"):
        mode_screen(states[name], MODES[1])
    for name in EARNED_STUDIO_STAGES:
        mode_screen(states[name], MODES[1], earned_stage=stages[name])
    for name in ("earned-offer-preview", "earned-offer-reopened"):
        offered_preview(states[name])
    old = stages["offer-2-finished"]
    for name in ("earned-offer-preview", "earned-offer-cancelled", "earned-offer-reopened"):
        stage = stages[name]
        require(stage["phase"] == "Finished"
                and all(stage["values"].get(key) == old["values"].get(key)
                        for key in ("0", "1", "2", "3", "5", "7", "8", "9", "10", "11", "20", "29", "43", "57", "70", "286"))
                and all(stage["review"].get(key) == old["review"].get(key) == 0 for key in ("18", "19")),
                "R2 earned preview or Cancel replaced/relabelled the completed attempt")
    mode_screen(states["earned-offer-prepared"], MODES[1])
    require(stages["earned-offer-prepared"]["phase"] == "Ready"
            and stages["earned-offer-prepared"]["skill"].get("404") == 20125
            and all(stages["earned-offer-prepared"]["values"].get(key) == value for key, value in
                    {"0": 0, "1": 0, "2": 0, "3": 0, "5": 100, "7": 0, "8": 8, "9": 4, "11": 4,
                     "20": 0, "43": 0, "57": -(1 << 63), "70": 9, "286": 44}.items()),
            "R2 explicit earned Prepare did not create a stopped, unscored larger Expert party")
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
        ("header-sound-open", "workspace.sound"), ("header-sound-cancel", "sound.cancel"),
        ("header-controls-open", "workspace.controls"), ("header-controls-cancel", "controls.cancel"),
        ("header-notifications-open", "workspace.notifications"),
        *((label, identity) for label, identity, _ in GAME_ACTIONS),
        ("open-compact-navigation", "navigation.menu"), ("close-compact-navigation", "navigation.menu"),
        ("try-unmapped-manual", MODES[2]), ("manual-layout-learning", "navigation.learning"),
        ("manual-layout-virtual", "learning.keyboard"), ("manual-layout-studio", "navigation.studio"),
        ("choose-manual", MODES[2]), ("choose-automatic", MODES[0]),
        ("restore-layout-learning", "navigation.learning"), ("restore-layout-studio", "learning.keyboard"),
        ("restore-layout-return", "navigation.studio"),
        ("open-learning", "navigation.learning"), ("choose-virtual-keyboard", "learning.keyboard"),
        ("learning-profile", "learning.tab.profile"), ("learning-review", "learning.tab.review"),
        ("learning-history", "learning.tab.history"), ("learning-exercises", "learning.tab.exercises"),
        ("open-assessment", "learning.assess"), ("open-profile", "learning.assessment.open-profile"),
        ("confirm-profile", "learning.assessment.apply-profile"),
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
        ("offer-library", "home.music"), ("offer-song", "library.song.44"),
        ("offer-learning", "navigation.learning"), ("offer-virtual-keyboard", "learning.keyboard"),
        ("offer-studio", "navigation.studio"), ("offer-semi", MODES[1]), ("offer-prepare", "1006"),
        ("offer-1-start", "studio.play"), ("offer-2-start", "studio.play"),
        ("offer-1-analysis", "studio.skill.review"), ("offer-1-save", "review.save"), ("offer-1-studio", "navigation.studio"),
        ("offer-2-analysis", "studio.skill.review"), ("offer-2-save", "review.save"), ("offer-2-studio", "navigation.studio"),
        ("earned-offer-open", "studio.assist.next-level"), ("earned-offer-cancel", "1007"),
        ("earned-offer-reopen", "studio.assist.next-level"), ("earned-offer-prepare", "1006"),
    )
    require(all((label, "invoke", identity) in actions for label, identity in needed_actions),
            "R2 ordinary user-action route is incomplete")
    layout_actions = ("try-unmapped-manual", "manual-layout-learning", "manual-layout-virtual", "manual-layout-studio",
                      "choose-manual", "choose-automatic", "restore-layout-learning", "restore-layout-studio",
                      "restore-layout-return", "choose-semi")
    layout_order = [next(i for i, action in enumerate(actions) if action[0] == label) for label in layout_actions]
    require(layout_order == sorted(set(layout_order)), "R2 keyboard selection bypassed the ordinary Manual refusal route")
    choices = (("choose-adaptive", "1001"), ("choose-hard-ceiling", "1002"), ("choose-full-speed", "1003"))
    require(all((label, "select-index", control) in actions for label, control in choices),
            "R2 Assist choices were not selected through ordinary native list items")
    ordinals = {command["label"]: command["ordinal"] for command in report["commands"]}
    header_commands = [command for command in report["commands"]
                       if stages["studio"]["command"] < command["ordinal"] < stages["header-notifications-returned"]["command"]
                       and command["request"].get("op") != "snapshot"]
    require([(command["request"].get("op"), command["request"].get("id")) for command in header_commands]
            == [("invoke", identity) for identity in ("workspace.sound", "sound.cancel", "workspace.controls",
                                                       "controls.cancel", "workspace.notifications")],
            "R2 header visit used a setting change, audition, Apply or nonordinary action")
    require(ordinals["header-sound-open"] < stages["header-sound"]["command"] < ordinals["header-sound-cancel"]
            < stages["header-sound-returned"]["command"] < ordinals["header-controls-open"]
            < stages["header-controls"]["command"] < ordinals["header-controls-cancel"]
            < stages["header-controls-returned"]["command"] < ordinals["header-notifications-open"]
            < stages["header-notifications"]["command"] < stages["header-notifications-returned"]["command"]
            and report["header_notifications"]["open_command"] == ordinals["header-notifications-open"]
            and report["header_notifications"]["close_after_command"] == stages["header-notifications"]["command"],
            "R2 header open, observed owned destination, Cancel and Ready-return order differs")
    require(ordinals["choose-adaptive"] < stages["assist-adaptive-ready"]["command"]
            < ordinals["choose-hard-ceiling"] < ordinals["choose-full-speed"] < stages["assist-selected"]["command"],
            "R2 adaptive level was selected before its real control/preview settled")
    require(stages["offer-1-finished"]["command"] < ordinals["offer-2-start"] < stages["offer-2-playing"]["command"]
            and not any(command["request"].get("id") == "1006" for command in report["commands"]
                        if stages["offer-1-finished"]["command"] < command["ordinal"] < ordinals["offer-2-start"])
            and stages["offer-2-returned"]["command"] < ordinals["earned-offer-open"]
            < stages["earned-offer-preview"]["command"] < ordinals["earned-offer-cancel"]
            < stages["earned-offer-cancelled"]["command"] < ordinals["earned-offer-reopen"]
            < stages["earned-offer-reopened"]["command"] < ordinals["earned-offer-prepare"]
            < stages["earned-offer-prepared"]["command"], "R2 earned recommendation bypassed ordinary Repeat, Preview, Cancel or Prepare")
    confirmed = actions.index(("confirm-profile", "invoke", "learning.assessment.apply-profile"))
    started = actions.index(("assist-start", "invoke", "studio.play"))
    require(confirmed < started and not any(identity in ("studio.skill.setup", "1006")
                for _, _, identity in actions[confirmed+1:started]),
            "R2 Skill required reopening Options before the ordinary Start")
    file_rows = report.get("files", [])
    files = {row.get("file"): checked(root, row) for row in file_rows}
    require(len(files) == len(file_rows)
            and set(files) == {"original.mid", "source-after.mid", "saved-detail.pnreview", "returned-detail.pnreview",
                              "skill-profile.json", "skill-profile-after.json", "skill-picker.json",
                              "game-assist-before.v1", "game-assist-after.v1",
                              "assist-before-restart.v1", "assist-after-restart.v1", "restart-detail.pnreview",
                              "offer-original.mid", "offer-source-after.mid", "offer-1.pnreview", "offer-2.pnreview", "offer-2-after.pnreview",
                              "offer-assist-before.v1", "offer-assist-cancelled.v1", "offer-assist-prepared.v1",
                              "after-offer-original-detail.pnreview", "after-offer-original.mid"},
            "R2 retained source/review inventory differs")
    require(files["game-assist-before.v1"] == files["game-assist-after.v1"],
            "R2 game preparation changed saved next choices or measured profile")
    persisted_preferences(files["game-assist-before.v1"])
    game_assist_storage(report.get("game_assist_storage"), files["game-assist-before.v1"])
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
    require(files.get("original.mid") == fixture_bytes() == files.get("source-after.mid") == files["after-offer-original.mid"],
            "R2 changed its original fixture")
    detail = files.get("saved-detail.pnreview")
    require(detail and detail == files.get("returned-detail.pnreview") == files.get("restart-detail.pnreview")
            == files["after-offer-original-detail.pnreview"],
            "R2 changed saved details while preparing a repeat or a new session")
    require(files["assist-before-restart.v1"] == files["assist-after-restart.v1"],
            "R2 restart changed the persisted Assist profile")
    persisted_preferences(files["assist-before-restart.v1"])
    short_attempt(decode_detail(detail), report.get("strikes", []), processes[0])
    require(files["offer-original.mid"] == offer_fixture() == files["offer-source-after.mid"]
            and files["offer-assist-before.v1"] == files["offer-assist-cancelled.v1"] == files["assist-after-restart.v1"]
            and files["offer-2.pnreview"] == files["offer-2-after.pnreview"],
            "R2 earned preview changed its source, confirmed profile or retained attempt")
    persisted_preferences(files["offer-assist-prepared.v1"], level=4)
    offer_strikes = report.get("offer_strikes", [])
    require(len(offer_strikes) == 8 and [strike.get("take") for strike in offer_strikes] == [1] * 4 + [2] * 4,
            "R2 earned recommendation lacks two real owned four-hit repetitions")
    first, second = (decode_detail(files[f"offer-{take}.pnreview"]) for take in (1, 2))
    require(first["id"] != second["id"], "R2 earned recommendation reused one saved attempt twice")
    earned_attempt(first, offer_strikes[:4], processes[2], 1)
    earned_attempt(second, offer_strikes[4:], processes[2], 2)
    captures = report.get("captures", [])
    expected_captures = tuple(name for name in CAPTURES if wide or name != "r2-learning-wide.png")
    require(tuple(row.get("file") for row in captures) == expected_captures, "R2 actual frame inventory differs")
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
        if row.get("step") in GAME_ASSIST_CHOICES:
            require(row.get("panel_geometry") == stage.get("panel_geometry"),
                    "R2 game capture geometry differs from its actual observed panel")
            game_assist_geometry(row.get("panel_geometry"), states[row["step"]])
    return dict(schema="pianino.unified-r2.native-readback.v1", passed=True, commit=commit,
                ordinary_start=True, navigation_destinations=8, modes_visible=3, learning_entry=True,
                common_header_controls_checked=True,
                current_assistance_caption_checked=True,
                game_preparation_navigation_checked=True,
                game_assist_preparation_checked=True,
                game_assist_review_explicitly_accepted=True,
                game_assist_difficulties=6, game_assist_gameplay_input=False,
                manual_layout_refusal_preserves_source=True, compatible_manual_layout_selected=True,
                learning_tabs=4, compact_learning_client=[880, 520],
                wide_learning_caption_checked=wide, wide_learning_scope=report["wide_learning"]["reason"],
                assessment_entry=True, synthetic_skill_selection_applied=True, physical_skill_assessment=False,
                skill_fixture_sha256=SKILL_SHA256, human_note_ids=list(HUMAN_IDS), accompaniment_note_ids=[0, 2, 4, 6, 8],
                assist_explicit_start=True, saved_review_repeat_return=True,
                no_unearned_level_offer=True,
                earned_level_preview_cancel_prepare=True, earned_level_live_repeats=2,
                earned_level_source_sha256=OFFER_SHA256,
                earned_level_before_human_note_ids=list(HUMAN_IDS), earned_level_after_human_note_ids=list(range(1, 9)),
                persisted_choices_and_skill=True, restart_without_playback=True,
                inline_learning_start_stop_return=True,
                native_captures=len(captures), actual_processes=3, **dict.fromkeys(FALSE_FLAGS, False))
