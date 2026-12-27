"""Owned keyboard route and strict transcript controls, never native evidence."""
import copy
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import types
import unittest
from unittest.mock import patch

import portable_stock
import portable_stock_receipt as proof

HOME_ORDER = tuple("navigation." + name for name in
    ("studio", "learning", "midi", "notes", "import", "recognition", "settings", "help")) + tuple(
    "home." + name for name in ("open", "new", "music", "versions", "controls", "recognition", "import"))
IMPORT_IDS = ("import.stock", "import.results", "import.source", "import.destination", "import.proceed")


def snapshot(pid, focused=None, *, ids=HOME_ORDER):
    rows = []
    for index, name in enumerate(("pianino.studio", *ids)):
        rows.append(dict(automation_id=name, runtime_id=[42, index + 1], process_id=pid,
            name=name, parent="pianino.studio" if index else "",
            control_type=50000 if index else 50033, enabled=True, focusable=bool(index),
            focused=focused == name, offscreen=False, control=True, content=True,
            bounds_empty=False, bounds=[0, 0, 20, 20], patterns=[10000] if index else []))
    return dict(process_id=pid, focused=focused or "", nodes=rows)


class NavigationClient:
    def __init__(self, *, order=HOME_ORDER, retry=False, wrong=False, error=None):
        self.order, self.retry, self.wrong, self.error = order, retry, wrong, error
        self.evidence = dict(commands=[], navigation=[], keyboard=[])
        self.tabs = 0

    def call(self, label, operation, **args):
        assert operation == "snapshot", "Navigation must never use UIA focus or invoke"
        self.evidence["commands"].append(dict(label=label, request=dict(op=operation)))
        if self.error:
            return dict(ok=False, error=self.error, hresult=proof.STALE_HRESULT)
        if self.retry and label.endswith("_snapshot_0"):
            return dict(ok=False, error=proof.STALE, hresult=proof.STALE_HRESULT)
        at = 0 if self.wrong else self.tabs - 1
        focused = self.order[at % len(self.order)] if self.tabs else None
        return dict(ok=True, result=snapshot(81, focused, ids=tuple(dict.fromkeys((*self.order, proof.TARGET)))))

    def press(self, key):
        assert key == 9, "The Home observer cannot enter a control"
        self.tabs += 1
        self.evidence["keyboard"].append(key)


def navigate(client, *, values=None):
    owner = dict(name="Pianino128", pid=81, hwnd=41)
    app = types.SimpleNamespace(process=types.SimpleNamespace(poll=lambda: None))
    values = proof.HOME_VALUES if values is None else values
    with patch.object(portable_stock.time, "sleep"):
        portable_stock.reach_home_import(app, client, owner, client.press,
                                        lambda key: values[str(key)])


class RouteFixture:
    def __init__(self):
        self.report = dict(schema=proof.SCHEMA, commit="a" * 40, passed=True,
            exe_sha256="b" * 64, worker_sha256="c" * 64, portable_sha256="d" * 64,
            physical_input=False, physical_playback_verified=False, release_accepted=False,
            bounds=proof.bounds(), clean_exits=2, client_exit=0, commands=[], processes=[],
            navigation=[], observations=[], keyboard=[],
            client_startup=dict(phase="client-bootstrap", ready=True, timeout_ms=45000,
                                startup_ms=12, pid=300, exit_code=None),
            client=dict(ready=True, apartment="MTA", api="System.Windows.Automation"))
        self.replies = [self.report["client"]]
        for number, (name, tab) in enumerate(proof.OWNERS, 1):
            owner = dict(name=name, tab=tab, pid=80 + number, hwnd=40 + number)
            self.report["processes"].append(owner)
            self.call(name + "_bind", dict(op="bind", pid=owner["pid"], hwnd=owner["hwnd"]),
                      dict(process_id=owner["pid"], automation_id="pianino.studio"))
            route = {key: owner[key] for key in ("name", "pid", "hwnd")}
            route["observations"] = []
            self.report["navigation"].append(route)
            for ordinal, focused in enumerate((None, *HOME_ORDER)):
                if ordinal:
                    self.report["keyboard"].append(dict(name=name, pid=owner["pid"],
                        hwnd=owner["hwnd"], key=9))
                # Both permitted retries appear in real transcript order: a
                # retired read, then an unchanged read after a single Tab.
                attempt = 0
                if ordinal == 1:
                    self.call(f"{name}_home_{ordinal}_snapshot_{attempt}", dict(op="snapshot"),
                              reply=dict(ok=False, error=proof.STALE, hresult=proof.STALE_HRESULT))
                    attempt += 1
                    self.call(f"{name}_home_{ordinal}_snapshot_{attempt}", dict(op="snapshot"),
                              snapshot(owner["pid"]))
                    attempt += 1
                self.call(f"{name}_home_{ordinal}_snapshot_{attempt}", dict(op="snapshot"),
                          snapshot(owner["pid"], focused))
                route["observations"].append(dict(ordinal=ordinal, focused=focused,
                    command=len(self.report["commands"]), keyboard=len(self.report["keyboard"]),
                    values=dict(proof.HOME_VALUES)))
            self.report["keyboard"].extend(dict(name=name, pid=owner["pid"], hwnd=owner["hwnd"], key=key)
                                            for key in proof.KEYS_AFTER_HOME)
            focus = {"tab": "import.stock" if tab == 1 else "import.results",
                     "source": "import.source", "preview": "import.proceed", "overwrite": "import.proceed"}
            for step in proof.STEPS:
                if step in focus:
                    self.call(name + "_" + step + "_focus",
                              dict(op="focus", id=focus[step], text="", number=0), True)
                expected = dict(focus, destination_tab="import.destination",
                                proceed_tab="import.proceed").get(step)
                home = step == "returned_home"
                self.call(name + "_" + step, dict(op="snapshot"),
                          snapshot(owner["pid"], expected, ids=HOME_ORDER if home else IMPORT_IDS))
                values = {str(key): 0 for key in proof.METRICS}
                values.update({"315": 1, "317": int(not home), "323": 0 if step == "tab" else tab,
                    "319": int(step == "preview_ready"), "320": int(step == "overwrite_refused"),
                    "321": int(step in ("copied", "overwrite"))})
                self.report["observations"].append(dict(name=name, step=step, pid=owner["pid"],
                    hwnd=owner["hwnd"], command=len(self.report["commands"]), values=values))
        self.call("client_quit", dict(op="quit"), True)

    def call(self, label, request, result=None, *, reply=None):
        self.report["commands"].append(dict(ordinal=len(self.report["commands"]) + 1,
                                            label=label, request=request))
        self.replies.append(dict(ok=True, result=result) if reply is None else reply)

    def seal(self):
        lines = [(json.dumps(reply, separators=(",", ":")) + "\n").encode() for reply in self.replies]
        for command, raw in zip(self.report["commands"], lines[1:], strict=True):
            command.update(response_bytes=len(raw), response_sha256=sha256(raw).hexdigest())
        transcript, stderr = b"".join(lines), b""
        for key, raw, suffix in (("transcript", transcript, "transcript.jsonl"),
                                 ("stderr", stderr, "stderr.txt")):
            self.report[key] = dict(file="accessibility-client-portable-stock-" + suffix,
                                    bytes=len(raw), sha256=sha256(raw).hexdigest())
        return self.report, transcript, stderr

    def reply(self, label):
        at = next(index for index, command in enumerate(self.report["commands"], 1)
                  if command["label"] == label)
        return self.replies[at]


class HomeNavigation(unittest.TestCase):
    def test_r2_reaches_import_after_real_navigation_and_home_actions(self):
        self.assertEqual(HOME_ORDER[6], "navigation.settings")  # Old seven-Tab failure.
        client = NavigationClient()
        navigate(client)
        self.assertEqual(client.tabs, 15)
        visits = client.evidence["navigation"][0]["observations"]
        self.assertEqual([row["focused"] for row in visits], [None, *HOME_ORDER])
        self.assertEqual(client.evidence["keyboard"], [9] * 15)

    def test_retries_only_read_and_do_not_duplicate_tab(self):
        client = NavigationClient(retry=True)
        navigate(client)
        self.assertEqual(client.tabs, 15)
        self.assertEqual(len(client.evidence["commands"]), 32)

    def test_changed_home_order_is_observed_instead_of_assuming_a_tab_count(self):
        for order in (HOME_ORDER[-7:], ("navigation.studio", proof.TARGET)):
            with self.subTest(order=order):
                client = NavigationClient(order=order)
                navigate(client)
                self.assertEqual(client.tabs, len(order))

    def test_stuck_or_cyclic_focus_is_refused_without_enter(self):
        for client in (NavigationClient(wrong=True), NavigationClient(order=HOME_ORDER[:3])):
            with self.subTest(client=client), self.assertRaises(ValueError):
                navigate(client)
            self.assertNotIn(13, client.evidence["keyboard"])
            self.assertLessEqual(client.tabs, proof.MAX_TABS)

    def test_state_change_nontransient_error_and_exhausted_reads_are_refused(self):
        for client, values in ((NavigationClient(), dict(proof.HOME_VALUES, **{"0": 1})),
                               (NavigationClient(error="System.InvalidOperationException"), None),
                               (NavigationClient(error=proof.STALE), None)):
            with self.subTest(client=client), self.assertRaises(ValueError):
                navigate(client, values=values)
            self.assertEqual(client.tabs, 0)

    def test_invisible_disabled_ambiguous_or_foreign_control_is_not_a_target(self):
        baseline = snapshot(81, proof.TARGET)
        for field, value in (("enabled", False), ("offscreen", True), ("focusable", False),
                             ("control_type", 50020), ("patterns", [])):
            changed = copy.deepcopy(baseline)
            changed["nodes"][-1][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                proof.home_focus(changed, 81)
        changed = copy.deepcopy(baseline)
        changed["nodes"][1]["focused"] = True
        with self.assertRaises(ValueError):
            proof.home_focus(changed, 81)
        with self.assertRaises(ValueError):
            proof.home_focus(baseline, 82)


class Readback(unittest.TestCase):
    def test_complete_two_owner_route_binds_each_tab_and_preserves_all_transfer_gates(self):
        fixture = RouteFixture()
        result = proof.verify(*fixture.seal())
        self.assertEqual(result["home_tabs"], [15, 15])
        self.assertEqual(result["transient_reads"], 2)
        self.assertEqual(result["observations"], 22)
        self.assertEqual(result["keyboard_events"], 58)
        self.assertFalse(result["release_accepted"])

    def test_saved_receipt_roundtrip_and_client_bytes_are_checked(self):
        report, transcript, stderr = RouteFixture().seal()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "portable-stock-uia.json"
            path.write_text(json.dumps(report), encoding="utf-8")
            (root / report["transcript"]["file"]).write_bytes(transcript)
            log = root / report["stderr"]["file"]
            log.write_bytes(stderr)
            self.assertTrue(proof.verify_files(path)["passed"])
            log.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                proof.verify_files(path)

    def test_missing_owner_navigation_key_focus_or_readback_binding_is_rejected(self):
        changes = (
            lambda r: r.update(schema="pianino.stock-transfer.keyboard.v1"),
            lambda r: r.update(passed=False),
            lambda r: r.update(release_accepted=True),
            lambda r: r["navigation"].pop(),
            lambda r: r["keyboard"].pop(0),
            lambda r: r["keyboard"][0].update(key=13),
            lambda r: r["processes"][1].update(pid=r["processes"][0]["pid"]),
            lambda r: r["navigation"][0].update(hwnd=999),
            lambda r: r["navigation"][0]["observations"][-1].update(focused="navigation.settings"),
            lambda r: r["navigation"][0]["observations"][2].update(command=1),
            lambda r: r["navigation"][0]["observations"][2].update(keyboard=0),
            lambda r: r["navigation"][0]["observations"][2]["values"].update({"0": 1}),
            lambda r: r["navigation"][0]["observations"][2]["values"].update({"315": True}),
            lambda r: r["processes"][0].update(tab=True),
            lambda r: r["bounds"].update(tabs=1000),
            lambda r: r["client_startup"].update(ready=False),
            lambda r: r["client_startup"].update(startup_ms=45001),
            lambda r: r["observations"][4]["values"].update({"319": 0}),
            lambda r: r["observations"][5]["values"].update({"319": 1}),
            lambda r: r["observations"][7]["values"].update({"321": 0}),
            lambda r: r["observations"][9]["values"].update({"320": 0}),
            lambda r: r["observations"][10]["values"].update({"317": 1}),
        )
        for index, change in enumerate(changes):
            fixture = RouteFixture()
            change(fixture.report)
            with self.subTest(index=index), self.assertRaises(ValueError):
                proof.verify(*fixture.seal())

    def test_rehashed_wrong_ui_replies_or_mutating_home_command_are_rejected(self):
        changes = (
            lambda f: f.reply("Pianino128_home_15_snapshot_0")["result"].update(process_id=999),
            lambda f: f.reply("Pianino128_home_1_snapshot_0").update(error="UnexpectedError"),
            lambda f: f.reply("Pianino128_home_1_snapshot_0").update(hresult=0),
            lambda f: f.reply("Pianino128_home_15_snapshot_0").update(ok=False, error=proof.STALE,
                                                                               hresult=proof.STALE_HRESULT),
            lambda f: f.reply("Pianino128_home_1_snapshot_1").update(result=snapshot(81, "navigation.studio")),
            lambda f: f.reply("Pianino128_home_15_snapshot_0").update(result=snapshot(81, "navigation.settings")),
            lambda f: f.reply("Pianino128_tab_focus").update(result=False),
            lambda f: f.reply("Pianino128_destination_tab").update(result=snapshot(81, "import.source", ids=IMPORT_IDS)),
            lambda f: f.report["commands"][1].update(request=dict(op="invoke", id=proof.TARGET)),
            lambda f: f.reply("client_quit").update(result=False),
        )
        for index, change in enumerate(changes):
            fixture = RouteFixture()
            change(fixture)
            with self.subTest(index=index), self.assertRaises(ValueError):
                proof.verify(*fixture.seal())

    def test_shared_client_budget_covers_both_bounded_routes(self):
        self.assertEqual(proof.MAX_UIA_COMMANDS, 1353)
        self.assertLessEqual(proof.MAX_UIA_COMMANDS, proof.CLIENT_COMMAND_LIMIT)
        script = Path(__file__).with_name("accessibility_client.ps1").read_text(encoding="utf-8")
        self.assertIn("ValidateSet(256,8192)", script.replace(" ", ""))


if __name__ == "__main__":
    unittest.main()
