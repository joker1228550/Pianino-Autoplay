"""Local observers around the *existing* first UIA client's real finish().

No client operation is added or replaced. The original call/wait return values
and errors propagate. Methods are restored even if an observation refuses.
"""
import sys
import time


def run_finalized(run, steps, report):
    """Preserve a workload exception while attempting every owned finalizer."""
    primary, workload_error, result, failures = None, None, None, []
    try:
        result = run()
    except BaseException as error:
        primary = sys.exc_info()
        workload_error = f"{type(error).__name__}: {error}"
    for stage, finish in steps:
        try:
            finish()
        except BaseException as error:
            failures.append(dict(stage=stage, error=f"{type(error).__name__}: {error}"[:1024]))
            if primary is None:
                primary = sys.exc_info()
    try:
        report(workload_error, failures)
    except BaseException as error:
        # A missing/malformed mandatory terminal sidecar is itself a reader
        # refusal. Never replace the original workload exception with it.
        if primary is None:
            primary = sys.exc_info()
        try:
            print(f"boundary terminal report failed: {type(error).__name__}: {str(error)[:1024]}", file=sys.stderr)
        except BaseException:
            pass  # A closed diagnostic stream must not replace the primary.
    if primary is not None:
        raise primary[1].with_traceback(primary[2])
    return result


class ExitBoundary:
    def __init__(self, client, observe, clock=time.monotonic_ns, sleep=time.sleep):
        self.client, self.observe, self.clock, self.sleep = client, observe, clock, sleep
        self.call, self.wait = client.call, client.process.wait
        self.armed, self.ack, self.wait_returned_ns = False, False, None

    def install(self):
        if self.armed:
            raise ValueError("client exit observer already installed")
        self.armed = True
        self.client.call, self.client.process.wait = self.after_call, self.after_wait

    def restore(self):
        if self.armed:
            self.client.call, self.client.process.wait = self.call, self.wait
            self.armed = False

    def after_call(self, label, operation, **arguments):
        try:
            result = self.call(label, operation, **arguments)
            if label != "client_quit" or operation != "quit" or arguments or self.ack:
                raise ValueError("unexpected operation inside original client finish")
            self.ack = True
            self.observe("quit_ack", self.client, None)
            return result
        except BaseException:
            self.restore()
            raise

    def after_wait(self, *args, **kwargs):
        try:
            if not self.ack or args or kwargs != {"timeout": 10}:
                raise ValueError("original client exit wait changed")
            result = self.wait(*args, **kwargs)
            self.wait_returned_ns = self.clock()
            if result != 0:
                return result  # The original finish() reports this failure.
            self.observe("wait_returned", self.client, self.wait_returned_ns)
            for phase, delay in (("quiet_150ms", 150_000_000), ("quiet_500ms", 500_000_000)):
                end = self.wait_returned_ns + delay
                while True:
                    remaining = end - self.clock()
                    if remaining <= 0:
                        break
                    self.sleep(min(remaining / 1_000_000_000, .025))
                self.observe(phase, self.client, self.wait_returned_ns)
            return result
        finally:
            self.restore()


class ObservedTransitions(dict):
    def __init__(self, observe):
        super().__init__()
        self.observe = observe

    def __setitem__(self, key, value):
        if key in self:
            raise ValueError("original transition overwritten")
        super().__setitem__(key, value)
        self.observe(key, value)


class ObservedCycles(list):
    def __init__(self, observe):
        super().__init__()
        self.observe = observe

    def append(self, value):
        super().append(value)
        if len(self) == 26:
            self.observe(value)


class ObservedEvidence(dict):
    def __init__(self, original, transition, settled):
        super().__init__(original)
        self.transition, self.settled = transition, settled

    def __setitem__(self, key, value):
        if key in ("client_transition", "cycles"):
            if key in self or value not in ({}, []):
                raise ValueError("original cycle containers replaced")
            value = ObservedTransitions(self.transition) if key == "client_transition" else ObservedCycles(self.settled)
        super().__setitem__(key, value)
