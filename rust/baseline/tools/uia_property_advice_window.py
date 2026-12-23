#!/usr/bin/env python3
"""Actual native root advisory callbacks with two independent MTA clients.
No injected action, property event, resource threshold or mock COM server.
"""
import argparse
import hashlib
import json
from pathlib import Path
import time

from accessibility_window import Client
from recognition_window import HostedWindow

METRICS = ("added", "removed", "allowed", "skipped", "uncertain",
           "value", "name", "wildcard")


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def run(exe, bank, folder, commit):
    folder.mkdir(parents=True, exist_ok=False)
    report = dict(schema="pianino.uia-advisory.v1", commit=commit,
                  executable_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
                  passed=False, root_cause_proven=False, full_T34_accepted=False,
                  observations=[], clients=[])
    host = None
    clients = []
    try:
        host = HostedWindow(exe, bank, folder / "profile", open_queue=False)
        report["studio_pid"] = host.process.pid
        report["owner_hwnd"] = int(host.main)

        def sample(label):
            values = {key: host.metric(1010+i) for i, key in enumerate(METRICS)}
            require(all(type(v) is int and v >= 0 for v in values.values()),
                    "candidate metrics unavailable")
            require(values["uncertain"] == 0,
                    "advice bookkeeping became uncertain; candidate must not be admitted")
            report["observations"].append(dict(label=label, **values))
            return values

        def active(label, name=False):
            def registered():
                values = sample(label)
                return (values["value"] > 0 or values["wildcard"] > 0) and (
                    not name or values["name"] > 0 or values["wildcard"] > 0)
            host.wait(registered, label, seconds=8)

        def received(client, label, property_id=30045):
            for n in range(24):
                result = client.call(label + "-" + str(n), "events")["result"]
                require(result["overflow"] is False, "event overflow")
                for row in result["records"]:
                    if (row["kind"] == "property" and row["property_id"] == property_id
                            and row["automation_id"] == "controls.find"):
                        report.setdefault("delivered_events", []).append(dict(label=label, **row))
                        return
                time.sleep(.12)
            raise AssertionError("requested property notification absent: " + label)

        for index in range(2):
            path = folder / ("client-" + str(index+1))
            path.mkdir()
            evidence = dict(commands=[])
            report["clients"].append(evidence)
            client = Client(path, evidence, startup_timeout=45)
            clients.append(client)
            client.call("bind-owned-root", "bind", hwnd=int(host.main), pid=host.process.pid)
        a, b = clients
        initial = sample("initial")
        a.call("open-settings", "invoke", id="home.controls")
        host.wait(lambda: host.metric(120) == 1, "ordinary settings")
        a.call("open-search", "invoke", id="controls.find")
        host.wait(lambda: host.metric(133) == 1, "ordinary search focused")
        a.call("watch-value", "watch-values")
        active("first-registration")
        b.call("watch-value-and-name", "watch-values-and-names")
        active("overlap-registration", name=True)
        before = sample("before-first-change")
        a.call("first-change", "set-value", id="controls.find", text="диагностика отчёт")
        received(a, "first-client")
        received(b, "second-client")
        after = sample("after-first-change")
        require(after["added"] > initial["added"] and after["allowed"] > before["allowed"],
                "no actual advised property dispatch")
        a.call("unwatch-first", "unwatch")
        active("second-still-registered")
        before = sample("before-second-change")
        b.call("second-change", "set-value", id="controls.find", text="помощь")
        # Client event list is cumulative; require a fresh received ordinal.
        first_ordinal = report["delivered_events"][-1]["ordinal"]
        found = False
        for n in range(24):
            result = b.call("second-after-removal-" + str(n), "events")["result"]
            require(result["overflow"] is False, "event overflow")
            matches = [row for row in result["records"]
                       if row["ordinal"] > first_ordinal and row["kind"] == "property"
                       and row["property_id"] == 30045
                       and row["automation_id"] == "controls.find"]
            if matches:
                report["delivered_events"].append(dict(label="second-after-first-removed", **matches[-1]))
                found = True
                break
            time.sleep(.12)
        require(found and sample("after-second-change")["allowed"] > before["allowed"],
                "remaining subscriber lost its notification")
        b.call("unwatch-second", "unwatch")
        host.wait(lambda: host.metric(1011) > initial["removed"], "actual removal callback", seconds=8)
        sample("both-removed")
        # Broad legacy event route must still receive a value notification.
        a.call("watch-all-supported", "watch")
        active("broad-registration", name=True)
        a.call("broad-change", "set-value", id="controls.find", text="импорт midi")
        received(a, "broad-client")
        sample("after-broad-change")
        a.call("unwatch-broad", "unwatch")
        for client in clients:
            client.finish()
        clients.clear()
        host.tap(27)
        host.close()
        report["process_exit"] = host.process.returncode
        report["passed"] = True
    finally:
        for client in clients:
            if not client.log.closed:
                client.cleanup()
        if host is not None:
            host.abort()
        (folder / "advice.json").write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n",
                                           encoding="utf-8")
    print(json.dumps(dict(passed=True, commit=commit, actual_clients=2,
                          property_events=len(report["delivered_events"]),
                          final=report["observations"][-1],
                          root_cause_proven=False, full_T34_accepted=False), sort_keys=True))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe", type=Path)
    p.add_argument("bank", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("commit")
    args = p.parse_args()
    run(args.exe.resolve(strict=True), args.bank.resolve(strict=True), args.folder.resolve(), args.commit)
