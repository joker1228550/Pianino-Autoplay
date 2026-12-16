"""Unacknowledged exits and consecutive upgrades with three unsigned Windows ZIPs.

A separate private pipe captures the real application acknowledgement on
a valid index. The detached signatures are ephemeral CI controls only.
"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import os
from pathlib import Path
import tempfile
import secrets
import subprocess
import sys
import time

from portable_practice import C, W, Studio, check, get_client, get_dpi, pressure

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "Release3187"))
from portable_check import PACKAGE, digest, stage, verify


class TrialWindow(Studio):
    def __init__(self, launch, profile, challenge=None):
        self.hwnd = None
        env = dict(os.environ, LOCALAPPDATA=str(profile), APPDATA=str(profile),
                   PIANINO_LIBRARY_DIR=str(profile / "PianinoStudio/NeonPreview/Music"))
        env.pop("PIANINO_TRIAL", None)
        if challenge:
            env["PIANINO_TRIAL"] = challenge
        with launch as exe:
            self.process = subprocess.Popen([exe, "--ci"], cwd=exe.parent, env=env,
                                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                            stderr=subprocess.DEVNULL)

    def library(self):
        rect = W.RECT()
        check(get_client(self.hwnd, C.byref(rect)) and get_dpi(self.hwnd) == 96, "DPI")
        point = ((rect.bottom // 2 + 90) << 16) | (rect.right // 2 - 240)
        self.message(self.hwnd, 0x201, 1, point)
        self.message(self.hwnd, 0x202, 0, point)


def exercise(root, probe, a_sha, a_source, b_sha, b_source, mid_sha, mid_source):
    builds = {"A": (1, "previous", a_sha, a_source), "M": (2, "middle", mid_sha, mid_source),
              "B": (3, "candidate", b_sha, b_source)}
    check(len({a_sha, mid_sha, b_sha}) == 3, "repeated build")
    stage(root / "middle", root / "Студия M", mid_sha, mid_source)
    journal = root / "Журнал"
    journal.mkdir()
    profile = root / "Профиль"
    keys = profile / "PianinoStudio/NeonPreview/shortcuts.v1"
    original = keys.read_bytes()

    signed = root / "SignedTest"
    anchor = os.environ["PN_INTERNAL_ANCHOR"]

    def envelope(seq, package, proof):
        out = subprocess.run([signed / "signed.exe", anchor, signed / "public.bin",
                              signed / f"payload-{seq}", signed / f"signature-{proof}",
                              package, str(seq-1)], capture_output=True, timeout=15)
        if out.returncode == 3 and not out.stdout:
            return None
        check(out.returncode == 0, "verifier error")
        return out.stdout.decode("ascii").strip()

    for seq, name, sha, source in builds.values():
        path = root / name / PACKAGE
        check(envelope(seq, path, seq) == f"VERIFIED {seq} {source} {sha}", "unsigned slot")
        for other in {1, 2, 3} - {seq}:
            check(envelope(seq, path, other) is None, "accepted swapped signature")
            check(envelope(other, path, other) is None, "accepted other package")

    # Test the native guard independently of the Python launcher's own check.
    # Stage a disposable clone only. Never edit either installed directory.
    with tempfile.TemporaryDirectory(dir=root) as test_folder:
        folder = Path(test_folder)
        path = root / "candidate" / PACKAGE
        files = verify(path.read_bytes(), b_sha, b_source)
        args = [signed / "signed.exe", "--hold", folder, anchor, signed / "public.bin",
                signed / "payload-3", signed / "signature-3", path, "2"]

        def native(valid=False):
            result = subprocess.run(args, input=bytes([1]), capture_output=True, timeout=15)
            if valid:
                check(result.returncode==0 and result.stdout.decode("ascii").strip()
                      == f"VERIFIED 3 {b_source} {b_sha}", "valid staged directory rejected")
            else:
                check(result.returncode==3 and not result.stdout, "unverified stage accepted")

        for name, data in files.items():
            (folder/name).write_bytes(data)
        native(True)
        for name, data in files.items():
            (folder/name).write_bytes(bytes([data[0]^1])+data[1:])
            native()
            (folder/name).write_bytes(data)
        extra = folder/"untracked.txt"
        extra.write_bytes(b"outside the allowlist")
        native()
        extra.unlink()
        (folder/"build.json").unlink()
        native()
        (folder/"build.json").write_bytes(files["build.json"])
        native(True)
        print("STAGED_FILES_PASS 6 altered, 1 unexpected, 1 missing; two valid controls")

    @contextmanager
    def program(slot):
        seq, name, sha, source = builds[slot]
        package = root / name / PACKAGE
        folder = root / ("Студия " + slot)
        args = [signed / "signed.exe", "--hold", folder, anchor, signed / "public.bin",
                signed / f"payload-{seq}", signed / f"signature-{seq}", package, str(seq-1)]
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as guard:
            try:
                receipt = guard.stdout.readline(200).decode("ascii").strip()
                check(receipt == f"VERIFIED {seq} {source} {sha}", "unverified launch")
                files = verify(package.read_bytes(), sha, source)
                check(all((folder / k).read_bytes() == v for k,v in files.items()), "changed slot")
                # No destructive write even if a handle unexpectedly succeeds.
                for target in [package, *(folder / k for k in files)]:
                    try:
                        with target.open("r+b"):
                            raise AssertionError("write lease obtained: "+target.name)
                    except PermissionError as exc:
                        check(exc.winerror in (None, 32), "not a sharing violation")
                check(guard.poll() is None, "lease ended during preflight")
                yield folder / "Pianino_Studio.exe"
            finally:
                if guard.poll() is None:
                    guard.stdin.write(bytes([1]))
                    guard.stdin.close()
                check(guard.wait(timeout=10) == 0, "lease did not finish")
        print("PINNED_LAUNCH_PASS", slot, "7 denied write opens")

    def route(*args, reject=False, package=b_sha, folder=journal, frame=""):
        done = subprocess.run([probe, folder, package, *map(str, args)],
                              input=frame.encode("ascii"), capture_output=True, timeout=5)
        done.stdout = done.stdout.decode("ascii")
        done.stderr = done.stderr.decode("utf-8", errors="replace")
        if reject:
            check(done.returncode == 1 and "InvalidData" in done.stderr, "unexpected refusal")
        else:
            check(done.returncode == 0, "journal failure " + done.stderr)
        return done.stdout.strip()

    check(route() == "Trial" and a_sha != b_sha, "initial state")
    check(route("select", a_sha) == "A", "missing initial selector")
    for attempt, expected in enumerate(("RetryManually", "Previous")):
        # Only the operator can request trial two. No timeout implies a crash.
        nonce = secrets.token_hex(16)
        child = TrialWindow(program("B"), profile, b_sha + ":" + nonce)
        try:
            pid = child.process.pid
            check(route("start", pid, nonce) == "Waiting", "start")
            check(route("select", a_sha) == "Waiting", "duplicate launch during trial")
            child.wait(child.locate, "candidate startup")
            check(child.metric(315) == 1 and child.metric(43) == 0, "wrong document")
            route("ready", pid, secrets.token_hex(16), reject=True)
            route("ready", pid+1, nonce, reject=True)
            route("ready", pid, nonce, package=a_sha, reject=True)
            if attempt:
                route("ready", *stale, reject=True)
            check(route() == "Waiting" and child.process.poll() is None, "false confirmation")
            stale = (pid, nonce)
        finally:
            child.abort()
        check(child.process.stdout.read() == b"", "Window alone acknowledged the update")
        check(child.process.poll() not in (0, None), "test did not interrupt candidate")
        check(route("exit", *stale) == expected and route() == expected, "lost failure")
        route("exit", *stale, reject=True)
        check(route("select", a_sha) == "A", "premature publication")
        check(keys.read_bytes() == original, "candidate changed shortcuts")
    route("start", pid, secrets.token_hex(16), reject=True)
    check(route() == "Previous" and route(package=a_sha) == "Trial", "wrong package blocked")
    torn = root / "Обрыв"
    torn.mkdir()
    (torn / (b_sha + ".0.trial")).write_bytes(b"PNTRIAL1 ")
    route(folder=torn, reject=True)
    hole = root / "Пропуск"
    hole.mkdir()
    (hole / (b_sha + ".1.trial")).write_bytes((journal / (b_sha + ".1.trial")).read_bytes())
    route(folder=hole, reject=True)
    with TrialWindow(program(route("select", a_sha)), profile) as fallback:
        fallback.wait(fallback.locate, "fallback")
        check(fallback.metric(315) == 1 and fallback.metric(43) == 0, "wrong fallback state")
        check([fallback.message(fallback.hwnd, 0x8152, 122, i) for i in range(3)]
              == [117, 115, 114], "fallback bindings")
    check(keys.read_bytes() == original and route() == "Previous", "lost profile or block")
    # Crash a real helper that owns the journal lock while waiting on its
    # input pipe. Its replacement cannot consume an undelivered receipt.
    work, = (root / "Сбой переноса/Copies").glob("Studio-*/Working")
    lost = root / "Прерванный помощник"
    lost.mkdir()
    check(route("select", a_sha, folder=lost) == "A", "no previous slot")
    for outcome in ("RetryManually", "Previous"):
        nonce = secrets.token_hex(16)
        delayed = outcome == "Previous"
        with TrialWindow(program("B"), work if delayed else profile, b_sha + ":" + nonce) as app:
            pid = app.process.pid
            app.wait(app.locate, "interrupted helper trial")
            check(route("start", pid, nonce, folder=lost) == "Waiting", "start before loss")
            with subprocess.Popen([probe, lost, b_sha, "ready", str(pid), nonce],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE) as helper:
                try:
                    until = time.monotonic() + 5
                    while True:
                        try:
                            with (lost / "selection.lock").open("rb"):
                                pass
                        except PermissionError:
                            break
                        check(time.monotonic() < until and helper.poll() is None, "no lease")
                        time.sleep(0.02)
                    check(helper.poll() is None, "helper exited before interruption")
                finally:
                    if helper.poll() is None:
                        helper.kill()
                    helper.wait(timeout=5)
            if delayed:
                app.library()
                app.wait(lambda: app.metric(190) == 1 and app.metric(191) == 1, "pending receipt")
            for _ in range(2):
                check(route("recover", folder=lost) == "Waiting" and app.process.poll() is None,
                      "live child counted as failure")
            check(route("select", a_sha, folder=lost) == "Waiting", "published live candidate")
        check(app.process.poll() is not None, "child not closed")
        late = app.process.stdout.read().decode("ascii")
        if not delayed:
            check(not late, "unexpected acknowledgement")
        else:
            check(late == f"PNREADY1 {b_sha} {pid} {nonce} profile index library-open\n",
                  "missing delayed acknowledgement")
            route("ready", pid, nonce, folder=lost, frame=late, reject=True)
            check(route(folder=lost) == "Waiting", "late receipt mutated the pending trial")
            route("select", "0"*64, folder=lost, reject=True)
            check(route(folder=lost) == "Waiting", "wrong pair modified the journal")
            check(route("select", a_sha, folder=lost) == "A", "automatic recovery")
            check(route(folder=lost) == outcome, "selector left orphaned trial")
            route("ready", pid, nonce, folder=lost, frame=late, reject=True)
        check(route("recover", folder=lost) == outcome, "orphaned trial")
        check(route("recover", folder=lost) == outcome, "counted the same loss twice")
        route("exit", pid, nonce, folder=lost, reject=True)
        check(route("select", a_sha, folder=lost) == "A", "published without receipt")
    route("start", pid, secrets.token_hex(16), folder=lost, reject=True)
    route("recover", folder=torn, reject=True)
    check(keys.read_bytes() == original, "helper loss altered preferences")
    print("ORPHAN_PASS two helper interruptions, live wait, exit, late receipt refused, automatic fallback")
    # A separate installation history, never clear the previous two-failure block.
    # In this route Rust owns the process, its private pipe and the journal
    # lease. The driver only interacts with the child through its own UI.
    from recognition_window import post

    def supervise(directory,mode="first",sequence=3):
        return [probe.parent/"supervisor.exe",mode,directory,work,root/"Студия B",
                signed/"public.bin",signed/f"payload-{sequence}",signed/f"signature-{sequence}",
                root/"candidate"/PACKAGE]

    def denied(command):
        result=subprocess.run(command,stdin=subprocess.DEVNULL,capture_output=True,timeout=15)
        check(result.returncode==3 and not result.stdout,"unexpected supervised launch")

    class Remote(TrialWindow):
        def __init__(self,manager,pid):
            self.hwnd=None
            self.process=self
            self.manager=manager
            self.pid=pid

        def poll(self):
            return self.manager.poll()

    def driven(directory,mode,expected):
        command=supervise(directory,mode)
        with subprocess.Popen(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE) as manager:
            pid_line=manager.stdout.readline(80).decode("ascii").strip()
            check(pid_line.startswith("STARTED "), "supervisor startup "+pid_line)
            view=Remote(manager,int(pid_line.split()[1]))
            try:
                view.wait(view.locate,"native trial")
                check(view.metric(315)==1,"start page")
                denied(command)
                check(len(list(directory.glob("*.trial")))%2==1,"premature ack")
                if expected=="Accepted":
                    time.sleep(32)
                    check(manager.poll() is None and view.metric(315)==1,"lost idle trial")
                    view.library()
                    view.wait(lambda:view.metric(190)==1 and view.metric(191)==1,"real library")
                    check(manager.stdout.readline(80)==b"ACCEPTED\n","native library receipt")
                    view.tap(27)
            finally:
                if view.hwnd:
                    post(view.hwnd,0x0010,0,0)
            tail=manager.communicate(timeout=12)[0].decode("ascii").strip()
            check(manager.returncode==0 and tail==("" if expected=="Accepted" else expected),
                  "native exit status "+tail)
        check(route(folder=directory)==expected,"persisted native state")

    fresh = root / "Новая проверка"
    fresh.mkdir()
    check(route("select", a_sha, folder=fresh) == "A", "missing clean pointer")
    prefs = work / "PianinoStudio/NeonPreview/shortcuts.v1"
    index = prefs.parent / "Music/music.pnlib"
    raw, bindings = index.read_bytes(), prefs.read_bytes()
    for item in (index, prefs):
        saved = item.read_bytes()
        item.write_bytes(saved[:-1])
        try:
            with TrialWindow(program("B"), work, b_sha + ":" + secrets.token_hex(16)) as app:
                app.wait(app.locate, "corrupt trial")
                app.library()
            check(app.process.stdout.read() == b"", "Damaged state was acknowledged")
        finally:
            item.write_bytes(saved)
    interrupted=root/"Lost-before-PID"
    interrupted.mkdir()
    command=supervise(interrupted)
    with subprocess.Popen([probe.parent/"interrupted.exe",*command[1:]],
                          stdin=subprocess.PIPE,stdout=subprocess.PIPE) as manager:
        line=manager.stdout.readline(80).decode("ascii").strip()
        check(line.startswith("PENDING "),"missing launch intent "+line)
        view=Remote(manager,int(line.split()[1]))
        try:
            view.wait(view.locate,"before PID journal")
            check(view.metric(315)==1 and not list(interrupted.glob("*.trial")),"pending start")
            pending=interrupted/"launch.pending"
            saved_intent=pending.read_bytes()
            check(saved_intent.startswith(("PNLAUNCH1 "+b_sha+" ").encode("ascii")),"unbound launch")
            manager.kill()
            manager.wait(timeout=5)
            denied(supervise(interrupted))
            denied(supervise(interrupted,"manual-retry"))
            route("select",a_sha,folder=interrupted,reject=True)
            check(pending.read_bytes()==saved_intent,"restart overwrote launch intent")
        finally:
            if view.hwnd:
                post(view.hwnd,0x0010,0,0)
            if manager.poll() is None:
                manager.kill()
        for _ in range(100):
            if not C.windll.user32.IsWindow(W.HWND(view.hwnd)):
                break
            time.sleep(.05)
        check(not C.windll.user32.IsWindow(W.HWND(view.hwnd)),"orphan window")
    denied(supervise(interrupted))
    check(not list(interrupted.glob("*.trial")),"ghost confirmation")
    print("INTENT_PASS supervisor lost before PID, no duplicate, retry or promotion",flush=True)
    native=root/"Supervised"
    native.mkdir()
    denied(supervise(native,"manual-retry"))
    denied(supervise(native,sequence=2))
    check(route(folder=native)=="Trial","bad inputs changed state")
    driven(native,"first","RetryManually")
    denied(supervise(native))
    driven(native,"manual-retry","Accepted")
    denied(supervise(native,"manual-retry"))
    check(route("select",a_sha,folder=native)=="B","missing native promotion")
    check(route("rollback",a_sha,folder=native)=="A","native rollback")
    failed=root/"Supervised-failures"
    failed.mkdir()
    driven(failed,"first","RetryManually")
    driven(failed,"manual-retry","Previous")
    denied(supervise(failed,"manual-retry"))
    check(route("select",a_sha,folder=failed)=="A","native fallback")
    check(index.read_bytes()==raw and prefs.read_bytes()==bindings,"native trial wrote data")
    check(not (native/"launch.pending").exists(),"unreleased intent")
    print("IDLE_RECEIPT_PASS native library acknowledged after 32 seconds",flush=True)
    print("SUPERVISOR_PASS native pipe, exclusive journal, manual retry, live library, rollback, two exits, no loop",flush=True)

    def confirm(slot, directory):
        package = builds[slot][2]

        def action(*args, **kwargs):
            return route(*args, package=package, folder=directory, **kwargs)

        nonce = secrets.token_hex(16)
        with ThreadPoolExecutor(max_workers=1) as pool:
            with TrialWindow(program(slot), work, package + ":" + nonce) as app:
                pid = app.process.pid
                check(action("start", pid, nonce) == "Waiting", "fresh trial")
                app.wait(app.locate, "healthy trial")
                receive = pool.submit(app.process.stdout.readline, 161)
                check(app.metric(315) == 1 and not receive.done(), "premature receipt")
                app.library()
                app.wait(lambda: app.metric(190) == 1 and app.metric(191) == 1, "live index")
                frame = receive.result(timeout=5).decode("ascii")
                check(frame == f"PNREADY1 {package} {pid} {nonce} profile index library-open\n",
                      "bad child acknowledgement")
                for wrong in ("", frame[:-1], frame + frame, frame.replace(nonce, "0"*32),
                              frame.replace(package, a_sha), frame.replace(f" {pid} ", f" {pid+1} ")):
                    action("ready", pid, nonce, frame=wrong, reject=True)
                check(app.process.poll() is None and action() == "Waiting", "lost attempt")
                check(action("ready", pid, nonce, frame=frame) == "Accepted", "no receipt")
                action("ready", pid, nonce, frame=frame, reject=True)
                app.tap(27)
                app.wait(lambda: app.metric(190) == 0, "close library")
                app.library()
                app.wait(lambda: app.metric(190) == 1, "repeat action")
            check(app.process.stdout.read() == b"", "duplicate response")

    confirm("B", fresh)
    check(route("recover", folder=fresh) == "Accepted" and route() == "Previous", "crossed journals")
    print("SIGNED_LAUNCH_PASS checked each ZIP and folder, rejected swapped proofs and packages")
    check(route("select", a_sha, folder=fresh) == "B", "confirmed slot not published")
    moved = root / "После переноса журнала"
    fresh.rename(moved)
    check(route("select", a_sha, folder=moved) == "B", "journal bound to absolute path")
    check(route("rollback", a_sha, folder=moved) == "A", "rollback not published")
    with TrialWindow(program(route("select", a_sha, folder=moved)), work) as restored:
        restored.wait(restored.locate, "explicit rollback")
        restored.library()
        restored.wait(lambda: restored.metric(191) == 1, "old build opening the migrated index")
    check(route("select", a_sha, folder=moved) == "A", "reselected the rolled-back candidate")
    # Physical directories A, M, B. Selector labels A/B are relative to
    # the current pair. After advance() the previous slot means M.
    chain = root / "Два обновления"
    chain.mkdir()
    check(route("select", a_sha, package=mid_sha, folder=chain) == "A", "first base")
    route("advance", a_sha, mid_sha, folder=chain, reject=True)
    confirm("M", chain)
    check(route("select", a_sha, package=mid_sha, folder=chain) == "B", "middle unpublished")
    for _ in range(2):
        check(route("advance", a_sha, mid_sha, folder=chain) == "A", "second base")
    route("select", a_sha, package=mid_sha, folder=chain, reject=True)
    check(route("select", mid_sha, folder=chain) == "A", "premature second upgrade")
    confirm("B", chain)
    check(route("select", mid_sha, folder=chain) == "B", "second upgrade unpublished")
    check(route("rollback", mid_sha, folder=chain) == "A", "second rollback failed")
    route("advance", a_sha, mid_sha, folder=chain, reject=True)
    fallback_slot = {"A": "M", "B": "B"}[route("select", mid_sha, folder=chain)]
    check(fallback_slot == "M", "rolled back past acknowledged program")
    with TrialWindow(program(fallback_slot), work) as previous:
        previous.wait(previous.locate, "middle build after rollback")
        def enter_library():
            previous.library()
            previous.wait(lambda: previous.metric(190) == 1 and previous.metric(191) == 1,
                          "restored live index")

        def leave_library():
            previous.tap(27)
            previous.wait(lambda: previous.metric(190) == 0 and previous.metric(315) == 1,
                          "restored home")

        pressure(previous, "rollback_library", 50, enter_library, leave_library)
    check(index.read_bytes() == raw and prefs.read_bytes() == bindings, "trial mutated data")
    check(digest(original)=="d55951c13237e78861435eb7d83d9ce4d2d39bcc24932b5d5066f3db75509ac9",
          "reported shortcut digest changed")
    print("CHAIN_PASS three authenticated ZIPs, A -> M -> B -> M, unchanged index and shortcuts")
    print("SLOT_PASS authenticated A, pending, acknowledged B, relocation, rollback A, live index")
    print("PORTABLE_TRIAL_PASS two forced exits, wrong PID/package, torn log, fallback,",
          "live one-shot acknowledgement and damaged-state refusal", digest(original), "unsigned")


if __name__ == "__main__":
    exercise(Path(sys.argv[1]), Path(sys.argv[2]), *sys.argv[3:])
