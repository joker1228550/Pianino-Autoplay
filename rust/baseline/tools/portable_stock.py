"""Build an offline import kit without distributing the 128 original scores."""
import base64
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

from profile_corpus import ARCHIVES, RUST, corpus
from profile_plan import digest, require

README = """Pianino Studio 3.18.7 · автономный импорт 128 комплектных партий

Это дополнение к тестовой сборке Rust Portable. Музыка в архив не входит.
Нужен собственный исходный ZIP Full 3.18.7 или его папка App\\playlist.
Подойдёт также исходный ZIP 3.16.3 Keyboard с теми же партиями.
Не используйте ZIP обновления или папку UserData. Сеть и старый EXE не нужны.

Распакуйте дополнение, откройте PowerShell в этой папке. Пример команды
.\\Import-PianinoStock.ps1 -Source "D:\\Music\\Full.zip" -Destination "D:\\Music\\Pianino128"

Укажите существующую родительскую папку и новое имя каталога. Для папки
вместо ZIP укажите путь до App\\playlist. Используйте локальный диск без
ссылок. Проверяется каждая из 128 исходных партий. В папке назначения
сохраняются их точные копии с расширением .autoplay и номером в имени.
Личные песни не копируются. Импорт не меняет профиль и не запускает музыку.

Запустите Pianino_Studio.exe. На главном экране нажмите «Открыть» и выберите
партию из новой папки либо перетащите одну партию в окно Студии.
Не отключайте системную защиту, если запуск сценариев заблокирован.
"""


def build_script(rows, sources):
    index = json.loads((RUST / "baseline/reference.json").read_text(encoding="utf-8"))
    songs = {s["sha256"]: s for s in index["songs"]}
    require(len(index["songs"]) == len(songs) == 128 and songs.keys() == sources.keys(),
            "Incomplete 3.18.7 stock identity")
    scores = []
    for i, row in enumerate(rows, 1):
        key = row["sha256"]
        song = songs[key]
        original = song["file"].removeprefix("App/playlist/")
        require(song["file"] == "App/playlist/" + original and original.endswith(".txt")
                and not set('/\\:*?"<>|').intersection(original)
                and song["format"] == row["version"] and song["bytes"] == len(sources[key]),
                "Invalid stock filename, format or size")
        scores.append(dict(original=original, name=f"{i:03} {original[:-4]}.autoplay",
                           sha256=key, bytes=song["bytes"]))
    require(len({r["original"].casefold() for r in scores}) == 128, "Duplicate stock path")
    template = Path(__file__).with_suffix(".ps1").read_text(encoding="utf-8")
    payload = json.dumps(dict(archives=ARCHIVES, scores=scores), ensure_ascii=False).encode()
    script = template.replace("__CATALOG__", base64.b64encode(payload).decode("ascii"))
    return script.encode("utf-8-sig"), scores


def import_scores(script, source, target, success):
    run = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File", script,
                          "-Source", source, "-Destination", target],
                         capture_output=True, timeout=90)
    require((run.returncode == 0) == success,
            "Unexpected stock import status: " + run.stderr.decode("utf-8", "replace")[-600:])


def packaged_window(exe, local, *args, **environment):
    from recognition_window import C, W, ENUM, Window, class_name, enum_windows, is_visible, window_pid

    class Studio(Window):
        def __init__(self):
            self.hwnd = None
            self.process = subprocess.Popen([exe, "--ci", *args], cwd=exe.parent,
                                            env=dict(os.environ, LOCALAPPDATA=str(local), **environment))

        def locate(self):
            @ENUM
            def inspect(hwnd, _):
                pid = W.DWORD()
                window_pid(hwnd, C.byref(pid))
                if pid.value == self.process.pid and is_visible(hwnd):
                    name = C.create_unicode_buffer(128)
                    class_name(hwnd, name, len(name))
                    if name.value == "Pianino.Neon.Preview.M1":
                        self.hwnd = hwnd
                return True
            enum_windows(inspect, 0)
            return self.studio_ready()

    return Studio()


def inspect_window(exe, score, attacks, local):
    with packaged_window(exe, local, score) as app:
        app.wait(app.locate, "packaged score window")
        for metric, expected in ((70, attacks), (315, 0), (0, 0), (43, 0)):
            require(app.message(app.hwnd, 0x8152, metric) == expected,
                    f"Wrong stock score metric {metric}")


def transfer(exe, local, source, destination, tab, name, client):
    # Only directory choices are injected. UIA locates the current controls;
    # Enter, Tab and Esc still exercise the production keyboard route.
    from accessibility_receipt import tree

    with packaged_window(exe, local, PIANINO_OLD_APP=str(source),
                         PIANINO_STAGING=str(destination)) as app:
        app.wait(app.locate, "packaged transfer")
        app.message(app.hwnd, 7)
        owner = dict(name=name, tab=tab, pid=app.process.pid, hwnd=int(app.hwnd))
        client.evidence["processes"].append(owner)
        client.call(name + "_bind", "bind", hwnd=owner["hwnd"], pid=owner["pid"])

        def metric(index):
            return app.message(app.hwnd, 0x8152, index)

        def press(key=13, count=1):
            for _ in range(count):
                require(app.process.poll() is None, "Packaged transfer process exited")
                app.message(app.hwnd, 0x100, key, 1)
                app.message(app.hwnd, 0x101, key, 0xC0000001)
                client.evidence["keyboard"].append(dict(name=name, pid=owner["pid"],
                    hwnd=owner["hwnd"], key=key))

        def snapshot(step, focused=None):
            response = client.call(name + "_" + step, "snapshot")
            nodes = tree(response["result"], owner["pid"])
            if focused is not None:
                node = nodes.get(focused, {})
                require(response["result"]["focused"] == focused and node.get("focused") is True
                        and node.get("enabled") is True and node.get("focusable") is True,
                        "Packaged transfer focus differs: " + focused)
            values = {str(key): metric(key) for key in (0, 43, 315, 317, 318, 319, 320, 321, 323)}
            require(values["0"] == values["43"] == 0, "Packaged transfer started playback")
            client.evidence["observations"].append(dict(name=name, step=step,
                pid=owner["pid"], hwnd=owner["hwnd"], command=len(client.evidence["commands"]), values=values))

        def focus(identity, step):
            client.call(name + "_" + step + "_focus", "focus", id=identity)
            snapshot(step, identity)

        require(metric(315) == 1, "Studio must start empty")
        press(9, 7)
        press()
        require(metric(317) == 1, "Transfer did not open")
        require(tab in (1, 2), "Unsupported packaged transfer tab")
        focus({1: "import.stock", 2: "import.results"}[tab], "tab")
        press()
        require(metric(323) == tab, "Tab switch failed")
        focus("import.source", "source")
        press()
        press(9)
        snapshot("destination_tab", "import.destination")
        press()
        focus("import.proceed", "preview")
        press()
        require(metric(319) == 1 and not (destination / name).exists(), "Premature write")
        snapshot("preview_ready")
        press(27)
        require(metric(319) == 0 and not (destination / name).exists(), "Cancel failed")
        snapshot("cancelled")
        press(9)
        snapshot("proceed_tab", "import.proceed")
        press()
        require(metric(319) == 1, "Second request failed")
        press()
        app.wait(lambda: metric(318) == 0, "copy completion", 90)
        require(metric(321) == 1 and metric(320) == 0, "Transfer failed")
        snapshot("copied")
        focus("import.proceed", "overwrite")
        press()
        press()
        press()
        app.wait(lambda: metric(318) == 0, "overwrite refusal", 90)
        require(metric(320) == 1, "Existing destination not protected")
        snapshot("overwrite_refused")
        press(27)
        require(metric(317) == 0 and metric(315) == 1, "Unexpected activation")
        snapshot("returned_home")
    client.evidence["clean_exits"] += 1
    return destination / name


def verify(work, script, archive, portable, commit, scores, rows, output):
    with ZipFile(portable) as z:
        build = json.loads(z.read("build.json"))
        worker = z.read("pianino-profile.exe")
        require(build["recognition_worker_sha256"] == digest(worker), "Wrong packaged worker")
        exe, bank = z.read("Pianino_Studio.exe"), z.read("bank.bin")
        require(build["commit"] == commit and build["exe_sha256"] == digest(exe)
                and build["bank_sha256"] == digest(bank), "Portable identity changed")
    program = work / "Pianino_Studio.exe"
    program.write_bytes(exe)
    (work / "bank.bin").write_bytes(bank)
    local = work / "Local"
    local.mkdir()
    target = work / "Партии"
    import_scores(script, archive, target, True)
    import_scores(script, archive, target, False)
    require({p.name for p in target.iterdir()} == {s["name"] for s in scores},
            "Unexpected import inventory")
    observed = {}
    for item, row in zip(scores, rows, strict=True):
        path = target / item["name"]
        require(digest(path.read_bytes()) == item["sha256"], "Stock import byte mismatch")
        version = row["version"]
        if version not in observed:
            attacks = int(row["attacks"])
            inspect_window(program, path, attacks, local)
            require(digest(path.read_bytes()) == item["sha256"], "Neon modified source")
            observed[version] = dict(sha256=item["sha256"], attacks=attacks)
    require(set(observed) == {"2.2c", "3.0", "3.2"}, "Missing supported format")
    # Simulate an installed Full folder with one unrelated private file.
    folder = work / "playlist"
    folder.mkdir()
    (folder / "personal.txt").write_bytes(b"private")
    for item in scores:
        (folder / item["original"]).write_bytes((target / item["name"]).read_bytes())
    native = work / "pianino-profile.exe"
    native.write_bytes(worker)

    def native_import(out, expected):
        run = subprocess.run([native, "--import-stock", folder, out], timeout=120, capture_output=True)
        require(run.returncode == expected,
                f"Unexpected native import exit {run.returncode}: {run.stderr[-350:]!r}")

    from accessibility_window import Client
    client_dir = work / "portable-stock-uia"
    client_dir.mkdir()
    evidence = dict(schema="pianino.stock-transfer.keyboard.v1", commit=commit, passed=False,
        exe_sha256=digest(exe), worker_sha256=digest(worker), portable_sha256=digest(portable.read_bytes()),
        commands=[], processes=[], observations=[], keyboard=[], clean_exits=0,
        physical_input=False, physical_playback_verified=False, release_accepted=False)
    client = None
    try:
        client = Client(client_dir, evidence)
        gui = transfer(program, local, folder, work, 1, "Pianino128", client)
        require(len(list(gui.iterdir())) == 128 and all(
            digest((gui / s["name"]).read_bytes()) == s["sha256"] for s in scores),
            "Packaged stock transfer mismatch")
        sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
        from check_performance_import import MAIN, BACKUP, encoded, entry
        history = work / "Результаты"
        history.mkdir()
        valid = encoded([entry(1)], [entry(1)])
        (history / MAIN).write_bytes(b"{")
        (history / BACKUP).write_bytes(valid)
        copied = transfer(program, local, history, work, 2, "PianinoResults", client)
        require({p.name: p.read_bytes() for p in copied.iterdir()} == {MAIN: valid, BACKUP: valid}
                and (history / MAIN).read_bytes() == b"{" and (history / BACKUP).read_bytes() == valid,
                "Packaged history transfer mismatch")
        client.finish()
        evidence["passed"] = True
    except BaseException as error:
        evidence["failure"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        if client is not None:
            client.cleanup()
        saved = output / "window"
        saved.mkdir(parents=True, exist_ok=True)
        for suffix in ("transcript.jsonl", "stderr.txt"):
            source = client_dir / ("accessibility-client-" + suffix)
            if source.is_file():
                name = "accessibility-client-portable-stock-" + suffix
                raw = source.read_bytes()
                with (saved / name).open("xb") as target:
                    target.write(raw)
                evidence["transcript" if suffix == "transcript.jsonl" else "stderr"] = dict(
                    file=name, bytes=len(raw), sha256=digest(raw))
        with (saved / "portable-stock-uia.json").open("x", encoding="utf-8") as target:
            json.dump(evidence, target, ensure_ascii=False, indent=2)
    print("M1_PACKAGED_TRANSFER_PASS keyboard, cancel, 128 hashes, history backup, overwrite refusal")
    installed = work / "Из Portable"
    native_import(installed, 0)
    native_import(installed, 3)
    native_import(folder / "nested", 3)
    require(not (folder / "nested").exists() and len(list(installed.iterdir())) == 128,
            "Native output location or count changed")
    for item in scores:
        require(digest((installed / item["name"]).read_bytes()) == item["sha256"]
                and digest((folder / item["original"]).read_bytes()) == item["sha256"],
                "Native stock bytes changed")
    require((folder / "personal.txt").read_bytes() == b"private", "Private file changed")
    copied = work / "folder-copy"
    import_scores(script, folder, copied, True)
    require(len(list(copied.iterdir())) == 128 and all(
        digest((copied / s["name"]).read_bytes()) == s["sha256"] for s in scores),
        "Folder import mismatch")
    last = folder / scores[-1]["original"]
    data = last.read_bytes()
    last.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
    rejected = work / "rejected"
    native_import(rejected, 3)
    require(not rejected.exists(), "Incomplete native set was published")
    import_scores(script, folder, rejected, False)
    require(not rejected.exists() and not list(work.glob(".pianino-*")),
            "Partial folder published after tamper")
    return observed


def main(archive, portable, proof, commit, output):
    receipt = json.loads(proof.read_text(encoding="utf-8-sig"))
    source_sha, rows, sources, total = corpus(archive)
    require(receipt["commit"] == commit and receipt["passed"] is True
            and receipt["songs"] == receipt["repeated"] == 128
            and receipt["source_archive_sha256"] == source_sha
            and receipt["source_bytes"] == total and receipt["source_unchanged"] is True,
            "Wrong stock migration receipt")
    script, scores = build_script(rows, sources)
    del sources
    kit = output / "Pianino_Studio_3.18.7_Stock_Import.zip"
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        work = Path(tmp)
        stage = work / kit.name
        name = "Import-PianinoStock.ps1"
        with ZipFile(stage, "x", compression=ZIP_DEFLATED) as z:
            z.writestr(name, script)
            z.writestr("README_RU.txt", README.encode("utf-8-sig"))
        with ZipFile(stage) as z:
            require(z.namelist() == [name, "README_RU.txt"] and z.testzip() is None
                    and z.read(name) == script, "Invalid standalone kit")
            (work / name).write_bytes(z.read(name))
        observed = verify(work, work / name, archive, portable, commit, scores, rows, output)
        require(digest(archive.read_bytes()) == source_sha, "Stock archive was modified")
        os.link(stage, kit)
    result = dict(schema="pianino.stock-import.v1", commit=commit, source_sha256=source_sha,
                  portable_sha256=digest(portable.read_bytes()), kit_sha256=digest(kit.read_bytes()),
                  formats=Counter(row["version"] for row in rows), imported_bytes=total,
                  checked_zip=128, checked_folder=128, checked_rust_folder=128, packaged_window_samples=observed,
                  overwrite_refused=True, tamper_refused=True, music_redistributed=False,
                  physical_playback_verified=False, release_accepted=False)
    with (output / "portable-stock.json").open("x", encoding="utf-8") as f:
        json.dump(result, f, indent=2)
    print("M1_PORTABLE_STOCK", json.dumps(result))


if __name__ == "__main__":
    main(*(Path(p).resolve() for p in sys.argv[1:4]), sys.argv[4], Path(sys.argv[5]).resolve())

