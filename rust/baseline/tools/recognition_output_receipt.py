#!/usr/bin/env python3
"""Independent readback of the bounded Dettato dual-output native proof.

This module never runs a PE, loads a model, or synthesizes native observations.
Small SMF goldens below are decoder test inputs and exact writer-fixture pins.
The Windows proof consumes queues produced by the real cfg(test) Rust writer.
"""
import argparse
import base64
import copy
from collections import Counter
import json
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import struct
import subprocess
import tempfile

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import ROOT, digest, origin, sources as appearance_sources
from browser_receipt import png_pixels
from draft_transfer_inputs import inventory as font_inventory
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply

SCHEMA = "pianino.recognition-output.native.v1"
SUBDIR = "recognition-output"
CLASS = "Pianino.Neon.Recognition.M1"
MAIN_CLASS = "Pianino.Neon.Preview.M1"
TEST = "plan::recognition_queue::tests::dual_result::publish_native_fixture"
JOB = "00000000000000000000000000000088"
ATTEMPT = "jobs/" + JOB + "/attempts/00000001/"
INPUT_SHA = "cfc6b206e99b298a229480f020e61d2b22a791e08a840fdd40ef62d8bd78b155"
MODEL_SHA = "c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605"
JOB_SHA = "ccecf3589f60e05fc8f140f0500f78c868e814b48d44ebaa65aef3d1087606cf"
FULL_SHA = "560e1d46ac5882c226b9c29101faf3c7a25e89be2f7f5c79284a5a24d1b5e4d9"
PIANO_SHA = "f0845cb5be53f80bfec1bbf178c7334a1a765f414378e0c78696bc4f1998c53c"
OUTCOME_SHA = "415c04e9e7e08e553a188c3ab447c4ceda946ec259deb4c62594d5d110fa8f62"
DRUMS_SHA = "e323fa76fa784b512c5b20effb52bda7be132a686374a22e000093187e7461d6"
DRUMS_OUTCOME_SHA = "670a86073c29bf5a132aa5620aa20147f1b0d3048d96928fd47bd25b96a362df"
STEM = JOB + "-1-" + FULL_SHA
CONTROL_IDS = tuple(range(101, 131)) + tuple(range(201, 209))
ENGINE_HELP = 202
# Control 202 deliberately changed from a passive label to a native,
# keyboard-accessible guidance button. Every other role stays exact.
CHILD_CLASSES = {
    **dict.fromkeys((101, 104, 105, 115, 125, 126), "edit"),
    108: "listbox",
    **dict.fromkeys((117, 118, 119, 201, 203, 204, 205, 206, 207, 208), "static"),
    **dict.fromkeys((102, 103, 106, 107, 109, 110, 111, 112, 113, 114, 116, 120, 121,
                     122, 123, 124, 127, 128, 129, 130, ENGINE_HELP), "button"),
}
GUIDANCE_DETTATO = ("Корень очереди · Dettato (эксп.): несколько инструментов; "
                    "партии приблизительны. · Как выбрать?")
GUIDANCE_UNCONFIRMED = "Корень очереди: отдельная папка · Как выбрать движок?"
METRICS = (0, 42, 43, 70, 315, 690, 691, 692, 695, 697)
FALSE_FLAGS = ("inference", "models_loaded", "physical_input", "physical_sound", "physical_game",
               "ordinary_unsaved_guard", "full_corpus", "production_acceptance", "portable_built")
MULTI_NOTICE = ("Для Студии: проекция для фортепиано · 17 нот · объединено унисонов: 2. "
                "Полный MIDI сохранён отдельно.")
DRUMS_NOTICE = "В результате только ударные. Полный MIDI доступен для экспорта; партии для клавиш нет."
CORRUPT_NOTICE = "Стенд переключения: Очередь или попытка распознавания неполна, повреждена или изменена."
STALE_NOTICE = "Стенд переключения: Квитанция результата изменилась; повторите проверку."
EXPORTED_NOTICE = "Экспорт проверен. MIDI сохранён, воспроизведение не запущено."
OPENED_NOTICE = ("MIDI передан. Звук запускается отдельно. Для продолжения сеанса:\n"
                 "«Моя музыка» → «Действия…» → «Из студии…» → «Подтвердить».")
CONNECTED_NOTICE = "Очередь обновлена. Автозапуск выключен."
STAGES = ("multi_connected", "multi_verified", "multi_exported", "first_open", "second_open",
          "corrupt_connected", "corrupt_verified", "corrupt_refused", "stale_connected",
          "stale_verified", "stale_refused", "drums_connected", "drums_verified", "drums_exported")
FRAMES = ("multi_verified", "second_open", "corrupt_refused", "stale_refused", "drums_verified")
ACTIONS = ((101, "Multiport"), (102, None), (114, None), (115, "Multiport"), (116, None),
           (124, None), (124, None), (101, "Corrupt"), (102, None), (114, None), (124, None),
           (101, "Stale"), (102, None), (114, None), (124, None), (101, "Drums"),
           (102, None), (114, None), (115, "Drums"), (116, None))
STAGE_ACTIONS = (2, 3, 5, 6, 7, 9, 10, 11, 13, 14, 15, 17, 18, 20)
STAGE_NOTICE = (CONNECTED_NOTICE, MULTI_NOTICE, EXPORTED_NOTICE, OPENED_NOTICE, OPENED_NOTICE,
                CONNECTED_NOTICE, MULTI_NOTICE, CORRUPT_NOTICE, CONNECTED_NOTICE, MULTI_NOTICE,
                STALE_NOTICE, CONNECTED_NOTICE, DRUMS_NOTICE, EXPORTED_NOTICE)
# Filled with the exact bounded writer fixtures, never a native evidence file.
GOLDEN_MIDI = {
    "full": "TVRoZAAAAAYAAQASEsBNVHJrAAAADQD/UQMHoSCBlgD/LwBNVHJrAAAALgD/AwxJbnN0cnVtZW50IDEA/yEBAADAAACQPFADkDxcBIA8AAiAPACBlXH/LwBNVHJrAAAAJgD/AwxJbnN0cnVtZW50IDIA/yEBAADBAQqRPVEHgT0AgZVv/y8ATVRyawAAACYA/wMMSW5zdHJ1bWVudCAzAP8hAQAAwgIUkj5SB4I+AIGVZf8vAE1UcmsAAAAmAP8DDEluc3RydW1lbnQgNAD/IQEAAMMDHpM/UweDPwCBlVv/LwBNVHJrAAAAJgD/AwxJbnN0cnVtZW50IDUA/yEBAADEBCiUQFQHhEAAgZVR/y8ATVRyawAAACYA/wMMSW5zdHJ1bWVudCA2AP8hAQAAxQUylUFVB4VBAIGVR/8vAE1UcmsAAAAmAP8DDEluc3RydW1lbnQgNwD/IQEAAMYGPJZCVgeGQgCBlT3/LwBNVHJrAAAAJgD/AwxJbnN0cnVtZW50IDgA/yEBAADHB0aXQ1cHh0MAgZUz/y8ATVRyawAAAC4A/wMMSW5zdHJ1bWVudCA5AP8hAQAAyAgVmDwVB4g8ADSYRFgHiEQAgZUp/y8ATVRyawAAACcA/wMNSW5zdHJ1bWVudCAxMAD/IQEAAMoJWppFWQeKRQCBlR//LwBNVHJrAAAAJwD/Aw1JbnN0cnVtZW50IDExAP8hAQAAywpkm0ZaB4tGAIGVFf8vAE1UcmsAAAAnAP8DDUluc3RydW1lbnQgMTIA/yEBAADMC26cR1sHjEcAgZUL/y8ATVRyawAAACcA/wMNSW5zdHJ1bWVudCAxMwD/IQEAAM0MeJ1IXAeNSACBlQH/LwBNVHJrAAAAKAD/Aw1JbnN0cnVtZW50IDE0AP8hAQAAzg2BAp5JXQeOSQCBlHf/LwBNVHJrAAAAKAD/Aw1JbnN0cnVtZW50IDE1AP8hAQAAzw6BDJ9KXgePSgCBlG3/LwBNVHJrAAAAMAD/Aw1JbnN0cnVtZW50IDE2AP8hAQEAwA8OkDxpB4A8AIEBkEtfB4BLAIGUY/8vAE1UcmsAAAAtAP8DDtCj0LTQsNGA0L3Ri9C1AP8hAQAAmSZRD4kmAACZJloFiSYAgZVs/y8A",
    "piano": "TVRoZAAAAAYAAQACEsBNVHJrAAAADQD/UQMHoSCBlgD/LwBNVHJrAAAAnwD/AwVQaWFubwD/IQEAAMAAAJA8aQqQPVEHgD0AA5A+UgGAPAAAkDwVBoA+AAGAPAACkD9TB4A/AAOQQFQHgEAAA5BBVQeAQQADkEJWB4BCAAOQQ1cHgEMAA5BEWAeARAADkEVZB4BFAAOQRloHgEYAA5BHWweARwADkEhcB4BIAAOQSV0HgEkAA5BKXgeASgADkEtfB4BLAIGUY/8vAA==",
    "drums": "TVRoZAAAAAYAAQACEsBNVHJrAAAADQD/UQMHoSCBlgD/LwBNVHJrAAAALQD/Aw7Qo9C00LDRgNC90YvQtQD/IQEAAJkmUQ+JJgAAmSZaBYkmAIGVbP8vAA=="
}


def sources():
    extra = ["rust/baseline/tools/recognition_output_window.py",
             "rust/baseline/tools/recognition_output_receipt.py",
             "rust/baseline/tools/recognition_window.py", "rust/baseline/tools/midi_output_receipt.py",
             ".github/workflows/pianino-recognition-output-focused.yml",
             ".github/workflows/pianino-c35-recognition-output-role-focused.yml",
             "rust/baseline/tools/recognition_output_c35_readback.py",
             "rust/baseline/tools/recognition_manual_guidance_window.py",
             "Release3187/native.py", "Release3187Package/rust_contract.py",
             "rust/Cargo.toml", "rust/Cargo.lock", "rust/rust-toolchain.toml", "rust/.cargo/config.toml"]
    extra += [name for name in ("rust/baseline/tools/recognition_output_retained_c35.py",
        ".github/workflows/pianino-c35-retained-dual-output.yml") if (ROOT / name).is_file()]
    extra += [p.relative_to(ROOT).as_posix() for p in (ROOT / "rust/crates").rglob("Cargo.toml")]
    extra += [p.relative_to(ROOT).as_posix() for p in (ROOT / "rust/vendor").rglob("*")
              if p.is_file() and p.suffix in (".rs", ".toml")]
    # A neighbouring agent may have untracked Rust drafts in the shared local
    # checkout. They are not inputs to a commit-frozen CI build. The three
    # explicit proof files above remain present before their own publication.
    tracked = set(subprocess.check_output(["git", "ls-files", "--cached", "-z", "--",
                                          "rust/crates", "rust/vendor"], cwd=ROOT).decode().split("\0"))
    names = set(appearance_sources()) | set(extra)
    return tuple(sorted(name for name in names if not name.startswith(("rust/crates/", "rust/vendor/"))
                        or name in tracked))


def safe_name(name):
    require(isinstance(name, str) and name and len(name) <= 512 and "\\" not in name and ":" not in name,
            "recognition retained path syntax")
    p = PurePosixPath(name)
    require(not p.is_absolute() and p.as_posix() == name and all(v not in (".", "..") for v in p.parts),
            "recognition retained path traversal")
    return p


def checked(root, row, maximum=16 * 1024 * 1024):
    name = safe_name(row.get("file"))
    path = root.joinpath(*name.parts)
    require(all(not root.joinpath(*name.parts[:i]).is_symlink() for i in range(1, len(name.parts) + 1))
            and path.is_file() and path.stat().st_size <= maximum, "recognition retained file type/bound")
    raw = path.read_bytes()
    require(len(raw) == row.get("bytes") and digest(raw) == row.get("sha256"), "recognition retained bytes changed")
    return raw


def row(name, raw):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def tree_bytes(root):
    require(root.is_dir() and not root.is_symlink(), "recognition fixture tree absent")
    values = {}
    paths = sorted(root.rglob("*"))
    require(len(paths) <= 256, "recognition bounded tree inventory")
    for path in paths:
        require(not path.is_symlink(), "recognition linked fixture")
        name = path.relative_to(root).as_posix()
        safe_name(name)
        if path.is_file():
            require(path.stat().st_size <= 1024 * 1024, "recognition fixture member too large")
            values[name] = path.read_bytes()
        else:
            require(path.is_dir(), "recognition special fixture member")
    require(sum(map(len, values.values())) <= 4 * 1024 * 1024, "recognition total fixture bound")
    expected_dirs = {str(p) for n in values for p in PurePosixPath(n).parents if str(p) != "."}
    require({p.relative_to(root).as_posix() for p in paths if p.is_dir()} == expected_dirs,
            "recognition unexpected empty directory")
    return values


def inventory(values):
    return [row(name, values[name]) for name in sorted(values)]


def midi(raw):
    """Small independent bounded SMF reader: ports, programs, notes and tempo."""
    require(14 <= len(raw) <= 4096 and raw[:8] == b"MThd\0\0\0\6", "SMF bounded header")
    form, tracks, ppq = struct.unpack_from(">HHH", raw, 8)
    require(form == 1 and 1 <= tracks <= 32 and 0 < ppq < 32768, "SMF format/track/division")
    at, notes, ends, tempos = 14, [], [], []
    for track in range(tracks):
        require(raw[at:at + 4] == b"MTrk" and at + 8 <= len(raw), "SMF track chunk")
        size = struct.unpack_from(">I", raw, at + 4)[0]
        at += 8
        end, tick, port, running, ended = at + size, 0, 0, None, False
        require(end <= len(raw), "SMF truncated track")
        programs, active, events = [0] * 16, {}, 0

        def vlq():
            nonlocal at
            value = 0
            for _ in range(4):
                require(at < end, "SMF truncated VLQ")
                byte = raw[at]
                at += 1
                value = (value << 7) | (byte & 127)
                if byte < 128:
                    return value
            raise ValueError("SMF oversized VLQ")

        while at < end:
            tick += vlq()
            events += 1
            require(tick <= 1_000_000 and events <= 256 and at < end and not ended, "SMF event bound")
            status = raw[at]
            if status < 128:
                require(running is not None, "SMF missing running status")
                status = running
            else:
                at += 1
            if status == 255:
                running = None
                require(at < end, "SMF truncated meta")
                kind = raw[at]
                at += 1
                size = vlq()
                require(at + size <= end, "SMF meta length")
                body = raw[at:at + size]
                at += size
                if kind == 0x21:
                    require(size == 1 and not active, "SMF port metadata")
                    port = body[0]
                elif kind == 0x51:
                    require(size == 3, "SMF tempo length")
                    tempos.append((tick, int.from_bytes(body, "big")))
                elif kind == 0x2f:
                    require(size == 0 and at == end and not active, "SMF premature end or stuck notes")
                    ended = True
                continue
            require(0x80 <= status <= 0xef, "SMF unsupported system event")
            running = status
            kind, channel = status >> 4, status & 15
            count = 1 if kind in (12, 13) else 2
            require(at + count <= end and all(x < 128 for x in raw[at:at + count]), "SMF channel data")
            data = raw[at:at + count]
            at += count
            if kind == 12:
                programs[channel] = data[0]
            elif kind == 9 and data[1]:
                active.setdefault((port, channel, data[0]), []).append((tick, data[1], programs[channel]))
            elif kind == 8 or kind == 9:
                key = (port, channel, data[0])
                require(key in active and active[key], "SMF unmatched note release")
                start, velocity, program = active[key].pop(0)
                if not active[key]:
                    del active[key]
                require(tick > start, "SMF zero/negative note")
                notes.append((port, channel, program, data[0], start, tick, velocity))
        require(ended, "SMF missing end event")
        ends.append(tick)
    require(at == len(raw), "SMF trailing bytes")
    return dict(format=form, tracks=tracks, ppq=ppq, notes=sorted(notes), ends=ends, tempos=tempos)


def outcome(raw):
    require(len(raw) <= 4096, "OUTCOME2 size")
    lines = raw.decode("ascii").splitlines(keepends=True)
    keys = ("job.sha256", "attempt", "status", "samples", "notes", "result.bytes", "result.sha256",
            "studio.mode", "melodic.notes", "studio.merged-unisons", "studio.notes", "studio.bytes", "studio.sha256")
    require(lines and lines[0] == "PIANINO-RECOGNITION-OUTCOME-2\n" and len(lines) == len(keys) + 1,
            "OUTCOME2 exact header/fields")
    result = {}
    for key, line in zip(keys, lines[1:]):
        require(line.startswith(key + "=") and line.endswith("\n") and "\r" not in line,
                "OUTCOME2 ordered canonical field")
        result[key] = line[len(key) + 1:-1]
    require(result["job.sha256"] == JOB_SHA and result["attempt"] == "1"
            and result["status"] == "ready" and result["samples"] == "88200", "OUTCOME2 job/attempt/source binding")
    for key in ("notes", "result.bytes", "melodic.notes", "studio.merged-unisons", "studio.notes", "studio.bytes"):
        require(re.fullmatch(r"0|[1-9][0-9]{0,5}", result[key]), "OUTCOME2 canonical numeric field")
        result[key] = int(result[key])
    for key in ("result.sha256", "studio.sha256"):
        require(re.fullmatch(r"[0-9a-f]{64}", result[key]), "OUTCOME2 hash syntax")
    return result


def canonical():
    full, piano, drums = (base64.b64decode(GOLDEN_MIDI[k], validate=True) for k in ("full", "piano", "drums"))
    require([(len(v), digest(v)) for v in (full, piano, drums)] ==
            [(858, FULL_SHA), (202, PIANO_SHA), (88, DRUMS_SHA)], "fixture MIDI pins")
    wav = (b"RIFF" + struct.pack("<I", 176436) + b"WAVEfmt "
           + struct.pack("<IHHIIHH", 16, 1, 1, 44100, 88200, 2, 16)
           + b"data" + struct.pack("<I", 176400) + bytes(176400))
    require(len(wav) == 176444 and digest(wav) == INPUT_SHA, "synthetic source pin")
    job = (f"PIANINO-RECOGNITION-JOB-1\nid={JOB}\ninput.bytes=176444\ninput.sha256={INPUT_SHA}\n"
           f"engine=dettato-native\nmodel.sha256={MODEL_SHA}\nselection=whole-wav\n").encode()
    require(digest(job) == JOB_SHA, "fixture job pin")
    values = {"synthetic-silence.wav": wav,
              "native-fixture.manifest": ("PIANINO-DUAL-RESULT-FIXTURE-1\ninference=none\n"
                  "producer=cfg-test-writer-queue\nsource.bytes=176444\nsource.sha256=" + INPUT_SHA + "\n").encode()}
    for name, data, count, mode, melodic, merged, selected in (
            ("Multiport", full, 21, "projection", 19, 2, piano),
            ("Drums", drums, 2, "unavailable-drums", 0, 0, b"")):
        prefix = name + "/"
        result = (f"PIANINO-RECOGNITION-OUTCOME-2\njob.sha256={JOB_SHA}\nattempt=1\nstatus=ready\n"
                  f"samples=88200\nnotes={count}\nresult.bytes={len(data)}\nresult.sha256={digest(data)}\n"
                  f"studio.mode={mode}\nmelodic.notes={melodic}\nstudio.merged-unisons={merged}\n"
                  f"studio.notes={melodic - merged}\nstudio.bytes={len(selected)}\n"
                  f"studio.sha256={digest(selected) if selected else '0' * 64}\n").encode()
        require(digest(result) == (OUTCOME_SHA if name == "Multiport" else DRUMS_OUTCOME_SHA), "fixture outcome pin")
        values.update({prefix + "recognition-queue.manifest": b"PIANINO-RECOGNITION-QUEUE-1\nengine=dettato-native\nsource=local-wav\nstartup=manual\n",
                       prefix + "queue.lock": b"PIANINO-RECOGNITION-QUEUE-LOCK-1\n",
                       prefix + "jobs/" + JOB + "/input.wav": wav,
                       prefix + "jobs/" + JOB + "/job.manifest": job,
                       prefix + ATTEMPT + "transcription.mid": data,
                       prefix + ATTEMPT + "outcome.manifest": result,
                       prefix + ATTEMPT + "transition.lock": b"PIANINO-RECOGNITION-ATTEMPT-LOCK-1\n"})
        for phase in ("queued", "started"):
            values[prefix + ATTEMPT + phase + ".manifest"] = (
                f"PIANINO-RECOGNITION-ATTEMPT-1\njob.sha256={JOB_SHA}\nattempt=1\nphase={phase}\n").encode()
        if selected:
            values[prefix + ATTEMPT + "studio.mid"] = selected
    require(len(values) == 21, "fixture member count")
    return values


def selected_change(piano, receipt):
    at = piano.find(b"\x90\x3c")
    require(at >= 0 and piano[at + 2] == 105, "fixture selected-velocity mutation")
    changed = piano[:at + 2] + bytes((104,)) + piano[at + 3:]
    replaced = receipt.replace(("studio.sha256=" + PIANO_SHA).encode(),
                               ("studio.sha256=" + digest(changed)).encode())
    require(changed != piano and replaced != receipt and outcome(replaced)["studio.sha256"] == digest(changed),
            "fixture internally consistent replacement")
    return changed, replaced


def semantic(values):
    full = midi(values["Multiport/" + ATTEMPT + "transcription.mid"])
    piano = midi(values["Multiport/" + ATTEMPT + "studio.mid"])
    drums = midi(values["Drums/" + ATTEMPT + "transcription.mid"])
    require((full["tracks"], piano["tracks"], drums["tracks"]) == (18, 2, 2)
            and all(m["ppq"] == 4800 and m["tempos"] == [(0, 500000)]
                    and all(v == 19200 for v in m["ends"]) for m in (full, piano, drums)),
            "fixture SMF clocks/tracks")
    require((len(full["notes"]), len(piano["notes"]), len(drums["notes"])) == (21, 17, 2)
            and len({v[0] for v in full["notes"]}) == 2
            and sum(v[1] != 9 for v in full["notes"]) == 19
            and all(v[1] == 9 for v in drums["notes"]), "fixture full/selected/percussion notes")
    wanted = [(0, 0, 0, 60, 0, 21, 105), (0, 0, 0, 60, 21, 28, 21)]
    wanted += [(0, 0, 0, 60 + p, p * 10, p * 10 + 7, 80 + p) for p in range(1, 16)]
    require(piano["notes"] == sorted(wanted), "fixture exact piano projection/unison merging")
    return dict(full_notes=21, melodic_notes=19, selected_notes=17, merged_unisons=2,
                full_tracks=18, full_ports=2, selected_ports=1, selected_channels=1, drums_notes=2)


def detached(values, kind="Multiport"):
    prefix = kind + "/"
    names = ("transcription.mid", "outcome.manifest") + (("studio.mid",) if kind == "Multiport" else ())
    result = {("recognition-result.manifest" if n == "outcome.manifest" else n): values[prefix + ATTEMPT + n]
              for n in names}
    result["job.manifest"] = values[prefix + "jobs/" + JOB + "/job.manifest"]
    return result


def expected_work(values):
    result = {}
    for name, source in (("Multiport", "Multiport"), ("Corrupt", "Multiport"),
                         ("Stale", "Multiport"), ("Drums", "Drums")):
        result.update({name + "/" + key.removeprefix(source + "/"): raw
                       for key, raw in values.items() if key.startswith(source + "/")})
    bundle = detached(values)
    for directory in ("studio-results/" + STEM, "studio-projects/" + STEM + "/open-00000001",
                      "studio-projects/" + STEM + "/open-00000002"):
        result.update({"Multiport/" + directory + "/" + name: raw for name, raw in bundle.items()})
    result["Corrupt/" + ATTEMPT + "studio.mid"] = b"damaged"
    changed, replaced = selected_change(values["Multiport/" + ATTEMPT + "studio.mid"],
                                        values["Multiport/" + ATTEMPT + "outcome.manifest"])
    result["Stale/" + ATTEMPT + "studio.mid"] = changed
    result["Stale/" + ATTEMPT + "outcome.manifest"] = replaced
    return result


def worker_verified(raw, receipt):
    data = outcome(receipt)
    keys = ("notes", "samples", "result.sha256", "studio.mode", "melodic.notes", "studio.merged-unisons",
            "studio.notes", "studio.bytes", "studio.sha256")
    expected = "status=verified\n"
    for key in keys:
        if key == "studio.mode":
            expected += "outcome.sha256=" + digest(receipt) + "\n"
        expected += key + "=" + str(data[key]) + "\n"
    expected += "writes=none\n"
    require(raw.decode("utf-8").replace("\r\n", "\n") == expected, "actual check-result output differs")


def producer_contract(root, report, fixture_exe, commit, values):
    info = parse_json(checked(root, report.get("fixture_producer", {})))
    require(info.get("schema") == "pianino.recognition-output.fixture-producer.v1" and info.get("commit") == commit
            and info.get("test") == TEST and info.get("inference") is False and info.get("cfg_test") is True,
            "fixture producer source/scope")
    require(info.get("exit_code") == 0 and type(info.get("pid")) is int and info["pid"] > 0
            and type(info.get("duration_ms")) is int and 0 <= info["duration_ms"] <= 60000,
            "fixture producer actual process outcome")
    require(info.get("build_argv") == ["cargo", "test", "--frozen", "--release", "-p", "pianino-neon",
            "--bin", "pianino-profile", "--no-run", "--message-format=json"]
            and info.get("build_exit_code") == 0 and PureWindowsPath(info.get("compiler_cwd", "")).is_absolute()
            and PureWindowsPath(info["compiler_cwd"]).name == "rust", "fixture exact test compiler invocation")
    raw_exe = Path(fixture_exe).read_bytes()
    require(raw_exe.startswith(b"MZ") and info.get("exe_sha256") == digest(raw_exe)
            and info.get("exe_bytes") == len(raw_exe), "fixture test PE differs")
    argv = info.get("argv")
    require(isinstance(argv, list) and len(argv) == 5 and argv[1:] == ["--ignored", "--exact", TEST, "--nocapture"]
            and PureWindowsPath(argv[0]).is_absolute() and PureWindowsPath(argv[0]).suffix == ".exe",
            "fixture producer exact native invocation")
    require(PureWindowsPath(info.get("fixture_dir", "")).is_absolute()
            and info.get("inventory") == inventory(values), "fixture producer original inventory")
    build = checked(root, info.get("compiler_artifacts", {}), 8 * 1024 * 1024)
    artifacts = [parse_json(line) for line in build.splitlines() if line.strip()]
    require(any(v.get("reason") == "build-finished" and v.get("success") is True for v in artifacts),
            "fixture test build did not finish")
    found = [v for v in artifacts if v.get("reason") == "compiler-artifact"
             and v.get("target", {}).get("name") == "pianino-profile" and v.get("profile", {}).get("test") is True
             and v.get("executable") is not None]
    require(len(found) == 1 and PureWindowsPath(found[0]["executable"]) == PureWindowsPath(argv[0]),
            "fixture compiler-produced test executable")
    require(found[0].get("target", {}).get("kind") == ["bin"] and PureWindowsPath(
            found[0].get("target", {}).get("src_path", "")) == PureWindowsPath(info["compiler_cwd"]) /
            "crates/neon/src/bin/pianino-profile.rs", "fixture actual test target source")
    stdout = checked(root, info.get("stdout", {}), 65536).decode("utf-8").replace("\r\n", "\n")
    require(checked(root, info.get("stderr", {}), 65536) == b"", "fixture producer test stderr")
    require(stdout.count("running 1 test\n") == 1 and stdout.count("test " + TEST + " ... ok\n") == 1
            and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out;", stdout),
            "fixture actual single-test result")
    for name in ("Multiport", "Drums"):
        marker = "fixture=" + name + "\n"
        require(stdout.count(marker) == 1, "fixture producer marker")
        text = stdout.split(marker, 1)[1].split("writes=none\n", 1)[0] + "writes=none\n"
        worker_verified(text.encode(), values[name + "/" + ATTEMPT + "outcome.manifest"])
    return info


def panel_contract(panel, stage, process):
    index = STAGES.index(stage)
    require(panel.get("pid") == process["pid"] and type(panel.get("hwnd")) is int and panel["hwnd"] > 0
            and type(process.get("hwnd")) is int and process["hwnd"] > 0
            and panel["hwnd"] != process["hwnd"]
            and type(panel.get("owner_hwnd")) is int and panel["owner_hwnd"] == process["hwnd"]
            and panel.get("class") == CLASS
            and panel.get("caption") == "Pianino Studio · Распознавание" and panel.get("visible") is True,
            "recognition actual hosted panel identity")
    geometry = panel.get("geometry", {})
    require(geometry == dict(dpi=96, layout_dpi=96, client=[764, 570], controls=38,
                            overlaps=0, labels_fitted=28, fonts_checked=38, preview_only=False),
            "recognition real control geometry/font measurements")
    controls = panel.get("controls", {})
    require(set(controls) == set(map(str, CONTROL_IDS)) and panel.get("child_inventory") == list(CONTROL_IDS),
            "recognition exact child inventory")
    handles, boxes = set(), []
    for ident in CONTROL_IDS:
        item = controls[str(ident)]
        hwnd, rect = item.get("hwnd"), item.get("rect")
        require(type(hwnd) is int and hwnd > 0 and hwnd not in handles and item.get("pid") == process["pid"]
                and item.get("visible") is True and type(item.get("enabled")) is bool
                and isinstance(item.get("text"), str) and len(item["text"]) <= 32768,
                "recognition native control identity/state")
        handles.add(hwnd)
        require(isinstance(rect, list) and len(rect) == 4 and all(type(v) is int for v in rect)
                and 0 <= rect[0] < rect[2] <= 764 and 0 <= rect[1] < rect[3] <= 570,
                "recognition native control bounds")
        for previous in boxes:
            require(max(rect[0], previous[0]) >= min(rect[2], previous[2])
                    or max(rect[1], previous[1]) >= min(rect[3], previous[3]), "recognition overlapping controls")
        boxes.append(rect)
        role = CHILD_CLASSES[ident]
        require(item.get("class", "").lower() == role,
                f"recognition child native class: {ident} expected {role}, got {item.get('class')!r}")
    require(all(controls[str(ident)]["text"] == "" for ident in (125, 126)),
            "recognition export-only route changed the source range")
    require({ident: controls[str(ident)]["text"] for ident in (206, 207, 208)} ==
            {206: "От, с:", 207: "До, с:", 208: "Пусто — вся запись"},
            "recognition source range labels differ")
    guidance = controls[str(ENGINE_HELP)]
    expected_guidance = GUIDANCE_UNCONFIRMED if stage.endswith("refused") else GUIDANCE_DETTATO
    require(guidance["text"] == expected_guidance and guidance["enabled"] is True,
            "recognition engine guidance is not the actual usable bound/unconfirmed help button")
    require(panel.get("list_count") == 1 and panel.get("selection") == 0
            and panel.get("row") == JOB + "  |  №1  |  Готово · нужна проверка",
            "recognition actual selected ready attempt")
    require(controls["117"]["text"] == STAGE_NOTICE[index], "recognition actual status/reason differs")
    status, measured = controls["117"], controls["117"].get("measured")
    require(isinstance(measured, list) and len(measured) == 2 and all(type(v) is int and v > 0 for v in measured)
            and measured[0] <= status["rect"][2] - status["rect"][0]
            and measured[1] <= status["rect"][3] - status["rect"][1], "recognition wrapped status is clipped")
    verified = stage not in ("multi_connected", "corrupt_connected", "corrupt_refused", "stale_connected",
                              "stale_refused", "drums_connected")
    can_open = verified and not stage.startswith("drums_")
    require(controls["116"]["enabled"] == verified and controls["124"]["enabled"] == can_open,
            "recognition full Export / selected Open availability")
    require(controls["102"]["enabled"] and controls["114"]["enabled"] == (not stage.endswith("refused")),
            "recognition idle connect/verify state")
    require(controls["128"]["enabled"] and controls["129"]["enabled"] == verified
            and controls["130"]["enabled"] is False,
            "recognition options/audition controls do not reflect the verified ready selection")


def main_contract(value, count):
    require(value.get("phase") == "Ready" and value.get("alive") is True, "recognition playback/Studio lifetime")
    require(value.get("dirty") == 0 and type(value.get("revision")) is int and value["revision"] >= 0,
            "recognition loaded document dirty/revision")
    actual = value.get("metrics", {})
    require(set(actual) == set(map(str, METRICS)) and all(type(v) is int for v in actual.values()),
            "recognition main metric set")
    wanted = {0: 0, 42: 0, 43: 0, 315: int(count == 0), 690: 0, 691: 0, 692: count}
    if count:
        wanted.update({70: 17, 695: 1, 697: 1})
        require(value.get("source_sha256") == PIANO_SHA, "Studio selected source is not the exact piano projection")
    require(all(actual[str(k)] == v for k, v in wanted.items()), "recognition opening/refusal changed document or playback")


def startup_contract(value):
    require(isinstance(value, dict)
            and set(value) == {"phase", "timeout_ms", "startup_ms", "pid", "exit_code", "ready"}
            and value.get("phase") == "client-bootstrap"
            and type(value.get("timeout_ms")) is int and value["timeout_ms"] == 45000 and value.get("ready") is True
            and type(value.get("startup_ms")) is int and 0 <= value["startup_ms"] <= 45000
            and type(value.get("pid")) is int and value["pid"] > 0
            and value.get("exit_code") is None and "error" not in value,
            "recognition bounded UIA bootstrap")


def transcript_contract(root, report):
    startup_contract(report.get("client_startup"))
    raw = checked(root, report.get("transcript", {}), 2 * 1024 * 1024)
    lines, commands = raw.splitlines(keepends=True), report.get("commands", [])
    require(5 <= len(lines) <= SNAPSHOT_ATTEMPTS + 4 and len(lines) == len(commands) + 1,
            "recognition UIA transcript bound")
    require(parse_json(lines[0]) == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client_exit") == 0, "recognition real UIA client")
    replies = []
    for i, (command, raw) in enumerate(zip(commands, lines[1:]), 1):
        require(command.get("ordinal") == i and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == digest(raw), "recognition UIA response binding")
        replies.append(parse_json(raw))
    process = report["process"]
    require(commands[0].get("request") == dict(op="bind", hwnd=process["hwnd"], pid=process["pid"])
            and commands[0].get("label") == "home_bind" and replies[0].get("ok") is True,
            "recognition Home ownership bind")
    for i, (command, response) in enumerate(zip(commands[1:-2], replies[1:-2])):
        require(command.get("label") == f"home_snapshot_{i}" and command.get("request") == dict(op="snapshot"),
                "recognition read-only snapshot retry grammar")
        success = snapshot_reply(response)
        require(success == (i == len(commands) - 4), "recognition snapshot terminal success")
    nodes = tree(replies[-3]["result"], process["pid"])
    item = nodes.get("home.recognition", {})
    require(item.get("enabled") is True and item.get("offscreen") is False
            and "Распознавание" in item.get("name", ""), "recognition actual Home command absent")
    require(commands[-2].get("label") == "home_recognition" and commands[-2].get("request") ==
            dict(op="invoke", id="home.recognition", text="", number=0) and replies[-2].get("ok") is True
            and commands[-1].get("label") == "client_quit" and commands[-1].get("request") == dict(op="quit")
            and replies[-1].get("ok") is True, "recognition ordinary Home invoke")
    require(checked(root, report.get("client_stderr", {}), 65536) == b"", "recognition UIA client stderr")


def verify_report(root, report, exe, bank, worker, commit, *, fixture_exe=None, reader_commit=None, retained=None):
    require(report.get("schema") == SCHEMA and report.get("passed") is True
            and all(report.get(k) is False for k in FALSE_FLAGS) and report.get("ci") is True
            and report.get("main_window_bound") is False and report.get("origin") == "focused-inputs",
            "recognition exact focused proof scope")
    origin(root, report, exe, bank, commit)
    if reader_commit is None:
        require(retained is None and "reader_commit" not in report and "retained_product" not in report,
                "unexpected retained proof identity")
    else:
        require(retained is not None and report.get("reader_commit") == reader_commit
                and subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT).decode().strip() == reader_commit
                and reader_commit != commit, "exact separate corrected reader identity")
        raw = checked(root, report.get("retained_product", {}))
        require(raw == Path(retained).read_bytes(), "retained original producer evidence differs")
        from recognition_output_retained_c35 import validate_binding
        binding = parse_json(raw)
        validate_binding(binding, commit, exe, bank, worker, fixture_exe or Path(exe).with_name("recognition-fixture-tests.exe"))
        require(report['focused_inputs']['sha256'] == binding['staged_focused_inputs_sha256']
                and report['fixture_producer']['sha256'] == binding['original_fixture_producer_sha256'],
                'retained producer and staged inputs exact binding')
    require(Path(worker).name == "pianino-profile.exe" and Path(worker).resolve() == Path(exe).with_name("pianino-profile.exe").resolve()
            and report.get("worker_sha256") == digest(Path(worker).read_bytes()), "recognition actual worker binding")
    inputs = parse_json(checked(root, report["focused_inputs"]))
    require(font_inventory(Path(exe).parent / "fonts") == inputs["fonts"]
            and digest((Path(exe).parent / "WebView2Loader.dll").read_bytes()) == inputs["loader_sha256"],
            "recognition actual fonts/loader bytes")
    expected_sources = [row(name, (ROOT / name).read_bytes()) for name in sources()]
    require(report.get("source_files") == expected_sources, "recognition source closure differs from checkout")
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "recognition exact commit required")
    values = canonical()
    require(tree_bytes(root / "fixture") == values, "recognition original fixture changed")
    require(report.get("fixture_before") == inventory(values) == report.get("fixture_after"),
            "recognition source fixture was modified")
    semantic_result = semantic(values)
    require(tree_bytes(root / "queues") == expected_work(values), "recognition working queues/copies/refusal side effects")
    for name in ("Multiport", "Drums"):
        require(tree_bytes(root / "exports" / name) == detached(values, name), "recognition exact detached export")
    expected_rows = inventory(expected_work(values))
    require(report.get("queues_after") == expected_rows and report.get("exports_after") ==
            inventory({name + "/" + key: raw for name in ("Multiport", "Drums")
                       for key, raw in detached(values, name).items()}), "recognition durable inventory binding")
    copies = report.get("copies", [])
    require(copies == [dict(open=n, directory="Multiport/studio-projects/" + STEM + f"/open-{n:08}",
                           files=inventory(detached(values)), installed=n, source_sha256=PIANO_SHA)
                       for n in (1, 2)], "recognition two independent installed working copies")
    require(report.get("staging_after_first") == report.get("staging_after_second") == inventory(detached(values)),
            "recognition immutable staging rewritten")
    producer_contract(root, report, fixture_exe or Path(exe).with_name("recognition-fixture-tests.exe"), commit, values)
    process = report.get("process", {})
    require(type(process.get("pid")) is int and process["pid"] > 0 and type(process.get("hwnd")) is int
            and process["hwnd"] > 0 and process.get("window_pid") == process["pid"]
            and process.get("process_handle_pid") == process["pid"] and process.get("window_class") == MAIN_CLASS
            and process.get("image_sha256") == report["exe_sha256"] and process.get("ci") is True,
            "recognition retained native Studio ownership")
    argv = process.get("argv", [])
    require(len(argv) == 4 and argv[1:3] == ["--ci", "--extended-keys"]
            and PureWindowsPath(argv[0]) == PureWindowsPath(process.get("image_path", ""))
            and PureWindowsPath(argv[3]) == PureWindowsPath(process.get("bank_path", ""))
            and all(PureWindowsPath(v).is_absolute() for v in (argv[0], argv[3], process.get("profile_path", ""))),
            "recognition real hosted process arguments")
    transcript_contract(root, report)
    actions = report.get("native_actions", [])
    require(len(actions) == len(ACTIONS), "recognition exact native action count")
    panel_hwnd = None
    for i, (action, (ident, value)) in enumerate(zip(actions, ACTIONS), 1):
        require(action.get("ordinal") == i and action.get("id") == ident and action.get("pid") == process["pid"]
                and action.get("message") == (0x000c if value else 0x00f5) and action.get("enabled_before") is True,
                "recognition actual user control action grammar")
        require(type(action.get("hwnd")) is int and action["hwnd"] > 0, "recognition native action control HWND")
        if value:
            require(action.get("value") == str(PureWindowsPath(report["output_path"]) /
                    ("queues" if ident == 101 else "exports") / value), "recognition user path edit target")
        else:
            require(action.get("value") is None, "recognition unexpected click payload")
    observations = report.get("observations", [])
    require([v.get("stage") for v in observations] == list(STAGES), "recognition stage grammar")
    for index, (stage, observed) in enumerate(zip(STAGES, observations)):
        require(observed.get("action_count") == STAGE_ACTIONS[index], "recognition stage/action ordering")
        panel_contract(observed.get("panel", {}), stage, process)
        queue_name = dict(multi="Multiport", first="Multiport", second="Multiport", corrupt="Corrupt",
                          stale="Stale", drums="Drums")[stage.split("_", 1)[0]]
        require(PureWindowsPath(observed["panel"]["controls"]["101"]["text"]) ==
                PureWindowsPath(report["output_path"]) / "queues" / queue_name,
                "recognition actual displayed queue differs from selected fixture")
        current = observed["panel"]["hwnd"]
        require(panel_hwnd in (None, current), "recognition hosted panel replaced")
        panel_hwnd = current
        main_contract(observed.get("main", {}), 0 if index <= 2 else 1 if index == 3 else 2)
        if index >= 4:
            require(observed["main"] == observations[4]["main"], "recognition failed actions changed the current document")
    require(all(a["hwnd"] == observations[0]["panel"]["controls"][str(a["id"])]["hwnd"] for a in actions),
            "recognition command escaped the observed actual child")
    final = report.get("closed", {})
    require(final.get("queue_hwnd") == panel_hwnd and final.get("queue_visible") is False
            and final.get("main_hwnd") == process["hwnd"], "recognition queue close ownership")
    main_contract(final.get("main", {}), 2)
    require(final["main"] == observations[4]["main"], "recognition queue close changed the current document")
    require(report.get("exit") == dict(pid=process["pid"], code=0, handle_pid=process["pid"], wait_result=0)
            and report.get("clean_exits") == 1 and report.get("cleanup_errors") == [], "recognition real Studio exit")
    require(type(report.get("duration_ms")) is int and 0 < report["duration_ms"] <= 240000,
            "recognition bounded native duration")
    changes = report.get("mutations", [])
    changed, replaced = selected_change(values["Multiport/" + ATTEMPT + "studio.mid"],
                                        values["Multiport/" + ATTEMPT + "outcome.manifest"])
    require(changes == [dict(queue="Corrupt", after_stage="corrupt_verified", before_action=11,
                            files=[row(ATTEMPT + "studio.mid", b"damaged")], full_sha256=FULL_SHA),
                       dict(queue="Stale", after_stage="stale_verified", before_action=15,
                            files=[row(ATTEMPT + "studio.mid", changed), row(ATTEMPT + "outcome.manifest", replaced)],
                            full_sha256=FULL_SHA, captured_outcome_sha256=OUTCOME_SHA,
                            replacement_outcome_sha256=digest(replaced))], "recognition exact owned negative mutations")
    check = report.get("stale_validity", {})
    expected_argv = [str(PureWindowsPath(process["image_path"]).with_name("pianino-profile.exe")),
                     "--recognition-check-result", str(PureWindowsPath(report["output_path"]) / "queues" / "Stale"), JOB, "1"]
    actual_argv = check.get("argv", [])
    require(len(actual_argv) == len(expected_argv) and PureWindowsPath(actual_argv[0]) == PureWindowsPath(expected_argv[0])
            and actual_argv[1:] == expected_argv[1:] and check.get("exit_code") == 0 and type(check.get("pid")) is int
            and check["pid"] > 0 and check["pid"] != process["pid"] and check.get("worker_sha256") == report["worker_sha256"],
            "recognition replacement ordinary worker invocation")
    worker_verified(checked(root, check.get("stdout", {}), 65536), replaced)
    require(checked(root, check.get("stderr", {}), 65536) == b"", "recognition replacement worker stderr")
    captures = report.get("captures", [])
    require([v.get("stage") for v in captures] == list(FRAMES), "recognition required native frames")
    for captured in captures:
        raw = checked(root, captured)
        size = (880, 520) if captured["stage"] == "second_open" else (764, 570)
        width, height, rgb = png_pixels(raw, size)
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(captured.get("width") == width and captured.get("height") == height and len(colors) >= 16
                and captured.get("theme") == "neon" and colors[(8, 9, 20)] > 1000,
                "recognition actual native frame pixels")
        require(captured.get("pid") == process["pid"] and captured.get("hwnd") ==
                (process["hwnd"] if captured["stage"] == "second_open" else panel_hwnd), "recognition frame owner")
        if captured["stage"] == "second_open":
            require(captured.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes"
                    and captured.get("matched_pixels") == width * height and captured.get("same_owner_capture") is True
                    and captured.get("foreground") is True and captured.get("visible") is True,
                    "recognition exact submitted Studio frame")
            direct = checked(root, captured.get("direct", {}))
            submitted = checked(root, captured.get("submitted", {}))
            require(direct == submitted and len(direct) == width * height * 4, "recognition retained native rasters differ")
            pixels = bytearray(width * height * 3)
            pixels[0::3], pixels[1::3], pixels[2::3] = direct[2::4], direct[1::4], direct[0::4]
            require(bytes(pixels) == rgb, "recognition PNG differs from actual submitted BGRA bytes")
        else:
            require(captured.get("capture_flags") in (1, 3), "recognition real PrintWindow frame")
    return dict(schema=SCHEMA, passed=True, commit=commit, exe_sha256=report["exe_sha256"],
                worker_sha256=report["worker_sha256"], bank_sha256=report["bank_sha256"],
                fixture_producer="cfg-test-writer-queue", **semantic_result, native_actions=len(actions),
                stages=len(observations), captures=len(captures), independent_copies=2, clean_exits=1,
                original_unchanged=True, stale_valid_replacement_refused=True, corrupt_projection_refused=True,
                drums_export_only=True, ci=True, **dict.fromkeys(FALSE_FLAGS, False))


def negative_controls(root, report, exe, bank, worker, commit, **kwargs):
    changes = [lambda v: v.update(inference=True), lambda v: v.update(models_loaded=True),
               lambda v: v.update(ordinary_unsaved_guard=True), lambda v: v.update(production_acceptance=True),
               lambda v: v.update(passed=False), lambda v: v.update(ci=False),
               lambda v: v.update(commit="0" * 40), lambda v: v.update(worker_sha256="0" * 64),
               lambda v: v["client_startup"].update(timeout_ms=12000),
               lambda v: v["client_startup"].update(startup_ms=45001),
               lambda v: v["client_startup"].update(ready=False),
               lambda v: v.update(fixture_after=[]), lambda v: v.update(copies=v["copies"][:1]),
               lambda v: v.update(staging_after_second=[]), lambda v: v.update(mutations=[]),
               lambda v: v["process"].update(process_handle_pid=v["process"]["pid"] + 1),
               lambda v: v["process"]["argv"].__setitem__(1, "--recognition"),
               lambda v: v["observations"][3]["main"].update(source_sha256=FULL_SHA),
               lambda v: v["observations"][4]["main"]["metrics"].update({"70": 21}),
               lambda v: v["observations"][7]["main"]["metrics"].update({"692": 3}),
               lambda v: v["observations"][10]["main"]["metrics"].update({"43": 1}),
               lambda v: v["observations"][10]["main"].update(revision=v["observations"][10]["main"]["revision"] + 1),
               lambda v: v["observations"][7]["main"].update(dirty=1),
               lambda v: v["observations"][10]["panel"]["controls"]["117"].update(text=CORRUPT_NOTICE),
               lambda v: v["observations"][12]["panel"]["controls"]["124"].update(enabled=True),
               lambda v: v["observations"][12]["panel"]["controls"]["116"].update(enabled=False),
               lambda v: v["observations"][0]["panel"].update(owner_hwnd=0),
               lambda v: v["observations"][0]["panel"].update(owner_hwnd=v["process"]["hwnd"] + 1),
               lambda v: v["observations"][0]["panel"].update(owner_hwnd=v["observations"][0]["panel"]["hwnd"]),
               lambda v: v["observations"][0]["panel"].update(selection=-1),
               lambda v: v["native_actions"][2].update(id=110),
               lambda v: v["native_actions"].append(v["native_actions"][-1]),
               lambda v: v["stale_validity"].update(exit_code=1),
               lambda v: v["mutations"][1].update(captured_outcome_sha256=v["mutations"][1]["replacement_outcome_sha256"]),
               lambda v: v["exit"].update(code=1), lambda v: v["closed"]["main"].update(alive=False),
               lambda v: v.update(captures=v["captures"][:-1]), lambda v: v["source_files"].pop()]
    if kwargs.get('reader_commit') is not None:
        changes.extend((lambda v: v.update(reader_commit='0'*40),
                        lambda v: v['retained_product'].update(sha256='0'*64),
                        lambda v: v.pop('retained_product')))
    for change in changes:
        bad = copy.deepcopy(report)
        change(bad)
        try:
            verify_report(root, bad, exe, bank, worker, commit, **kwargs)
        except (ValueError, KeyError, TypeError, OSError):
            continue
        raise ValueError("recognition negative control was accepted")
    return len(changes)


def self_test():
    values = canonical()
    require(semantic(values)["selected_notes"] == 17, "decoder self-test baseline")
    changed, receipt = selected_change(values["Multiport/" + ATTEMPT + "studio.mid"],
                                       values["Multiport/" + ATTEMPT + "outcome.manifest"])
    require(len(midi(changed)["notes"]) == 17 and outcome(receipt)["studio.sha256"] == digest(changed)
            and digest(receipt) != OUTCOME_SHA, "valid replaced receipt self-test")
    count = 0

    def reject(fn):
        nonlocal count
        try:
            fn()
        except (ValueError, UnicodeError, KeyError, TypeError, OSError, struct.error):
            count += 1
            return
        raise ValueError("recognition decoder negative accepted")

    startup = dict(phase="client-bootstrap", timeout_ms=45000, startup_ms=13000,
                   pid=7, exit_code=None, ready=True)
    startup_contract(startup)
    for key, value in (("phase", "action"), ("timeout_ms", 12000), ("startup_ms", -1),
                       ("timeout_ms", 45000.0),
                       ("startup_ms", 45001), ("startup_ms", True), ("pid", 0),
                       ("pid", True), ("exit_code", 0), ("ready", False), ("error", "timeout")):
        wrong = dict(startup, **{key: value})
        reject(lambda wrong=wrong: startup_contract(wrong))
    reject(lambda: startup_contract(None))
    reject(lambda: startup_contract({k: v for k, v in startup.items() if k != "exit_code"}))

    piano = values["Multiport/" + ATTEMPT + "studio.mid"]
    full_receipt = values["Multiport/" + ATTEMPT + "outcome.manifest"]
    for raw in (b"", b"damaged", piano[:-1], piano + b"x", b"MThd\0\0\0\7" + piano[8:],
                piano[:10] + b"\0\x21" + piano[12:], piano[:12] + b"\x80\0" + piano[14:]):
        reject(lambda raw=raw: midi(raw))
    for raw in (full_receipt.replace(b"OUTCOME-2", b"OUTCOME-1"), full_receipt + b"unknown=1\n",
                full_receipt.replace(b"attempt=1", b"attempt=2"), full_receipt.replace(b"notes=21", b"notes=021"),
                full_receipt.replace(JOB_SHA.encode(), b"0" * 64), full_receipt.replace(b"\n", b"\r\n"),
                full_receipt.replace(b"status=ready", b"status=queued"), full_receipt[:-1]):
        reject(lambda raw=raw: outcome(raw))
    for name in ("../a", "/a", "a/../b", "a\\b", "C:/a", "a//b", "a/./b", ""):
        reject(lambda name=name: safe_name(name))
    baseline = dict(phase="Ready", alive=True, dirty=0, revision=0, source_sha256=PIANO_SHA,
                    metrics={str(k): 0 for k in METRICS})
    baseline["metrics"].update({"70": 17, "692": 2, "695": 1, "697": 1})
    main_contract(baseline, 2)
    for key, value in (("phase", "Playing"), ("alive", False), ("dirty", 1),
                       ("source_sha256", FULL_SHA), ("revision", -1)):
        changed_main = copy.deepcopy(baseline)
        changed_main[key] = value
        reject(lambda changed_main=changed_main: main_contract(changed_main, 2))
    for key, value in (("0", 1), ("42", 1), ("43", 1), ("70", 21), ("315", 1),
                       ("690", 1), ("691", 1), ("692", 3), ("695", 3), ("697", 2)):
        changed_main = copy.deepcopy(baseline)
        changed_main["metrics"][key] = value
        reject(lambda changed_main=changed_main: main_contract(changed_main, 2))
    # Component fixtures below exercise the strict readback grammar, not a
    # simulated native run. No screenshot/check.json is published by self-test.
    process = dict(pid=7, hwnd=8)
    controls = {}
    for index, ident in enumerate(CONTROL_IDS):
        x, y = 10 + index % 4 * 185, 10 + index // 4 * 55
        role = {"edit": "Edit", "listbox": "ListBox", "static": "Static", "button": "Button"}[CHILD_CLASSES[ident]]
        controls[str(ident)] = dict(hwnd=1000 + ident, pid=7, visible=True, enabled=True,
                                   text="x", rect=[x, y, x + 180, y + 52], **{"class": role})
    for ident, value in ((125, ""), (126, ""), (206, "От, с:"), (207, "До, с:"),
                         (208, "Пусто — вся запись")):
        controls[str(ident)]["text"] = value
    panel = dict(pid=7, hwnd=9, owner_hwnd=process["hwnd"], visible=True, **{"class": CLASS},
                 caption="Pianino Studio · Распознавание", controls=controls,
                 child_inventory=list(CONTROL_IDS), list_count=1, selection=0, row=JOB + "  |  №1  |  Готово · нужна проверка",
                 geometry=dict(dpi=96, layout_dpi=96, client=[764, 570], controls=38,
                               overlaps=0, labels_fitted=28, fonts_checked=38, preview_only=False))
    for stage in STAGES:
        item = copy.deepcopy(panel)
        item["controls"]["117"].update(text=STAGE_NOTICE[STAGES.index(stage)], measured=[170, 42])
        verified = stage not in ("multi_connected", "corrupt_connected", "corrupt_refused", "stale_connected",
                                  "stale_refused", "drums_connected")
        item["controls"]["116"]["enabled"] = verified
        item["controls"]["124"]["enabled"] = verified and not stage.startswith("drums_")
        item["controls"]["114"]["enabled"] = not stage.endswith("refused")
        item["controls"]["129"]["enabled"] = verified
        item["controls"]["130"]["enabled"] = False
        item["controls"][str(ENGINE_HELP)]["text"] = (
            GUIDANCE_UNCONFIRMED if stage.endswith("refused") else GUIDANCE_DETTATO)
        panel_contract(item, stage, process)
        for ident in (114, 116, 124, 128, 129, 130, ENGINE_HELP):
            wrong = copy.deepcopy(item)
            wrong["controls"][str(ident)]["enabled"] = not wrong["controls"][str(ident)]["enabled"]
            reject(lambda wrong=wrong, stage=stage: panel_contract(wrong, stage, process))
    for key, value in (("owner_hwnd", 0), ("owner_hwnd", process["hwnd"] + 100),
                       ("owner_hwnd", item["hwnd"]), ("owner_hwnd", str(process["hwnd"])),
                       ("hwnd", process["hwnd"]), ("hwnd", 0), ("pid", process["pid"] + 1)):
        wrong = copy.deepcopy(item)
        wrong[key] = value
        reject(lambda wrong=wrong: panel_contract(wrong, "drums_exported", process))
    for ident in (125, 126, 206, 207, 208):
        missing = copy.deepcopy(item)
        del missing["controls"][str(ident)]
        reject(lambda missing=missing: panel_contract(missing, "drums_exported", process))
        wrong = copy.deepcopy(item)
        wrong["controls"][str(ident)]["class"] = "Button"
        reject(lambda wrong=wrong: panel_contract(wrong, "drums_exported", process))
        changed = copy.deepcopy(item)
        changed["controls"][str(ident)]["text"] = "unexpected"
        reject(lambda changed=changed: panel_contract(changed, "drums_exported", process))
    # Exact role/identity and both confirmed and refused guidance states.
    for native_class in ("Static", "Edit", "ListBox"):
        wrong = copy.deepcopy(item)
        wrong["controls"][str(ENGINE_HELP)]["class"] = native_class
        reject(lambda wrong=wrong: panel_contract(wrong, "drums_exported", process))
    for value in ("", "Как выбрать?", GUIDANCE_UNCONFIRMED):
        wrong = copy.deepcopy(item)
        wrong["controls"][str(ENGINE_HELP)]["text"] = value
        reject(lambda wrong=wrong: panel_contract(wrong, "drums_exported", process))
    missing = copy.deepcopy(item)
    del missing["controls"][str(ENGINE_HELP)]
    reject(lambda: panel_contract(missing, "drums_exported", process))
    wrong = copy.deepcopy(item)
    wrong["controls"][str(ENGINE_HELP)]["hwnd"] = wrong["controls"]["201"]["hwnd"]
    reject(lambda: panel_contract(wrong, "drums_exported", process))
    wrong = copy.deepcopy(item)
    wrong["controls"]["201"]["class"] = "Button"
    reject(lambda: panel_contract(wrong, "drums_exported", process))
    bad_panel = copy.deepcopy(item)
    bad_panel["controls"]["117"]["measured"][1] = 999
    reject(lambda: panel_contract(bad_panel, "drums_exported", process))
    with tempfile.TemporaryDirectory(prefix="pianino-recognition-reader-") as work:
        root = Path(work)
        for name, raw in values.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        require(tree_bytes(root) == values, "retained fixture tree self-test")
        (root / "unexpected-empty").mkdir()
        reject(lambda: tree_bytes(root))
        (root / "unexpected-empty").rmdir()
        path = root / "native-fixture.manifest"
        reject(lambda: checked(root, row(path.name, b"wrong")))
    return dict(passed=True, negative_controls=count, native_execution=False,
                independent_projection_notes=17, fixture_members=len(values))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", nargs="?")
    parser.add_argument("exe", nargs="?")
    parser.add_argument("bank", nargs="?")
    parser.add_argument("worker", nargs="?")
    parser.add_argument("commit", nargs="?")
    parser.add_argument("--fixture-exe")
    parser.add_argument("--reader-commit")
    parser.add_argument("--retained")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        result = self_test()
    else:
        require(all((args.root, args.exe, args.bank, args.worker, args.commit)), "recognition reader arguments")
        root = Path(args.root)
        path = root / "check.json"
        require(path.stat().st_size <= 4 * 1024 * 1024, "recognition report bound")
        report = parse_json(path.read_bytes())
        kwargs = dict(fixture_exe=args.fixture_exe, reader_commit=args.reader_commit, retained=args.retained)
        result = verify_report(root, report, args.exe, args.bank, args.worker, args.commit, **kwargs)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(root, report, args.exe, args.bank, args.worker, args.commit, **kwargs)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
