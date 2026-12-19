"""Read the retained Portable stock-transfer proof; never run its programs.

The UIA transcript and owned state transitions are checked locally. The original
128 scores and temporary result-history files are not retained here: their byte
comparisons remain assertions of the exact, successful CI helper. This reader
does not claim to repeat those imports or to validate physical keyboard input.
"""
import ast
import base64
from collections import Counter
import csv
from hashlib import sha256
import io
import json
import math
from pathlib import PurePosixPath
import re
import subprocess
import zipfile


KIT = "Pianino_Studio_3.18.7_Stock_Import.zip"
STOCK = "portable-stock.json"
CORPUS = "profile-corpus.json"
UIA = "window/portable-stock-uia.json"
TRANSCRIPT = "window/accessibility-client-portable-stock-transcript.jsonl"
STDERR = "window/accessibility-client-portable-stock-stderr.txt"
METRICS = (0, 43, 315, 317, 318, 319, 320, 321, 323)
OWNERS = (("Pianino128", 1), ("PianinoResults", 2))
STEPS = ("tab", "source", "destination_tab", "preview", "preview_ready", "cancelled",
         "proceed_tab", "copied", "overwrite", "overwrite_refused", "returned_home")
KEYS = (*([9] * 7), 13, 13, 13, 9, 13, 13, 27, 9, 13, 13, 13, 13, 13, 27)
SOURCE_FILES = (
    *("rust/baseline/tools/" + name for name in (
        "portable_stock.py", "portable_stock.ps1", "profile_corpus.py", "profile_plan.py",
        "recognition_window.py", "accessibility_window.py", "accessibility_receipt.py",
        "accessibility_client.cs", "accessibility_client.ps1", "accessibility_fixture.py",
        "desktop_settings_window.py", "desktop_settings_receipt.py", "browser_window.py",
        "browser_receipt.py", "accessibility_versions_fixture.py", "webview2_loader.py")),
    "rust/scripts/check_performance_import.py", "rust/baseline/reference.json",
    "rust/progress/M1-sheets/catalog.csv", ".github/scripts/rust_candidate_receipt.py",
    ".github/workflows/pianino-rust3187-reference.yml",
    *("rust/crates/neon/src/" + name for name in (
        "win.rs", "win/home.rs", "win/import.rs", "win/import/drafts.rs", "canvas/import.rs",
        "win/accessibility.rs", "win/accessibility/import.rs", "win/accessibility/actions.rs",
        "win/accessibility/scene.rs", "win/accessibility/provider.rs", "accessibility.rs",
        "bin/pianino-profile.rs", "bin/profile/plan.rs", "bin/profile/stock.rs",
        "bin/profile/stock.tsv", "bin/profile/performance.rs", "bin/profile/destination.rs")),
)


def require(value, reason):
    if not value:
        raise ValueError(reason)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate stock proof JSON field: " + key)
        result[key] = value
    return result


def parse(raw):
    def invalid(value):
        raise ValueError("invalid stock proof number: " + value)
    return json.loads(raw, object_pairs_hook=unique, parse_constant=invalid)


def digest(raw):
    return sha256(raw).hexdigest()


def descriptor(raw, name):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def plain_file(root, name, maximum=16 << 20):
    require(isinstance(name, str) and name and "\\" not in name and ":" not in name, "invalid stock evidence path")
    relative = PurePosixPath(name)
    require(not relative.is_absolute() and relative.as_posix() == name and ".." not in relative.parts, "unsafe stock evidence path")
    path = root.joinpath(*relative.parts)
    require(not root.is_symlink() and not any(root.joinpath(*relative.parts[:i]).is_symlink()
            for i in range(1, len(relative.parts) + 1)), "linked stock evidence path")
    require(path.is_file() and path.stat().st_size <= maximum, "missing or oversized stock evidence: " + name)
    path.resolve(strict=True).relative_to(root.resolve(strict=True))
    return path.read_bytes()


def checked_file(root, row, maximum=16 << 20):
    require(type(row["bytes"]) is int and row["bytes"] >= 0
            and isinstance(row["sha256"], str) and re.fullmatch("[0-9a-f]{64}", row["sha256"]), "invalid stock file descriptor")
    raw = plain_file(root, row["file"], maximum)
    require(descriptor(raw, row["file"]) == {key: row[key] for key in ("file", "bytes", "sha256")}, "stock evidence bytes differ: " + row["file"])
    return raw


def sources(repo, commit):
    require(isinstance(commit, str) and re.fullmatch("[0-9a-f]{40}", commit), "invalid stock source commit")
    records, data = [], {}
    for name in SOURCE_FILES:
        raw = plain_file(repo, name)
        exact = subprocess.check_output(["git", "show", commit + ":" + name], cwd=repo)
        require(raw == exact, "stock verification source differs from Git: " + name)
        if name.endswith(".py"):
            ast.parse(raw, name)
        records.append(descriptor(raw, name))
        data[name] = raw
    return records, data


def literal(raw, name):
    matches = [node.value for node in ast.parse(raw).body if isinstance(node, ast.Assign)
               and any(isinstance(target, ast.Name) and target.id == name for target in node.targets)]
    require(len(matches) == 1, "stock source constant absent/duplicated: " + name)
    return ast.literal_eval(matches[0])


def owned_tree(value, pid):
    require(isinstance(value, dict) and value.get("process_id") == pid, "stock UIA snapshot owner differs")
    rows = value.get("nodes")
    require(isinstance(rows, list) and 2 <= len(rows) <= 512, "stock UIA tree is empty or unbounded")
    nodes, identities = {}, set()
    for row in rows:
        name, runtime = row.get("automation_id"), row.get("runtime_id")
        require(isinstance(name, str) and 0 < len(name) <= 256 and name not in nodes, "stock UIA identity differs")
        require(row.get("process_id") == pid and isinstance(row.get("name"), str) and row["name"], "stock UIA child/name owner differs")
        require(isinstance(runtime, list) and 2 <= len(runtime) <= 16 and all(type(v) is int for v in runtime)
                and tuple(runtime) not in identities, "stock UIA runtime identity differs")
        identities.add(tuple(runtime))
        require(type(row.get("control_type")) is int and 50000 <= row["control_type"] <= 50040, "stock UIA role differs")
        require(all(type(row.get(key)) is bool for key in ("enabled", "focusable", "focused", "offscreen", "bounds_empty")), "stock UIA state type differs")
        bounds = row.get("bounds")
        require(isinstance(bounds, list) and len(bounds) == 4 and all(type(v) in (int, float) and math.isfinite(v) for v in bounds)
                and bounds[2] >= 0 and bounds[3] >= 0, "stock UIA bounds differ")
        require(row["offscreen"] or not row["bounds_empty"] and bounds[2] > 0 and bounds[3] > 0, "stock UIA visible control has no area")
        nodes[name] = row
    require(nodes.get("pianino.studio", {}).get("control_type") == 50033, "stock native UIA root absent")
    for name, row in nodes.items():
        parent = row.get("parent")
        require(isinstance(parent, str) and parent != name, "stock UIA parent invalid")
        chain = {name}
        while name != "pianino.studio" and parent != "pianino.studio":
            require(parent in nodes and parent not in chain, "stock UIA parent escaped or cycled")
            chain.add(parent)
            parent = nodes[parent].get("parent")
    require(isinstance(value.get("focused"), str), "stock UIA focus missing")
    return nodes


def command_contract(owners):
    result = []
    for owner in owners:
        name, tab = owner["name"], owner["tab"]
        result.append((name + "_bind", dict(op="bind", pid=owner["pid"], hwnd=owner["hwnd"])))
        focus = {"tab": "import.stock" if tab == 1 else "import.results",
                 "source": "import.source", "preview": "import.proceed", "overwrite": "import.proceed"}
        for step in STEPS:
            if step in focus:
                result.append((name + "_" + step + "_focus", dict(op="focus", id=focus[step], text="", number=0)))
            result.append((name + "_" + step, dict(op="snapshot")))
    result.append(("client_quit", dict(op="quit")))
    return result


def transcript(root, report, inventory):
    require(report.get("passed") is True and report.get("clean_exits") == len(OWNERS)
            and type(report.get("clean_exits")) is int and type(report.get("client_exit")) is int
            and report["client_exit"] == 0 and "failure" not in report, "stock GUI proof did not complete")
    require(all(report.get(key) is False for key in ("physical_input", "physical_playback_verified", "release_accepted")), "stock GUI proof escalates scope")
    owners = report.get("processes", [])
    require([(row.get("name"), row.get("tab")) for row in owners] == list(OWNERS), "stock GUI process coverage differs")
    require(all(type(row.get(key)) is int and row[key] > 0 for row in owners for key in ("pid", "hwnd")), "stock GUI process owner invalid")
    require(report.get("keyboard") == [dict(name=row["name"], pid=row["pid"], hwnd=row["hwnd"], key=key)
            for row in owners for key in KEYS], "stock Enter/Tab/Escape path differs")
    for field, name in (("transcript", TRANSCRIPT), ("stderr", STDERR)):
        row = report[field]
        require(row["file"] == PurePosixPath(name).name, "stock client log path differs")
        require(dict(row, file=name) == inventory[name], "stock client log descriptor differs from artifact")
    raw = checked_file(root, inventory[TRANSCRIPT], 8 << 20)
    checked_file(root, inventory[STDERR], 8 << 20)
    lines = raw.splitlines(keepends=True)
    require(lines and all(line.endswith(b"\n") and len(line) <= 1 << 20 for line in lines), "stock UIA transcript framing differs")
    replies = [parse(line) for line in lines]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(replies[0] == report.get("client") == ready, "stock proof lacks real MTA UIA client")
    commands, contract = report.get("commands", []), command_contract(owners)
    require(len(commands) == len(contract) and len(replies) == len(commands) + 1, "stock UIA command coverage differs")
    for index, (row, (label, request)) in enumerate(zip(commands, contract), 1):
        require(type(row.get("ordinal")) is int and row["ordinal"] == index and row.get("label") == label
                and row.get("request") == request, "stock UIA command order/operation differs")
        require(type(row.get("response_bytes")) is int and row["response_bytes"] == len(lines[index])
                and row.get("response_sha256") == digest(lines[index]), "stock UIA response bytes differ")
        require(replies[index].get("ok") is True, "stock UIA command failed")
        if request["op"] == "bind":
            owner = next(owner for owner in owners if label.startswith(owner["name"] + "_"))
            reply = replies[index]["result"]
            require(isinstance(reply, dict) and reply.get("process_id") == owner["pid"]
                    and reply.get("automation_id") == "pianino.studio", "stock UIA bind target differs")
        elif request["op"] == "focus":
            require(replies[index].get("result") is True, "stock UIA focus was not acknowledged")
    require(replies[-1].get("result") is True, "stock client did not acknowledge quit")
    observed = report.get("observations", [])
    require([(row.get("name"), row.get("step")) for row in observed] ==
            [(owner["name"], step) for owner in owners for step in STEPS], "stock observation coverage differs")
    by_name = {row["name"]: row for row in owners}
    for row in observed:
        owner, step = by_name[row["name"]], row["step"]
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"], "stock observation owner differs")
        index = row.get("command")
        require(type(index) is int and 1 <= index <= len(commands)
                and commands[index - 1]["request"] == dict(op="snapshot")
                and commands[index - 1]["label"] == row["name"] + "_" + step, "stock observation not bound to its UIA snapshot")
        snapshot = replies[index]["result"]
        nodes = owned_tree(snapshot, owner["pid"])
        values = row.get("values", {})
        require(set(values) == {str(key) for key in METRICS} and all(type(value) is int for value in values.values()), "stock metric inventory/type differs")
        require(values["0"] == values["43"] == 0 and values["315"] == 1, "stock route started playback or activated a document")
        if step == "returned_home":
            require(values["317"] == 0 and "home.import" in nodes and not any(name.startswith("import.") for name in nodes), "stock route failed to return home")
            continue
        require(values["317"] == 1 and values["318"] == 0 and values["323"] == (0 if step == "tab" else owner["tab"]), "stock tab or request ownership differs")
        require((values["319"], values["320"], values["321"]) ==
                (int(step == "preview_ready"), int(step == "overwrite_refused"), int(step in ("copied", "overwrite"))), "stock preview/cancel/copy/overwrite state differs")
        require(not any(name.startswith("import.draft.") for name in nodes), "stock proof entered the draft route")
        expected_focus = {"tab": "import.stock" if owner["tab"] == 1 else "import.results", "source": "import.source",
            "destination_tab": "import.destination", "preview": "import.proceed", "proceed_tab": "import.proceed", "overwrite": "import.proceed"}.get(step)
        if expected_focus:
            node = nodes.get(expected_focus, {})
            require(snapshot["focused"] == expected_focus and node.get("focused") is True and node.get("enabled") is True
                    and node.get("focusable") is True and node.get("offscreen") is False, "stock keyboard focus differs")
    return dict(processes=len(owners), clean_exits=report["clean_exits"], client_exit=report["client_exit"],
                commands=len(commands), observations=len(observed), keyboard_events=len(report["keyboard"]),
                owned_tabs=[row["tab"] for row in owners], state_and_transcript_readback=True, no_activation=True, autoplay=False)


def stock_metadata(data):
    rows = list(csv.DictReader(io.StringIO(data["rust/progress/M1-sheets/catalog.csv"].decode("utf-8"))))
    songs = parse(data["rust/baseline/reference.json"])["songs"]
    by_hash = {row["sha256"]: row for row in songs}
    require(len(rows) == len(songs) == len(by_hash) == len({row["sha256"] for row in rows}) == 128
            and set(by_hash) == {row["sha256"] for row in rows}, "stock Git catalog coverage differs")
    scores, samples = [], {}
    for index, row in enumerate(rows, 1):
        song = by_hash[row["sha256"]]
        original = song["file"].removeprefix("App/playlist/")
        require(song["file"] == "App/playlist/" + original and original.endswith(".txt")
                and not set('/\\:*?"<>|').intersection(original)
                and song["format"] == row["version"] and type(song["bytes"]) is int and song["bytes"] > 0,
                "stock Git score identity differs")
        scores.append(dict(original=original, name=f"{index:03} {original[:-4]}.autoplay",
                           sha256=row["sha256"], bytes=song["bytes"]))
        samples.setdefault(row["version"], dict(sha256=row["sha256"], attacks=int(row["attacks"])))
    archives = literal(data["rust/baseline/tools/profile_corpus.py"], "ARCHIVES")
    require(set(samples) == {"2.2c", "3.0", "3.2"}, "stock format sample coverage differs")
    payload = json.dumps(dict(archives=archives, scores=scores), ensure_ascii=False).encode()
    script = data["rust/baseline/tools/portable_stock.ps1"].decode("utf-8").replace(
        "__CATALOG__", base64.b64encode(payload).decode("ascii")).encode("utf-8-sig")
    readme = literal(data["rust/baseline/tools/portable_stock.py"], "README").encode("utf-8-sig")
    return dict(scores=scores, formats=dict(Counter(row["version"] for row in rows)), samples=samples,
                archives=archives, total=sum(row["bytes"] for row in scores),
                kit_members={"Import-PianinoStock.ps1": script, "README_RU.txt": readme})


def verify(repo, root, commit, portable, artifact_inventory, *, read_kit=True):
    """Recheck required retained files. The application adapter also opens the kit.

    The finalizer uses read_kit=False only after binding the original application
    report and its exact artifact inventory; its copies intentionally omit ZIPs.
    """
    selected_sources, data = sources(repo, commit)
    metadata = stock_metadata(data)
    rows = artifact_inventory["members"]
    require(artifact_inventory["api_matched"] is True and isinstance(rows, list)
            and len({row["file"] for row in rows}) == len(rows), "stock artifact inventory differs")
    inventory = {row["file"]: row for row in rows}
    required = (STOCK, CORPUS, UIA, TRANSCRIPT, STDERR)
    require(set((*required, KIT, portable["file"])) <= set(inventory), "required stock artifact member missing")
    portable_signature = {key: portable[key] for key in ("file", "bytes", "sha256")}
    require(inventory[portable["file"]] == portable_signature, "stock Portable differs from artifact inventory")
    retained = {name: checked_file(root, inventory[name]) for name in required}
    stock, corpus, report = (parse(retained[name]) for name in (STOCK, CORPUS, UIA))
    members = {row["file"]: row for row in portable["files"]}
    require(stock.get("schema") == "pianino.stock-import.v1" and stock.get("commit") == commit, "stock receipt source/schema differs")
    require(report.get("schema") == "pianino.stock-transfer.keyboard.v1" and report.get("commit") == commit, "stock UIA source/schema differs")
    require(stock.get("portable_sha256") == report.get("portable_sha256") == portable["sha256"]
            and report.get("exe_sha256") == members["Pianino_Studio.exe"]["sha256"]
            and report.get("worker_sha256") == members["pianino-profile.exe"]["sha256"], "stock proof used different Portable bytes")
    require(corpus.get("schema") == "pianino.profile-corpus-proof.v1" and corpus.get("commit") == commit
            and corpus.get("passed") is True and corpus.get("songs") == corpus.get("repeated") == len(metadata["scores"])
            and corpus.get("source_unchanged") is True and corpus.get("active_unchanged") is True
            and corpus.get("activated") is False and corpus.get("synthetic_profile") is True, "stock corpus receipt differs")
    require(stock.get("source_sha256") == corpus.get("source_archive_sha256")
            and stock["source_sha256"] in metadata["archives"], "stock source archive is not pinned")
    require(type(stock.get("imported_bytes")) is int and stock["imported_bytes"] == corpus.get("source_bytes") == metadata["total"], "stock byte count differs from Git catalog")
    require(stock.get("formats") == metadata["formats"] and stock.get("packaged_window_samples") == metadata["samples"], "stock formats/native sample identities differ")
    require(all(type(stock.get(key)) is int and stock[key] == len(metadata["scores"])
                for key in ("checked_zip", "checked_folder", "checked_rust_folder")), "stock import coverage differs")
    require(stock.get("overwrite_refused") is True and stock.get("tamper_refused") is True
            and all(stock.get(key) is False for key in ("music_redistributed", "physical_playback_verified", "release_accepted")), "stock refusal/scope differs")
    kit = inventory[KIT]
    require(stock.get("kit_sha256") == kit["sha256"], "stock import kit differs from artifact")
    if read_kit:
        raw = checked_file(root, kit, 8 << 20)
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            require(archive.namelist() == list(metadata["kit_members"]), "stock import kit member set differs")
            require(all(archive.getinfo(name).file_size == len(content)
                        for name, content in metadata["kit_members"].items()), "stock import kit member size differs")
            require(archive.testzip() is None, "stock import kit CRC differs")
            require(all(archive.read(name) == raw for name, raw in metadata["kit_members"].items()), "stock import kit differs from exact Git metadata/template")
    state = transcript(root, report, inventory)
    summary = dict(schema="pianino.studio3187.block-k-stock-readback.v1", source_commit=commit, passed=True,
        portable_sha256=portable["sha256"], exe_sha256=report["exe_sha256"], worker_sha256=report["worker_sha256"],
        source_archive_sha256=stock["source_sha256"], kit_sha256=stock["kit_sha256"],
        checked_zip=stock["checked_zip"], checked_folder=stock["checked_folder"], checked_rust_folder=stock["checked_rust_folder"],
        imported_bytes=stock["imported_bytes"], formats=stock["formats"], packaged_window_samples=stock["packaged_window_samples"],
        overwrite_refused=True, tamper_refused=True, **state,
        ci_helper_exact_byte_assertions=True, temporary_stock_and_history_bytes_retained=False,
        local_original_score_rehash=False, artifact_programs_executed=False, physical_input=False,
        physical_playback_verified=False, release_accepted=False)
    return dict(summary=summary, receipt=inventory[UIA], stock_import_receipt=inventory[STOCK],
        profile_corpus_receipt=inventory[CORPUS], transcript=inventory[TRANSCRIPT], stderr=inventory[STDERR],
        retained_files=[inventory[name] for name in required], selected_source_files_verified_against_git=selected_sources,
        stock_kit=dict(archive=kit, members=[descriptor(raw, name) for name, raw in metadata["kit_members"].items()]),
        ci_assertions=["preview and cancelled preview wrote no destination", "stock transfer matched all 128 expected hashes",
            "history main and backup matched the exact synthetic backup; both source files stayed unchanged",
            "existing destinations, nested native destination and altered final stock score were refused",
            "unrelated private file stayed unchanged; no partial stock directory was published"],
        scope="Local readback of the saved UIA replies, keyboard receipts, states, source metadata and artifact hashes. Exact temporary score/history byte comparisons were enforced by the successful source-bound CI helper; they are not replayed locally.")
