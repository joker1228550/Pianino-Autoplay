"""Compare both archives and a timer-only control in mirrored order."""
from functools import partial
import json
import os
from pathlib import Path
import sys
import shutil
import tempfile
import time

from compare_charts import stage
import portable_practice as practice
from portable_practice import check, pressure


def compare(app, label, count, enter, leave, *, prefix="", reverse=False):
    if label != "cancel_clear_500":
        return pressure(app, prefix+label, count, enter, leave)
    original = app.wait
    # Reuse the original action, window metrics and synchronous final paint.
    # Only vary observer sleep. Do not patch the application or its clock.
    for block, interval in enumerate([1,50] if reverse else [50,1]):
        observations = []
        stages = []

        def after_paint():
            # pressure() synchronously draws the current page before calling
            # this function. Use cumulative app times from a single Instant.
            ready,received,painted = (app.metric(n) for n in (410,411,412))
            check(0<ready<=received<=painted, f"invalid timing {ready} {received} {painted}")
            stages.append([ready,received,painted])
            leave()

        def observed(predicate, description, seconds=15):
            check(description=="clear confirmation did not open", "unrelated wait")
            start = time.perf_counter_ns()
            attempts = 0
            while time.perf_counter_ns()-start < seconds*1_000_000_000:
                check(app.process.poll() is None, "app closed")
                attempts += 1
                if predicate():
                    observations.append([attempts,time.perf_counter_ns()-start])
                    return
                time.sleep(interval/1000)
            raise AssertionError(description)

        app.wait = observed
        try:
            name = prefix+f"confirm_{block}_{interval}"
            pressure(app, name, count, enter, after_paint)
        finally:
            app.wait = original
        check(len(observations)==count+20, "missing warmup or measurement")
        check(len(stages)==count+20, "incomplete stage sequence")
        print("CONFIRM_STAGES",name,json.dumps(stages[20:]),flush=True)
        print("CONFIRM_WAIT",name,json.dumps(observations[20:]),flush=True)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        stage(Path(sys.argv[1]),root/"Студия B",sys.argv[2],sys.argv[3])
        os.environ["PN_TIMING_DIR"] = temp
        stage(Path(sys.argv[4]),root/"previous",sys.argv[5],sys.argv[6])
        run_clear = practice.clear_history

        def both(exe, full, series, exported):
            sources = {f.relative_to(full):f.read_bytes() for f in full.rglob("*") if f.is_file()}
            flag = "PIANINO_TEST_HISTORY_POLL_ONLY"
            check(flag not in os.environ, "unexpected inherited setting")
            order = ("base","timer","wake","wake","timer","base")
            for index, mode in enumerate(order):
                profile = root/f"profile-{index}"
                shutil.copytree(full,profile)
                check({f.relative_to(profile):f.read_bytes() for f in profile.rglob("*")
                       if f.is_file()}==sources, "different paired input")
                binary = root/"previous/Pianino_Studio.exe" if mode=="base" else exe
                practice.pressure = partial(compare,prefix=f"{mode}_{index}_",reverse=index>=3)
                if mode=="timer":
                    os.environ[flag] = "1"
                try:
                    run_clear(binary,profile,profile/series.relative_to(full),
                              profile/exported.relative_to(full))
                finally:
                    os.environ.pop(flag,None)
                    practice.pressure = compare
                check(all((full/f).read_bytes()==b for f,b in sources.items()), "original changed")
                print("SAME_INPUT_PASS",index,mode,sys.argv[5] if mode=="base" else sys.argv[2],
                      flush=True)

        practice.clear_history = both
        practice.pressure = compare
        practice.exercise(root)
        print("CONFIRM_PAIR_PASS",sys.argv[2],flush=True)
