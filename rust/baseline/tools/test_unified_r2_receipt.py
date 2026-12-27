"""Refuse incomplete design routes and inflated scope in detached R2 readback.

These are reader controls, not native UI observations or product acceptance.
"""
import copy
from hashlib import sha256
import json
from pathlib import Path
import struct
import tempfile
import unittest

from accessibility_receipt import tree
import unified_r2_receipt as reader
from test_assist_owner_receipt import panel as assist_panel, transcript_fixture
from assist_owner_receipt import native_tree, transcript


def observed_current_local_panel():
    # Exact original UIA response from C9 run 51965943412, native-local job
    # 160670710364, Import command 62. This is retained reader regression data,
    # never a replacement for a newly executed native proof.
    raw = (Path(__file__).parent / "fixtures/c9-assist-native-response.json").read_bytes()
    if sha256(raw).hexdigest() != "4678688a9189d9091046160116136e12075feca56b37e8b051ac68b11daa4b36":
        raise AssertionError("original C9 native response changed")
    response = json.loads(raw)
    if response.get("ok") is not True:
        raise AssertionError("original C9 native response failed")
    return response["result"]


def current_local_transcript_fixture(folder, snapshot):
    process = dict(label="current", pid=5376, hwnd=917664)
    rows = [dict(ready=True, apartment="MTA", api="System.Windows.Automation")]
    commands = []

    def add(label, request, result):
        response = dict(ok=True, result=result)
        raw = (json.dumps(response, ensure_ascii=False) + "\n").encode()
        rows.append(response)
        commands.append(dict(label=label, ordinal=len(commands)+1, request=request,
                             response_bytes=len(raw), response_sha256=sha256(raw).hexdigest()))

    add("current-bind", dict(op="bind", pid=5376, hwnd=917664),
        dict(process_id=5376, native_window_handle=917664, automation_id="pianino.studio"))
    add("current-panel-bind", dict(op="bind-native-settings", pid=5376, hwnd=197340),
        dict(process_id=5376, native_window_handle=197340, class_name="Pianino.Neon.Assist.Settings"))
    add("current-panel-snapshot", dict(op="snapshot"), snapshot)
    add("current-owner-rebind", dict(op="bind", pid=5376, hwnd=917664),
        dict(process_id=5376, native_window_handle=917664, automation_id="pianino.studio"))
    add("client_quit", dict(op="quit"), True)
    raw = b"".join((json.dumps(row, ensure_ascii=False) + "\n").encode() for row in rows)
    (folder / "transcript.jsonl").write_bytes(raw)
    return dict(commands=commands, processes=[process], client=rows[0], client_exit=0,
                transcript=dict(file="transcript.jsonl", bytes=len(raw), sha256=sha256(raw).hexdigest()))


def navigation_fixture():
    return {identity: dict(name=label + (" · выбран" if identity == "navigation.studio" else ""),
                          selected=identity == "navigation.studio", offscreen=False, bounds_empty=False)
            for identity, label in reader.NAVIGATION.items()}


def g01_range_transcript_fixture(folder, *, owner="r2-g01", result=True, request=None, label="g01-cue-source"):
    process = dict(label=owner, pid=4242, hwnd=1000)
    rows = [dict(ready=True, apartment="MTA", api="System.Windows.Automation")]
    commands = []

    def add(name, payload, response):
        raw = (json.dumps(response, ensure_ascii=False) + "\n").encode()
        rows.append(response)
        commands.append(dict(label=name, ordinal=len(commands)+1, request=payload,
                             response_bytes=len(raw), response_sha256=sha256(raw).hexdigest()))

    add(owner + "-bind", dict(op="bind", pid=4242, hwnd=1000),
        dict(ok=True, result=dict(process_id=4242, native_window_handle=1000, automation_id="pianino.studio")))
    add(label, request if request is not None else dict(op="range", id="studio.seek", text="", number=1.25),
        dict(ok=True, result=result))
    nodes = []
    for index, identity in enumerate(("pianino.studio", "studio.seek")):
        node = dict(automation_id=identity, process_id=4242, runtime_id=[42, index], name=identity,
                    control_type=50015 if index else 50033, enabled=True, focusable=True, focused=bool(index),
                    offscreen=False, control=True, content=True, bounds_empty=False, bounds=[10, 10, 500, 40],
                    patterns=[10003] if index else [], parent="pianino.studio" if index else "")
        if index:
            node.update(range=[1.25, 0, 4.8, 5, 5], range_readonly=False)
        nodes.append(node)
    add("g01-cued-snapshot", dict(op="snapshot"),
        dict(ok=True, result=dict(process_id=4242, focused="studio.seek", nodes=nodes)))
    add("client_quit", dict(op="quit"), dict(ok=True, result=True))
    raw = b"".join((json.dumps(row, ensure_ascii=False) + "\n").encode() for row in rows)
    (folder / "transcript.jsonl").write_bytes(raw)
    return dict(commands=commands, processes=[process], client=rows[0], client_exit=0,
                transcript=dict(file="transcript.jsonl", bytes=len(raw), sha256=sha256(raw).hexdigest()))


def learning_fixture():
    nodes = navigation_fixture()
    for identity in (*reader.LEARNING, *reader.LEARNING_TABS,
                     "learning.exercise.choose", "learning.exercise.start", "learning.exercise.pause",
                     "learning.exercise.stop", "learning.exercise.hand", "learning.exercise.speed",
                     "learning.exercise.target", "learning.exercise.count"):
        nodes[identity] = dict(offscreen=False, bounds_empty=False, selected=identity == "learning.tab.exercises")
    return nodes


def learning_offer_fixture():
    """Synthetic reader fault controls, never a claim of Windows execution."""
    duration = 8020 * 441 // 10
    detail = dict(snapshot=dict(events=[dict(id=i, attack_id=attack, expected_frame=(500+1060*(attack-1))*441//10,
        actual_frame=(496+1060*(attack-1))*441//10, expected_pitch=60, actual_pitch=60,
        error_ms=-24.125, grade=0) for i, attack in enumerate(reader.HUMAN_IDS)]))
    events = [[e[key] for key in ("id", "expected_frame", "actual_frame", "expected_pitch", "actual_pitch")]
              + [-24125, 0] for e in detail["snapshot"]["events"]]
    values = {"0": duration, "1": 4, "2": 0, "3": 0, "5": 100, "7": 0, "8": 4, "9": 3,
              "10": 4, "11": 3, "20": 4, "29": 0, "43": 0, "57": 20125, "70": 9, "286": 44, "981": 1}
    payload = dict(owner=7, active=0, selected=-2, cursor=-2, count=-2, range=[-2, -2], event=[-2]*4,
        events=events, assigned=[int(i in reader.HUMAN_IDS) for i in range(9)], timing=[20125, 1, 0],
        draft=[0]*6, source=reader.OFFER_SHA256)
    baseline = dict(step="offer-2-finished", command=90, process="r2-offer", pid=101, hwnd=202,
        phase="Finished", keyboard_virtual=1, values=values, review={"18": 0, "19": 0},
        skill={"404": 20125}, learning_offer=payload)
    stages = {"offer-2-finished": baseline, "earned-offer-cancelled": dict(command=100)}
    states, commands = {}, []
    boundaries = {
        "earned-learning-enter": "earned-learning-exercises", "earned-learning-review": "earned-learning-review",
        "earned-learning-note": "earned-learning-selected", "earned-learning-bind": "earned-learning-preview",
        "earned-learning-cancel-rebind": "earned-learning-cancelled", "earned-offer-rebind": "earned-offer-reopened",
        "earned-offer-prepare-rebind": "earned-learning-prepared", "earned-learning-studio": "earned-offer-prepared",
    }
    ordinal = 100
    for label, op, identity in reader.LEARNING_OFFER_ACTIONS:
        request = dict(op=op, id=identity, text="", number=0) if op == "invoke" else dict(op=op, pid=101, hwnd=202)
        ordinal += 1
        commands.append(dict(ordinal=ordinal, label=label, request=request))
        step = boundaries.get(label)
        if step is None:
            continue
        ordinal += 1
        commands.append(dict(ordinal=ordinal, label=step+"-snapshot-0", request=dict(op="snapshot")))
        row = copy.deepcopy(baseline)
        row.update(step=step, command=ordinal)
        data = row["learning_offer"]
        nodes = learning_fixture()
        nodes[reader.LEARNING_OFFER] = dict(name="Показать «Эксперт»", enabled=True, control_type=50000,
            patterns=[10000], offscreen=False, bounds_empty=False, focused=True,
            help="Отмена сохраняет текущий разбор. Применение готовит партию без запуска.")
        if step not in ("earned-learning-exercises", "earned-learning-prepared", "earned-offer-prepared"):
            cursor = 0 if step == "earned-learning-review" else 1
            data.update(selected=-1, cursor=cursor, count=4, range=[0, duration],
                event=[events[cursor][i] for i in (0, 1, 2, 5)], draft=[2, 0, 176400, 0, 100, 0])
            for identity in reader.LEARNING_TABS:
                nodes[identity]["selected"] = identity == "learning.tab.review"
            nodes["learning.review.timeline"] = dict(offscreen=False, bounds_empty=False, control_type=50033,
                enabled=True, focusable=True, patterns=[], help=f"Нота {cursor+1} из 4. Текущий разбор.")
        if step in ("earned-learning-preview", "earned-offer-reopened"):
            nodes = assist_panel(mode=5, ceiling=4, speed=3)
            nodes["1006"]["name"] = "Подготовить"
            nodes["1004"]["name"] = "«Эксперт»: ваша партия 4 → 8 нот. На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."
            for node in nodes.values():
                node["bounds_empty"] = False
            for control in ("1001", "1002", "1003"):
                nodes[control]["enabled"] = False
        if step in ("earned-learning-prepared", "earned-offer-prepared"):
            row["phase"] = "Ready"
            row["values"] = {"0": 0, "1": 0, "2": 0, "3": 0, "5": 100, "7": 0, "8": 8, "9": 4,
                "10": -1, "11": 4, "20": 0, "29": 0, "43": 0, "57": -(1 << 63), "70": 9, "286": 44, "981": 1}
            data.update(owner=8, events=[], assigned=[0]+[1]*8, timing=[-(1 << 63), 1, -(1 << 63)],
                draft=[2, 0, 176400, 0, 100, 0])
            nodes.pop(reader.LEARNING_OFFER)
            nodes["learning.exercise.start"].update(name="Начать упражнение", enabled=True, focused=True,
                control_type=50000, patterns=[10000])
        stages[step], states[step] = row, nodes
    return dict(commands=commands, stages=stages, states=states, detail=detail)


def fragment_fixture():
    before = dict(process="fragment", pid=42, hwnd=420, phase="Ready",
                  values={key: 0 for key in reader.FRAGMENT_PRESERVED_KEYS})
    before["values"].update({"8": 4, "57": -(1 << 63), "981": 1})
    stages, states = {}, {}
    for name in (*reader.FRAGMENT_RANGES, *reader.FRAGMENT_RETURNS):
        stage = copy.deepcopy(before)
        stage["step"] = name
        nodes = learning_fixture()
        if name in reader.FRAGMENT_RANGES:
            first, last = reader.FRAGMENT_RANGES[name]
            stage["values"].update({"14": first, "15": last})
            for identity in ("learning.exercise.later", "learning.exercise.whole", "learning.back"):
                nodes[identity] = dict(offscreen=False, bounds_empty=False)
        nodes["learning.status"] = dict(name="Выберите участок стрелками, затем начните упражнение.")
        stages[name], states[name] = stage, nodes
    return before, stages, states


def short_take_fixture():
    # Refusal-control data only. Native proof never imports this test module.
    plan = reader.fixture_plan()
    plan.update(level=3, ceiling=3, offset_ms=20.125)
    plan["phrases"] = [dict(start=0, end=9, level=3)]
    for target in plan["targets"]:
        target["human"] = target["id"] in (1, 3, 5, 7)
    owner = dict(pid=42, hwnd=420)
    events, strikes = [], []
    for identity, ms in zip((1, 3, 5), (496, 1696, 2896)):
        frame = ms * 441 // 10
        events.append(dict(attack_id=identity, grade=0, actual_pitch=60, actual_frame=frame))
        strikes.append(dict(**owner, physical=False, planned_ms=ms, message="WM_KEYDOWN/WM_KEYUP",
            key=0x54, scan=20, keydown_lparam=1 | (20 << 16), keyup_lparam=1 | (20 << 16) | (3 << 30),
            before_frame=frame, after_frame=frame+1))
    events.append(dict(attack_id=7, grade=3, actual_pitch=None, actual_frame=None))
    context = dict(source=sha256(reader.fixture_bytes()).digest(),
        input=bytes.fromhex("4346133236e78577722e467a4af2d9b8fae45773a2a60df0d42ae54606b9d038"))
    return dict(context=context, snapshot=dict(plan=plan, outcome=1, events=events)), strikes, owner


def game_panel_fixture(mode=5, ceiling=3):
    # Synthetic reader refusal data only; the native proof never imports it.
    nodes = {str(key): dict(name="Label", control_type=50020, enabled=True, offscreen=False,
                            bounds_empty=False) for key in (*range(201, 209), *range(1101, 1112))}
    for key, text in (("201", "Полуавтоматически · игра"),
                      ("205", "Темп исходной композиции: 100% · отсчёт перед началом: 3 с"),
                      ("206", "Измеренный профиль · 1.0 нот/с · аккорд 3 · подтверждено 4 сочетаний")):
        nodes[key]["name"] = text
    for key, label in (("1101", reader.ASSIST_MODES[mode]), ("1102", reader.ASSIST_LEVELS[ceiling]),
                       ("1103", "Выберите конкретное окно")):
        nodes[key].update(control_type=50003, selection_names=[label])
    nodes["1102"].update(enabled=mode == 5, offscreen=mode != 5)
    nodes["204"]["offscreen"] = mode != 5
    human = 1
    automatic = 9-human
    nodes["1105"]["name"] = f"На старте: ваша партия {human}/9 атак ({human*100/9:.1f}%); сопровождение {automatic} ({automatic*100/9:.1f}%)."
    nodes["1106"]["name"] = "Предварительная проверка готова. В автоматической проверке игровой ввод отключён."
    for key, label, enabled in (("1104", "Обновить", True), ("1107", "Разрешить сеанс", False),
                                ("1108", "Стоп", False), ("1109", "Вернуться в студию", True),
                                ("1110", "Сохранить игровой разбор", False),
                                ("1111", "Повышение пока не предложено", False)):
        nodes[key].update(control_type=50000, name=label, enabled=enabled)
    for index, (ident, row) in enumerate(nodes.items()):
        role = row["control_type"]
        row.update(automation_id=ident, process_id=4242, framework="Win32", parent="",
            native_window_handle=10000+index, runtime_id=[42, index], bounds=[20, 20+index*24, 600, 20],
            class_name={50003: "ComboBox", 50000: "Button", 50020: "Static"}[role],
            focusable=role != 50020, focused=False, control=True, content=True,
            patterns=[10001, 10005] if role == 50003 else [10000] if role == 50000 else [])
    return nodes


def positive_game_fixture():
    # Synthetic negative controls for the detached reader, never native proof.
    skill = reader.skill_fixture()
    hard = b"PNASST1\0" + bytes((3, 0, 100, 1)) + len(skill).to_bytes(4, "little") + skill
    expert = hard[:8] + bytes((4,)) + hard[9:]
    files = {"positive-original.mid": reader.short_game_fixture(), "positive-source-after.mid": reader.short_game_fixture(),
             "positive-assist-seed.v1": hard, "assist-after-restart.v1": hard,
             "positive-assist-before.v1": hard, "positive-assist-after.v1": hard,
             "after-positive-original-assist.v1": expert, "offer-assist-prepared.v1": expert,
             "after-positive-original.mid": reader.fixture_bytes()}
    identity = lambda raw: dict(bytes=len(raw), sha256=sha256(raw).hexdigest())
    stored = dict(settings=dict.fromkeys(reader.GAME_PROFILE_FILES), assist=identity(hard), p09_files={},
                  source=identity(reader.short_game_fixture()), library=identity(b"separate short source library"),
                  practice_files={"Records/" + name: identity(reader.ranking_bytes())
                      for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak")})
    route = [(label, "invoke", control, step, 0) for label, control, step in reader.POSITIVE_SETUP_ACTIONS]
    route += [("positive-game-menu-open", "invoke", "workspace.more", "positive-game-menu", 0),
              ("positive-game-open", "invoke", "studio.performance", "positive-game-review", 0),
              ("positive-game-apply", "invoke", "game.apply", "positive-game-ready", 0)]
    route += [(f"positive-game-choose-{i}", "select-index", "1101", f"positive-game-fixed-{i}", i) for i in range(5)]
    route += [("positive-game-choose-adaptive", "select-index", "1101", "positive-game-adaptive", 5),
              ("positive-game-choose-ceiling", "select-index", "1102", "positive-game-ceiling", 0),
              ("positive-game-cancel", "invoke", "1109", "positive-game-cancelled", 0),
              ("positive-game-reopen-menu", "invoke", "workspace.more", "positive-game-reopen-menu", 0),
              ("positive-game-reopen", "invoke", "studio.performance", "positive-game-reopened", 0),
              ("positive-game-return", "invoke", "1109", "positive-game-returned", 0)]
    commands = [dict(label="positive-home-snapshot", ordinal=1, request=dict(op="snapshot"))]
    stages, states = {}, {}

    def button(name, index=0):
        return dict(name=name, enabled=True, control_type=50000, patterns=[10000],
                    offscreen=False, bounds_empty=False, bounds=[60 + 250*index, 129, 180, 34])

    for index, step in enumerate(reader.POSITIVE_STEPS):
        if index:
            label, op, control, destination, number = route[index-1]
            if destination != step:
                raise AssertionError("synthetic positive route fixture lost its destination")
            commands.append(dict(label=label, ordinal=len(commands)+1,
                                 request=dict(op=op, id=control, text="", number=number)))
            commands.append(dict(label=step + "-snapshot", ordinal=len(commands)+1, request=dict(op="snapshot")))
        training = int(step == "positive-local-ready" or (step in reader.POSITIVE_GAME_STAGES and step != "positive-game-review"))
        stage = dict(step=step, command=len(commands), process="r2-game-positive", pid=4242, hwnd=420,
                     phase="Ready", kind="studio", project_sha256=reader.SHORT_GAME_SHA256,
                     keyboard_virtual=int(index >= reader.POSITIVE_STEPS.index("positive-virtual")),
                     values={"0": 0, "3": 0, "5": 100, "8": 1, "9": 3, "43": 0, "70": 9, "286": 45, "981": training},
                     review={"18": 0, "19": 0}, skill={"400": 0, "401": 0, "402": 0, "403": 0, "404": 20125, "405": 0})
        nodes = navigation_fixture()
        for control in (*reader.MODES, "studio.play", "studio.pause", "studio.stop", "studio.learn.fragment",
                        "studio.skill.assess", "studio.skill.setup", "studio.skill.review", "home.music", "library.song.45"):
            nodes[control] = button(control)
            nodes[control]["selected"] = control == reader.MODES[1 if training else 0]
        if step in ("positive-learning", "positive-virtual"):
            nodes = learning_fixture()
        if training:
            for control, text in (("studio.assistance.current", "Сейчас: по моему уровню · предел «Сложный» · 100%"),
                                  ("studio.assistance.next-profile", "Следующий профиль: измерен · 1.0 нот/с · аккорд 3")):
                nodes[control] = dict(name=text, control_type=50020, patterns=[], offscreen=False, bounds_empty=False)
            nodes["studio.performance"] = button("Игровой Assist")
        if step == "positive-local-choices":
            nodes = assist_panel(mode=5, ceiling=3, speed=3)
            nodes["1006"]["name"] = "Подготовить"
            nodes["1004"]["name"] = "На старте: ваша партия 1 из 9 нот (11.1%); сопровождение 8 (88.9%)."
            stage["kind"] = "panel"
        elif step == "positive-game-review":
            labels = {"game.acapella": "Настроить игру и акапеллу", "game.inspect": "Что изменилось",
                      "game.back": "Назад в Студию", "game.apply": "Применить адаптацию"}
            nodes = {key: button(label, i) for i, (key, label) in enumerate(labels.items())}
            nodes["pianino.studio"] = dict(offscreen=False, bounds_empty=False, bounds=[28, 51, 1280, 720])
            stage["game_runtime"] = dict.fromkeys((str(key) for key in reader.GAME_METRICS), 0)
            stage["game_runtime"].update({"100": 1, "101": 1, "129": -1})
        elif step in reader.POSITIVE_GAME_CHOICES:
            mode, ceiling = reader.POSITIVE_GAME_CHOICES[step]
            nodes = game_panel_fixture(mode, ceiling)
            stage.update(kind="panel", panel_size=[720, 510],
                         panel_geometry=dict(client=[720, 510], dpi=96, window_outer=[0, 0, 730, 520],
                                             client_screen=[10, 10, 730, 520], work_area=[0, 0, 1920, 1080]),
                         game_assist_runtime=dict(zip(map(str, range(1, 12)), (1, mode, ceiling, 100, 1, 8, 0, 96, 0, 0, 0))))
        stages[step], states[step] = stage, nodes
    return commands, stages, states, files, dict(before=stored, after=copy.deepcopy(stored))


def g01_fixture():
    # Synthetic refusal-control data only. The native producer reads real
    # HWND state, source bytes and the actual P09 profile at every stage.
    def profile(mode):
        body = b"PNACAP01" + struct.pack("<5HBQBqH", 0x38, 0x12, 0x3f, 0x3d, 0x40, 1, 100, mode, 0, 20) + bytes(8)
        return body + sha256(body).digest()

    files = {"g01-original.mid": reader.fixture_bytes(), "g01-source-after.mid": reader.fixture_bytes(),
             "g01-manual-profile.v1": profile(1), "g01-automatic-profile.v1": profile(0),
             "offer-assist-prepared.v1": b"previous confirmed Assist fixture"}
    identity = lambda raw: dict(bytes=len(raw), sha256=sha256(raw).hexdigest())
    stored = dict(settings=dict.fromkeys(reader.GAME_PROFILE_FILES),
                  assist=identity(files["offer-assist-prepared.v1"]), p09_files={},
                  source=identity(reader.fixture_bytes()), library=dict(bytes=20, sha256="5" * 64))
    common = dict(process="r2-g01", pid=42, hwnd=420, phase="Ready", kind="studio",
                  project_sha256=sha256(reader.fixture_bytes()).hexdigest(), keyboard_virtual=1,
                  skill={"400": 0, "401": 0, "404": 20125},
                  header_runtime=dict(sound_open=0, sound_phase=0, volume=65, remembered_output=0),
                  review={"18": 0, "19": 0}, values=dict.fromkeys(reader.HEADER_PRESERVED_KEYS, 0))
    common["values"].update({"0": reader.G01_FRAME, "70": 9, "286": 43})

    def button(name, index=0):
        return dict(name=name, enabled=True, control_type=50000, patterns=[10000],
                    offscreen=False, bounds_empty=False, bounds=[60 + index * 250, 129, 180, 34])

    stages, states = {}, {}
    commands = [dict(ordinal=1, label="g01-home-snapshot", request=dict(op="snapshot"))]
    for index, step in enumerate(reader.G01_STEPS):
        if index:
            label, operation, control, _ = reader.G01_ACTIONS[index - 1]
            number = reader.G01_SEEK_SECONDS if operation == "range" else 0
            commands.append(dict(ordinal=len(commands)+1, label=label,
                                 request=dict(op=operation, id=control, text="", number=number)))
            commands.append(dict(ordinal=len(commands)+1, label=step + "-snapshot", request=dict(op="snapshot")))
        stage = copy.deepcopy(common)
        stage.update(step=step, command=len(commands), g01_storage=copy.deepcopy(stored),
                     g01_review_details=dict.fromkeys((str(key) for key in reader.G01_REVIEW_METRICS), 0))
        pane = reader.g01_pane(step)
        nested = step in ("g01-nested-manual", "g01-nested-cancelled")
        runtime = dict.fromkeys((str(key) for key in reader.GAME_METRICS), 0)
        runtime.update({"100": int(pane in ("settings", "review")),
                        "101": int(pane in ("settings", "review") or nested), "111": 9, "125": -1, "127": 1})
        runtime["106"] = int(step in ("g01-nested-manual-settings", "g01-nested-manual-draft", "g01-nested-exit"))
        runtime.update({str(key): -1 for key in reader.GAME_METRICS if key >= 129})
        stage["game_runtime"] = runtime
        name, saved_mode = reader.g01_saved_profile(step)
        if name:
            stage["g01_storage"]["p09_files"] = {
                ".p09-writer.lease": identity(b""), "acapella.v1": identity(files[name])}
        if pane == "settings":
            stage["values"]["0"] = 0
            runtime.update({str(key): 0 for key in reader.GAME_METRICS if key >= 129})
            runtime.update({"132": -1, "135": 100, "136": 20, "137": 63, "143": 18, "146": -1, "152": 56,
                            "139": int(saved_mode is None or saved_mode != reader.G01_P09_MODES[step])})
        manual = dict.fromkeys((str(key) for key in reader.G01_MANUAL_METRICS), -1)
        if step in reader.G01_MANUAL_STEPS:
            frame = 0 if nested else reader.G01_FRAME
            stage["values"]["0"] = 0
            manual = {"140": 0 if nested else 3, "141": 9, "142": 0, "143": 9, "144": 0, "146": frame, "147": 1}
            if nested:
                manual.update({"141": 11, "143": 12})
                runtime["111"] = 12
        stage["manual_runtime"] = manual
        nodes = navigation_fixture()
        nodes["pianino.studio"] = dict(offscreen=False, bounds_empty=False, bounds=[28, 51, 1280, 720])
        if pane == "home":
            nodes["home.music"] = button("Моя музыка")
        elif pane == "library":
            nodes["library.song.43"] = button("Original nine-note exercise")
        elif pane == "learning":
            nodes.update(learning_fixture())
        elif step in reader.G01_EXIT_STEPS:
            for ident, label, enabled in (("save-track", "Сохранить привязку", False),
                    ("save-profile", "Сохранить профиль", True),
                    ("exit-discard", "Отбросить несохранённое и вернуться в Студию", True),
                    ("exit-keep", "Продолжить настройку без потери черновика", True)):
                nodes["p09." + ident] = button(label)
                nodes["p09." + ident].update(enabled=enabled, focused=ident == "exit-keep")
            for ident, label in (("title", "Сохранить изменения перед выходом?"),
                    ("binding", "Привязка вокала: нет несохранённых изменений"),
                    ("profile", "Устройства и управление: есть несохранённые изменения")):
                nodes["p09.exit." + ident] = dict(name=label, offscreen=False, control_type=50020, patterns=[])
        elif pane in ("settings", "review"):
            labels = ({"p09.calibration": "Калибровка", "p09.live": "Запуск в игре", "p09.back": "Назад или отмена"}
                      if pane == "settings" else {"game.acapella": "Настроить игру и акапеллу",
                          "game.inspect": "Что изменилось", "game.back": "Назад в Студию"})
            nodes.update({key: button(value, i) for i, (key, value) in enumerate(labels.items())})
            if pane == "settings":
                for i, (key, label) in enumerate((("p09.mode", "Авто"), ("p09.mode-manual", "Вручную"), ("p09.mode-chords", "Аккорды"))):
                    nodes[key] = button(("✓ " if i == reader.G01_P09_MODES[step] else "") + label, i)
                nodes["p09.save-profile"] = button("Сохранить профиль")
            else:
                nodes["game.steps"] = button("Репетиция по шагам")
        else:
            selected = reader.MODES[2] if step in reader.G01_MANUAL_STEPS else reader.MODES[0]
            for key in (*reader.MODES, "studio.learn.fragment", "studio.play", "studio.pause", "studio.stop"):
                nodes[key] = button(key)
                nodes[key]["selected"] = key == selected
            nodes["studio.seek"] = dict(offscreen=False, bounds_empty=False, enabled=True, control_type=50015,
                                        patterns=[10003], range_readonly=False, range=[reader.G01_SEEK_SECONDS, 0, 4.8, 5, 5])
            nodes["studio.performance"] = button("Подготовка к игре")
            nodes["manual.back"] = button("Назад")
        stages[step], states[step] = stage, nodes
    return commands, stages, states, files


class ReadbackRefusals(unittest.TestCase):
    def test_g01_range_full_current_transcript_is_explicitly_opted_in_and_owned(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            report = g01_range_transcript_fixture(folder)
            snapshots, actions = reader.current_transcript(folder, report)
            self.assertEqual(actions, [("g01-cue-source", "range", "studio.seek")])
            self.assertEqual(snapshots[3][0]["studio.seek"]["range"][0], 1.25)
            self.assertEqual(snapshots[3][1], report["processes"][0])
            self.assertEqual(snapshots[3][2:], ("studio", 1000))
            with self.assertRaises(ValueError):
                transcript(folder, report)
            for kwargs in (dict(owner="r2"), dict(result=False), dict(result=1),
                           dict(result=dict(process_id=4242, range=[1.25])), dict(label="other-cue")):
                wrong = g01_range_transcript_fixture(folder, **kwargs)
                with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                    reader.current_transcript(folder, wrong)
            for key, value in (("id", "studio.volume"), ("text", "injected"), ("number", True),
                                ("number", 1), ("number", 1.0), ("extra", 0)):
                request = dict(op="range", id="studio.seek", text="", number=1.25)
                request[key] = value
                wrong = g01_range_transcript_fixture(folder, request=request)
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    reader.current_transcript(folder, wrong)

    def test_g01_range_success_still_requires_real_current_slider_and_source_frame(self):
        commands, stages, states, files = g01_fixture()
        reader.g01_route(commands, stages, states, files)
        for key, value in (("range", [0, 0, 4.8, 5, 5]), ("range", [1.25, 0, 4.8]),
                            ("control_type", 50020), ("patterns", []), ("range_readonly", True), ("enabled", False)):
            wrong = copy.deepcopy(states)
            wrong["g01-cued"]["studio.seek"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                reader.g01_route(commands, stages, wrong, files)
        wrong = copy.deepcopy(stages)
        wrong["g01-cued"]["values"]["0"] = 0
        with self.assertRaises(ValueError):
            reader.g01_route(commands, wrong, states, files)

    def test_positive_game_separate_source_requires_all_choices_same_owner_and_no_transport(self):
        commands, stages, states, files, storage = positive_game_fixture()
        reader.positive_game_route(commands, stages, states, files, storage)
        for step, group, field, value in (
                ("positive-home", None, "process", "r2-g01"),
                ("positive-studio", None, "pid", 4243),
                ("positive-game-ready", None, "hwnd", 421),
                ("positive-game-ready", None, "phase", "Playing"),
                ("positive-local-choices", None, "project_sha256", sha256(reader.fixture_bytes()).hexdigest()),
                ("positive-virtual", None, "keyboard_virtual", True),
                ("positive-local-ready", "values", "8", 4),
                ("positive-local-ready", "skill", "404", -1),
                ("positive-game-review", "values", "286", 43),
                ("positive-game-review", "values", "981", 1),
                ("positive-game-ready", "values", "0", 1),
                ("positive-game-ready", "values", "43", 1),
                ("positive-game-ready", "game_assist_runtime", "1", 0),
                ("positive-game-ready", "game_assist_runtime", "5", 4),
                ("positive-game-ready", "game_assist_runtime", "7", 1),
                ("positive-game-ready", "game_assist_runtime", "9", 1),
                ("positive-game-fixed-0", "game_assist_runtime", "2", 5),
                ("positive-game-cancelled", "review", "18", 1),
                ("positive-game-returned", "values", "981", 0)):
            wrong = copy.deepcopy(stages)
            (wrong[step] if group is None else wrong[step][group])[field] = value
            with self.subTest(step=step, field=field), self.assertRaises(ValueError):
                reader.positive_game_route(commands, wrong, states, files, storage)
        missing = copy.deepcopy(stages)
        del missing["positive-game-fixed-4"]
        with self.assertRaises(ValueError):
            reader.positive_game_route(commands, missing, states, files, storage)

    def test_positive_game_route_refuses_start_target_reordered_setup_and_extra_payloads(self):
        commands, stages, _, _, _ = positive_game_fixture()
        reader.positive_game_order(commands, stages)
        for field, value in (("id", "studio.play"), ("id", "1107"), ("id", "1103"),
                              ("op", "toggle"), ("text", "hidden"), ("number", True), ("number", 1), ("extra", 0)):
            wrong = copy.deepcopy(commands)
            wrong[1]["request"][field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                reader.positive_game_order(wrong, stages)
        for label in ("positive-local-prepare", "positive-game-apply", "positive-game-choose-4"):
            wrong = [command for command in commands if command["label"] != label]
            with self.subTest(missing=label), self.assertRaises(ValueError):
                reader.positive_game_order(wrong, stages)
        wrong = copy.deepcopy(stages)
        wrong["positive-local-ready"]["command"] = stages["positive-local-choices"]["command"]
        with self.assertRaises(ValueError):
            reader.positive_game_order(commands, wrong)
        trailing = dict(label="late-start", ordinal=commands[-1]["ordinal"]+1,
                        request=dict(op="invoke", id="studio.play", text="", number=0))
        with self.assertRaises(ValueError):
            reader.positive_game_order([*commands, trailing], stages)

    def test_positive_game_profile_is_an_exact_confirmed_copy_without_overwriting_parent(self):
        _, _, _, files, storage = positive_game_fixture()
        reader.positive_game_files(files, storage)
        for name in files:
            wrong = dict(files)
            wrong[name] += b"changed"
            with self.subTest(file=name), self.assertRaises(ValueError):
                reader.positive_game_files(wrong, storage)
        for key in storage["after"]:
            wrong = copy.deepcopy(storage)
            wrong["after"][key] = {"different": 1}
            with self.subTest(storage=key), self.assertRaises(ValueError):
                reader.positive_game_files(files, wrong)
        wrong = copy.deepcopy(files)
        wrong["positive-original.mid"] = wrong["positive-source-after.mid"] = reader.fixture_bytes()
        with self.assertRaises(ValueError):
            reader.positive_game_files(wrong, storage)

    def test_positive_game_requires_fresh_absolute_case_distinct_profile_and_source_roots(self):
        def owner(label):
            root = "C:\\proof\\" + label
            return dict(label=label, profile_environment=dict(LOCALAPPDATA=root + "\\Local", APPDATA=root + "\\Roaming",
                PIANINO_PRACTICE_DIR=root + "\\Practice", PIANINO_LIBRARY_DIR=root + "\\Music",
                PIANINO_ASSIST_PROFILE=root + "\\Profile\\assist-settings.v1"))
        earlier = [owner(label) for label in ("r2", "r2-restart", "r2-offer", "r2-g01")]
        positive = owner("r2-game-positive")
        reader.positive_environment(positive, earlier)
        for key in positive["profile_environment"]:
            for value in (earlier[0]["profile_environment"][key], earlier[2]["profile_environment"][key].upper(),
                          "relative", "C:\\proof"):
                wrong = copy.deepcopy(positive)
                wrong["profile_environment"][key] = value
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    reader.positive_environment(wrong, earlier)

    def test_short_local_preview_is_distinct_from_original_measured_four_note_contract(self):
        _, _, states, _, _ = positive_game_fixture()
        nodes = states["positive-local-choices"]
        self.assertEqual(reader.positive_local_preview(nodes), dict(human=1, total=9, accompaniment=8))
        with self.assertRaises(ValueError):
            reader.prepared_preview(nodes, 5, 3, 3, measured=True)
        for key, field, value in (("1004", "name", "На старте: ваша партия 4 из 9 нот (44.4%); сопровождение 5 (55.6%)."),
                                  ("1006", "name", "Начать"), ("1006", "enabled", False),
                                  ("1001", "selection_names", [reader.ASSIST_MODES[4]]),
                                  ("1002", "selection_names", [reader.ASSIST_LEVELS[4]])):
            wrong = copy.deepcopy(nodes)
            wrong[key][field] = value
            with self.subTest(control=key, field=field), self.assertRaises(ValueError):
                reader.positive_local_preview(wrong)

    def test_actual_g01_manual_ready_player_and_displayed_source_have_distinct_cursors(self):
        # Retained actual observations from the original failed 84d8 run.
        # This exercises that exact boundary, not the unexecuted later route.
        raw = (Path(__file__).parent / "fixtures/c10-g01-manual-native.json").read_bytes()
        self.assertEqual(sha256(raw).hexdigest(),
                         "f8d67be7726460f4add182a0a3d41708f9ae9887e2a9ad98516f861720ae7eb5")
        capture = json.loads(raw)
        self.assertEqual(capture["origin"]["commit"], "84d8b5072b078e9869a4c93c097dd7559ea63776")
        before, manual = capture["before"], capture["manual"]
        self.assertEqual(manual["values"]["0"], 0)
        self.assertEqual(manual["manual_runtime"]["146"], reader.G01_FRAME)
        reader.g01_state(before, manual)
        reader.g01_screen(tree(capture["snapshot"]["result"], manual["pid"]), "g01-manual")
        for group, field, value in (("values", "0", reader.G01_FRAME),
                                    ("values", "0", True),
                                    ("manual_runtime", "146", 0),
                                    ("manual_runtime", "146", reader.G01_FRAME + 1),
                                    ("manual_runtime", "142", 1)):
            changed = copy.deepcopy(manual)
            changed[group][field] = value
            with self.subTest(group=group, field=field, value=value), self.assertRaises(ValueError):
                reader.g01_state(before, changed)

    def test_g01_exit_requires_explicit_choice_and_preserves_default_focus(self):
        _, _, states, _ = g01_fixture()
        for step in reader.G01_EXIT_STEPS:
            nodes = states[step]
            reader.g01_exit_screen(nodes)
            for ident, key, value in (("p09.save-profile", "enabled", False),
                    ("p09.save-track", "enabled", True), ("p09.exit-keep", "focused", False),
                    ("p09.exit.profile", "name", "Устройства и управление: нет несохранённых изменений")):
                changed = copy.deepcopy(nodes); changed[ident][key] = value
                with self.subTest(step=step, ident=ident, key=key), self.assertRaises(ValueError):
                    reader.g01_exit_screen(changed)
            changed = copy.deepcopy(nodes); changed["p09.arm"] = dict(enabled=True)
            with self.assertRaises(ValueError): reader.g01_exit_screen(changed)

    def test_actual_g01_save_retains_only_the_exact_empty_writer_lease(self):
        raw = (Path(__file__).parent / "fixtures/c10-g01-storage-native.json").read_bytes()
        self.assertEqual(sha256(raw).hexdigest(),
                         "829e57431390cc601710a5ca344b32a2cdfaf7f00a86081a49a7f9b671bafbfa")
        capture = json.loads(raw)
        self.assertEqual(capture["origin"]["commit"], "a059fca959a9a61d6ad51449a8a319355d0b9dbf")
        stages = copy.deepcopy(capture["stages"])
        # The historical native bytes predate the explicit exit prompt.
        # These added control rows reuse its last unchanged storage state;
        # they do not claim a new native execution of the prompt.
        for step, previous in (("g01-auto-exit", "g01-auto-draft"),
                ("g01-manual-exit", "g01-manual-draft"),
                ("g01-nested-exit", "g01-nested-manual-draft")):
            stages[step] = copy.deepcopy(stages[previous])
            stages[step]["step"] = step
        files = {name: bytes.fromhex(value) for name, value in capture["files_hex"].items()}
        reader.g01_storage(stages, files)
        lease = {"bytes": 0, "sha256": sha256(b"").hexdigest()}
        for mutation in ("early", "missing", "nonempty", "boolean", "renamed", "extra", "changed-source"):
            changed = copy.deepcopy(stages)
            current = changed["g01-manual-saved"]["g01_storage"]
            if mutation == "early":
                changed["g01-cued"]["g01_storage"]["p09_files"][".p09-writer.lease"] = lease
            elif mutation == "missing":
                del current["p09_files"][".p09-writer.lease"]
            elif mutation == "nonempty":
                current["p09_files"][".p09-writer.lease"] = {"bytes": 1, "sha256": sha256(b"x").hexdigest()}
            elif mutation == "boolean":
                current["p09_files"][".p09-writer.lease"]["bytes"] = False
            elif mutation == "renamed":
                current["p09_files"]["wrong.lease"] = current["p09_files"].pop(".p09-writer.lease")
            elif mutation == "extra":
                current["p09_files"]["another.file"] = lease
            else:
                current["source"]["sha256"] = "f" * 64
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                reader.g01_storage(changed, files)

    def test_g01_mode_handoff_preserves_source_cursor_cancel_and_explicit_profile_saves(self):
        commands, stages, states, files = g01_fixture()
        reader.g01_route(commands, stages, states, files)
        for stage, group, field, value in (
                ("g01-manual", None, "phase", "Playing"),
                ("g01-manual", None, "process", "r2"),
                ("g01-manual", None, "pid", 43),
                ("g01-manual", None, "hwnd", 421),
                ("g01-manual", None, "project_sha256", "4" * 64),
                ("g01-manual", None, "keyboard_virtual", True),
                ("g01-automatic", "values", "0", 0),
                ("g01-manual", "values", "70", 8),
                ("g01-manual", "values", "286", 44),
                ("g01-manual", "values", "981", 1),
                ("g01-manual", "values", "43", 1),
                ("g01-manual", "manual_runtime", "140", 4),
                ("g01-manual", "manual_runtime", "142", 1),
                ("g01-manual", "manual_runtime", "146", 0),
                ("g01-manual-cancelled", "manual_runtime", "147", 2),
                ("g01-manual", "header_runtime", "sound_open", 1),
                ("g01-manual-saved", "game_runtime", "139", 1),
                ("g01-manual-saved", "game_runtime", "130", 1),
                ("g01-manual-saved", "game_runtime", "141", 1),
                ("g01-manual-saved", "game_runtime", "153", 1),
                ("g01-nested-cancelled", "manual_runtime", "141", 10),
                ("g01-nested-cancelled", "game_runtime", "106", 1),
                ("g01-nested-returned", "g01_review_details", "103", 1),
                ("g01-nested-returned", "g01_review_details", "104", False)):
            changed = copy.deepcopy(stages)
            (changed[stage] if group is None else changed[stage][group])[field] = value
            with self.subTest(stage=stage, group=group, field=field), self.assertRaises(ValueError):
                reader.g01_route(commands, changed, states, files)

    def test_g01_requires_visible_current_mode_buttons_and_direct_manual_game_entry(self):
        _, _, states, _ = g01_fixture()
        for step, identity in (("g01-manual", "studio.performance"),
                               ("g01-manual", "manual.back"),
                               ("g01-manual-settings", "p09.mode-manual"),
                               ("g01-manual-saved", "p09.save-profile"),
                               ("g01-nested-review", "game.steps")):
            reader.g01_screen(states[step], step)
            for field, value in (("enabled", False), ("offscreen", True), ("bounds_empty", True),
                                 ("name", "Another mode"), ("control_type", 50020), ("patterns", [])):
                changed = copy.deepcopy(states[step])
                changed[identity][field] = value
                with self.subTest(step=step, field=field), self.assertRaises(ValueError):
                    reader.g01_screen(changed, step)
        for mode in (reader.MODES[0], reader.MODES[1]):
            changed = copy.deepcopy(states["g01-manual"])
            changed[reader.MODES[2]]["selected"] = False
            changed[mode]["selected"] = True
            with self.subTest(selected=mode), self.assertRaises(ValueError):
                reader.g01_screen(changed, "g01-manual")
        changed = copy.deepcopy(states["g01-automatic"])
        changed["studio.seek"]["range"][0] = 0
        with self.assertRaises(ValueError):
            reader.g01_screen(changed, "g01-automatic")

    def test_g01_requires_exact_seek_draft_save_and_return_order_without_live_actions(self):
        commands, stages, _, _ = g01_fixture()
        reader.g01_order(commands, stages)
        saved = next(i for i, row in enumerate(commands) if row["label"] == "g01-save-manual")
        for identity in ("p09.arm", "p09.arm-midi", "p09.arm-manual", "p09.target", "p09.voice", "studio.play", "game.apply"):
            changed = copy.deepcopy(commands)
            changed[saved]["request"]["id"] = identity
            with self.subTest(identity=identity), self.assertRaises(ValueError):
                reader.g01_order(changed, stages)
        for field, value in (("text", "payload"), ("number", False), ("number", 1), ("extra", 0)):
            changed = copy.deepcopy(commands)
            changed[saved]["request"][field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                reader.g01_order(changed, stages)
        for changed in (commands[:saved] + commands[saved+1:], commands[:saved] + [commands[saved]] + commands[saved:]):
            with self.assertRaises(ValueError):
                reader.g01_order(changed, stages)
        changed = copy.deepcopy(stages)
        changed["g01-manual-saved"]["command"] = stages["g01-manual"]["command"]
        with self.assertRaises(ValueError):
            reader.g01_order(commands, changed)
        changed = copy.deepcopy(commands)
        next(row for row in changed if row["label"] == "g01-cue-source")["request"]["number"] = 0
        with self.assertRaises(ValueError):
            reader.g01_order(changed, stages)

    def test_g01_preserves_every_unsaved_profile_and_retains_only_explicit_mode_changes(self):
        _, stages, _, files = g01_fixture()
        reader.g01_storage(stages, files)
        for step, source in (("g01-auto-draft", "g01-manual-saved"),
                             ("g01-manual-draft", "g01-auto-saved"),
                             ("g01-automatic", "g01-manual-saved")):
            changed = copy.deepcopy(stages)
            changed[step]["g01_storage"]["p09_files"] = copy.deepcopy(stages[source]["g01_storage"]["p09_files"])
            with self.subTest(step=step), self.assertRaises(ValueError):
                reader.g01_storage(changed, files)
        for field in ("source", "library", "assist"):
            changed = copy.deepcopy(stages)
            changed["g01-manual-cancelled"]["g01_storage"][field]["sha256"] = "6" * 64
            with self.subTest(field=field), self.assertRaises(ValueError):
                reader.g01_storage(changed, files)
        changed = copy.deepcopy(stages)
        changed["g01-auto-saved"]["g01_storage"]["p09_files"]["acapella.v1.stage"] = dict(bytes=1, sha256="7" * 64)
        with self.assertRaises(ValueError):
            reader.g01_storage(changed, files)
        for offset, value in ((27, 2), (38, 1), (8, 0)):
            changed = dict(files)
            body = bytearray(changed["g01-manual-profile.v1"][:-32])
            body[offset] = value
            changed["g01-manual-profile.v1"] = bytes(body) + sha256(body).digest()
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                reader.g01_storage(stages, changed)

    def test_current_local_panel_reads_every_observed_profile_control_and_keeps_historical_bound(self):
        snapshot = observed_current_local_panel()
        self.assertEqual(len(snapshot["nodes"]), 13)
        nodes = reader.local_assist_tree(snapshot, 5376)
        self.assertTrue({"1008", "1009", "1010"} <= nodes.keys())
        with self.assertRaisesRegex(ValueError, "Assist native child bound"):
            native_tree(snapshot, 5376)
        for missing in ("1008", "1009", "1010", "1006", "1007"):
            wrong = copy.deepcopy(snapshot)
            wrong["nodes"] = [row for row in wrong["nodes"] if row["automation_id"] != missing]
            with self.subTest(missing=missing), self.assertRaises(ValueError):
                reader.local_assist_tree(wrong, 5376)
        for field, value in (("process_id", 5377), ("automation_id", "1109"),
                             ("native_window_handle", nodes["1001"]["native_window_handle"]),
                             ("runtime_id", nodes["1001"]["runtime_id"]),
                             ("class_name", "Static"), ("patterns", [])):
            wrong = copy.deepcopy(snapshot)
            row = next(row for row in wrong["nodes"] if row["automation_id"] == "1009")
            row[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                reader.local_assist_tree(wrong, 5376)

    def test_current_transcript_requires_current_children_and_rebinds_the_same_original_owner(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            snapshot = observed_current_local_panel()
            report = current_local_transcript_fixture(folder, snapshot)
            states, _ = reader.current_transcript(folder, report)
            self.assertEqual(set(states[3][0]), {row["automation_id"] for row in snapshot["nodes"]})
            self.assertEqual(states[3][2:], ("panel", 197340))
            with self.assertRaisesRegex(ValueError, "Assist native child bound"):
                transcript(folder, report)
            for field, value in (("pid", 5377), ("hwnd", 197340)):
                wrong = copy.deepcopy(report)
                wrong["commands"][3]["request"][field] = value
                with self.subTest(owner=field), self.assertRaises(ValueError):
                    reader.current_transcript(folder, wrong)
            stale = copy.deepcopy(snapshot)
            stale["nodes"] = [row for row in stale["nodes"] if row["automation_id"] not in ("1008", "1009", "1010")]
            report = current_local_transcript_fixture(folder, stale)
            with self.assertRaisesRegex(ValueError, "Assist native child bound"):
                reader.current_transcript(folder, report)

    def test_game_assist_geometry_refuses_the_observed_four_pixel_offscreen_client(self):
        # Recorded run 51915422929: a 720px client at x=308 on a 1024px
        # desktop produced four white columns in both original modal PNGs.
        observed = dict(client=[720, 510], dpi=96,
                        window_outer=[300, 125, 1036, 674],
                        client_screen=[308, 156, 1028, 666], work_area=[0, 0, 1024, 728])
        with self.assertRaisesRegex(ValueError, "outside its actual monitor work area"):
            reader.game_assist_geometry(observed)
        observed.update(window_outer=[288, 125, 1024, 674], client_screen=[296, 156, 1016, 666])
        controls = {"1110": dict(offscreen=False, bounds=[316, 576, 290, 34]),
                    "1111": dict(offscreen=False, bounds=[616, 576, 380, 34])}
        reader.game_assist_geometry(observed, controls)
        for shift in (-1920, 1920):
            moved = copy.deepcopy(observed)
            shifted = copy.deepcopy(controls)
            for key in ("window_outer", "client_screen", "work_area"):
                moved[key][0] += shift
                moved[key][2] += shift
            for node in shifted.values():
                node["bounds"][0] += shift
            reader.game_assist_geometry(moved, shifted)

    def test_game_assist_geometry_checks_each_monitor_edge_and_actual_child_bounds(self):
        valid = dict(client=[720, 510], dpi=96,
                     window_outer=[288, 125, 1024, 674],
                     client_screen=[296, 156, 1016, 666], work_area=[0, 0, 1024, 728])
        for key, value in (("window_outer", [-1, 125, 1024, 674]),
                           ("window_outer", [288, -1, 1024, 674]),
                           ("window_outer", [288, 125, 1025, 674]),
                           ("window_outer", [288, 125, 1024, 729]),
                           ("client_screen", [288, 156, 1016, 666]),
                           ("work_area", [0, 0, 0, 728]),
                           ("dpi", 120), ("client", [716, 510])):
            invalid = copy.deepcopy(valid)
            invalid[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.game_assist_geometry(invalid)
        for bounds in ([296, 156, 721, 34], [296, 156, 290, 511], [296, 156, 0, 34],
                       [295, 156, 290, 34], [296, 155, 290, 34], [float("nan"), 156, 290, 34], None):
            with self.subTest(bounds=bounds), self.assertRaises(ValueError):
                reader.game_assist_geometry(valid, {"1110": dict(offscreen=False, bounds=bounds)})
        with self.assertRaises(ValueError):
            reader.game_assist_geometry(None)

    def test_game_assist_native_reader_requires_explicit_opt_in_and_exact_children(self):
        nodes = game_panel_fixture()
        snapshot = dict(process_id=4242, focused="1101", nodes=list(nodes.values()))
        self.assertEqual(set(reader.game_assist_tree(snapshot, 4242)), set(nodes))
        with self.assertRaises(ValueError):
            native_tree(snapshot, 4242)
        for field, value in (("process_id", 7), ("automation_id", "1100"),
                             ("native_window_handle", nodes["202"]["native_window_handle"]),
                             ("parent", "pianino.studio"), ("class_name", "Button")):
            invalid = copy.deepcopy(snapshot)
            invalid["nodes"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                reader.game_assist_tree(invalid, 4242)

    def test_game_assist_transcript_extends_only_exact_class_without_relaxing_historical_default(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            report = transcript_fixture(folder)
            path = folder / "transcript.jsonl"
            replies = [json.loads(line) for line in path.read_bytes().splitlines()]
            replies[3]["result"]["class_name"] = reader.GAME_ASSIST_CLASS
            report["commands"][3]["request"]["id"] = "1102"
            replies[4]["result"]["automation_id"] = "1102"
            lines = [(json.dumps(reply, ensure_ascii=False) + "\n").encode() for reply in replies]
            for command, line in zip(report["commands"], lines[1:]):
                command.update(response_bytes=len(line), response_sha256=sha256(line).hexdigest())
            raw = b"".join(lines)
            path.write_bytes(raw)
            report["transcript"].update(bytes=len(raw), sha256=sha256(raw).hexdigest())
            with self.assertRaises(ValueError):
                transcript(folder, report)
            transcript(folder, report, native_panels={reader.GAME_ASSIST_CLASS:
                                                      (reader.game_assist_tree, reader.game_assist_choice)})
            with self.assertRaises(ValueError):
                transcript(folder, report, native_panels={"Pianino.Neon.Assist.Settings":
                                                          (reader.game_assist_tree, reader.game_assist_choice)})

    def test_game_assist_preview_has_real_six_choices_original_tempo_and_no_target_or_arm(self):
        for mode in range(6):
            for ceiling in (0, 3):
                nodes = game_panel_fixture(mode, ceiling)
                reader.game_assist_preview(nodes, mode=mode, ceiling=ceiling)
        for control, field, value in (("1101", "selection_names", ["Неизвестно"]),
                                      ("1102", "enabled", False), ("1102", "offscreen", True),
                                      ("1102", "selection_names", ["Эксперт"]),
                                      ("1103", "selection_names", ["Другое окно"]),
                                      ("1105", "name", "На старте: ваша партия 8/9 атак (88.9%); сопровождение 1 (11.1%)."),
                                      ("1106", "name", "Исполнение"), ("1107", "enabled", True),
                                      ("1108", "enabled", True), ("1109", "enabled", False),
                                      ("1110", "enabled", True), ("1111", "enabled", True),
                                      ("1110", "name", "Разбор сохранён"),
                                      ("1111", "name", "Принять уровень «Эксперт»"),
                                      ("205", "name", "Темп: 70%"), ("206", "name", "Базовый профиль")):
            invalid = game_panel_fixture()
            invalid[control][field] = value
            with self.subTest(control=control, field=field), self.assertRaises(ValueError):
                reader.game_assist_preview(invalid, mode=5, ceiling=3)
        fixed = game_panel_fixture(mode=0)
        fixed["1102"].update(enabled=True, offscreen=False)
        with self.assertRaises(ValueError):
            reader.game_assist_preview(fixed, mode=0, ceiling=3)
        fixed.pop("1102")
        reader.game_assist_preview(fixed, mode=0, ceiling=3)

    def test_long_bass_native_refusal_is_not_a_success_or_armed_plan(self):
        nodes = game_panel_fixture()
        nodes["1105"]["name"] = "Подготовка остановлена. Исходная партия сохранена."
        nodes["1106"]["name"] = "Человек и сопровождение не могут безопасно разделить физическую клавишу."
        nodes["1107"].update(name="Подготовить заново", enabled=True)
        reader.game_assist_refused(nodes, mode=5, ceiling=3)
        with self.assertRaises(ValueError):
            reader.game_assist_preview(nodes, mode=5, ceiling=3)
        for control, field, value in (("1105", "name", "Проверяем назначение нот, клавиш и вариантов фраз…"),
                ("1106", "name", "Готово"), ("1107", "name", "Разрешить сеанс"),
                ("1108", "enabled", True), ("1109", "enabled", False),
                ("1103", "selection_names", ["Some game window"]), ("1110", "enabled", True)):
            wrong = copy.deepcopy(nodes)
            wrong[control][field] = value
            with self.subTest(control=control, field=field), self.assertRaises(ValueError):
                reader.game_assist_refused(wrong, mode=5, ceiling=3)

    def test_rejected_game_plan_has_no_prepared_counts_or_output(self):
        before = dict(phase="Ready", keyboard_virtual=1, values={"0": 0, "3": 0, "5": 100, "9": 3},
                      review={"0": 0, "18": 0, "19": 0}, skill={"404": 20125})
        stage = copy.deepcopy(before)
        stage.update(kind="panel", panel_size=[720, 510], game_assist_runtime=
                     dict(zip(map(str, range(1, 12)), (0, 5, 3, 100, -1, -1, 0, 96, 0, 0, 0))))
        reader.game_assist_state(before, stage, choice=(5, 3), accepted=False)
        for key, value in (("1", 1), ("5", 4), ("6", 5), ("7", 1), ("9", 1), ("10", 1), ("11", 1)):
            wrong = copy.deepcopy(stage)
            wrong["game_assist_runtime"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                reader.game_assist_state(before, wrong, choice=(5, 3), accepted=False)
        self.assertNotEqual(reader.short_game_fixture(), reader.fixture_bytes())
        self.assertEqual(sha256(reader.short_game_fixture()).hexdigest(), reader.SHORT_GAME_SHA256)

    def test_game_assist_state_preserves_local_current_attempt_and_rejects_session_or_cleanup(self):
        before = dict(phase="Ready", keyboard_virtual=1, values={"0": 0, "3": 0, "5": 100, "9": 3},
                      review={"0": 0, "18": 0, "19": 0}, skill={"404": 20125})
        stage = copy.deepcopy(before)
        stage.update(kind="panel", panel_size=[720, 510], game_assist_runtime=
                     dict(zip(map(str, range(1, 12)), (1, 5, 3, 100, 1, 8, 0, 96, 0, 0, 0))))
        reader.game_assist_state(before, stage, choice=(5, 3))
        for group, key, value in ((None, "phase", "Playing"), (None, "keyboard_virtual", 0),
                                  ("values", "0", 100), ("values", "3", 20), ("values", "9", 4),
                                  ("review", "18", 1), ("skill", "404", 20000),
                                  ("game_assist_runtime", "1", 0), ("game_assist_runtime", "1", True),
                                  ("game_assist_runtime", "2", 4), ("game_assist_runtime", "4", 70),
                                  ("game_assist_runtime", "5", 8), ("game_assist_runtime", "7", 1),
                                  ("game_assist_runtime", "9", 1), ("game_assist_runtime", "11", 1)):
            invalid = copy.deepcopy(stage)
            (invalid if group is None else invalid[group])[key] = value
            with self.subTest(group=group, key=key), self.assertRaises(ValueError):
                reader.game_assist_state(before, invalid, choice=(5, 3))

    def test_game_assist_preview_cancel_preserves_profile_and_preexisting_rankings(self):
        identity = lambda data: dict(bytes=len(data), sha256=sha256(data).hexdigest())
        profile = b"unchanged measured next preferences"
        stored = dict(settings=dict.fromkeys(reader.GAME_PROFILE_FILES), assist=identity(profile), p09_files={},
                      source=identity(reader.fixture_bytes()), library=identity(b"same indexed library"),
                      practice_files={"Records/" + name: identity(reader.ranking_bytes())
                          for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak")})
        visit = dict(before=stored, after=copy.deepcopy(stored))
        reader.game_assist_storage(visit, profile)
        for key in stored:
            invalid = copy.deepcopy(visit)
            invalid["after"][key] = {}
            if invalid != visit:
                with self.subTest(key=key), self.assertRaises(ValueError):
                    reader.game_assist_storage(invalid, profile)
        with self.assertRaises(ValueError):
            reader.game_assist_storage(visit, profile + b"changed")

    def test_game_assist_selection_cannot_choose_target_and_requires_actual_item_names(self):
        for control, values in (("1101", reader.ASSIST_MODES), ("1102", reader.ASSIST_LEVELS)):
            for index in range(len(values)):
                result = dict(api="ExpandCollapsePattern/SelectionItemPattern", automation_id=control,
                              index=index, items=list(values), after=[values[index]])
                reader.game_assist_choice(result, control, index)
                for field, value in (("after", ["Wrong"]), ("items", [values[index]]), ("api", "WM_COMMAND")):
                    invalid = copy.deepcopy(result)
                    invalid[field] = value
                    with self.subTest(control=control, index=index, field=field), self.assertRaises(ValueError):
                        reader.game_assist_choice(invalid, control, index)
                with self.assertRaises(ValueError):
                    reader.game_assist_choice(result, "1103", index)

    def test_game_assist_order_refuses_arm_target_and_unobserved_or_reordered_choices(self):
        route = [("game-assist-menu-open", "invoke", "workspace.more", "game-assist-menu", None),
                 ("game-assist-open", "invoke", "studio.performance", "game-assist-review", None),
                 ("game-assist-apply", "invoke", "game.apply", "game-assist-ready", None)]
        route += [(f"game-assist-choose-{i}", "select-index", "1101", f"game-assist-fixed-{i}", i)
                  for i in range(5)]
        route += [("game-assist-choose-adaptive", "select-index", "1101", "game-assist-adaptive", 5),
                  ("game-assist-choose-ceiling", "select-index", "1102", "game-assist-ceiling", 0),
                  ("game-assist-cancel", "invoke", "1109", "game-assist-cancelled", None),
                  ("game-assist-reopen-menu", "invoke", "workspace.more", "game-assist-reopen-menu", None),
                  ("game-assist-reopen", "invoke", "studio.performance", "game-assist-reopened", None),
                  ("game-assist-return", "invoke", "1109", "game-assist-returned", None)]
        stages, commands = {"semi-restored": dict(command=1)}, []
        for index, (label, op, control, step, number) in enumerate(route):
            ordinal = 2 + index * 2
            commands.append(dict(label=label, ordinal=ordinal, request=dict(op=op, id=control, number=number)))
            commands.append(dict(label=step + "-snapshot", ordinal=ordinal+1, request=dict(op="snapshot")))
            stages[step] = dict(command=ordinal+1)
        reader.game_assist_order(commands, stages)
        for control in ("1103", "1107", "p09.arm-midi", "studio.play", "1006"):
            invalid = copy.deepcopy(commands)
            invalid[6]["request"]["id"] = control
            with self.subTest(control=control), self.assertRaises(ValueError):
                reader.game_assist_order(invalid, stages)
        for number in (1, True):
            invalid = copy.deepcopy(commands)
            invalid[6]["request"]["number"] = number
            with self.subTest(number=number), self.assertRaises(ValueError):
                reader.game_assist_order(invalid, stages)
        missing_apply = [command for command in commands if command["label"] != "game-assist-apply"]
        with self.assertRaises(ValueError):
            reader.game_assist_order(missing_apply, stages)
        missing_review = copy.deepcopy(stages)
        missing_review["game-assist-review"]["command"] = stages["game-assist-ready"]["command"]
        with self.assertRaises(ValueError):
            reader.game_assist_order(commands, missing_review)
        invalid = copy.deepcopy(stages)
        invalid["game-assist-fixed-0"]["command"] = stages["game-assist-ceiling"]["command"]
        with self.assertRaises(ValueError):
            reader.game_assist_order(commands, invalid)

    def test_game_assist_requires_visible_apply_and_real_unarmed_review_before_dialog(self):
        nodes = {"pianino.studio": dict(offscreen=False, bounds_empty=False, bounds=[28, 51, 1280, 720])}
        labels = {"game.acapella": "Настроить игру и акапеллу", "game.inspect": "Что изменилось",
                  "game.back": "Назад в Студию", "game.apply": "Применить адаптацию"}
        for index, (identity, label) in enumerate(labels.items()):
            nodes[identity] = dict(name=label, control_type=50000, patterns=[10000], enabled=True,
                offscreen=False, bounds_empty=False, bounds=[60+250*index, 129, 180, 34])
        runtime = {str(key): 0 for key in (105, 106, 107, 108, 109, 110, 119, 126)}
        runtime.update({"100": 1, "101": 1, "129": -1})
        stage = dict(kind="studio", phase="Ready", keyboard_virtual=1,
                     values={"0": 0, "43": 0, "981": 0}, game_runtime=runtime)
        reader.game_assist_review(nodes, stage)
        for field, value in (("enabled", False), ("offscreen", True), ("patterns", []),
                             ("name", "Already accepted"), ("control_type", 50020)):
            wrong = copy.deepcopy(nodes)
            wrong["game.apply"][field] = value
            with self.subTest(apply=field), self.assertRaises(ValueError):
                reader.game_assist_review(wrong, stage)
        missing = copy.deepcopy(nodes)
        del missing["game.apply"]
        with self.assertRaises(ValueError):
            reader.game_assist_review(missing, stage)
        for group, field, value in ((None, "kind", "panel"), (None, "phase", "Playing"),
                ("values", "981", 1), ("values", "43", 1), ("game_runtime", "100", 0),
                ("game_runtime", "101", 0), ("game_runtime", "106", 1), ("game_runtime", "129", 0)):
            wrong = copy.deepcopy(stage)
            (wrong if group is None else wrong[group])[field] = value
            with self.subTest(group=group, field=field), self.assertRaises(ValueError):
                reader.game_assist_review(nodes, wrong)

    def test_game_and_p09_navigation_actions_must_be_visible_below_the_header(self):
        for pane, labels in (
            ("review", {"game.acapella": "Настроить игру и акапеллу", "game.inspect": "Что изменилось",
                        "game.back": "Назад в Студию"}),
            ("settings", {"p09.calibration": "Калибровка", "p09.live": "Запуск в игре",
                          "p09.back": "Назад или отмена"}),
        ):
            nodes = {"pianino.studio": dict(offscreen=False, bounds_empty=False, bounds=[28, 51, 1280, 720])}
            for index, (identity, label) in enumerate(labels.items()):
                nodes[identity] = dict(name=label, control_type=50000, patterns=[10000], enabled=True,
                                       offscreen=False, bounds_empty=False, bounds=[60 + 250 * index, 129, 180, 34])
            reader.game_navigation_screen(nodes, pane=pane)
            for identity in labels:
                missing = copy.deepcopy(nodes)
                del missing[identity]
                with self.subTest(pane=pane, missing=identity), self.assertRaises(ValueError):
                    reader.game_navigation_screen(missing, pane=pane)
                for field, value in (("offscreen", True), ("bounds_empty", True), ("enabled", False),
                                     ("name", "Другая команда"), ("patterns", []), ("control_type", 50020),
                                     ("bounds", [60, 66, 180, 34]), ("bounds", [1200, 129, 180, 34])):
                    invalid = copy.deepcopy(nodes)
                    invalid[identity][field] = value
                    with self.subTest(pane=pane, identity=identity, field=field), self.assertRaises(ValueError):
                        reader.game_navigation_screen(invalid, pane=pane)
            foreign = copy.deepcopy(nodes)
            foreign["p09.live" if pane == "review" else "game.acapella"] = dict(nodes[next(iter(labels))])
            with self.assertRaises(ValueError):
                reader.game_navigation_screen(foreign, pane=pane)

    def test_game_navigation_keeps_source_ready_and_refuses_input_audio_or_arming(self):
        values = dict.fromkeys(reader.HEADER_PRESERVED_KEYS, 0)
        values.update({"70": 9, "286": 43})
        before = dict(phase="Ready", values=values, keyboard_virtual=0, skill={"400": -1, "401": 0},
                      header_runtime=dict(sound_open=0, sound_phase=0, volume=65, remembered_output=0))
        settings = copy.deepcopy(before)
        runtime = dict.fromkeys((str(key) for key in reader.GAME_METRICS), 0)
        runtime.update({"100": 1, "101": 1, "111": 9, "125": -1, "132": -1, "135": 100,
                        "136": 20, "137": 63, "139": 1, "143": 18, "146": -1, "152": 56})
        settings["game_runtime"] = runtime
        reader.game_navigation_state(before, settings, pane="settings")
        returned = copy.deepcopy(settings)
        returned["game_runtime"].update({"100": 0, "101": 0})
        returned["game_runtime"].update({str(key): -1 for key in reader.GAME_METRICS if key >= 129})
        reader.game_navigation_state(before, returned, pane="studio")
        for group, key, value in ((None, "phase", "Playing"), (None, "keyboard_virtual", 1),
                                  ("values", "0", 1), ("values", "43", 1), ("values", "981", 1),
                                  ("values", "70", 8), ("values", "286", 44), ("skill", "400", 3),
                                  ("header_runtime", "sound_phase", 2), ("header_runtime", "remembered_output", 1),
                                  ("game_runtime", "106", 1), ("game_runtime", "108", 2),
                                  ("game_runtime", "110", 1), ("game_runtime", "129", 2),
                                  ("game_runtime", "130", 1), ("game_runtime", "132", 1),
                                  ("game_runtime", "140", 1), ("game_runtime", "141", 1),
                                  ("game_runtime", "146", 0), ("game_runtime", "153", 1)):
            invalid = copy.deepcopy(settings)
            (invalid if group is None else invalid[group])[key] = value
            with self.subTest(group=group, key=key), self.assertRaises(ValueError):
                reader.game_navigation_state(before, invalid, pane="settings")

    def test_game_navigation_preserves_profile_library_and_original_source_bytes(self):
        original = dict(settings=dict.fromkeys(reader.GAME_PROFILE_FILES), assist=None, p09_files={},
                        source=dict(bytes=len(reader.fixture_bytes()), sha256=sha256(reader.fixture_bytes()).hexdigest()),
                        library=dict(bytes=20, sha256="5" * 64))
        report = dict(before=original, after=copy.deepcopy(original))
        reader.game_navigation_storage(report)
        for key, value in (("assist", dict(bytes=30, sha256="1" * 64)),
                           ("p09_files", {"acapella.v1": dict(bytes=30, sha256="2" * 64)}),
                           ("source", dict(bytes=10, sha256="3" * 64)),
                           ("library", dict(bytes=20, sha256="4" * 64))):
            invalid = copy.deepcopy(report)
            invalid["after"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                reader.game_navigation_storage(invalid)
        invalid = copy.deepcopy(report)
        invalid["after"]["settings"]["preparation-settings.v1"] = dict(bytes=20, sha256="6" * 64)
        with self.assertRaises(ValueError):
            reader.game_navigation_storage(invalid)

    def test_game_navigation_allows_only_the_six_ordinary_actions_in_observed_order(self):
        commands, stages = [], {"game-before": dict(command=1)}
        for index, (label, identity, step) in enumerate(reader.GAME_ACTIONS):
            ordinal = 2 + 2 * index
            commands.append(dict(label=label, ordinal=ordinal, request=dict(op="invoke", id=identity)))
            commands.append(dict(label=step + "-snapshot", ordinal=ordinal + 1, request=dict(op="snapshot")))
            stages[step] = dict(command=ordinal + 1)
        reader.game_navigation_order(commands, stages)
        for identity in ("p09.target", "p09.arm", "p09.arm-midi", "p09.arm-manual", "p09.preview",
                         "p09.cable-test", "p09.save-profile", "p09.attach", "game.apply", "game.save"):
            invalid = copy.deepcopy(commands)
            invalid[2]["request"]["id"] = identity
            with self.subTest(identity=identity), self.assertRaises(ValueError):
                reader.game_navigation_order(invalid, stages)
        missing = commands[:2] + commands[3:]
        with self.assertRaises(ValueError):
            reader.game_navigation_order(missing, stages)
        wrong_order = copy.deepcopy(stages)
        wrong_order["game-direct-settings"]["command"] = stages["game-review"]["command"] + 1
        with self.assertRaises(ValueError):
            reader.game_navigation_order(commands, wrong_order)

    def test_current_assistance_is_retained_hard_until_an_explicit_expert_preparation(self):
        nodes = {identity: dict(selected=identity == reader.MODES[1]) for identity in reader.MODES}
        current, profile = "studio.assistance.current", "studio.assistance.next-profile"
        for identity, label in ((current, "Сейчас: по моему уровню · предел «Сложный» · 100%"),
                                 (profile, "Следующий профиль: базовый · без оценки")):
            nodes[identity] = dict(name=label, control_type=50020, patterns=[], offscreen=False, bounds_empty=False)
        reader.studio_assistance(nodes, level=3, measured=False)
        nodes[profile]["name"] = "Следующий профиль: измерен · 1.0 нот/с · аккорд 3"
        reader.studio_assistance(nodes, level=3, measured=True)
        with self.assertRaises(ValueError):
            reader.studio_assistance(nodes, level=4, measured=True)
        for identity, key, value in ((current, "name", "Сейчас: по моему уровню · предел «Эксперт» · 100%"),
                                     (current, "name", "Сейчас: по моему уровню · предел «Сложный» · 70%"),
                                     (current, "offscreen", True), (current, "control_type", 50000),
                                     (current, "patterns", [10000]),
                                     (profile, "name", "Сейчас: по моему уровню · предел «Сложный» · 100%")):
            invalid = copy.deepcopy(nodes)
            invalid[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError):
                reader.studio_assistance(invalid, level=3, measured=True)
        nodes[current]["name"] = "Сейчас: по моему уровню · предел «Эксперт» · 100%"
        reader.studio_assistance(nodes, level=4, measured=True)
        with self.assertRaises(ValueError):
            reader.studio_assistance(nodes, level=None, measured=False)
        reader.studio_assistance({}, level=None, measured=False)

    def test_header_cancel_preserves_ready_source_and_never_auditions_or_changes_output(self):
        values = dict.fromkeys(reader.HEADER_PRESERVED_KEYS, 0)
        values.update({"70": 9, "286": 43})
        baseline = dict(phase="Ready", values=values,
                        header_runtime=dict(sound_open=0, sound_phase=0, volume=65, remembered_output=0))
        sound = copy.deepcopy(baseline)
        sound["header_runtime"]["sound_open"] = 1
        reader.header_preserves_ready(baseline, sound, sound_open=1)
        returned = copy.deepcopy(baseline)
        returned["header_runtime"]["sound_phase"] = 4
        reader.header_preserves_ready(baseline, returned, sound_open=0)
        for group, key, value in ((None, "phase", "Playing"), ("values", "0", 1),
                                  ("values", "43", 1), ("values", "70", 8),
                                  ("values", "286", 44), ("values", "981", 1),
                                  ("header_runtime", "sound_open", 1), ("header_runtime", "sound_phase", 2),
                                  ("header_runtime", "volume", 64), ("header_runtime", "remembered_output", 1)):
            invalid = copy.deepcopy(returned)
            (invalid if group is None else invalid[group])[key] = value
            with self.subTest(group=group, key=key), self.assertRaises(ValueError):
                reader.header_preserves_ready(baseline, invalid, sound_open=0)

    def test_bell_visit_requires_actual_owned_visible_window_and_the_same_close_target(self):
        owner = dict(pid=42, hwnd=420)
        window = dict(hwnd=421, pid=42, thread=19, owner=420, class_name="Pianino.Neon.Notifications.Center",
                      title="Pianino · Уведомления", visible=True, enabled=True, owner_enabled=True,
                      client=[640, 560], dpi=96)
        visit = dict(opened=window, before_close=copy.deepcopy(window), closed_hwnd=421,
                     close_message="WM_CLOSE", close_result=0, visible_after=False, remaining_windows=[])
        reader.header_notification_visit(visit, owner)
        for key, value in (("hwnd", 420), ("pid", 43), ("owner", 422), ("visible", False),
                           ("class_name", "Pianino.Neon.Notifications.Toast"), ("title", "Другое окно"),
                           ("client", [1, 1]), ("dpi", 120)):
            invalid = copy.deepcopy(visit)
            invalid["opened"][key] = value
            invalid["before_close"][key] = value
            with self.subTest(window_key=key), self.assertRaises(ValueError):
                reader.header_notification_visit(invalid, owner)
        for key, value in (("closed_hwnd", 420), ("close_message", "WM_COMMAND"),
                           ("visible_after", True), ("remaining_windows", [421])):
            invalid = copy.deepcopy(visit)
            invalid[key] = value
            with self.subTest(visit_key=key), self.assertRaises(ValueError):
                reader.header_notification_visit(invalid, owner)

    def test_common_header_is_drawn_once_in_the_top_row_and_tracks_playback_readiness(self):
        nodes = {"pianino.studio": dict(offscreen=False, bounds_empty=False, bounds=[28, 51, 880, 520])}
        left = 500
        for identity, label in reader.HEADER_CONTROLS.items():
            top, height = (13, 38) if identity == "workspace.notifications" else (10, 40)
            nodes[identity] = dict(name=label, control_type=50000, patterns=[10000], enabled=True,
                                   offscreen=False, bounds_empty=False, bounds=[left, 51 + top, 100, height])
            left += 110
        reader.workspace_header(nodes, interactive=True)
        playing = copy.deepcopy(nodes)
        for identity in ("workspace.sound", "workspace.controls"):
            playing[identity]["enabled"] = False
        reader.workspace_header(playing, interactive=False)
        with self.assertRaises(ValueError):
            reader.workspace_header(playing, interactive=True)
        for identity, field, value in (("workspace.sound", "name", "Звучание"),
                                        ("workspace.controls", "patterns", []),
                                        ("workspace.notifications", "enabled", False),
                                        ("workspace.sound", "bounds", [500, 115, 100, 40]),
                                        ("workspace.controls", "bounds", [550, 61, 100, 40]),
                                        ("workspace.notifications", "bounds", [850, 64, 100, 38]),
                                        ("workspace.notifications", "offscreen", True)):
            invalid = copy.deepcopy(nodes)
            invalid[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError):
                reader.workspace_header(invalid, interactive=True)
        for identity in ("studio.sound", "studio.controls"):
            invalid = dict(nodes)
            invalid[identity] = dict(nodes["workspace.sound"])
            with self.subTest(legacy=identity), self.assertRaises(ValueError):
                reader.workspace_header(invalid, interactive=True)

    def test_result_action_is_exclusive_and_requires_the_exact_earned_finished_stage(self):
        learn = {"studio.learn.fragment": dict(offscreen=False, bounds_empty=False)}
        offer = {"studio.assist.next-level": dict(name="Показать «Эксперт»", enabled=True,
                                                  offscreen=False, bounds_empty=False)}
        earned = dict(step="offer-2-returned", phase="Finished", values={"10": 4})
        reader.result_action(learn)
        for step in ("offer-2-finished", "offer-2-returned", "earned-offer-cancelled"):
            reader.result_action(offer, earned_stage=dict(earned, step=step))
        for nodes in ({}, offer, dict(learn, **offer)):
            with self.subTest(ordinary=nodes), self.assertRaises(ValueError):
                reader.result_action(nodes)
        for nodes in ({}, learn, dict(learn, **offer)):
            with self.subTest(earned=nodes), self.assertRaises(ValueError):
                reader.result_action(nodes, earned_stage=earned)
        for key, value in (("name", "Показать «Сложный»"), ("enabled", False),
                           ("offscreen", True), ("bounds_empty", True)):
            invalid = copy.deepcopy(offer)
            invalid["studio.assist.next-level"][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.result_action(invalid, earned_stage=earned)
        for key, value in (("step", "finished"), ("step", "offer-1-finished"),
                           ("step", "earned-offer-prepared"), ("phase", "Ready"),
                           ("phase", "Playing"), ("values", {"10": -1}), ("values", {"10": 3})):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.result_action(offer, earned_stage=dict(earned, **{key: value}))

    def test_wide_reason_captions_are_actual_and_absent_from_narrow_layout(self):
        nodes = learning_fixture()
        reader.learning_reasons(nodes, present=False)
        with self.assertRaises(ValueError):
            reader.learning_reasons(nodes, present=True)
        for identity, name in reader.LEARNING_REASONS.items():
            nodes[identity] = dict(name=name, offscreen=False, bounds_empty=False)
        reader.learning_reasons(nodes, present=True)
        with self.assertRaises(ValueError):
            reader.learning_reasons(nodes, present=False)
        nodes["learning.reason.line.0"]["name"] = "Вы сделали ошибку"
        with self.assertRaises(ValueError):
            reader.learning_reasons(nodes, present=True)

    def test_earned_preview_requires_locked_expert_choice_and_actual_larger_party(self):
        nodes = assist_panel(mode=5, ceiling=4, speed=3)
        nodes["1006"]["name"] = "Подготовить"
        nodes["1004"]["name"] = "«Эксперт»: ваша партия 4 → 8 нот. На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."
        for node in nodes.values():
            node["bounds_empty"] = False
        for control in ("1001", "1002", "1003"):
            nodes[control]["enabled"] = False
        reader.offered_preview(nodes)
        for control, field, value in (("1002", "enabled", True), ("1002", "selection_names", ["Сложный"]),
                                      ("1004", "name", "На старте: ваша партия 4 из 9 нот (44.4%); сопровождение 5 (55.6%)."),
                                      ("1004", "name", "На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."),
                                      ("1004", "name", "«Эксперт»: ваша партия 4 → 8 нот. На старте: ваша партия 8 из 9 нот (88.8%); сопровождение 1 (11.2%)."),
                                      ("1006", "name", "Начать")):
            bad = copy.deepcopy(nodes)
            bad[control][field] = value
            with self.assertRaises(ValueError):
                reader.offered_preview(bad)

    def reject_learning_offer(self, change):
        data = learning_offer_fixture()
        change(data)
        with self.assertRaises((ValueError, KeyError, TypeError)):
            reader.learning_offer_route(**data)

    def test_learning_offer_requires_measured_review_cancel_then_explicit_prepare(self):
        reader.learning_offer_route(**learning_offer_fixture())

    def test_learning_offer_rejects_hidden_disabled_or_wrong_level_action(self):
        for change in (dict(enabled=False), dict(offscreen=True), dict(bounds_empty=True),
                       dict(name="Показать «Сложный»"), dict(patterns=[]), dict(control_type=50020)):
            with self.subTest(change=change):
                self.reject_learning_offer(lambda d: d["states"]["earned-learning-selected"][reader.LEARNING_OFFER].update(change))

    def test_learning_offer_rejects_wrong_review_cursor_or_cancel_focus(self):
        self.reject_learning_offer(lambda d: d["states"]["earned-learning-cancelled"][reader.LEARNING_OFFER].update(focused=False))
        self.reject_learning_offer(lambda d: d["states"]["earned-learning-cancelled"]["learning.review.timeline"].update(help="Нота 1 из 4."))
        self.reject_learning_offer(lambda d: d["states"]["earned-learning-selected"]["learning.tab.review"].update(selected=False))

    def test_learning_offer_cancel_cannot_change_live_desk_events_assignment_or_timing(self):
        for key, value in (("owner", 8), ("cursor", 0), ("range", [0, 176400]),
                           ("assigned", [0]+[1]*8), ("timing", [0, 1, 0]),
                           ("draft", [2, 0, 176400, 0, 70, 0]), ("events", [])):
            with self.subTest(key=key):
                self.reject_learning_offer(lambda d: d["stages"]["earned-learning-cancelled"]["learning_offer"].update({key: value}))

    def test_learning_offer_rejects_another_source_window_or_noninteger_observation(self):
        for key, value in (("pid", 999), ("hwnd", 999), ("process", "r2")):
            with self.subTest(key=key):
                self.reject_learning_offer(lambda d: d["stages"]["earned-learning-preview"].update({key: value}))
        self.reject_learning_offer(lambda d: d["stages"]["earned-learning-selected"]["learning_offer"].update(source="0"*64))
        self.reject_learning_offer(lambda d: d["stages"]["earned-learning-selected"]["learning_offer"].update(active=False))
        self.reject_learning_offer(lambda d: d["stages"]["earned-learning-selected"]["learning_offer"]["event"].__setitem__(0, 1.0))

    def test_learning_offer_live_event_read_must_match_the_saved_second_real_attempt(self):
        self.reject_learning_offer(lambda d: d["detail"]["snapshot"]["events"][1].update(actual_frame=999))
        self.reject_learning_offer(lambda d: d["detail"]["snapshot"]["events"][1].update(error_ms=12.5))
        self.reject_learning_offer(lambda d: d["stages"]["offer-2-finished"]["learning_offer"].update(owner=8))

    def test_learning_offer_prepare_has_new_unscored_desk_and_separate_start(self):
        for key, value in (("owner", 7), ("count", 4), ("assigned", [int(i in reader.HUMAN_IDS) for i in range(9)]),
                           ("draft", [1, 0, 176400, 0, 100, 0]), ("timing", [20125, 1, 0])):
            with self.subTest(key=key):
                self.reject_learning_offer(lambda d: d["stages"]["earned-learning-prepared"]["learning_offer"].update({key: value}))
        self.reject_learning_offer(lambda d: d["states"]["earned-learning-prepared"]["learning.exercise.start"].update(focused=False))
        self.reject_learning_offer(lambda d: d["states"]["earned-learning-prepared"].update({reader.LEARNING_OFFER: {}}))

    def test_learning_offer_rejects_playback_or_scoring_before_separate_start(self):
        for step in ("earned-learning-prepared", "earned-offer-prepared"):
            with self.subTest(step=step):
                self.reject_learning_offer(lambda d: d["stages"][step].update(phase="Playing"))
                for key in ("0", "1", "20", "43"):
                    self.reject_learning_offer(lambda d: d["stages"][step]["values"].update({key: 1}))

    def test_learning_offer_requires_the_exact_uia_cancel_apply_and_return_route(self):
        def change(d, label, **request):
            next(row for row in d["commands"] if row["label"] == label)["request"].update(request)
        self.reject_learning_offer(lambda d: change(d, "earned-learning-open", id="studio.assist.next-level"))
        self.reject_learning_offer(lambda d: change(d, "earned-learning-cancel", id="1006"))
        self.reject_learning_offer(lambda d: change(d, "earned-offer-prepare", id="studio.play"))
        self.reject_learning_offer(lambda d: change(d, "earned-learning-studio", id="navigation.studio"))
        self.reject_learning_offer(lambda d: change(d, "earned-learning-open", number=False))
        self.reject_learning_offer(lambda d: change(d, "earned-learning-open", text="changed"))
        self.reject_learning_offer(lambda d: d["commands"].pop(next(i for i, row in enumerate(d["commands"])
            if row["label"] == "earned-learning-cancel")))

    def test_learning_offer_observations_cannot_precede_their_native_action(self):
        self.reject_learning_offer(lambda d: d["stages"]["earned-learning-cancelled"].update(command=101))
        self.reject_learning_offer(lambda d: d["stages"]["earned-learning-prepared"].update(command=101))

    def test_weak_short_take_cannot_create_an_unearned_level_offer(self):
        stage = dict(phase="Finished", values={"10": -1})
        reader.no_unearned_level_offer({}, stage)
        with self.assertRaises(ValueError):
            reader.no_unearned_level_offer({"studio.assist.next-level": {}}, stage)
        for value in (0, 4, None):
            with self.assertRaises(ValueError):
                reader.no_unearned_level_offer({}, dict(phase="Finished", values={"10": value}))

    def test_native_selection_requires_the_exact_name_after_collapse(self):
        result = dict(focused_before_expand=True, after_collapse=True, selection_reads=2,
                      selection_elapsed_ms=100, before_collapse=["Сложный"], after=["Сложный"])
        reader.settled_native_choice(result)
        for key, value in (("focused_before_expand", False), ("after_collapse", False),
                           ("after", ["Новичок"]), ("selection_reads", 1), ("selection_reads", True),
                           ("selection_elapsed_ms", 10001)):
            bad = dict(result)
            bad[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.settled_native_choice(bad)

    def test_unmapped_manual_cannot_silently_change_mode_or_hide_its_reason(self):
        nodes = navigation_fixture()
        for identity in (*reader.MODES, "studio.learn.fragment", "studio.play", "studio.pause", "studio.stop", "screen.status"):
            nodes[identity] = dict(offscreen=False, bounds_empty=False, selected=identity == reader.MODES[0])
        nodes["screen.status"]["name"] = "Для ноты нет клавиши. Проверьте раскладку"
        reader.manual_unmapped(nodes)
        for identity, field, value in ((reader.MODES[2], "selected", True),
                                        ("screen.status", "offscreen", True),
                                        ("screen.status", "name", "Готово")):
            bad = copy.deepcopy(nodes)
            bad[identity][field] = value
            with self.assertRaises(ValueError):
                reader.manual_unmapped(bad)

    def test_unmapped_manual_refusal_preserves_source_and_never_prepares_or_starts(self):
        before = dict(phase="Ready", values={"0": 0, "43": 0, "70": 9, "286": 43, "981": 0},
                      review={"18": 0, "19": 0}, keyboard_virtual=0)
        reader.manual_refusal_preserves_source(before, before)
        for group, key, value in (("values", "0", 1), ("values", "43", 1), ("values", "70", 8),
                                  ("values", "286", 44), ("values", "981", 1),
                                  ("review", "18", 1), ("review", "19", 1),
                                  (None, "phase", "Playing"), (None, "keyboard_virtual", 1)):
            after = copy.deepcopy(before)
            (after if group is None else after[group])[key] = value
            with self.subTest(group=group, key=key), self.assertRaises(ValueError):
                reader.manual_refusal_preserves_source(before, after)

    def test_measured_preview_cannot_revert_to_generic_eight_note_assignment(self):
        nodes = assist_panel(mode=5, ceiling=3, speed=3)
        nodes["1006"]["name"] = "Подготовить"
        reader.prepared_preview(nodes, 5, 3, 3)
        with self.assertRaises(ValueError):
            reader.prepared_preview(nodes, 5, 3, 3, measured=True)
        nodes["1004"]["name"] = "На старте: ваша партия 4 из 9 нот (44.4%); сопровождение 5 (55.6%)."
        self.assertEqual(reader.prepared_preview(nodes, 5, 3, 3, measured=True)["human"], 4)
        for key, value in (("1006", "Начать"), ("1004", "На старте: ваша партия 4 из 9 нот (44.5%); сопровождение 5 (55.5%).")):
            bad = copy.deepcopy(nodes)
            bad[key]["name"] = value
            with self.assertRaises(ValueError):
                reader.prepared_preview(bad, 5, 3, 3, measured=True)

    def test_persistent_preferences_require_exact_choice_and_confirmed_skill_bytes(self):
        profile = reader.skill_fixture()
        raw = b"PNASST1\0" + bytes((3, 0, 100, 1)) + len(profile).to_bytes(4, "little") + profile
        reader.persisted_preferences(raw)
        for index in (0, 8, 9, 10, 11, 12, len(raw)-1):
            bad = bytearray(raw)
            bad[index] ^= 1
            with self.subTest(index=index), self.assertRaises(ValueError):
                reader.persisted_preferences(bad)
        with self.assertRaises(ValueError):
            reader.persisted_preferences(raw + b" ")
        expert = raw[:8] + bytes((4,)) + raw[9:]
        reader.persisted_preferences(expert, level=4)
        with self.assertRaises(ValueError):
            reader.persisted_preferences(expert)

    def test_empty_home_is_ready_only_with_the_actual_absent_training_sentinels(self):
        self.assertTrue(reader.review_ready(0, -1, -1))
        for page, busy in ((0, 0), (-1, 0), (0, -1), (-1, 1)):
            with self.subTest(page=page, busy=busy):
                self.assertFalse(reader.review_ready(0, page, busy))
        self.assertFalse(reader.review_ready(0, -1, -1, requested_page=0))

    def test_prepared_training_must_exist_and_be_idle_on_the_requested_page(self):
        for page in range(5):
            self.assertTrue(reader.review_ready(1, page, 0))
            self.assertTrue(reader.review_ready(1, page, 0, requested_page=page))
            self.assertFalse(reader.review_ready(1, page, 1))
            self.assertFalse(reader.review_ready(1, page, 0, requested_page=(page + 1) % 5))
        for training, page, busy in ((1, -1, -1), (1, -1, 0), (1, 5, 0),
                                     (2, 0, 0), (-1, -1, -1), (True, 0, 0), (0, -1, None)):
            with self.subTest(training=training, page=page, busy=busy):
                self.assertFalse(reader.review_ready(training, page, busy))

    def test_learning_cannot_be_hidden_or_replaced_by_settings(self):
        source = navigation_fixture()
        reader.navigation(source)
        for mutation in ("missing", "hidden", "wrong_label"):
            nodes = copy.deepcopy(source)
            if mutation == "missing":
                del nodes["navigation.learning"]
            elif mutation == "hidden":
                nodes["navigation.learning"]["offscreen"] = True
            else:
                nodes["navigation.learning"]["name"] = "Настройки"
            with self.assertRaises(ValueError):
                reader.navigation(nodes)

    def test_unapproved_ninth_permanent_destination_is_not_silently_accepted(self):
        nodes = navigation_fixture()
        nodes["navigation.extra"] = dict(name="Ещё", offscreen=False, bounds_empty=False)
        with self.assertRaises(ValueError):
            reader.navigation(nodes)

    def test_three_labels_alone_do_not_establish_selected_mode(self):
        nodes = {identity: dict(selected=identity == reader.MODES[1]) for identity in reader.MODES}
        reader.selected_mode(nodes, reader.MODES[1])
        for identity in reader.MODES:
            changed = copy.deepcopy(nodes)
            del changed[identity]["selected"]
            with self.assertRaises(ValueError):
                reader.selected_mode(changed, reader.MODES[1])
        nodes[reader.MODES[0]]["selected"] = True
        with self.assertRaises(ValueError):
            reader.selected_mode(nodes, reader.MODES[1])

    def test_semiauto_cannot_omit_personal_skill_entry(self):
        nodes = navigation_fixture()
        for identity in (*reader.MODES, "studio.learn.fragment", "studio.play", "studio.pause", "studio.stop",
                         "studio.skill.assess", "studio.skill.setup", "studio.skill.review"):
            nodes[identity] = dict(offscreen=False, bounds_empty=False)
        reader.main_screen(nodes, semi=True)
        del nodes["studio.skill.assess"]
        with self.assertRaises(ValueError):
            reader.main_screen(nodes, semi=True)

    def test_software_proof_never_turns_into_physical_or_full_acceptance(self):
        report = dict(schema=reader.SCHEMA, execution_completed=True, **dict.fromkeys(reader.FALSE_FLAGS, False))
        reader.acceptance_flags(report)
        for key in (*reader.FALSE_FLAGS, "execution_completed", "schema"):
            changed = dict(report)
            changed[key] = True if key in reader.FALSE_FLAGS else False
            with self.assertRaises(ValueError):
                reader.acceptance_flags(changed)

    def test_raised_window_minimum_cannot_be_reported_as_compact_pass(self):
        reader.actual_size("studio-small", [880, 520])
        reader.actual_size("learning-small", [880, 520])
        reader.actual_size("studio", [1280, 720])
        reader.actual_size("learning-wide", [1600, 900])
        for size in ([1440, 900], [1600, 520], [1920, 1080]):
            with self.assertRaises(ValueError):
                reader.actual_size("learning-wide", size)
        for size in ([1034, 680], [1280, 720], [880, 680]):
            with self.assertRaises(ValueError):
                reader.actual_size("studio-small", size)
            with self.assertRaises(ValueError):
                reader.actual_size("learning-small", size)

    def test_assessment_requires_an_enabled_native_action_after_virtual_keyboard_selection(self):
        nodes = learning_fixture()
        nodes["learning.assess"].update(name="Оценить уровень", control_type=50000,
                                         enabled=True, patterns=[10000])
        reader.assessment_entry(nodes)
        # Original C10 command85 was Ready/Virtual with a real inline Desk,
        # but this button was disabled. Its next actual Invoke failed.
        for field, value in (("enabled", False), ("patterns", []), ("control_type", 50020),
                             ("name", "Настроить помощь"), ("offscreen", True), ("bounds_empty", True)):
            wrong = copy.deepcopy(nodes)
            wrong["learning.assess"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                reader.assessment_entry(wrong)

    def test_learning_tabs_need_selected_state_and_actual_exercise_controls(self):
        nodes = learning_fixture()
        reader.learning_screen(nodes)
        for identity in ("learning.tab.exercises", "learning.exercise.choose", "learning.exercise.start"):
            incomplete = copy.deepcopy(nodes)
            del incomplete[identity]
            with self.assertRaises(ValueError):
                reader.learning_screen(incomplete)
        nodes["learning.tab.profile"]["selected"] = True
        with self.assertRaises(ValueError):
            reader.learning_screen(nodes)

    def test_fragment_selection_keeps_later_and_whole_ranges_after_studio_return(self):
        before, stages, states = fragment_fixture()
        reader.fragment_selection(before, stages, states)
        for name in reader.FRAGMENT_RANGES:
            for key in ("14", "15"):
                wrong = copy.deepcopy(stages)
                wrong[name]["values"][key] += 1
                with self.subTest(stage=name, boundary=key), self.assertRaises(ValueError):
                    reader.fragment_selection(before, wrong, states)

    def test_fragment_entry_refuses_a_hidden_editor_autostart_or_changed_source_take(self):
        before, stages, states = fragment_fixture()
        for name in (*reader.FRAGMENT_RANGES, *reader.FRAGMENT_RETURNS):
            for key in reader.FRAGMENT_PRESERVED_KEYS:
                wrong = copy.deepcopy(stages)
                wrong[name]["values"][key] += 1
                with self.subTest(stage=name, changed=key), self.assertRaises(ValueError):
                    reader.fragment_selection(before, wrong, states)
        for key in ("phase", "pid", "hwnd"):
            wrong = copy.deepcopy(stages)
            wrong["fragment-reopened"][key] = "Playing" if key == "phase" else 777
            with self.subTest(owner=key), self.assertRaises(ValueError):
                reader.fragment_selection(before, wrong, states)
        for missing in ("learning.exercise.later", "learning.exercise.whole", "learning.back", "learning.status"):
            wrong = copy.deepcopy(states)
            del wrong["inline-learning"][missing]
            with self.subTest(missing=missing), self.assertRaises(ValueError):
                reader.fragment_selection(before, stages, wrong)
        wrong = copy.deepcopy(states)
        wrong["fragment-reopened"]["lesson.command.13"] = {}
        with self.assertRaises(ValueError):
            reader.fragment_selection(before, stages, wrong)

    def test_selected_profile_label_does_not_hide_an_unchanged_generic_plan(self):
        detail, strikes, owner = short_take_fixture()
        reader.short_attempt(detail, strikes, owner)
        for target in detail["snapshot"]["plan"]["targets"]:
            target["human"] = target["id"] != 0
        with self.assertRaises(ValueError):
            reader.short_attempt(detail, strikes, owner)

    def test_selected_profile_requires_actual_input_digest_and_owned_attack_clock(self):
        for mutation in ("wrong_profile", "wrong_owner", "wrong_clock"):
            detail, strikes, owner = short_take_fixture()
            if mutation == "wrong_profile":
                detail["context"]["input"] = bytes(32)
            elif mutation == "wrong_owner":
                strikes[0]["pid"] += 1
            else:
                strikes[0]["after_frame"] = strikes[0]["before_frame"] - 1
            with self.assertRaises(ValueError):
                reader.short_attempt(detail, strikes, owner)


if __name__ == "__main__":
    unittest.main()
