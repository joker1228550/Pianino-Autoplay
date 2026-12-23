#!/usr/bin/env python3
"""Two real UIA subscribers; source-bound native and independent transcript proof."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import time

VALUE = 30045
NAME = 30005
SCHEMA = "pianino.uia.property-advice.v1"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def readback(output, exe, commit):
    data = json.loads((output / "proof.json").read_text(encoding="utf-8"))
    require(data["schema"] == SCHEMA and data["commit"] == commit
            and data["exe_sha256"] == digest(exe), "unbound subscription receipt")
    require(data["passed"] is True and data["studio_exit"] == 0 and data["pid"] > 0,
            "native subscriber proof incomplete")
    pids = set()
    observed = {}
    for name in ("a", "b"):
        client = data["clients"][name]
        pids.add(client["client_startup"]["pid"])
        require(client["client_startup"]["ready"] and client["client_exit"] == 0,
                "client did not complete")
        file = output / name / "accessibility-client-transcript.jsonl"
        raw = file.read_bytes()
        require(client["transcript"]["bytes"] == len(raw)
                and client["transcript"]["sha256"] == digest(file), "client transcript changed")
        lines = raw.splitlines(keepends=True)
        require(len(lines) == len(client["commands"]) + 1, "incomplete client transcript")
        require(json.loads(lines[0]) == client["client"], "client bootstrap changed")
        replies = {}
        for i, (line, command) in enumerate(zip(lines[1:], client["commands"]), 1):
            require(command["ordinal"] == i
                    and command["response_bytes"] == len(line)
                    and command["response_sha256"] == hashlib.sha256(line).hexdigest(),
                    "client command response mismatch")
            response = json.loads(line)
            require(response["ok"] is True, "unconfirmed client command")
            replies[command["label"]] = (command["request"], response["result"])
        request, _ = replies["bind"]
        require(request["pid"] == data["pid"] and request["hwnd"] == data["hwnd"],
                "client bound wrong process")
        require(replies["subscribe"][0]["op"] ==
                ("watch-values" if name == "a" else "watch-values-and-names"),
                "subscription route changed")
        count = 0
        for label in (["both-a"] if name == "a" else ["both-b", "remaining-b"]):
            records = replies[label][1]
            current = sum(row["kind"] == "property" and row["automation_id"] == "controls.find"
                          and row["property_id"] == VALUE for row in records["records"])
            require(records["overflow"] is False and current > count,
                    "missing a new actual Value event without re-registering")
            count = current
        require(not any(c["request"]["op"] in ("watch-values", "watch-values-and-names")
                        for c in client["commands"] if c["label"] != "subscribe"),
                "remaining subscriber was silently re-registered")
        require(replies["detach"][0]["op"] == "unwatch", "missing removal")
        observed[name] = len(client["commands"])
    require(len(pids) == 2 and data["pid"] not in pids, "clients not independent")
    a, b, c = (data["observations"][key] for key in ("both", "remaining", "detached"))
    require(all(row["mode"] == 1 for row in (a,b,c))
            and a["value"] > 0 and a["name"] > 0 and b["value"] > 0
            and c["value"] == c["name"] == 0 and c["removes"] > 0,
            "provider subscription ownership changed")
    require(data["second_value"] != data["first_value"], "duplicate value mutation")
    return dict(commit=commit, clients=observed, passed=True,
                provider_observations=data["observations"],
                full_T34_accepted=False, physical_accepted=False)


def run(exe, bank, output, commit):
    import recognition_window as native
    from accessibility_window import Client
    from browser_window import Win32
    import ctypes as C
    from ctypes import wintypes as W

    require(re.fullmatch(r"[0-9a-f]{40}", commit) and
            subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == commit,
            "exact source commit required")
    output.mkdir(parents=True, exist_ok=False)
    data = dict(schema=SCHEMA, commit=commit, exe_sha256=digest(exe), passed=False,
                clients={}, observations={}, full_T34_accepted=False, physical_accepted=False)
    host = None
    handle = None
    clients = {}
    ui = Win32()

    def wait(predicate, name):
        until = time.monotonic() + 8
        while time.monotonic() < until:
            require(host.process.poll() is None and ui.is_window(host.main), "lost exact Studio")
            if predicate():
                return
            time.sleep(.12)
        raise ValueError("native subscription timeout: " + name)

    def metrics():
        return dict(adds=host.metric(991), removes=host.metric(992), mode=host.metric(993),
                    value=host.message(host.main, 0x8152, 994, VALUE),
                    name=host.message(host.main, 0x8152, 994, NAME),
                    emitted=host.metric(995), skipped=host.metric(996))

    def event_count(result):
        require(not result["overflow"], "unexpected UIA event flood")
        return sum(row["kind"] == "property" and row["automation_id"] == "controls.find"
                   and row["property_id"] == VALUE for row in result["records"])

    def check_events(client, label, previous=0):
        ordinal = 0
        def seen():
            nonlocal ordinal
            ordinal += 1
            result = client.call(label + "-poll-" + str(ordinal), "events")["result"]
            return event_count(result) > previous
        wait(seen, label)
        # Bind the exact final observed response into the named receipt.
        count = event_count(client.call(label, "events")["result"])
        require(count > previous, "observed event disappeared")
        return count

    try:
        journal = output / "runtime"
        journal.mkdir()
        host = native.HostedWindow(exe, bank, output / "profile", open_queue=False,
                                   diagnostics_dir=journal)
        data.update(pid=host.process.pid, hwnd=int(host.main))
        handle = ui.open_process(0x00101000, False, host.process.pid)
        require(handle and ui.process_id(handle) == host.process.pid, "wrong process handle")
        image, count = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(ui.process_image(handle, 0, image, C.byref(count))
                and Path(image.value).resolve(strict=True) == exe, "wrong executable")
        for name, op in (("a", "watch-values"), ("b", "watch-values-and-names")):
            folder = output / name
            folder.mkdir()
            evidence = dict(commands=[])
            data["clients"][name] = evidence
            client = Client(folder, evidence, startup_timeout=45)
            clients[name] = client
            client.call("bind", "bind", hwnd=int(host.main), pid=host.process.pid)
            client.call("subscribe", op)
        a, b = clients["a"], clients["b"]
        wait(lambda: metrics()["mode"] == 1 and metrics()["value"] > 0
             and metrics()["name"] > 0, "root receives property advice")
        data["observations"]["both"] = metrics()
        b.call("open-controls", "invoke", id="home.controls")
        wait(lambda: host.metric(120) == 1, "controls")
        b.call("open-search", "invoke", id="controls.find")
        wait(lambda: host.metric(133) == 1, "search focus")
        first, second = "диагностика", "отчёт"
        b.call("first-value", "set-value", id="controls.find", text=first)
        require(b.call("first-read", "node", id="controls.find")["result"]["value"] == first,
                "first value not applied")
        data["first_value"] = first
        check_events(a, "both-a")
        previous = check_events(b, "both-b")
        a.call("detach", "unwatch")
        a.finish()
        del clients["a"]
        wait(lambda: metrics()["mode"] == 1 and metrics()["value"] > 0,
             "remaining subscriber retains its interest")
        data["observations"]["remaining"] = metrics()
        # Do not re-register B: the already subscribed client must remain
        # functional after A has detached. Capture any late first-value
        # event before issuing the distinct next mutation.
        previous = max(previous, event_count(b.call("before-second", "events")["result"]))
        b.call("second-value", "set-value", id="controls.find", text=second)
        require(b.call("second-read", "node", id="controls.find")["result"]["value"] == second,
                "second value not applied")
        data["second_value"] = second
        check_events(b, "remaining-b", previous)
        b.call("detach", "unwatch")
        wait(lambda: metrics()["mode"] == 1 and metrics()["value"] == 0
             and metrics()["name"] == 0, "last subscriber removed")
        data["observations"]["detached"] = metrics()
        b.finish()
        del clients["b"]
        host.close()
        data["studio_exit"] = host.process.returncode
        require(data["studio_exit"] == 0, "Studio did not exit normally")
        data["passed"] = True
    except BaseException as error:
        data["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        for client in clients.values():
            client.cleanup()
        if host is not None:
            host.abort()
        if handle:
            ui.close_handle(handle)
        (output / "proof.json").write_text(json.dumps(data, ensure_ascii=False, indent=2)+"\n",
                                          encoding="utf-8")
    return readback(output, exe, commit)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("commit")
    p.add_argument("--bank", type=Path)
    p.add_argument("--readback", action="store_true")
    a = p.parse_args()
    exe = a.exe.resolve(strict=True)
    output = a.output.resolve()
    result = readback(output, exe, a.commit) if a.readback else run(
        exe, a.bank.resolve(strict=True), output, a.commit)
    print(json.dumps(result, sort_keys=True))
