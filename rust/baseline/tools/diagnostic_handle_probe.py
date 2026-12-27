"""Bounded observer primitives; passive mode sends no extra owner messages."""
import time

from diagnostic_handle_types import OwnedHandleTypes
from portable_journal_handles_receipt import OWNER_METRICS, PHASES


def unavailable(error):
    return dict(status="unavailable", error_type="OSError" if isinstance(error, OSError) else type(error).__name__)


def observe_phase(proof, index, phase, origin, resources, *, trace_owner):
    proof.owned()
    if phase != PHASES[proof.observation_count % len(PHASES)] or proof.observation_count >= 105:
        raise ValueError("handle observer phase bound/order")
    started = round((time.monotonic() - origin) * 1000)
    owner_before = {name: proof.metric(key) for name, key in OWNER_METRICS.items()} if trace_owner else None
    before = resources.sample()
    try:
        if proof.types is None:
            # Borrow exactly the base workload handle. No OpenProcess,
            # DuplicateHandle, CloseHandle, or per-target calibration here.
            proof.types = OwnedHandleTypes(proof.handle)
        types = proof.types.sample()
    except (OSError, AttributeError, ValueError) as error:
        types = unavailable(error)
    after = resources.sample()
    owner_after = {name: proof.metric(key) for name, key in OWNER_METRICS.items()} if trace_owner else None
    proof.owned()
    value = dict(cycle=index, phase=phase, pid=proof.process.pid, hwnd=int(proof.hwnd),
        started_ms=started, finished_ms=round((time.monotonic() - origin) * 1000),
        before=before, after=after, handle_types=types)
    if trace_owner:
        value.update(owner_before=owner_before, owner_after=owner_after)
    return value
