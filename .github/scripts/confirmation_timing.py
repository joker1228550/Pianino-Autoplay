"""Paired observation of the same cancel dialog with two polling intervals."""
import json
import os
from pathlib import Path
import sys
import tempfile
import time

from compare_charts import stage
import portable_practice as practice
from portable_practice import check, pressure


def compare(app, label, count, enter, leave):
    if label != "cancel_clear_500":
        return pressure(app, label, count, enter, leave)
    original = app.wait
    # Reuse the original action, window metrics and synchronous final paint.
    # Only vary observer sleep. Do not patch the application or its clock.
    for block, interval in enumerate([50,1,1,50]):
        observations = []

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
            name = f"confirm_{block}_{interval}"
            pressure(app, name, count, enter, leave)
        finally:
            app.wait = original
        check(len(observations)==count+20, "missing warmup or measurement")
        print("CONFIRM_WAIT",name,json.dumps(observations[20:]),flush=True)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        stage(Path(sys.argv[1]),root/"Студия B",sys.argv[2],sys.argv[3])
        os.environ["PN_TIMING_DIR"] = temp
        practice.pressure = compare
        practice.exercise(root)
        print("CONFIRM_PAIR_PASS",sys.argv[2],flush=True)
