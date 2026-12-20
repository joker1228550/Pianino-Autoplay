#!/usr/bin/env python3
"""Independent inspection of the synthetic-only native sound diagnostic UI.

No PE, real audio capture, model inference, game input or physical audibility.
The fixture is explicitly synthetic and never substitutes for a capture gate.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import struct

from accessibility_receipt import parse_json, require
from appearance_receipt import ROOT, digest, sources as shared_sources
from browser_receipt import png_pixels
from diagnostic_export_receipt import checked, inventory, row

SCHEMA = "pianino.audio-diagnostics.native.v1"
CLASS, CI, SIZE = "Pianino.Neon.Audio.Diagnostics", 0x8188, (780, 600)
SUBDIR = "audio-diagnostics"
IDS = tuple(range(101, 120)) + tuple(range(201, 208))
FLAGS = ("real_audio_capture", "microphone", "inference", "physical_input", "physical_game",
         "physical_sound", "production_acceptance", "network", "user_profile", "automatic_analysis")
STAGES = (("opened", 0), ("recorded", 6), ("source_changed", 0), ("unpublished", 6),
          ("recovered", 6), ("stale_midi", 6), ("interrupted", 6), ("corrupt_refused", 8), ("analysis_failed", 8))
CORE = ("capture.lock", "capture.pending", "capture.staged", "capture.receipt", "capture.wav", "take.json", "sender.manifest")


def sources():
    return tuple(dict.fromkeys((*shared_sources(), "rust/baseline/tools/recognition_window.py",
        "rust/baseline/tools/diagnostic_export_receipt.py", "rust/baseline/tools/diagnostic_export_window.py", "rust/baseline/tools/audio_diagnostics_window.py",
        "rust/baseline/tools/audio_diagnostics_receipt.py", ".github/workflows/pianino-audio-diagnostics-focused.yml")))


def fields(raw, header):
    text = raw.decode("utf-8")
    require(len(raw) <= 4096 and text.endswith("\n") and "\r" not in text, "audio metadata bound/newline")
    lines = text.splitlines()
    require(lines.pop(0) == header, "audio metadata schema")
    result = {}
    for line in lines:
        key, equal, value = line.partition("=")
        require(equal and key not in result and value, "audio metadata duplicate/empty field")
        result[key] = value
    return result


def capture(root):
    root = Path(root)
    pending = fields((root / "capture.pending").read_bytes(), "PIANINO-AUDIO-PENDING-1")
    require(set(pending) == {"id", "seconds", "endpoint.sha256"} and pending["id"] == root.name
            and pending["seconds"] == "1", "synthetic audio pending binding")
    raw = (root / "capture.receipt").read_bytes()
    require(raw == (root / "capture.staged").read_bytes(), "audio final/staged publication differs")
    report = fields(raw, "PIANINO-AUDIO-CAPTURE-1")
    wav, meta, sender = ((root / name).read_bytes() for name in ("capture.wav", "take.json", "sender.manifest"))
    expected = dict(id=root.name, seconds="1", termination="finished", frames="44100", packets="1",
        inserted="0", overlap="0", discontinuities="0", truncated="0", leading="0", trailing="0", clipped="0", failed="0")
    expected.update({"endpoint.sha256": pending["endpoint.sha256"], "started-qpc": "90000", "ended-qpc": "10100000",
        "wave.sha256": digest(wav), "metadata.sha256": digest(meta), "sender.sha256": digest(sender),
        "timestamp-errors": "0", "first-qpc": "100000", "user-stopped": "0", "limit-reached": "1"})
    require(re.fullmatch(r"[0-9a-f]{32}", root.name) and re.fullmatch(r"[0-9a-f]{64}", pending["endpoint.sha256"])
            and report == expected, "synthetic audio exact receipt/id/bounds differ")
    require(report["wave.sha256"] == digest(wav) and report["metadata.sha256"] == digest(meta)
            and report["sender.sha256"] == digest(sender), "audio durable payload differs")
    require(len(wav) == 176444 and wav[:4] == b"RIFF" and wav[8:12] == b"WAVE"
            and struct.unpack_from("<I", wav, 4)[0] == len(wav)-8 and wav[12:16] == b"fmt "
            and struct.unpack_from("<IHHIIHH", wav, 16) == (16,1,2,44100,176400,4,16)
            and wav[36:40] == b"data" and struct.unpack_from("<I", wav, 40)[0] == 176400
            and wav[44:] == b"\x64\0\x64\0" * 44100, "synthetic PCM differs")
    require(parse_json(meta).get("SyntheticFixture") is True and parse_json(meta).get("AnalysisRun") is False,
            "audio fixture must not masquerade as native capture")
    require(report["frames"] == "44100" and report["packets"] == "1" and report["first-qpc"] == "100000"
            and report["termination"] == "finished" and report["failed"] == "0"
            and all(report[k] == "0" for k in ("inserted", "overlap", "discontinuities", "timestamp-errors", "leading", "trailing", "clipped")),
            "audio packet facts differ")
    expected_sender = b"PIANINO-AUDIO-SENDER-1\ncoverage=p09-owned-musical-input\nlost=0\n"
    for pitch, qpc in ((60,200000),(64,2200000),(67,4200000)):
        expected_sender += f"note=1,{pitch},1,{qpc}\nnote=1,{pitch},0,{qpc+100000}\n".encode()
    require(sender == expected_sender, "synthetic sender fixture differs")
    return report


def accessible(result, controls, pid):
    require(result.get("process_id") == pid and isinstance(result.get("nodes"), list)
            and 1 <= len(result["nodes"]) <= 512, "audio actual UIA tree absent")
    for ident in (107, 108, 109, 110, 111, 113, 117, 118):
        found = [n for n in result["nodes"] if n.get("automation_id") == str(ident)]
        require(len(found) == 1 and found[0].get("process_id") == pid
                and found[0].get("enabled") is controls[str(ident)]["enabled"], "audio UIA/native action differs")
        if ident == 113:
            node = found[0]
            normalize = lambda t: t.replace("\r\n", "\n").replace("\r", "\n")
            require(node.get("control_type") == 50030 and 10014 in node.get("patterns", [])
                    and node.get("document_readonly") is True and node.get("document_complete") is True
                    and isinstance(node.get("document_text"), str) and len(node["document_text"]) <= 4096
                    and normalize(node["document_text"]) == normalize(controls["113"]["text"]), "audio complete accessible report differs")


def verify(path, exe, worker, bank, commit):
    root = Path(path); report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("passed") is True and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit) and report.get("cleanup_errors") == []
            and all(report.get(k) is False for k in FLAGS), "audio proof scope/status")
    for key, file in (("exe", exe), ("worker", worker), ("bank", bank)):
        require(report.get(key+"_sha256") == digest(Path(file).read_bytes()), "audio exact binary: "+key)
    require(report.get("source_files") == [row(name, (ROOT/name).read_bytes()) for name in sources()], "audio source closure differs")
    owner = report["process"]; pid = owner["pid"]
    require(type(pid) is int and pid > 0 and owner.get("ci") is True and report.get("process_exit") == 0
            and owner.get("image_sha256") == report["exe_sha256"] and report.get("client_exit") == 0, "audio owned process lifetime")
    raw = checked(root, report["transcript"], 4*1024*1024).splitlines(keepends=True)
    replies = [parse_json(v) for v in raw]; commands = report["commands"]
    require(25 <= len(commands) <= 100 and len(replies) == len(commands)+1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "audio actual UIA transcript")
    operations = []
    for i, cmd in enumerate(commands, 1):
        require(cmd["ordinal"] == i and cmd["response_bytes"] == len(raw[i]) and cmd["response_sha256"] == digest(raw[i])
                and replies[i].get("ok") is True, "audio exact UIA response")
        request = cmd["request"]; operations.append((cmd["label"], request.get("op"), request.get("id")))
        require(request.get("op") in ("bind", "bind-native-settings", "invoke", "snapshot", "set-value", "quit"), "audio unsupported UIA operation")
    for action in (("controls", "invoke", "home.controls"), ("open", "invoke", "controls.open-audio-diagnostics"),
                   ("recover", "invoke", "111"), ("analyze", "invoke", "117"), ("close", "invoke", "118")):
        require(action in operations, "audio ordinary user route missing")
    observed = report["observations"]
    require([(v["step"], v["stage"]) for v in observed] == list(STAGES), "audio complete state sequence")
    previous = 0
    for value in observed:
        require(value["pid"] == pid and value["owner_hwnd"] == owner["hwnd"] and value["owner_enabled"] is True
                and value["client"] == list(SIZE) and value["dpi"] == 96 and value["pending"] == 0
                and value["endpoint_count"] == 0 and value["engine_selection"] == 0
                and value["frame"] == value["audition"] == 0, "audio modeless/CI/idle observation")
        controls = value["controls"]; require(set(controls) == set(map(str, IDS)), "audio native control inventory")
        rectangles = []
        for c in controls.values():
            x,y,r,b = c["rect"]
            require(c["pid"] == pid and c["visible"] is True and type(c["enabled"]) is bool
                    and 0 <= x < r <= SIZE[0] and 0 <= y < b <= SIZE[1], "audio native control geometry/owner")
            require(all(max(x,a) >= min(r,d) or max(y,e) >= min(b,f) for a,e,d,f in rectangles), "audio native overlap")
            rectangles.append((x,y,r,b))
        require(controls["107"]["enabled"] is False and controls["108"]["enabled"] is False
                and controls["109"]["enabled"] is False and controls["110"]["enabled"] is True
                and controls["111"]["enabled"] is (value["step"] == "unpublished")
                and controls["117"]["enabled"] is (value["step"] in ("recorded", "recovered")), "audio truthful action authority")
        ordinal = value["command"]
        require(previous < ordinal <= len(commands) and commands[ordinal-1]["label"] == value["step"]+"_snapshot"
                and commands[ordinal-1]["request"] == dict(op="snapshot"), "audio observation transcript boundary")
        accessible(replies[ordinal]["result"], controls, pid); previous = ordinal
    for name in ("recorded", "unpublished"):
        capture(root / "fixtures" / report["fixtures"][name])
    before = report["fixture_before"]; after = inventory(root/"fixtures")
    require(report["fixture_after"] == after, "audio retained fixture inventory differs")
    allowed = report["fixtures"]["unpublished"] + "/capture.receipt"
    for name, value in before.items():
        require(after.get(name) == value, "audio source file changed: "+name)
    new = set(after)-set(before)
    require(allowed in new and all(n == allowed or n.startswith(report["fixtures"]["recorded"]+"/analysis-") for n in new)
            and not any(n.endswith("heard.mid") and n.startswith(report["fixtures"]["recorded"]+"/") for n in after), "audio unexpected publication/false analysis result")
    outcomes = [n for n in new if n.endswith("/outcome.manifest")]
    require(len(outcomes) == 1 and fields((root/"fixtures"/outcomes[0]).read_bytes(), "PIANINO-RECOGNITION-OUTCOME-1").get("status") == "failed",
            "audio missing model did not retain the actual failed attempt")
    require([v["step"] for v in report["captures"]] == ["opened", "recorded", "recovered"], "audio retained frames")
    for v in report["captures"]:
        w,h,rgb = png_pixels(checked(root,v["image"],4*1024*1024), SIZE)
        require((w,h) == SIZE and len(Counter(zip(rgb[::3],rgb[1::3],rgb[2::3]))) >= 8, "audio blank frame")
    return dict(schema=SCHEMA, passed=True, observations=len(observed), synthetic_packet_fixtures=True,
                actual_capture=False, inference=False, production_acceptance=False)


def self_test():
    controls = {str(i):dict(enabled=i in (110,118),text="") for i in (107,108,109,110,111,113,117,118)}
    controls["113"]["text"] = "Полный отчёт\r\n"
    nodes = [dict(automation_id=k,process_id=5,enabled=v["enabled"]) for k,v in controls.items()]
    node = next(n for n in nodes if n["automation_id"] == "113")
    node.update(control_type=50030,patterns=[10014],document_readonly=True,document_complete=True,document_text="Полный отчёт\n")
    base = dict(process_id=5,nodes=nodes); accessible(base,controls,5)
    count = 0
    for key,value in (("document_text","Полный"),("document_readonly",False),("document_complete",False),("patterns",[])):
        changed=json.loads(json.dumps(base));next(n for n in changed["nodes"] if n["automation_id"]=="113")[key]=value
        try: accessible(changed,controls,5)
        except ValueError: count+=1
        else: raise ValueError("audio negative reader control accepted")
    return dict(passed=True,reader_controls=count,native_execution=False)


if __name__ == "__main__":
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("--self-test",action="store_true")
    for key in ("path","exe","worker","bank","commit"):p.add_argument(key,nargs="?")
    a=p.parse_args();print(json.dumps(self_test() if a.self_test else verify(a.path,a.exe,a.worker,a.bank,a.commit),sort_keys=True))
