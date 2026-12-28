#!/usr/bin/env python3
"""Native library export/import and exact-audio relink, without physical IO.

Usage: python -B acapella_transfer_window.py EXE BANK MIDI OUTPUTDIR COMMIT
Four owned --ci processes use two isolated libraries. Environment paths replace
only the OS picker; preview, Apply, validation and saving use ordinary GUI code.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time

from accessibility_receipt import parse_json, tree
from accessibility_window import Client
from browser_receipt import require
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from midi_import_settings_window import queued_main_click
from acapella_transfer_receipt import (FILES, FRAMES, PENDING, PENDING_ENTRY, PRACTICE, ROOT, SCHEMA,
                                      SOUND, SOURCE_FILES, STATUS, SUBDIR, binding, index_song,
                                      profile_bytes, verify, wav_bytes)


def source_index(path, digest):
    body = b"PNMUSIC1" + struct.pack("<QIIQB", 42, 1, 0, 41, 0) + digest
    for value in ("Portable vocal transfer", str(path)):
        text = value.encode("utf-8")
        body += struct.pack("<I", len(text)) + text
    return body + sha256(body).digest()


def source_binding(path, song_digest, audio):
    text = str(path).encode("utf-8")
    body = (b"PNVOCAL1" + struct.pack("<Q", 41) + song_digest
            + struct.pack("<Q", len(audio)) + sha256(audio).digest()
            + struct.pack("<BqBI", 43, -1327, 3, len(text)) + text)
    return body + sha256(body).digest()


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR
        require(not self.output.exists(), "acapella transfer output exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.ui, self.process, self.hwnd = Win32(), None, None
        self.client, self.bound_status = None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            passed=False, clean_exits=0, source_files=[], observations=[], captures=[], files=[],
            protected=[], processes=[], process_exits=[], audio_paths={}, commands=[], pointers=[])
        main = parse_json((parent / "window-check.json").read_bytes())
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(main[key] == self.evidence[key], f"main/transfer proof {key} differs")
        for name in SOURCE_FILES:
            data = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
            require(data == pinned, f"uncommitted transfer source: {name}")
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def launch(self, work, export, imported=None, vocal=None):
        self.work = work
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), PIANINO_LIBRARY_DIR=str(work / "Music"),
            PIANINO_OFFLINE_METADATA="1", PIANINO_BUNDLE_FULL=str(export),
            PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        if imported is not None:
            env["PIANINO_BUNDLE_IMPORT"] = str(imported)
        if vocal is not None:
            env["PIANINO_P09_VOCAL"] = str(vocal)
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(self.midi)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "transfer window creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned transfer window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690),
                  "transfer document startup", 20)
        self.resize()
        self.evidence["processes"].append(self.process.pid)
        self.bound_status = None

    def observe(self, step, practice=None, sound=None):
        practice, sound = practice or {}, sound or {}
        self.wait(lambda: all(self.metric(k) == v for k, v in practice.items())
                  and all(self.sound(k) == v for k, v in sound.items()), step, 20,
                  expected=dict(practice=practice, sound=sound))
        p = {str(k): self.metric(k) for k in PRACTICE}
        s = {str(k): self.sound(k) for k in SOUND}
        require(p["0"] == p["43"] == 0 and s["141"] in (-1, 0), "transfer started playback or a live session")
        status_command = None
        if step in STATUS:
            if self.client is None:
                self.client = Client(self.output, self.evidence)
            if self.bound_status is None:
                require(self.ui.find(self.process, MAIN_CLASS) == [self.hwnd], "status read escaped the owned window")
                self.client.call("bind_status_" + str(len(self.evidence["processes"])), "bind",
                                 hwnd=int(self.hwnd), pid=self.process.pid)
                self.bound_status = self.process.pid
            response = self.client.call(step + "_status", "snapshot")
            nodes = tree(response["result"], self.process.pid)
            require(nodes.get("screen.status", {}).get("name") == STATUS[step], "exposed P09 instruction differs: " + step)
            status_command = len(self.evidence["commands"])
        self.evidence["observations"].append(dict(step=step, pid=self.process.pid, practice=p, sound=s,
                                                status_command=status_command))

    def failure_state(self):
        state = dict(step=self.waiting_for, expected=self.expected,
                     child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(practice={str(k): self.metric(k) for k in PRACTICE},
                             sound={str(k): self.sound(k) for k in SOUND})
            except Exception as error:
                state["readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def close(self):
        pid = self.process.pid
        super().close()
        self.evidence["process_exits"].append(dict(pid=pid, code=0))

    def retain(self, path, name):
        require(not (self.output / name).exists(), "duplicate transfer retained file")
        super().retain(path, name)

    def protected(self, step, expected):
        hashes = {key: sha256(path.read_bytes()).hexdigest() for key, path in self.protected_paths.items()}
        current = sha256(self.target_record.read_bytes()).hexdigest() if self.target_record.exists() else None
        require(hashes == self.protected_hashes and not self.source_audio.exists()
                and current == expected, "transfer changed protected bytes: " + step)
        self.evidence["protected"].append(dict(step=step, hashes=hashes,
            source_audio_absent=not self.source_audio.exists(), target_binding=current))

    def library(self):
        queued_main_click(self, "library")
        self.wait(lambda: self.metric(190) == 1 and self.metric(198) == 0, "transfer library")

    def archive(self, importing):
        self.click(615, 32)
        self.wait(lambda: self.metric(250) == 1, "transfer archive panel")
        self.click(550 if importing else 340, 94)
        self.wait(lambda: self.metric(251) == 2, "transfer checked preview", 20)

    def apply(self):
        self.click(742, 472)
        self.wait(lambda: self.metric(251) == 4, "transfer publication", 20)

    def back_to_library(self):
        self.click(100, 472)
        self.wait(lambda: self.metric(250) == 0 and self.metric(190) == 1, "transfer back to library")

    def p09(self):
        self.click(230, 170)
        self.key(13)
        self.wait(lambda: self.metric(190) == 0 and not self.metric(690), "open imported library song", 20)
        self.key(0x78)
        self.wait(lambda: self.sound(100) == 1 and self.sound(101) == 1, "P09 preparation", 20)
        self.click(370, 32)
        self.wait(lambda: self.sound(129) == 0, "P09 transferred attachment")

    def reopen_pending(self, step, pending):
        # Each refusal needs its own observed 0 -> 1 error transition. A stale
        # error must not let a disabled or unhandled click count as a refusal.
        self.key(27)
        self.wait(lambda: self.sound(129) == -1, "close P09 before independent refusal")
        self.click(370, 32)
        self.observe(step, sound=PENDING_ENTRY)
        require(self.target_record.read_bytes() == pending, "reopening changed pending attachment")

    def run(self, work):
        source, target = work / "Source", work / "Target"
        for directory in (source / "Music/P09/vocals.v1", target / "Music/P09", source / "Audio",
                          target / "Wrong", target / "Matching"):
            directory.mkdir(parents=True)
        music = self.midi.read_bytes()
        midi_hash = sha256(music).digest()
        source_midi = source / "input.mid"
        source_midi.write_bytes(music)
        self.source_audio = source / "Audio/portable-vocal.wav"
        wrong, matching = target / "Wrong/portable-vocal.wav", target / "Matching/portable-vocal.wav"
        self.source_audio.write_bytes(wav_bytes())
        wrong.write_bytes(wav_bytes(True))
        matching.write_bytes(wav_bytes())
        self.evidence["audio_paths"] = dict(source=str(self.source_audio), wrong=str(wrong), matching=str(matching))
        source_idx = source / "Music/music.pnlib"
        source_idx.write_bytes(source_index(source_midi, midi_hash))
        source_record = source / f"Music/P09/vocals.v1/{41:016x}-{midi_hash.hex()}.pnv"
        source_record.write_bytes(source_binding(self.source_audio, midi_hash, wav_bytes()))
        self.target_record = target / f"Music/P09/vocals.v1/{1:016x}-{midi_hash.hex()}.pnv"
        source_profile, target_profile = source / "Music/P09/acapella.v1", target / "Music/P09/acapella.v1"
        source_profile.write_bytes(profile_bytes(True))
        target_profile.write_bytes(profile_bytes(False))
        self.protected_paths = dict(source_index=source_idx, source_midi=source_midi,
            source_binding=source_record, source_profile=source_profile, target_profile=target_profile,
            matching_audio=matching, wrong_audio=wrong)
        self.protected_hashes = {key: sha256(path.read_bytes()).hexdigest() for key, path in self.protected_paths.items()}
        for path, name in ((source_idx, FILES[0]), (source_record, FILES[1]), (source_profile, FILES[2]),
                           (target_profile, FILES[3]), (self.source_audio, FILES[4]), (wrong, FILES[5])):
            self.retain(path, name)
        self.source_audio.unlink()  # This proof removes only its own synthetic file.
        exported, pending_export, final_export = work / "source.pianino.zip", work / "pending.pianino.zip", work / "final.pianino.zip"

        self.launch(source, exported)
        self.library()
        self.observe("source_library", {190:1, 191:1, 198:0})
        self.archive(False)
        self.observe("source_export_preview", {250:1, 251:2, 252:1, 253:0, 260:0, 287:0})
        self.capture(FRAMES[0])
        require(not exported.exists(), "preview wrote an export")
        self.apply()
        self.observe("source_export_done", {251:4, 287:0})
        self.retain(exported, FILES[6])
        self.protected("source_export", None)
        self.close()

        self.launch(target, pending_export, exported, wrong)
        self.library()
        self.archive(True)
        self.observe("target_import_preview", {251:2, 252:1, 254:1, 255:0, 287:0})
        self.protected("target_preview", None)
        self.apply()
        self.observe("target_import_done", {251:4, 191:1, 287:0})
        pending = self.target_record.read_bytes()
        pending_hash = sha256(pending).hexdigest()
        require(binding(pending)["schema"] == "PNVOCAL2" and binding(pending)["id"] == 1, "import did not remap pending attachment")
        self.retain(target / "Music/music.pnlib", FILES[7])
        self.retain(self.target_record, FILES[8])
        self.protected("target_import", pending_hash)
        self.back_to_library()
        self.archive(False)
        self.apply()
        self.observe("pending_reexport_done", {251:4, 252:1, 287:0})
        self.retain(pending_export, FILES[9])
        self.protected("pending_export", pending_hash)
        self.back_to_library()
        self.p09()
        self.observe("pending_open", {190:0}, PENDING_ENTRY)
        self.capture(FRAMES[1])
        self.click(230, 389)
        self.observe("pending_saved_track", sound=PENDING)
        self.click(650, 389)
        self.observe("pending_saved_profile", sound=PENDING)
        require(self.target_record.read_bytes() == pending and target_profile.read_bytes() == profile_bytes(False),
                "saving unchanged pending metadata changed the binding/profile")
        self.click(362, 341)  # Saved vocal catalog must omit unresolved records.
        self.observe("pending_catalog_empty", sound={129:3, 130:1, 138:0, 140:0, 141:0, 145:0})
        self.key(27)
        self.observe("pending_catalog_return", sound=PENDING_ENTRY)
        self.click(580, 32)
        self.wait(lambda: self.sound(129) == 1, "P09 pending calibration page")
        self.key(27)
        self.observe("pending_calibration_return", sound=PENDING_ENTRY)
        self.click(750, 32)
        self.wait(lambda: self.sound(129) == 2, "P09 pending performance page")
        self.key(27)
        self.observe("pending_live_return", sound=PENDING_ENTRY)
        self.click(510, 341)
        self.observe("pending_analysis_refused", sound={**PENDING, 142:1})
        self.protected("pending_analysis", pending_hash)
        self.reopen_pending("wrong_attach_ready", pending)
        self.click(180, 149)
        self.observe("wrong_attach_refused", sound={**PENDING, 142:1})
        self.protected("wrong_attach", pending_hash)
        self.capture(FRAMES[2])
        self.reopen_pending("wrong_relocate_ready", pending)
        self.click(282, 149)  # Exact Layout::acapella_buttons centre at 880 px.
        self.observe("wrong_relocate_refused", sound={**PENDING, 142:1})
        self.protected("wrong_relocate", pending_hash)
        self.close()

        self.launch(target, final_export, exported, matching)
        self.library()
        self.p09()
        self.observe("pending_restart", {190:0}, PENDING_ENTRY)
        self.click(282, 149)
        self.observe("correct_relocate_unsaved", sound={**PENDING, 131:4410, 138:1})
        self.protected("relink_unsaved", pending_hash)
        self.click(230, 389)
        self.observe("correct_relocate_saved", sound={**PENDING, 131:4410})
        linked_hash = sha256(self.target_record.read_bytes()).hexdigest()
        require(binding(self.target_record.read_bytes())["schema"] == "PNVOCAL1", "explicit save did not resolve attachment")
        self.retain(self.target_record, FILES[10])
        self.protected("relink_saved", linked_hash)
        self.capture(FRAMES[3])
        self.close()

        self.launch(target, final_export, exported, matching)
        self.library()
        self.p09()
        self.observe("resolved_restart", {190:0}, {**PENDING, 147:0x921})
        self.retain(self.target_record, FILES[11])
        self.protected("restart", linked_hash)
        self.key(27)
        self.wait(lambda: self.sound(129) == -1, "close P09 settings")
        self.key(27)
        self.wait(lambda: self.sound(100) == 0, "close P09 preparation")
        self.library()
        self.archive(True)
        self.observe("local_reimport_preview", {251:2, 252:1, 254:0, 255:1, 287:0})
        self.apply()
        self.observe("local_reimport_done", {251:4, 191:1, 287:0})
        self.retain(self.target_record, FILES[12])
        self.retain(target_profile, FILES[13])
        self.protected("reimport", linked_hash)
        self.back_to_library()
        self.archive(False)
        self.apply()
        self.observe("final_reexport_done", {251:4, 252:1, 287:0})
        self.retain(final_export, FILES[14])
        row = index_song((target / "Music/music.pnlib").read_bytes())
        imported_midi = target / "Music" / row["path"]
        self.retain(imported_midi, FILES[15])
        self.protected("final_export", linked_hash)
        self.close()
        self.client.finish()
        self.client = None
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    work = tempfile.TemporaryDirectory(prefix="pianino-acapella-transfer-")
    try:
        proof.run(Path(work.name))
    except BaseException as error:
        proof.evidence["failure"] = f"{type(error).__name__}: {error}"
        proof.evidence["failure_state"] = proof.failure_state()
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            proof.process.kill()
            proof.process.wait(timeout=10)
        if proof.client is not None:
            proof.client.cleanup()
        proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        work.cleanup()
    verify(proof.output / "check.json", proof.exe, args.commit)


if __name__ == "__main__":
    main()
