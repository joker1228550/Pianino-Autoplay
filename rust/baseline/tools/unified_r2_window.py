#!/usr/bin/env python3
"""Exercise the actual extracted R2 Portable through ordinary owned UIA paths.

All indexed exercises are original synthetic nine-note fixtures. The first
take has three owned T presses; two clean earned-level repeats add eight.
These are software input, and --ci uses the established output clock.
No physical keyboard, audio device, game, private library or model is accessed.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
from hashlib import sha256
import struct
import subprocess
import time

from accessibility_receipt import parse_json, require, tree
from assist_owner_receipt import METRICS, geometry
from assist_owner_window import Proof as AssistProof, AssistPanel, is_enabled, window_owner
from attempt_review_receipt import saved_action_ready, ranking_bytes
from browser_window import MAIN_CLASS
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from recognition_window import client_to_screen, get_rect
from unified_r2_display import DisplayScope, monitor_work_area
from unified_r2_receipt import (ROOT, SCHEMA, SKILL_ORIGIN, MODES, CAPTURES, HIT_TIMES,
    OFFER_HIT_TIMES, HEADER_STAGES, ASSISTANCE_STAGES, GAME_STAGES, GAME_ACTIONS, GAME_METRICS,
    GAME_PROFILE_FILES, workspace_header, header_pane, studio_assistance, game_navigation_screen,
    game_navigation_state, game_navigation_storage,
    G01_ACTIONS, G01_STEPS, G01_MANUAL_METRICS, G01_REVIEW_METRICS, G01_SEEK_SECONDS,
    g01_pane, g01_screen, g01_state,
    POSITIVE_STEPS, POSITIVE_GAME_CHOICES, short_game_fixture, positive_local_preview,
    GAME_ASSIST_CLASS, GAME_ASSIST_CHOICES, local_assist_tree, game_assist_tree, game_assist_preview, game_assist_refused, game_assist_state,
    game_assist_geometry, game_assist_review,
    navigation, main_screen, mode_screen, manual_unmapped, learning_screen, assessment_entry,
    offered_preview, prepared_preview, review_ready, skill_fixture, offer_fixture, learning_reasons,
    LEARNING_OFFER, LEARNING_OFFER_STEPS, learning_offer_screen)


class GameAssistPanel(AssistPanel):
    def geometry(self):
        geometry = super().geometry()
        outer, origin = W.RECT(), W.POINT()
        require(get_rect(self.hwnd, C.byref(outer)) and client_to_screen(self.hwnd, C.byref(origin)),
                "R2 game panel has no actual outer/client position")
        width, height = geometry["client"]
        geometry.update(window_outer=[outer.left, outer.top, outer.right, outer.bottom],
                        client_screen=[origin.x, origin.y, origin.x + width, origin.y + height],
                        work_area=monitor_work_area(self.owner))
        game_assist_geometry(geometry)
        return geometry

    def capture(self, path):
        before = self.geometry()
        result = super().capture(path)
        require(self.geometry() == before, "R2 game panel moved during its native capture")
        result["panel_geometry"] = before
        return result


class Proof(AssistProof):
    def __init__(self, exe, bank, output, commit):
        super().__init__(exe, bank, output, commit)
        self.evidence["schema"] = SCHEMA
        self.evidence["skill_fixture"] = SKILL_ORIGIN
        self.evidence["offer_strikes"] = []
        self.display_scope = None
        self.panel_reader = local_assist_tree
        self.assist_path = self.output / "profile" / "assist-settings.v1"
        self.assist_path.parent.mkdir()
        self.extra_environment = {"PIANINO_SKILL_NATIVE": "1", "PIANINO_ASSIST_PROFILE": str(self.assist_path)}
        self.skill_path = self.output / "skill-input" / "neon-performance3187.json"
        self.skill_path.parent.mkdir()
        self.skill_path.write_bytes(skill_fixture())

    def profile_environment(self):
        return dict(LOCALAPPDATA=str(self.work / "Local"), APPDATA=str(self.work / "Roaming"),
                    PIANINO_PRACTICE_DIR=str(self.practice), PIANINO_LIBRARY_DIR=str(self.work / "Music"),
                    PIANINO_ASSIST_PROFILE=str(self.assist_path))

    def launch(self, label):
        super().launch(label)
        self.evidence["processes"][-1]["profile_environment"] = self.profile_environment()

    def relaunch(self, label="r2-restart"):
        # Reuse the actual first process's isolated roots. Never reinstall the
        # MIDI index, profile, rankings or reviews across this ordinary restart.
        require(self.process is None and self.hwnd is None and self.assist_path.is_file(),
                "R2 restart requires the closed first process and its saved profile")
        self.label = label
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(self.profile_environment(), PIANINO_RECOVERY_DIR=str(self.work / "Versions"),
                   PIANINO_OFFLINE_METADATA="1", PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"),
                   PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"))
        env.update(self.extra_environment)
        args = [str(self.exe), "--ci", "--extended-keys", "--layout", "studio", str(self.bank)]
        self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env,
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "R2 restarted ordinary window", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "R2 restarted window is ambiguous")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1 and self.metric(981) == 0, "R2 restarted empty Home", 25)
        self.resize(1280, 720)
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
                                               args=args, profile_environment=self.profile_environment()))
        self.call(self.label + "-bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.kind, self.panel = "studio", None

    def launch_offer(self):
        # A separate indexed synthetic source earns its own real recommendation.
        # The original short take and both restart profiles have already closed.
        self.work = self.output / "work" / "r2-offer"
        self.practice = self.work / "Practice"
        music = self.work / "Music"
        music.mkdir(parents=True)
        self.practice.mkdir()
        self.midi = music / "Original measured next-level exercise.mid"
        raw = offer_fixture()
        self.midi.write_bytes(raw)
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 45, 1, 0))
        index.extend(struct.pack("<QB", 44, 0) + sha256(raw).digest())
        for value in ("Original measured next-level exercise", str(self.midi)):
            data = value.encode("utf-8")
            index.extend(struct.pack("<I", len(data)) + data)
        (music / "music.pnlib").write_bytes(index + sha256(index).digest())
        self.relaunch("r2-offer")

    def observe(self, step, *, page=None, check=None, phase=None):
        # R2 creates Training only after explicit preparation. Preserve the
        # real -1 sentinels while requiring idle Training once it exists; the
        # inherited C4 observer incorrectly waited for busy == 0 on empty Home.
        self.wait(lambda: review_ready(self.metric(981), self.review(0), self.review(1), page)
                  and (phase is None or self.phase() == phase), step, 20)
        if step in GAME_STAGES:
            pane = GAME_STAGES[step]
            # Only observe the settled destination of the single UIA action.
            # Preparing the nine-note adaptation is a real ordinary worker.
            self.wait(lambda: self.game_page_ready(pane), step + " ordinary game page", 20)
        if step in G01_STEPS and g01_pane(step) in ("settings", "review"):
            self.wait(lambda: self.game_page_ready(g01_pane(step)), step + " settled mode page", 20)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            read = self.panel_reader if self.kind == "panel" else tree
            nodes = read(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None and step in HEADER_STAGES:
                try:
                    workspace_header(nodes, interactive=HEADER_STAGES[step])
                except ValueError:
                    nodes = None
            if nodes is not None and step in ASSISTANCE_STAGES:
                level, measured = ASSISTANCE_STAGES[step]
                try:
                    studio_assistance(nodes, level=level, measured=measured)
                except ValueError:
                    nodes = None
            if nodes is not None and step in GAME_STAGES:
                try:
                    game_navigation_screen(nodes, pane=GAME_STAGES[step])
                except ValueError:
                    nodes = None
            if nodes is not None and (check is None or check(nodes)):
                geometry(nodes, self.size if self.kind == "studio" else None)
                break
            time.sleep(.025)
        else:
            raise ValueError("R2 visible state did not settle: " + step)
        item = dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), kind=self.kind, size=list(self.size), phase=self.phase(),
            values={str(key): self.metric(key) for key in (*METRICS, 10, 57)},
            review={str(key): self.review(key) for key in range(20)},
            keyboard_virtual=int(self.ui.message(self.hwnd, 0x8153, 127)),
            skill={str(key): self.metric(key) for key in (400, 401, 402, 403, 404, 405)})
        require(review_ready(item["values"]["981"], item["review"]["0"], item["review"]["1"], page),
                "R2 Training changed during observation: " + step)
        if self.kind == "panel":
            panel_geometry = self.panel.geometry()
            item.update(panel_hwnd=int(self.panel.hwnd), panel_owner=int(window_owner(self.panel.hwnd, 4)),
                        parent_enabled=bool(is_enabled(self.hwnd)), panel_size=panel_geometry["client"])
            if isinstance(self.panel, GameAssistPanel):
                item["panel_geometry"] = panel_geometry
        if step == "studio" or step.startswith("header-") or step in GAME_STAGES or step in G01_STEPS:
            item["header_runtime"] = dict(sound_open=self.sound(80), sound_phase=self.sound(85),
                                           volume=self.metric(717), remembered_output=self.metric(718))
        if step in GAME_STAGES or step in ("game-assist-review", "positive-game-review") or step in G01_STEPS:
            item["game_runtime"] = self.game_metrics()
        if step in POSITIVE_STEPS:
            item["project_sha256"] = b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                                               for key in range(48, 56)).hex()
        if step in G01_STEPS:
            item.update(
                project_sha256=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                    for key in range(48, 56)).hex(),
                manual_runtime={str(key): self.metric(key) for key in G01_MANUAL_METRICS},
                g01_review_details={str(key): int(self.ui.message(self.hwnd, 0x8153, key))
                                    for key in G01_REVIEW_METRICS},
                g01_storage=self.game_storage())
        if step in GAME_ASSIST_CHOICES or step in POSITIVE_GAME_CHOICES:
            item["game_assist_runtime"] = {str(key): int(self.ui.message(self.panel.hwnd, 0x81e5, key))
                                            for key in range(1, 12)}
        if step == "offer-2-finished" or step in LEARNING_OFFER_STEPS:
            count = self.metric(20)
            require(0 <= count <= 16, "R2 earned-learning event read bound")
            item["learning_offer"] = dict(owner=self.review(27), active=self.review(17),
                selected=self.review(30), cursor=self.review(31), count=self.review(32),
                range=[self.review(33), self.review(34)], event=[self.review(i) for i in range(36, 40)],
                events=[[self.ui.message(self.hwnd, 0x816a, i, j) for i in range(40, 47)] for j in range(count)],
                assigned=[self.ui.message(self.hwnd, 0x816a, 26, j) for j in range(9)],
                timing=[self.review(i) for i in range(47, 50)],
                draft=[self.metric(i) for i in (12, 14, 15, 17, 18, 23)],
                source=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                    for key in range(48, 56)).hex())
        self.evidence["observations"].append(item)
        if step in GAME_STAGES:
            baseline = next(row for row in self.evidence["observations"] if row["step"] == "studio")
            game_navigation_state(baseline, item, pane=GAME_STAGES[step])
        if step in G01_STEPS[G01_STEPS.index("g01-cued"):]:
            baseline = next(row for row in self.evidence["observations"] if row["step"] == "g01-cued")
            g01_state(baseline, item)
        return nodes

    def shot(self, name):
        require(name in CAPTURES, "Unexpected R2 capture")
        if self.kind == "panel":
            self.evidence["captures"].append(self.panel.capture(self.output / name))
        else:
            self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=self.evidence["observations"][-1]["step"], command=len(self.evidence["commands"]),
            pid=self.process.pid, hwnd=int(self.hwnd), kind=self.kind)

    def checked(self, validator, **kwargs):
        def ready(nodes):
            try:
                validator(nodes, **kwargs)
                return True
            except ValueError:
                return False
        return ready

    def mode(self, mode, *, earned_step=None):
        def ready(nodes):
            try:
                stage = (dict(step=earned_step, phase=self.phase(), values={"10": self.metric(10)})
                         if earned_step is not None else None)
                mode_screen(nodes, mode, earned_stage=stage)
                return True
            except ValueError:
                return False
        return ready

    def header_profiles(self):
        folder = self.work / "Local" / "PianinoStudio" / "NeonPreview"
        result = {}
        for name in ("desktop-settings.v1", "shortcuts.v1"):
            path = folder / name
            if path.is_file():
                data = path.read_bytes()
                result[name] = dict(bytes=len(data), sha256=sha256(data).hexdigest())
            else:
                result[name] = None
        return result

    def notification_window(self):
        self.owned()
        windows = self.ui.find(self.process, "Pianino.Neon.Notifications.Center")
        require(len(windows) == 1, "R2 expected one actual owned notifications center")
        hwnd = windows[0]
        pid, client = W.DWORD(), W.RECT()
        name = C.create_unicode_buffer(128)
        thread = self.ui.pid(hwnd, C.byref(pid))
        require(self.ui.class_name(hwnd, name, len(name))
                and self.ui.get_client(hwnd, C.byref(client)), "R2 notifications window readback failed")
        result = dict(hwnd=int(hwnd), pid=pid.value, thread=int(thread), owner=int(window_owner(hwnd, 4)),
                      class_name=name.value, title=self.ui.text(hwnd), visible=bool(self.ui.visible(hwnd)),
                      enabled=bool(self.ui.enabled(hwnd)), owner_enabled=bool(self.ui.enabled(self.hwnd)),
                      client=[client.right, client.bottom], dpi=int(self.ui.get_dpi(hwnd)))
        require(result["pid"] == self.process.pid and result["thread"] > 0
                and result["owner"] == int(self.hwnd) and result["hwnd"] != int(self.hwnd)
                and result["class_name"] == "Pianino.Neon.Notifications.Center"
                and result["title"] == "Pianino · Уведомления" and result["visible"] and result["enabled"]
                and result["owner_enabled"] and result["client"] == [640, 560] and result["dpi"] == 96
                and client.left == client.top == 0, "R2 notification center ownership/title/geometry differs")
        return result

    def visit_header(self):
        before = self.header_profiles()
        for pane in ("sound", "controls"):
            self.invoke("header-" + pane + "-open", "workspace." + pane)
            self.observe("header-" + pane, phase="Ready", check=self.checked(header_pane, pane=pane))
            self.shot("r2-header-" + pane + "-1280.png")
            self.invoke("header-" + pane + "-cancel", pane + ".cancel")
            self.observe("header-" + pane + "-returned", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("header-notifications-open", "workspace.notifications")
        open_command = len(self.evidence["commands"])
        self.wait(lambda: len(self.ui.find(self.process, "Pianino.Neon.Notifications.Center")) == 1,
                  "actual owned notifications center", 5)
        opened = self.notification_window()
        visit = dict(open_command=open_command, opened=opened)
        self.evidence["header_notifications"] = visit
        self.observe("header-notifications", phase="Ready", check=self.mode(MODES[0]))
        # This pane has no custom UIA provider. Retain its actual owned Win32
        # identity, and close only that same window through ordinary WM_CLOSE.
        visit["before_close"] = self.notification_window()
        require(visit["before_close"] == opened, "R2 notification center identity changed before Close")
        visit["close_after_command"] = len(self.evidence["commands"])
        visit["close_message"] = "WM_CLOSE"
        visit["closed_hwnd"] = opened["hwnd"]
        visit["close_result"] = self.ui.message(opened["hwnd"], 0x10)
        self.wait(lambda: not self.ui.is_window(opened["hwnd"]) or not self.ui.visible(opened["hwnd"]),
                  "owned notifications center closed", 5)
        visit["remaining_windows"] = [int(value) for value in self.ui.find(self.process, "Pianino.Neon.Notifications.Center")]
        visit["visible_after"] = bool(self.ui.is_window(opened["hwnd"]) and self.ui.visible(opened["hwnd"]))
        require(visit["remaining_windows"] == [] and not visit["visible_after"],
                "R2 notifications center remained visible after ordinary Close")
        self.observe("header-notifications-returned", phase="Ready", check=self.mode(MODES[0]))
        after = self.header_profiles()
        self.evidence["header_profiles"] = dict(before=before, after=after)
        require(before == after, "R2 header viewing/Cancel changed saved sound or shortcut settings")

    def choices(self, step, mode, ceiling, speed, *, measured=False):
        return self.observe(step, phase="Ready",
            check=self.checked(prepared_preview, mode=mode, ceiling=ceiling, speed=speed, measured=measured))

    def bind_panel(self, step):
        super().bind_panel(step)
        self.panel_reader = local_assist_tree

    def bind_game_assist(self, step):
        self.wait(lambda: len(self.ui.find(self.process, GAME_ASSIST_CLASS)) == 1,
                  "R2 actual owned game Assist preparation", 20)
        hwnd = self.ui.find(self.process, GAME_ASSIST_CLASS)[0]
        self.panel = GameAssistPanel(self.process, hwnd, self.hwnd)
        self.panel.geometry()
        self.call(step, "bind-native-settings", pid=self.process.pid, hwnd=int(hwnd))
        self.kind, self.panel_reader = "panel", game_assist_tree

    def close_game_assist(self, step):
        self.invoke(step, "1109")
        self.wait(lambda: not self.ui.find(self.process, GAME_ASSIST_CLASS) and bool(is_enabled(self.hwnd)),
                  "R2 game preparation joined and restored its original owner", 20)
        self.panel, self.kind, self.panel_reader = None, "studio", local_assist_tree
        self.call(step + "-rebind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def game_assist_storage(self):
        stored = self.game_storage()
        paths = sorted(self.practice.rglob("*"))
        require(len(paths) <= 128 and not any(path.is_symlink() for path in paths),
                "R2 game preparation practice inventory exceeded its bound")
        files = [path for path in paths if path.is_file()]
        require(len(files) <= 64 and all(0 < path.stat().st_size <= 1024 * 1024 for path in files),
                "R2 game preparation practice files exceeded their bound")
        stored["practice_files"] = {path.relative_to(self.practice).as_posix():
            dict(bytes=path.stat().st_size, sha256=sha256(path.read_bytes()).hexdigest()) for path in files}
        return stored

    def visit_game_assist(self):
        baseline = self.evidence["observations"][-1]
        require(baseline["step"] == "semi-restored", "R2 game Assist requires the retained measured local take")
        storage = dict(before=self.game_assist_storage())
        self.evidence["game_assist_storage"] = storage
        self.retain(self.assist_path, "game-assist-before.v1")
        self.invoke("game-assist-menu-open", "workspace.more")
        self.observe("game-assist-menu", phase="Ready", check=lambda nodes:
                     nodes.get("studio.performance", {}).get("name") == "Игровой Assist"
                     and nodes["studio.performance"].get("enabled") is True)
        self.invoke("game-assist-open", "studio.performance")
        self.wait(lambda: self.game_page_ready("review"), "actual game Assist adaptation review", 20)
        review_nodes = self.observe("game-assist-review", phase="Ready", check=lambda nodes:
            nodes.get("game.apply", {}).get("enabled") is True)
        game_assist_review(review_nodes, self.evidence["observations"][-1])
        self.shot("r2-game-assist-review-1280.png")
        self.invoke("game-assist-apply", "game.apply")
        self.bind_game_assist("game-assist-panel-bind")

        def preview(step):
            mode, ceiling = GAME_ASSIST_CHOICES[step]
            self.observe(step, phase="Ready", check=self.checked(game_assist_refused, mode=mode, ceiling=ceiling))
            game_assist_state(baseline, self.evidence["observations"][-1], choice=(mode, ceiling), accepted=False)

        preview("game-assist-ready")
        self.shot("r2-game-assist-preparation.png")
        for level in range(5):
            self.choose(f"game-assist-choose-{level}", 1101, level)
            preview(f"game-assist-fixed-{level}")
        self.choose("game-assist-choose-adaptive", 1101, 5)
        preview("game-assist-adaptive")
        self.choose("game-assist-choose-ceiling", 1102, 0)
        preview("game-assist-ceiling")
        self.shot("r2-game-assist-adaptive.png")
        self.close_game_assist("game-assist-cancel")
        self.observe("game-assist-cancelled", phase="Ready", check=self.mode(MODES[1]))
        self.invoke("game-assist-reopen-menu", "workspace.more")
        self.observe("game-assist-reopen-menu", phase="Ready", check=lambda nodes:
                     nodes.get("studio.performance", {}).get("name") == "Игровой Assist"
                     and nodes["studio.performance"].get("enabled") is True)
        self.invoke("game-assist-reopen", "studio.performance")
        self.bind_game_assist("game-assist-panel-rebind")
        preview("game-assist-reopened")
        self.close_game_assist("game-assist-return")
        self.observe("game-assist-returned", phase="Ready", check=self.mode(MODES[1]))
        self.retain(self.assist_path, "game-assist-after.v1")
        storage["after"] = self.game_assist_storage()
        require(storage["before"] == storage["after"], "R2 game preparation changed persistent local data")

    def game_metrics(self):
        self.owned()
        return {str(key): int(self.ui.message(self.hwnd, 0x8153, key)) for key in GAME_METRICS}

    def game_page_ready(self, pane):
        self.owned()
        expected = {100: int(pane in ("settings", "review")), 101: int(pane in ("settings", "review")),
                    129: 0 if pane == "settings" else -1, 140: 0 if pane == "settings" else -1}
        return all(self.ui.message(self.hwnd, 0x8153, key) == value for key, value in expected.items())

    def game_storage(self):
        def identity(path):
            if not path.exists():
                return None
            require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 1024 * 1024,
                    "R2 game profile/source storage is not a bounded ordinary file")
            data = path.read_bytes()
            return dict(bytes=len(data), sha256=sha256(data).hexdigest())
        local = self.work / "Local" / "PianinoStudio" / "NeonPreview"
        p09 = self.work / "Music" / "P09"
        files = sorted(p09.rglob("*")) if p09.exists() else []
        require(len(files) <= 64 and not any(path.is_symlink() for path in files),
                "R2 game isolated profile inventory exceeded its bound")
        return dict(settings={name: identity(local / name) for name in GAME_PROFILE_FILES},
                    assist=identity(self.assist_path),
                    p09_files={path.relative_to(p09).as_posix(): identity(path) for path in files if path.is_file()},
                    source=identity(self.midi), library=identity(self.work / "Music" / "music.pnlib"))

    def visit_game_preparation(self):
        storage = dict(before=self.game_storage())
        self.evidence["game_navigation_storage"] = storage
        self.observe("game-before", phase="Ready")
        for label, identity, step in GAME_ACTIONS:
            self.invoke(label, identity)
            self.observe(step, phase="Ready")
            if step in ("game-review", "game-settings"):
                self.shot("r2-" + step + "-1280.png")
        storage["after"] = self.game_storage()
        game_navigation_storage(storage)

    def visit_g01(self):
        # This fourth ordinary process has separate source/history/P09 roots.
        # The earlier no-save routes and earned Assist profile stay intact.
        self.launch("r2-g01")
        self.resize(1280, 720)
        self.observe("g01-home", phase="Ready", check=self.checked(g01_screen, step="g01-home"))
        self.retain(self.midi, "g01-original.mid")
        for label, operation, identity, step in G01_ACTIONS:
            if operation == "range":
                self.call(label, operation, id=identity, number=G01_SEEK_SECONDS)
            else:
                self.invoke(label, identity)
            self.observe(step, phase="Ready", check=self.checked(g01_screen, step=step))
            if step in ("g01-manual-saved", "g01-auto-saved"):
                name = "g01-manual-profile.v1" if step == "g01-manual-saved" else "g01-automatic-profile.v1"
                self.retain(self.work / "Music" / "P09" / "acapella.v1", name)
            if step in ("g01-manual", "g01-automatic", "g01-nested-returned"):
                name = "review-returned" if step == "g01-nested-returned" else step.removeprefix("g01-")
                self.shot("r2-g01-" + name + "-1280.png")
        self.retain(self.midi, "g01-source-after.mid")
        self.close()

    def visit_positive_game(self, original_midi):
        original_profile = self.assist_path
        self.work = self.output / "work" / "r2-game-positive"
        self.practice = self.work / "Practice"
        music, records = self.work / "Music", self.practice / "Records"
        music.mkdir(parents=True)
        records.mkdir(parents=True)
        self.midi = music / "Original short-bass game exercise.mid"
        raw = short_game_fixture()
        self.midi.write_bytes(raw)
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 46, 1, 0))
        index.extend(struct.pack("<QB", 45, 0) + sha256(raw).digest())
        for value in ("Original short-bass game exercise", str(self.midi)):
            data = value.encode("utf-8")
            index.extend(struct.pack("<I", len(data)) + data)
        (music / "music.pnlib").write_bytes(index + sha256(index).digest())
        for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak"):
            (records / name).write_bytes(ranking_bytes())
        # Seed a separate profile from the earlier byte-exact, explicitly
        # confirmed measured Hard choice. Ordinary Semi Prepare still owns
        # activation on this new source; no pending/runtime state is copied.
        self.assist_path = self.output / "positive-profile" / "assist-settings.v1"
        self.assist_path.parent.mkdir()
        self.assist_path.write_bytes((self.output / "assist-after-restart.v1").read_bytes())
        self.extra_environment["PIANINO_ASSIST_PROFILE"] = str(self.assist_path)
        self.retain(self.assist_path, "positive-assist-seed.v1")
        self.retain(self.midi, "positive-original.mid")
        self.relaunch("r2-game-positive")
        self.observe("positive-home", phase="Ready", check=self.checked(navigation))
        self.invoke("positive-open-library", "home.music")
        self.observe("positive-library", phase="Ready", check=lambda nodes: "library.song.45" in nodes)
        self.invoke("positive-open-song", "library.song.45")
        self.observe("positive-studio", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("positive-open-learning", "navigation.learning")
        self.observe("positive-learning", phase="Ready", check=self.checked(learning_screen))
        self.invoke("positive-choose-virtual", "learning.keyboard")
        self.observe("positive-virtual", phase="Ready", check=self.checked(learning_screen))
        self.invoke("positive-return-studio", "navigation.studio")
        self.observe("positive-studio-return", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("positive-choose-semi", MODES[1])
        self.bind_panel("positive-local-bind")
        self.observe("positive-local-choices", phase="Ready", check=self.checked(positive_local_preview))
        self.panel_close("positive-local-prepare", 1006)
        self.observe("positive-local-ready", phase="Ready", check=self.mode(MODES[1]))
        self.shot("r2-game-positive-source-1280.png")
        baseline = self.evidence["observations"][-1]
        storage = dict(before=self.game_assist_storage())
        self.evidence["positive_game_assist_storage"] = storage
        self.retain(self.assist_path, "positive-assist-before.v1")
        self.invoke("positive-game-menu-open", "workspace.more")
        self.observe("positive-game-menu", phase="Ready", check=lambda nodes:
                     nodes.get("studio.performance", {}).get("name") == "Игровой Assist"
                     and nodes["studio.performance"].get("enabled") is True)
        self.invoke("positive-game-open", "studio.performance")
        self.wait(lambda: self.game_page_ready("review"), "positive actual game review", 20)
        nodes = self.observe("positive-game-review", phase="Ready",
                             check=lambda nodes: nodes.get("game.apply", {}).get("enabled") is True)
        game_assist_review(nodes, self.evidence["observations"][-1])
        self.shot("r2-game-positive-review-1280.png")
        self.invoke("positive-game-apply", "game.apply")
        self.bind_game_assist("positive-game-panel-bind")

        def preview(step):
            mode, ceiling = POSITIVE_GAME_CHOICES[step]
            self.observe(step, phase="Ready", check=self.checked(game_assist_preview, mode=mode, ceiling=ceiling))
            game_assist_state(baseline, self.evidence["observations"][-1], choice=(mode, ceiling), accepted=True)

        preview("positive-game-ready")
        self.shot("r2-game-positive-preparation.png")
        for level in range(5):
            self.choose(f"positive-game-choose-{level}", 1101, level)
            preview(f"positive-game-fixed-{level}")
        self.choose("positive-game-choose-adaptive", 1101, 5)
        preview("positive-game-adaptive")
        self.choose("positive-game-choose-ceiling", 1102, 0)
        preview("positive-game-ceiling")
        self.shot("r2-game-positive-adaptive.png")
        self.close_game_assist("positive-game-cancel")
        self.observe("positive-game-cancelled", phase="Ready", check=self.mode(MODES[1]))
        self.invoke("positive-game-reopen-menu", "workspace.more")
        self.observe("positive-game-reopen-menu", phase="Ready", check=lambda nodes:
                     nodes.get("studio.performance", {}).get("name") == "Игровой Assist"
                     and nodes["studio.performance"].get("enabled") is True)
        self.invoke("positive-game-reopen", "studio.performance")
        self.bind_game_assist("positive-game-panel-rebind")
        preview("positive-game-reopened")
        self.close_game_assist("positive-game-return")
        self.observe("positive-game-returned", phase="Ready", check=self.mode(MODES[1]))
        storage["after"] = self.game_assist_storage()
        require(storage["before"] == storage["after"], "Positive game preview changed its isolated source/history/profile")
        self.retain(self.assist_path, "positive-assist-after.v1")
        self.retain(self.midi, "positive-source-after.mid")
        self.retain(original_profile, "after-positive-original-assist.v1")
        self.retain(original_midi, "after-positive-original.mid")
        self.close()

    def wide_learning(self):
        self.display_scope = DisplayScope(self.ui, self.hwnd)
        try:
            scope = self.display_scope.prepare()
            self.evidence["wide_learning"] = scope
            if scope["supported"]:
                self.size = tuple(scope["client"])
                self.ui.foreground(self.hwnd)
                self.observe("learning-wide", phase="Ready", check=self.checked(learning_reasons, present=True))
                self.shot("r2-learning-wide.png")
        finally:
            restored = self.display_scope.restore()
            self.evidence["wide_learning_restore"] = restored
            require(restored["ok"], "R2 original display/window could not be restored")
            self.size = (1280, 720)

    def select_skill(self):
        self.ui.message(self.hwnd, 7)
        self.invoke("open-profile", "learning.assessment.open-profile")
        # Reuse the existing real system-dialog helper. It rechecks the owned
        # HWND/PID and reads the filename back before posting its Open button.
        command = r'''
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
. $env:PN_HELPER
$proc = Get-Process -Id ([int]$env:PN_PID)
$owner = [IntPtr]([long]$env:PN_OWNER)
$result = Invoke-PianinoLibraryDialog -Process $proc -Owner $owner -Skill -Paths @($env:PN_INPUT)
$result['pid'] = $proc.Id
$result['hwnd'] = [long]$owner
$result | ConvertTo-Json -Compress
'''
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", command],
            env=dict(os.environ, PN_HELPER=str(ROOT / "rust/baseline/tools/library_dialog.ps1"),
                     PN_PID=str(self.process.pid), PN_OWNER=str(self.hwnd), PN_INPUT=str(self.skill_path)),
            capture_output=True, timeout=35, check=False)
        target = self.output / "skill-picker.json"
        target.write_bytes(result.stdout)
        (self.output / "skill-picker.stderr.log").write_bytes(result.stderr)
        require(result.returncode == 0, "R2 actual system Skill picker failed")
        row = parse_json(result.stdout)
        require(row.get("system_dialog") is True and row.get("owner_verified") is True
                and row.get("names_verified") is True and row.get("command") == 1,
                "R2 system Skill picker did not select the owned fixture")
        self.retain(target, "skill-picker.json")

    def strike(self, milliseconds, *, offer_take=None):
        # The route explicitly switches Studio -> Virtual Piano. C4 is then
        # physical-position T (scan20); this is the same Mapping::Virtual
        # definition exercised by the production Rust tests, not character IO.
        wanted, end = milliseconds * 441 // 10, time.monotonic() + 10
        while (before := self.metric(0)) < wanted:
            self.owned()
            require(time.monotonic() < end, "R2 short fixture clock stalled")
            time.sleep(.01 if wanted - before > 4400 else .002)
        self.owned()
        down = 1 | (20 << 16)
        up = down | (1 << 30) | (1 << 31)
        self.ui.message(self.hwnd, 0x100, 0x54, down)
        self.ui.message(self.hwnd, 0x101, 0x54, up)
        record = dict(pid=self.process.pid, hwnd=int(self.hwnd), key=0x54,
            planned_ms=milliseconds, before_frame=before, after_frame=self.metric(0), physical=False,
            scan=20, keydown_lparam=down, keyup_lparam=up, message="WM_KEYDOWN/WM_KEYUP")
        if offer_take is not None:
            record["take"] = offer_take
        self.evidence["strikes" if offer_take is None else "offer_strikes"].append(record)

    def playing_strikes(self, step, times, *, offer_take=None):
        # A full cross-process UIA tree can take longer than the first 496 ms
        # input deadline. Read the real clock state first, deliver that owned
        # input on schedule, then capture Playing before the remaining notes.
        self.wait(lambda: self.phase() == "Playing" and self.metric(57) == 20125,
                  step + " actual clock ready", 20)
        self.strike(times[0], offer_take=offer_take)
        self.observe(step, phase="Playing", check=lambda _: self.metric(57) == 20125)
        for milliseconds in times[1:]:
            self.strike(milliseconds, offer_take=offer_take)

    def save_offer_take(self, take):
        prefix = f"offer-{take}"
        before = set((self.practice / "AttemptReviews").glob("*.pnreview"))
        self.invoke(prefix + "-analysis", "studio.skill.review")
        live = self.observe(prefix + "-analysis", phase="Finished", check=lambda nodes: "review.save" in nodes)
        self.invoke(prefix + "-save", "review.save")
        self.wait(lambda: self.review(1) == 0
                  and len(set((self.practice / "AttemptReviews").glob("*.pnreview")) - before) == 1,
                  prefix + " actual saved details", 20)
        self.observe(prefix + "-saved", phase="Finished", check=lambda nodes: saved_action_ready(nodes, live))
        detail, = set((self.practice / "AttemptReviews").glob("*.pnreview")) - before
        self.retain(detail, prefix + ".pnreview")
        self.invoke(prefix + "-studio", "navigation.studio")
        self.observe(prefix + "-returned", phase="Finished",
                     check=self.mode(MODES[1], earned_step=prefix + "-returned" if take == 2 else None))
        return detail

    def earned_offer(self, original_detail, original_midi):
        self.launch_offer()
        self.retain(self.midi, "offer-original.mid")
        self.retain(self.assist_path, "offer-assist-before.v1")
        self.observe("offer-home", phase="Ready", check=self.checked(navigation))
        self.invoke("offer-library", "home.music")
        self.observe("offer-library", phase="Ready", check=lambda nodes: "library.song.44" in nodes)
        self.invoke("offer-song", "library.song.44")
        self.observe("offer-studio", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("offer-learning", "navigation.learning")
        self.observe("offer-learning", phase="Ready", check=self.checked(learning_screen))
        self.invoke("offer-virtual-keyboard", "learning.keyboard")
        self.observe("offer-virtual-keyboard", phase="Ready", check=self.checked(learning_screen))
        self.invoke("offer-studio", "navigation.studio")
        self.observe("offer-studio-return", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("offer-semi", MODES[1])
        self.bind_panel("offer-panel-bind")
        self.choices("offer-choices", 5, 3, 3, measured=True)
        self.panel_close("offer-prepare", 1006)
        self.observe("offer-ready", phase="Ready", check=self.mode(MODES[1]))
        for take in (1, 2):
            self.ui.message(self.hwnd, 7)
            self.invoke(f"offer-{take}-start", "studio.play")
            self.playing_strikes(f"offer-{take}-playing", OFFER_HIT_TIMES, offer_take=take)
            self.observe(f"offer-{take}-finished", phase="Finished",
                         check=self.mode(MODES[1], earned_step=f"offer-{take}-finished" if take == 2 else None))
            detail = self.save_offer_take(take)
        self.shot("r2-earned-offer-1280.png")
        self.invoke("earned-offer-open", "studio.assist.next-level")
        self.bind_panel("earned-offer-panel-bind")
        self.observe("earned-offer-preview", phase="Finished", check=self.checked(offered_preview))
        self.shot("r2-earned-offer-preview.png")
        self.panel_close("earned-offer-cancel", 1007)
        self.observe("earned-offer-cancelled", phase="Finished",
                     check=self.mode(MODES[1], earned_step="earned-offer-cancelled"))
        self.retain(self.assist_path, "offer-assist-cancelled.v1")
        self.invoke("earned-learning-enter", "navigation.learning")
        self.observe("earned-learning-exercises", phase="Finished",
                     check=self.checked(lambda nodes: learning_offer_screen(nodes, tab="exercises")))
        self.invoke("earned-learning-review", "learning.tab.review")
        self.observe("earned-learning-review", phase="Finished",
                     check=self.checked(lambda nodes: learning_offer_screen(nodes, cursor=0)))
        self.invoke("earned-learning-note", "learning.review.note.next")
        self.observe("earned-learning-selected", phase="Finished",
                     check=self.checked(lambda nodes: learning_offer_screen(nodes, cursor=1)))
        self.invoke("earned-learning-open", LEARNING_OFFER)
        self.bind_panel("earned-learning-bind")
        self.observe("earned-learning-preview", phase="Finished", check=self.checked(offered_preview))
        self.panel_close("earned-learning-cancel", 1007)
        self.observe("earned-learning-cancelled", phase="Finished",
                     check=self.checked(lambda nodes: learning_offer_screen(nodes, cursor=1, returned=True)))
        self.shot("r2-earned-learning-review-1280.png")
        self.retain(self.assist_path, "offer-learning-assist-cancelled.v1")
        self.invoke("earned-offer-reopen", LEARNING_OFFER)
        self.bind_panel("earned-offer-rebind")
        self.observe("earned-offer-reopened", phase="Finished", check=self.checked(offered_preview))
        self.panel_close("earned-offer-prepare", 1006)
        self.observe("earned-learning-prepared", phase="Ready",
                     check=self.checked(lambda nodes: learning_offer_screen(nodes, tab="exercises", prepared=True)))
        self.shot("r2-earned-learning-prepared-1280.png")
        self.invoke("earned-learning-studio", "learning.back")
        self.observe("earned-offer-prepared", phase="Ready", check=self.mode(MODES[1]))
        self.shot("r2-earned-offer-prepared-1280.png")
        self.retain(self.assist_path, "offer-assist-prepared.v1")
        self.retain(detail, "offer-2-after.pnreview")
        self.retain(self.midi, "offer-source-after.mid")
        self.retain(original_detail, "after-offer-original-detail.pnreview")
        self.retain(original_midi, "after-offer-original.mid")
        self.close()

    def run(self):
        self.launch("r2")
        self.resize(1280, 720)
        self.observe("home", check=self.checked(navigation))
        self.shot("r2-home-1280.png")
        self.retain(self.midi, "original.mid")
        self.retain(self.skill_path, "skill-profile.json")
        self.invoke("open-library", "home.music")
        self.observe("library", check=lambda n: "library.song.43" in n)
        self.invoke("open-song", "library.song.43")
        # Invoke posts the ordinary asynchronous source transition. Ready also
        # describes the empty/library owner, so wait for this exact committed
        # document before traversing its new UIA tree. These 0x8152 reads are
        # transient; they do not force publication or repeat the Open action.
        self.wait(lambda: self.metric(286) == 43 and self.metric(70) == 9
                  and self.metric(315) == 0 and self.metric(316) > 0
                  and self.metric(690) == 0 and self.metric(691) == 0,
                  "original library source committed before Studio snapshot", 20)
        self.observe("studio", phase="Ready", check=self.checked(main_screen))
        self.shot("r2-studio-1280.png")
        self.visit_header()
        self.visit_game_preparation()
        self.resize(880, 520)
        self.observe("studio-small", phase="Ready", check=self.checked(main_screen, compact=True))
        self.shot("r2-studio-880.png")
        self.invoke("open-compact-navigation", "navigation.menu")
        self.observe("studio-small-navigation", phase="Ready", check=self.checked(navigation))
        self.shot("r2-navigation-880.png")
        self.invoke("close-compact-navigation", "navigation.menu")
        self.resize(1280, 720)
        # The original fixture's C2 bass is outside Studio's C3-C6 keys.
        # Preserve that ordinary refusal, then select compatible keys through
        # the visible Learning controls without changing the supplied score.
        self.invoke("try-unmapped-manual", MODES[2])
        self.observe("manual-unmapped", phase="Ready", check=self.checked(manual_unmapped))
        self.shot("r2-manual-unmapped-1280.png")
        self.invoke("manual-layout-learning", "navigation.learning")
        self.observe("manual-layout-learning", phase="Ready", check=self.checked(learning_screen))
        self.invoke("manual-layout-virtual", "learning.keyboard")
        self.observe("manual-layout-virtual", phase="Ready", check=self.checked(learning_screen))
        self.invoke("manual-layout-studio", "navigation.studio")
        self.observe("manual-layout-studio", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("choose-manual", MODES[2])
        self.observe("manual-selected", phase="Ready", check=self.mode(MODES[2]))
        self.shot("r2-manual-1280.png")
        self.invoke("choose-automatic", MODES[0])
        self.observe("automatic-selected", phase="Ready", check=self.mode(MODES[0]))
        self.shot("r2-automatic-1280.png")
        self.invoke("restore-layout-learning", "navigation.learning")
        self.observe("restore-layout-learning", phase="Ready", check=self.checked(learning_screen))
        self.invoke("restore-layout-studio", "learning.keyboard")
        self.observe("restore-layout-studio", phase="Ready", check=self.checked(learning_screen))
        self.invoke("restore-layout-return", "navigation.studio")
        self.observe("automatic-restored", phase="Ready", check=self.mode(MODES[0]))

        self.invoke("choose-semi", MODES[1])
        self.bind_panel("semi-panel-bind")
        self.choices("assist-choices", 2, 2, 3)
        self.choose("choose-adaptive", 1001, 5)
        self.choices("assist-adaptive-ready", 5, 2, 3)
        self.choose("choose-hard-ceiling", 1002, 3)
        self.choose("choose-full-speed", 1003, 3)
        self.choices("assist-selected", 5, 3, 3)
        self.shot("r2-assist-options.png")
        self.panel_close("assist-prepare", 1006)
        self.observe("semi-selected", phase="Ready", check=self.mode(MODES[1]))
        require(self.metric(0) == 0, "R2 mode preparation started playback")
        self.shot("r2-semi-1280.png")
        self.invoke("open-assist-settings", "studio.skill.setup")
        self.bind_panel("settings-panel-bind")
        self.choices("settings-reopened", 5, 3, 3)
        self.panel_close("cancel-settings", 1007)
        self.observe("settings-cancelled", phase="Ready", check=self.mode(MODES[1]))

        self.invoke("open-learning", "navigation.learning")
        self.observe("learning", phase="Ready", check=self.checked(learning_screen))
        self.shot("r2-learning-1280.png")
        self.wide_learning()
        self.resize(880, 520)
        self.observe("learning-small", phase="Ready", check=self.checked(learning_screen, compact=True))
        self.shot("r2-learning-880.png")
        self.resize(1280, 720)
        for tab in ("profile", "review", "history", "exercises"):
            self.invoke("learning-" + tab, "learning.tab." + tab)
            self.observe("learning-" + tab, phase="Ready", check=self.checked(learning_screen, tab=tab))
            if tab != "exercises":
                self.shot("r2-learning-" + tab + "-1280.png")
        self.invoke("choose-virtual-keyboard", "learning.keyboard")
        self.observe("virtual-keyboard", phase="Ready", check=self.checked(assessment_entry))
        self.invoke("open-assessment", "learning.assess")
        self.observe("assessment", phase="Ready", check=lambda n: "learning.assessment.cancel" in n and self.metric(400) == 1)
        self.shot("r2-assessment-1280.png")
        self.select_skill()
        self.observe("profile-choice", phase="Ready", check=lambda n:
            "learning.assessment.apply-profile" in n and self.metric(400) == 5 and self.metric(404) == -1)
        self.shot("r2-profile-choice-1280.png")
        self.invoke("confirm-profile", "learning.assessment.apply-profile")
        self.observe("profile-confirmed", phase="Ready", check=lambda n: self.metric(400) == 0 and self.metric(404) == 20125)
        self.invoke("assessment-to-learning", "navigation.learning")
        self.observe("learning-return", phase="Ready", check=self.checked(learning_screen))
        self.invoke("learning-to-studio", "navigation.studio")
        self.observe("semi-restored", phase="Ready", check=self.mode(MODES[1]))
        self.shot("r2-profile-applied-1280.png")
        self.visit_game_assist()

        self.ui.message(self.hwnd, 7)
        self.invoke("assist-start", "studio.play")
        self.playing_strikes("playing", HIT_TIMES)
        self.observe("finished", phase="Finished")
        self.shot("r2-finished-1280.png")
        self.invoke("open-analysis", "studio.skill.review")
        live = self.observe("analysis", check=lambda n: "review.save" in n)
        self.invoke("save-review", "review.save")
        self.wait(lambda: self.review(1) == 0 and len(list((self.practice / "AttemptReviews").glob("*.pnreview"))) == 1,
                  "R2 saved ordinary attempt details", 20)
        self.observe("analysis-saved", check=lambda n: saved_action_ready(n, live))
        self.retain(self.detail_path(), "saved-detail.pnreview")
        self.invoke("open-saved", "review.saved")
        self.observe("saved-list", page=1, check=lambda n: "review.item.0" in n)
        self.invoke("open-detail", "review.open")
        self.observe("saved-detail", page=2, check=lambda n: "review.context" in n)
        self.shot("r2-saved-review-1280.png")
        self.invoke("prepare-exercise", "review.repeat")
        self.observe("exercise-ready", page=4, phase="Ready", check=lambda n: n.get("review.return", {}).get("enabled") is True)
        self.shot("r2-exercise-1280.png")
        self.ui.message(self.hwnd, 7)
        self.invoke("start-exercise", "lesson.command.13")
        self.observe("exercise-finished", page=4, phase="Finished")
        self.invoke("return-exercise", "review.return")
        self.observe("exercise-returned", page=2)
        self.retain(self.detail_path(), "returned-detail.pnreview")
        self.invoke("return-studio", "navigation.studio")
        self.observe("studio-returned", check=self.checked(main_screen))
        self.retain(self.midi, "source-after.mid")
        self.retain(self.skill_path, "skill-profile-after.json")
        self.invoke("retake-automatic", MODES[0])
        self.observe("retake-automatic", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("retake-semi", MODES[1])
        self.observe("retake-restored", phase="Finished", check=self.mode(MODES[1]))
        self.invoke("retake-settings", "studio.skill.setup")
        self.bind_panel("retake-panel-bind")
        # An existing Finished attempt remains parked until preparation commits.
        self.observe("retake-choices", check=self.checked(prepared_preview, mode=5, ceiling=3, speed=3, measured=True))
        self.panel_close("retake-prepare", 1006)
        self.observe("retake-prepared", phase="Ready", check=self.mode(MODES[1]))
        self.invoke("inline-learning", "studio.learn.fragment")
        self.observe("inline-learning", phase="Ready", check=lambda n:
                     self.checked(learning_screen)(n) and "Выберите участок" in n.get("learning.status", {}).get("name", ""))
        self.invoke("inline-choose", "learning.exercise.choose")
        self.observe("inline-ready", phase="Ready", check=lambda n:
                     n.get("learning.exercise.start", {}).get("enabled") is True)
        self.invoke("fragment-later", "learning.exercise.later")
        self.observe("fragment-later", phase="Ready", check=lambda n:
                     self.checked(learning_screen)(n) and self.metric(14) == 176400 and self.metric(15) == 211680)
        self.invoke("fragment-selected-back", "learning.back")
        self.observe("fragment-selected-returned", phase="Ready", check=self.mode(MODES[1]))
        self.invoke("fragment-reopen", "studio.learn.fragment")
        self.observe("fragment-reopened", phase="Ready", check=lambda n:
                     self.checked(learning_screen)(n) and self.metric(14) == 176400 and self.metric(15) == 211680)
        self.invoke("fragment-whole", "learning.exercise.whole")
        self.observe("fragment-whole", phase="Ready", check=lambda n:
                     self.checked(learning_screen)(n) and self.metric(14) == 0 and self.metric(15) == 211680)
        self.invoke("fragment-whole-back", "learning.back")
        self.observe("fragment-whole-returned", phase="Ready", check=self.mode(MODES[1]))
        self.invoke("fragment-whole-reopen", "studio.learn.fragment")
        self.observe("fragment-whole-reopened", phase="Ready", check=lambda n:
                     self.checked(learning_screen)(n) and self.metric(14) == 0 and self.metric(15) == 211680)
        self.invoke("inline-start", "learning.exercise.start")
        self.observe("inline-playing", phase="Playing", check=lambda n:
                     n.get("learning.exercise.stop", {}).get("enabled") is True)
        self.shot("r2-inline-playing-1280.png")
        self.invoke("inline-stop", "learning.exercise.stop")
        self.observe("inline-stopped", phase="Stopped", check=lambda n:
                     n.get("learning.back", {}).get("enabled") is True)
        self.shot("r2-inline-stopped-1280.png")
        self.invoke("inline-return", "learning.back")
        self.observe("inline-returned", phase="Ready", check=self.mode(MODES[1]))
        self.retain(self.assist_path, "assist-before-restart.v1")
        self.close()

        self.relaunch()
        self.observe("restart-home", phase="Ready", check=self.checked(navigation))
        self.invoke("restart-library", "home.music")
        self.observe("restart-library", phase="Ready", check=lambda n: "library.song.43" in n)
        self.invoke("restart-song", "library.song.43")
        self.observe("restart-studio", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("restart-learning", "navigation.learning")
        self.observe("restart-learning", phase="Ready", check=self.checked(learning_screen))
        self.invoke("restart-virtual-keyboard", "learning.keyboard")
        self.observe("restart-virtual-keyboard", phase="Ready", check=self.checked(learning_screen))
        self.invoke("restart-studio", "navigation.studio")
        self.observe("restart-studio-return", phase="Ready", check=self.mode(MODES[0]))
        self.invoke("restart-semi", MODES[1])
        self.bind_panel("restart-panel-bind")
        self.choices("restart-choices", 5, 3, 3, measured=True)
        self.shot("r2-restart-assist-options.png")
        self.panel_close("restart-prepare", 1006)
        self.observe("restart-prepared", phase="Ready", check=self.mode(MODES[1]))
        self.shot("r2-restart-prepared-1280.png")
        self.retain(self.assist_path, "assist-after-restart.v1")
        self.retain(self.detail_path(), "restart-detail.pnreview")
        original_detail, original_midi = self.detail_path(), self.midi
        self.close()
        self.earned_offer(original_detail, original_midi)
        self.visit_g01()
        self.visit_positive_game(original_midi)
        self.client.finish()
        self.client = None
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = f"{type(error).__name__}: {error}"
        proof.evidence["failure_state"] = proof.failure_state()
        if proof.process is not None and proof.process.poll() is None and proof.hwnd:
            try:
                proof.evidence["failure_state"]["training_present"] = proof.metric(981)
                proof.evidence["failure_state"]["game_runtime"] = proof.game_metrics()
                if proof.client is not None:
                    proof.call("failure-diagnostic-snapshot", "snapshot", allow_error=True)
                    proof.evidence["failure_snapshot_command"] = len(proof.evidence["commands"])
                if proof.kind == "panel":
                    proof.evidence["failure_capture"] = proof.panel.capture(proof.output / "r2-failure.png")
                else:
                    proof.capture("r2-failure.png")
                    proof.evidence["failure_capture"] = proof.evidence["captures"].pop()
            except Exception as diagnostic_error:
                proof.evidence["failure_diagnostic_error"] = f"{type(diagnostic_error).__name__}: {diagnostic_error}"
        raise
    finally:
        if proof.display_scope is not None:
            try:
                restored = proof.display_scope.restore()
                proof.evidence["wide_learning_restore"] = restored
                if not restored["ok"]:
                    proof.evidence["cleanup_errors"].append("wide display restoration failed")
            except Exception as error:
                proof.evidence["cleanup_errors"].append(f"display: {type(error).__name__}: {error}")
        if proof.client is not None:
            try:
                proof.client.cleanup()
            except Exception as error:
                proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
        if proof.process is not None and proof.process.poll() is None:
            try:
                proof.process.kill()
                proof.process.wait(timeout=10)
            except Exception as error:
                proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
        proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(execution_completed=True, actual_processes=len(proof.evidence["processes"]),
                          captures=len(proof.evidence["captures"]))))


if __name__ == "__main__":
    main()
