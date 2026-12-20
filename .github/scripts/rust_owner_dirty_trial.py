"""Ordinary native owner return with a real unsaved-project Cancel then OK.

Build the internal Setup with current_setup/current_setup_test, WITHOUT
current_native_proof. Its ordinary launch path supplies the selected profile;
all application observations use actual UIA/native controls, never CI metrics.
The inputs/signatures and bounded process/storage helpers are shared with the
prepared-return proof. No new input pin, release or production hook is created.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import struct
import subprocess
import sys
import time

import rust_candidate_trial as native
import rust_owner_dirty_receipt as proof
import rust_owner_return_trial as returned_native
import rust_setup_trial as setup_native


def acknowledged_cancel_trace(path, expected):
    """Poll an appending owner trace without accepting an unstable snapshot.

    The bounded reader remains strict. Only its two observed concurrent-change
    outcomes are pending; bounds, reparse, permissions and other failures are
    still fatal. The caller's existing deadline bounds repeated appends.
    """
    try:
        retained = proof.contract.bounded_file(path, 65536)
    except proof.contract.CandidateError as error:
        if str(error) in ("input identity changed", "input changed while reading"):
            return None
        raise
    try:
        proof.returned.prepared_trace(retained, expected, complete=False)
    except ValueError:
        return None  # Stable but still incomplete; never a successful ACK.
    return retained


def ordinary_panel_type(base):
    class OrdinaryPanel(base):
        def metric(self, key):
            raise ValueError("ordinary Updates proof must not send CI metrics")

        def read(self):
            p, ui, C, W = self.proof, self.proof.ui, self.proof.win.C, self.proof.win.W
            geometry, origin = self.geometry(), W.POINT()
            proof.require(p.win.client_to_screen(self.hwnd, C.byref(origin)), "actual Updates client origin")
            control_id = p.win.api("GetDlgCtrlID", C.c_int, W.HWND)
            children, hwnd = [], p.get_window(self.hwnd, 5)
            while hwnd:
                proof.require(len(children) < 32, "bounded actual Updates child inventory")
                children.append(control_id(hwnd)); hwnd = p.get_window(hwnd, 2)
            proof.exact(sorted(children), sorted(proof.CONTROL_IDS), "actual ordinary native controls")
            controls = {}
            for ident in proof.CONTROL_IDS:
                hwnd, box, klass = self.control(ident), W.RECT(), C.create_unicode_buffer(128)
                proof.require(ui.get_rect(hwnd, C.byref(box)) and ui.class_name(hwnd, klass, len(klass)), "ordinary control geometry/class")
                controls[str(ident)] = dict(hwnd=int(hwnd), pid=self.process.pid, **{"class": klass.value},
                    visible=bool(ui.visible(hwnd)), enabled=bool(ui.enabled(hwnd)), text=ui.text(hwnd),
                    rect=[box.left-origin.x, box.top-origin.y, box.right-origin.x, box.bottom-origin.y])
            window = p.actual_window(self.hwnd, self.process)
            return dict(window, owner_hwnd=int(p.get_window(self.hwnd, 4) or 0), **geometry,
                child_inventory=sorted(children), controls=controls, combo_items=self.items(),
                combo_selection=self.message(self.control(1001), 0x147))
    return OrdinaryPanel


class DirtyProof(returned_native.ReturnProof):
    def __init__(self, args):
        # This constructor only prepares files, native APIs and retained input
        # identities. No PE is started before the ordinary compile check below.
        super().__init__(args)
        for name in returned_native.proof.CLAIMS:
            self.record.pop(name, None)
        self.record.update(proof.CLAIMS, passed=False, open_items=proof.OPEN_ITEMS, guards=[])
        compile_value = proof.common.parse_json((args.helpers / "compile.json").read_bytes())
        proof.exact(compile_value, dict(schema="pianino.rust-owner.dirty.compile.v1", proof_commit=args.commit,
            rustc="1.88.0", target="x86_64-pc-windows-msvc", internal_cfg=["current_setup", "current_setup_test"],
            internal_anchor=self.signatures["public"]["sha256"], publisher_key_used=False), "ordinary helper launch contract")
        self.Panel = ordinary_panel_type(self.Panel)
        self.latest_snapshots = {}

    def env(self, **extra):
        values = super().env(**extra)
        # The real child obtains its Library/recovery/preferences from the
        # selected ordinary profile. Do not supply a testing-only path.
        values.pop("PIANINO_LIBRARY_DIR", None)
        proof.require(not any(k.startswith("PIANINO_") for k in values), "ordinary parent has a private application override")
        return values

    def metric(self, key):
        raise ValueError("ordinary owner proof must not send CI metrics")

    def bridge(self):
        raise ValueError("ordinary owner proof must use actual trace/control observations")

    def freeze_sources(self):
        names = proof.sources()
        raw = subprocess.check_output(["git", "cat-file", "--batch"], cwd=proof.ROOT,
            input="".join(f"{self.args.commit}:{name}\n" for name in names).encode())
        cursor = 0
        for name in names:
            end = raw.index(b"\n", cursor); header = raw[cursor:end].split()
            proof.require(len(header) == 3 and header[1] == b"blob", "uncommitted ordinary proof source: " + name)
            size = int(header[2]); cursor = end + 1
            content = raw[cursor:cursor + size]; cursor += size + 1
            proof.exact(content, (proof.ROOT / name).read_bytes(), "modified ordinary proof source: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, content)))
        proof.exact(cursor, len(raw), "bounded ordinary source stream")

    def save_profile(self, stage):
        current, original = native.inventory(self.profile), proof.setup.fixture_files()
        proof.require(set(original).issubset(current), "an original profile file disappeared")
        files, extras = [], []
        for name in sorted(current):
            raw = proof.contract.bounded_file(self.profile / name, 65536)
            if name in original:
                proof.exact(raw, original[name], "protected original profile " + name)
                target = files
            else:
                proof.extras_kind(name)
                target = extras
            target.append(dict(path=name, **self.file(f"profiles/{stage}/{name}", raw)))
        proof.require(len(extras) <= 10 and sum(r["bytes"] for r in extras) <= 131072, "ordinary profile additions exceed tiny bounds")
        self.record["profile_inventories"].append(dict(stage=stage, files=files, extras=extras))

    def wait(self, predicate, description, seconds=12):
        self.waiting_for = description
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.owned()
            proof.require(self.owned_processes["setup"].poll() is None and
                          self.owned_processes[self.active_helper].poll() is None, "actual owner/helper exited during ordinary operation")
            if predicate(): return
            time.sleep(.025)
        raise ValueError("ordinary wait timed out: " + description)

    def attach(self, mode, before, helper_role, studio_role, slot):
        path, helper_pid, pid = setup_native.SetupProof.started(self, self.wizard, "main", mode, before)
        proof.require(helper_role not in self.owned_processes and studio_role not in self.owned_processes,
                      "cannot replace retained ordinary process handles")
        helper = self.Owned(helper_pid, self.internal)
        process = self.Owned(pid, self.root / "releases" / self.pins[slot]["portable_sha256"] / "Pianino_Studio.exe")
        self.owned_processes[helper_role], self.owned_processes[studio_role] = helper, process
        app = self.View(process, instrumented=False)
        app.wait(app.locate, "actual ordinary Studio " + studio_role, 20)
        self.app, self.process, self.hwnd, self.active_helper = app, process, app.hwnd, helper_role
        self.record["application_hwnds"][studio_role] = int(app.hwnd)
        if self.client is None:
            from accessibility_window import Client
            self.client = Client(self.output, self.record["accessibility"])
        label = {"first_studio": "first", "studio": "managed", "update_studio": "update"}[studio_role]
        self.call("bind-" + label, "bind", hwnd=int(self.hwnd), pid=process.pid)
        self.snapshot(label + "-home", "home")
        self.application_observation(label + "-home", app, slot)
        return path, helper, app

    def snapshot(self, label, kind):
        from accessibility_receipt import tree
        from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
        for attempt in range(SNAPSHOT_ATTEMPTS):
            reply = self.call(label + "_snapshot_" + str(attempt), "snapshot", allow_error=True)
            if snapshot_reply(reply):
                nodes = tree(reply["result"], self.process.pid)
                if proof.view_matches(nodes, kind):
                    self.latest_snapshots[label] = len(self.record["accessibility"]["commands"])
                    return nodes
            time.sleep(.025)
        raise ValueError("ordinary UIA view did not settle: " + label)

    def application_observation(self, label, app, slot):
        self.record["application_observations"].append(dict(step=label, slot=slot, pid=app.process.pid,
            hwnd=int(app.hwnd), client=app.geometry()["client"], uia_command=self.latest_snapshots[label], instrumented=False))

    def ready(self, slot, log, app):
        proof.require(b"PNREADY1 " not in log.read_bytes(), "Home alone invented ordinary Library readiness")
        label = "first" if slot == "A" else "update"
        self.call(label + "-music", "invoke", id="home.music")
        self.snapshot(label + "-library", "library")
        self.application_observation(label + "-library", app, slot)
        self.wizard.wait(lambda: b"ACCEPTED\n" in log.read_bytes(), "actual ordinary PNREADY accepted " + slot)
        if slot == "B":
            self.wizard.wait(lambda: (self.root / "state/deployment-00000002.record").exists(), "ordinary B activated after real Ready")
        frames = [line for line in log.read_bytes().splitlines(keepends=True) if line.startswith(b"PNREADY1 ")]
        proof.exact(len(frames), 1, "single actual ordinary startup acknowledgement")
        self.record["ready"][slot] = self.file("raw/first-" + slot + ".ready", frames[0])

    def bootstrap(self):
        self.wizard = self.Wizard(self.internal, self.env(), self.root)
        self.owned_processes["setup"] = self.Owned(self.wizard.process.pid, self.internal)
        self.record["setup_hwnd"] = int(self.wizard.hwnd)
        self.wizard.wait(lambda: self.wizard.enabled(202), "initial ordinary idle Setup")
        self.wizard.set(103, self.profile)
        self.wizard.plan(self.sources["A"])
        proof.require(not self.root.exists(), "initial planning wrote installation state")
        before = self.logs("main", "first")
        self.setup_action("accept-A", 203, "Подтверждение плана")
        log, helper, app = self.attach("first", before, "first_helper", "first_studio", "A")
        self.save_state("A-first-waiting")
        self.ready("A", log, app)
        self.save_state("A-first-ready")
        app.close()
        proof.exact(helper.wait(timeout=8), 0, "ordinary first helper normal exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and not self.wizard.enabled(203), "ordinary A accepted")
        self.save_state("A-accepted"); self.save_profile("A-accepted"); self.storage("A-accepted")

    def edit_document(self):
        self.call("managed-music", "invoke", id="home.music")
        self.snapshot("managed-library", "library")
        self.call("choose-song", "select", id="library.song.1")
        self.call("open-song", "invoke", id="library.song.1")
        self.snapshot("loaded-studio", "studio")
        self.call("edit-source", "invoke", id="studio.source")
        self.snapshot("source-before", "source")
        self.call("choose-note", "select", id="source.note.0.0")
        self.call("edit-note", "invoke", id="source.action.edit")
        self.snapshot("velocity-before", "velocity81")
        self.call("change-velocity", "range", id="source.field.velocity", number=64)
        self.snapshot("velocity-draft", "velocity64")
        self.call("apply-note", "invoke", id="source.action.apply")
        self.snapshot("applied-source", "source")
        self.call("leave-source", "invoke", id="source.action.back")
        self.snapshot("dirty-studio", "studio")

    def open_updates(self, group):
        self.call(group + "-controls", "invoke", id="studio.controls")
        self.snapshot(group + "-controls-ready", "controls")
        self.call(group + "-find", "invoke", id="controls.find")
        self.snapshot(group + "-find-ready", "search-edit")
        self.call(group + "-query", "set-value", id="controls.find", text="обновления")
        self.snapshot(group + "-search", "search")
        query = len(self.record["accessibility"]["commands"])
        self.call(group + "-open", "invoke", id="controls.open-updates")
        invoked = len(self.record["accessibility"]["commands"])
        self.wait(lambda: bool(self.ui.find(self.process, proof.handoff.PANEL_CLASS)), "actual ordinary Updates page")
        windows = self.ui.find(self.process, proof.handoff.PANEL_CLASS)
        proof.exact(len(windows), 1, "one actual ordinary Updates page")
        self.panel = self.Panel(self, windows[0])
        self.record["openings"].append(dict(panel_hwnd=int(windows[0]), query_command=query, invoke_command=invoked))

    def applied_checkpoint(self):
        path = self.profile / proof.SESSION_PATH
        if not path.exists(): return False
        try:
            pointer = proof.session(proof.contract.bounded_file(path, 161))
            candidates = sorted((self.profile / proof.VERSION_PREFIX).glob("*.pnversion"))
            proof.require(len(candidates) <= 6, "unbounded actual recovery writer")
            for item in candidates:
                decoded = proof.version(item.relative_to(self.profile).as_posix(), proof.contract.bounded_file(item, 16384))
                if decoded["digest"] == pointer["pin"] and decoded["pending"] is False:
                    return True
        except (ValueError, FileNotFoundError):
            # Bounded reads may overlap atomic publication, not user actions.
            return False
        return False

    def observe_panel(self, stage):
        self.wait(lambda: self.applied_checkpoint() and self.panel.enabled(1007),
                  "actual applied recovery checkpoint and idle ordinary Restart", 15)
        page = self.panel.read()
        proof.panel(page, self.process.pid, int(self.hwnd))
        self.record["panels"].append(dict(stage=stage, native_actions=len(self.record["native_actions"]), panel=page))

    def dirty_dialog(self):
        windows = self.ui.find(self.process, "#32770")
        proof.require(len(windows) <= 1, "more than one actual Studio modal dialog")
        if not windows: return None
        hwnd = windows[0]
        proof.exact(self.ui.text(hwnd), "Pianino Studio", "unexpected ordinary recovery/error dialog")
        return hwnd

    def read_guard(self, stage, hwnd, *, retain=True):
        C, W = self.win.C, self.win.W
        origin, client = W.POINT(), W.RECT()
        proof.require(self.win.client_to_screen(hwnd, C.byref(origin)) and self.ui.get_client(hwnd, C.byref(client)), "actual dirty guard geometry")
        buttons, text, child, count = [], [], self.get_window(hwnd, 5), 0
        control_id = self.win.api("GetDlgCtrlID", C.c_int, W.HWND)
        while child:
            count += 1; proof.require(count <= 12, "dirty dialog child inventory bound")
            observed = self.actual_window(child, self.process)
            if observed["class"].lower() == "static" and observed["caption"]:
                text.append(observed["caption"])
            if observed["class"].lower() == "button":
                box = W.RECT(); proof.require(self.ui.get_rect(child, C.byref(box)), "actual dirty button bounds")
                buttons.append(dict(id=control_id(child), hwnd=int(child), pid=self.process.pid,
                    **{"class": observed["class"]}, visible=observed["visible"], enabled=observed["enabled"],
                    text=observed["caption"], rect=[box.left-origin.x, box.top-origin.y, box.right-origin.x, box.bottom-origin.y]))
            child = self.get_window(child, 2)
        row = dict(stage=stage, window=self.actual_window(hwnd, self.process), owner_hwnd=int(self.get_window(hwnd, 4) or 0),
            main_enabled=bool(self.ui.enabled(self.hwnd)), default_id=self.ui.message(hwnd, 0x400) & 0xffff,
            dpi=self.ui.get_dpi(hwnd), client=[client.right, client.bottom], text="\n".join(text),
            buttons=sorted(buttons, key=lambda r: r["id"]), native_actions=len(self.record["native_actions"]))
        proof.guard(row, self.process.pid, int(self.hwnd))
        if retain:
            self.record["guards"].append(row)
        return row

    def capture_guard(self, row):
        C, win = self.win.C, self.win
        hwnd, (width, height) = row["window"]["hwnd"], row["client"]
        proof.exact(self.read_guard(row["stage"], hwnd, retain=False), row,
                    "actual dirty guard changed before repaint")
        redraw = win.api("RedrawWindow", win.W.BOOL, win.W.HWND,
                         C.POINTER(win.W.RECT), win.W.HANDLE, win.W.UINT)
        # A visible HWND and populated controls can precede their first paint.
        # INVALIDATE | ERASE | ALLCHILDREN | UPDATENOW synchronously draws this
        # exact modal and its children. The owner-thread acknowledgement does
        # not click either button or retry Restart. No timeout is extended.
        proof.require(redraw(hwnd, None, None, 0x0185), "synchronous owned modal repaint")
        proof.exact(self.ui.message(hwnd, 0), 0, "actual modal owner-thread paint acknowledgement")
        # Native system dialogs can return success with an entirely blank
        # PW_CLIENTONLY raster. Request the documented full-window WM_PRINT
        # path, which includes native child controls, then retain only the
        # actual client rectangle measured from this same owned HWND.
        outer, origin = win.W.RECT(), win.W.POINT()
        proof.require(self.ui.get_rect(hwnd, C.byref(outer))
            and win.client_to_screen(hwnd, C.byref(origin)), "owned modal full-window capture geometry")
        full_width, full_height = outer.right - outer.left, outer.bottom - outer.top
        offset_x, offset_y = origin.x - outer.left, origin.y - outer.top
        proof.require(0 < full_width <= 2048 and 0 < full_height <= 1200
            and 0 <= offset_x <= full_width - width and 0 <= offset_y <= full_height - height,
            "owned modal client lies within the full capture")
        dc, bits = win.create_dc(None), C.c_void_p()
        proof.require(dc, "actual modal capture DC")
        full_size = full_width * full_height * 4
        header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, full_width, -full_height,
            1, 32, 0, full_size, 0, 0, 0, 0))
        bitmap = old = None
        try:
            bitmap = win.create_dib(dc, header, 0, C.byref(bits), None, 0)
            proof.require(bitmap and bits.value, "actual modal capture DIB")
            old = win.select_object(dc, bitmap)
            proof.require(old, "actual modal capture bitmap selection")
            C.memset(bits, 0, full_size)
            printed = bool(win.print_window(hwnd, dc, 0))
            full_raw = C.string_at(bits, full_size)
            raw = b"".join(full_raw[((offset_y + y) * full_width + offset_x) * 4:
                ((offset_y + y) * full_width + offset_x + width) * 4] for y in range(height))
            rgb = bytearray(width*height*3)
            rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
            colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
            name = "owner-dirty-" + row["stage"] + "-dialog.png"
            data = win.png_bytes(width, height, rgb)
            # Keep the one actual raster even when its paint/pixel/identity
            # check fails; a rejected PrintWindow frame is diagnostic evidence.
            captured = dict(**self.file(name, data), width=width, height=height,
                colors=len(colors), theme="native-system-dialog", capture_flags=0, stage=row["stage"],
                surface="dirty-dialog", pid=self.process.pid, hwnd=int(hwnd), capture="PrintWindow-owned-client",
                client_crop=dict(window=[full_width, full_height], offset=[offset_x, offset_y],
                    client=[width, height], api="GetWindowRect+ClientToScreen"),
                print_succeeded=printed, paint=dict(api="RedrawWindow", flags=0x0185,
                    succeeded=True, owner_ack_message=0, owner_ack_result=0))
            self.record["captures"].append(captured)
            proof.require(printed, "real owned modal PrintWindow")
            captured["guard_after"] = self.read_guard(row["stage"], hwnd, retain=False)
            proof.guard_capture(captured, row, self.process.pid, int(self.hwnd))
            proof.require(len(colors) >= 8 and colors.most_common(1)[0][1] < width*height*.99,
                          "blank actual unsaved-project dialog")
        finally:
            if old: win.select_object(dc, old)
            if bitmap: win.delete_object(bitmap)
            win.delete_dc(dc)

    def begin_guard(self, stage):
        self.action("restart-" + stage, "studio", self.panel.hwnd, "BM_CLICK", 1007)
        self.wait(lambda: self.dirty_dialog() is not None, "real ordinary unsaved-document guard")
        hwnd = self.dirty_dialog()
        row = self.read_guard(stage, hwnd)
        self.capture_guard(row)
        return hwnd

    def cancelled(self, log, dialog):
        self.action("dirty-cancel", "studio", dialog, "BM_CLICK", 2)
        self.wait(lambda: not self.ui.is_window(dialog) and bool(self.ui.enabled(self.hwnd))
            and not self.ui.find(self.process, proof.handoff.PANEL_CLASS), "actual Cancel returned to the same Studio")
        self.panel = None
        expected = proof.returned.trace_expected(self.record, self.pins, {k: dict(pid=v.pid) for k, v in self.owned_processes.items()})
        retained = None
        def acknowledged():
            nonlocal retained
            retained = acknowledged_cancel_trace(log.with_suffix(".pnowner"), expected)
            return retained is not None
        self.wait(acknowledged, "actual Cancel ACK without Commit/Apply")
        self.record["cancel_trace"] = self.file("raw/cancelled-owner.pnowner", retained)
        self.record["cancel_result"] = dict(studio_pid=self.process.pid, studio_hwnd=int(self.hwnd),
            main_enabled=bool(self.ui.enabled(self.hwnd)), dialog_destroyed=not bool(self.ui.is_window(dialog)),
            updates_destroyed=not bool(self.ui.find(self.process, proof.handoff.PANEL_CLASS)),
            studio_exit=self.process.poll(), helper_exit=self.owned_processes["helper"].poll(),
            owner_exit=self.owned_processes["setup"].poll(), native_actions=len(self.record["native_actions"]))

    def retained_note(self):
        self.call("cancelled-controls", "invoke", id="controls.cancel")
        self.snapshot("cancelled-studio", "studio")
        self.call("retained-source", "invoke", id="studio.source")
        self.snapshot("retained-source-ready", "source")
        self.call("retained-choose-note", "select", id="source.note.0.0")
        self.call("retained-edit", "invoke", id="source.action.edit")
        self.snapshot("retained-velocity", "retained-velocity64")
        self.record["retained_note_command"] = self.latest_snapshots["retained-velocity"]
        row = self.app.capture(self.output / "owner-dirty-retained-note.png", "source-note-editor")
        row.update(bytes=(self.output / row["file"]).stat().st_size, stage="retained-note", surface="source",
            pid=self.process.pid, hwnd=int(self.hwnd), capture="PrintWindow-owned-client",
            uia_command=self.record["retained_note_command"])
        self.record["captures"].append(row)
        self.call("retained-cancel-draft", "invoke", id="source.action.back")
        self.snapshot("retained-notes", "source")
        self.call("retained-leave-source", "invoke", id="source.action.back")
        self.snapshot("retained-studio", "studio")

    def run(self):
        self.bootstrap()
        self.wizard.plan(self.sources["B"])
        self.save_state("B-planned"); self.save_profile("B-planned"); self.storage("B-planned")
        self.capture("owner-dirty-plan-B.png", "B-planned", "setup")
        before = self.logs("main", "launch-installed")
        self.setup_action("launch-prepared-A", 204)
        log, helper, app = self.attach("launch-installed", before, "helper", "studio", "A")
        self.record["studio_hwnd"] = int(app.hwnd)
        self.save_state("A-owned-waiting")
        proof.require(b"PNREADY1 " not in log.read_bytes(), "ordinary accepted A invented another trial")
        self.edit_document(); self.open_updates("first"); self.observe_panel("prepared")
        self.capture("owner-dirty-prepared.png", "prepared", "updates")
        self.save_profile("prepared"); self.storage("prepared"); self.process_snapshot("prepared")
        dialog = self.begin_guard("cancel")
        self.cancelled(log, dialog)
        self.save_state("A-return-cancelled"); self.save_profile("cancelled"); self.storage("cancelled")
        self.process_snapshot("cancelled")
        self.retained_note(); self.open_updates("second"); self.observe_panel("cancelled")
        self.save_profile("before-restart"); self.storage("before-restart"); self.process_snapshot("before-restart")
        before_b = self.logs("main", "install-first")
        dialog = self.begin_guard("confirm")
        self.action("dirty-confirm", "studio", dialog, "BM_CLICK", 1)
        proof.exact(self.process.wait(timeout=15), 0, "ordinary accepted Close/drains/Commit normal exit")
        proof.exact(helper.wait(timeout=8), 0, "actual old helper exited")
        self.process_snapshot("A-exited"); self.panel = None
        log_b, helper_b, app_b = self.attach("install-first", before_b, "update_helper", "update_studio", "B")
        self.save_state("B-first-waiting"); self.save_profile("B-first-waiting"); self.storage("B-first-waiting")
        self.process_snapshot("B-live"); self.publication_times()
        self.ready("B", log_b, app_b)
        self.save_state("B-first-ready"); self.save_profile("B-first-ready")
        self.library_capture("owner-dirty-B-library.png", "B-first-ready", app_b)
        app_b.close(); proof.exact(helper_b.wait(timeout=8), 0, "ordinary B helper normal exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and self.wizard.enabled(205) and not self.wizard.enabled(203),
                         "B accepted with the old retained Plan consumed exactly once")
        self.process_snapshot("B-exited")
        self.save_state("B-accepted"); self.save_profile("B-accepted"); self.storage("B-accepted")
        self.client.finish()
        self.setup_action("close-setup", 208)
        proof.exact(self.wizard.process.wait(timeout=5), 0, "ordinary Setup normal close")
        proof.exact(self.owned_processes["setup"].wait(timeout=5), 0, "actual retained owner exit")
        self.process_snapshot("final"); self.save_state("final"); self.save_profile("final")
        self.retain(); self.final_processes()

    def final_processes(self):
        C, W = self.win.C, self.win.W
        for role in proof.ROLES:
            process = self.owned_processes[role]
            created, exited, kernel, user = (W.FILETIME() for _ in range(4))
            proof.require(self.process_times(process.handle, C.byref(created), C.byref(exited), C.byref(kernel), C.byref(user)), "actual retained process times")
            stamp = lambda value: value.dwLowDateTime | (value.dwHighDateTime << 32)
            self.record["processes"].append(dict(role=role, pid=process.pid, handle_pid=int(self.ui.process_id(process.handle)),
                image_path=str(process.image), image_sha256=proof.digest(process.image.read_bytes()),
                created_100ns=stamp(created), exited_100ns=stamp(exited), exit_code=process.poll()))

    def retain(self):
        # Publication and envelope validation are the same established contract
        # as ReturnProof; only this route's exact command/trace counts differ.
        slots = {}
        for slot in "AB":
            package = self.packages[slot]
            actual = proof.common.retained_files(self.root / "releases" / package.sha256, package.files, package.schema)
            payloads = [dict(path=name, **self.file("retained/" + slot + "/" + name, actual[name]))
                        for name in sorted(proof.common.payload_order(package.files, package.schema))]
            source = self.root / "packages" / package.sha256 / "portable.zip"
            proof.exact(source.read_bytes(), package.raw, "actual retained original Portable")
            envelope = [dict(path="portable.zip", **self.record["inputs"][slot])]
            for suffix in (".key", ".pnup4", ".sig"):
                raw = Path(str(source) + suffix).read_bytes()
                proof.exact(raw, Path(str(self.sources[slot]) + suffix).read_bytes(), "actual original signed envelope")
                envelope.append(dict(path="portable.zip" + suffix, **self.file("retained/envelope-" + slot + "/portable.zip" + suffix, raw)))
            slots[slot] = dict(payloads=payloads, envelope=envelope)
        paths = sorted((self.root / "logs").iterdir())
        proof.exact([p.name for p in paths], sorted((*proof.LOG_NAMES, *proof.TRACE_NAMES)), "exact ordinary command/trace inventory")
        logs, traces = [], []
        for path in paths:
            raw = proof.contract.bounded_file(path, 65536)
            row = dict(path=path.name, **self.file("logs/" + path.name, raw))
            (traces if path.suffix == ".pnowner" else logs).append(row)
        self.record["retained"] = dict(intent=self.file("roots/setup.intent", (self.root / "setup.intent").read_bytes()),
            identity=self.file("roots/setup.identity", (self.root / "setup.identity").read_bytes()),
            launcher=self.file("roots/Pianino_Studio_Setup.exe", (self.root / "Pianino_Studio_Setup.exe").read_bytes()),
            release_directories=sorted(p.name for p in (self.root / "releases").iterdir()),
            package_directories=sorted(p.name for p in (self.root / "packages").iterdir()), slots=slots, logs=logs, traces=traces)

    def failure_evidence(self):
        self.record["waiting_for"] = self.waiting_for
        try:
            if self.process is not None and self.process.poll() is None and self.hwnd:
                self.record["failure_window"] = self.actual_window(self.hwnd, self.process)
                if self.panel is not None and self.ui.is_window(self.panel.hwnd):
                    self.record["failure_panel"] = self.panel.read()
            if self.wizard is not None and self.wizard.process.poll() is None:
                self.record["failure_setup"] = self.setup_window()
        except Exception as error:
            self.record["failure_readback_error"] = str(error)
        self.record["failure_logs"] = [dict(path=path.name, **self.file("failure-logs/" + path.name,
            proof.contract.bounded_file(path, 65536))) for path in sorted((self.root / "logs").glob("*"))
            if path.is_file() and not path.is_symlink()]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "a-zip", "b-zip", "artifact-a", "artifact-b", "signatures", "internal", "helpers", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args(); proof.common.identity(args.commit, 40)
    trial = DirtyProof(args)
    error = None
    try:
        trial.run(); trial.record["passed"] = True
        trial.record["readback"] = proof.verify_document(trial.output, trial.record, args.commit)
    except BaseException as caught:
        error = caught; trial.record.update(passed=False, failure=str(caught))
        try: trial.failure_evidence()
        except BaseException as nested: trial.record["failure_retention_error"] = str(nested)
    finally:
        if trial.cleanup(): trial.record["passed"] = False
        native.write_json(trial.output / "rust-owner-dirty-native.json", trial.record)
    if error is not None: raise error
    proof.require(trial.record["passed"], "ordinary cleanup failed")
    print(json.dumps(trial.record["readback"], ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
