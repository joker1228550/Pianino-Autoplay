"""CI-only aggregate observed handle-slot signatures, NOT object identities.

No raw handle values, signature tokens, object names or addresses are written.
A slot reused with identical metadata between observations is indistinguishable.
"""
import hashlib
import secrets
import struct
from collections import Counter

FIELDS = {"present", "retained", "entered", "departed", "initial_present",
          "initial_continuous", "new_age_ge6"}


class SlotCohorts:
    def __init__(self):
        self._key = secrets.token_bytes(16)
        self._previous = {}
        self._initial = None
        self._ordinal = 0

    def observe(self, entries):
        current = {}
        slots = set()
        for slot, kind, access, attributes in entries:
            if slot in slots or not 0 < kind <= 65535:
                raise ValueError("Invalid duplicate or untyped slot")
            slots.add(slot)
            token = hashlib.blake2b(
                struct.pack("<QIII", slot, kind, access, attributes),
                key=self._key, digest_size=16).digest()
            if token in current:
                raise ValueError("Ambiguous signature")
            previous = self._previous.get(token)
            current[token] = (str(kind), previous[1]+1 if previous else 1)
            if len(current) > 16384:
                raise ValueError("Unbounded cohort")
        if not current:
            raise ValueError("Empty cohort")
        self._ordinal += 1
        if self._initial is None:
            self._initial = set(current)
        totals = {}
        def add(kind, field):
            totals.setdefault(kind, dict.fromkeys(FIELDS, 0))[field] += 1
        for token, (kind, age) in current.items():
            add(kind, "present")
            add(kind, "retained" if token in self._previous else "entered")
            if token in self._initial:
                add(kind, "initial_present")
                if age == self._ordinal:
                    add(kind, "initial_continuous")
            elif age >= 6:
                add(kind, "new_age_ge6")
        for token, (kind, _) in self._previous.items():
            if token not in current:
                add(kind, "departed")
        self._previous = current
        return totals


def validate_rows(sidecar, phases):
    """Check completeness and aggregate conservation against original samples."""
    if len(sidecar) != len(phases) or not phases:
        raise ValueError("Missing cohort samples")
    initial, previous, previous_continuous = {}, {}, {}
    for ordinal, (row, phase) in enumerate(zip(sidecar, phases), 1):
        if (set(row) != {"cycle", "phase", "pid", "counts"}
                or any(row[k] != phase[k] for k in ("cycle", "phase", "pid"))
                or phase["handle_types"]["status"] != "observed"):
            raise ValueError("Cohort route identity mismatch")
        histogram = phase["handle_types"]["by_type"]
        counts = row["counts"]
        if not isinstance(counts, dict) or set(counts) != set(histogram) | set(previous):
            raise ValueError("Cohort type coverage mismatch")
        if ordinal == 1:
            initial = histogram.copy()
        present, continuous = {}, {}
        for kind, values in counts.items():
            if (not isinstance(values, dict) or set(values) != FIELDS
                    or any(type(v) is not int or not 0 <= v <= 16384 for v in values.values())):
                raise ValueError("Invalid cohort count")
            n, retained = values["present"], values["retained"]
            i, c, age = (values[k] for k in
                         ("initial_present", "initial_continuous", "new_age_ge6"))
            if (n != histogram.get(kind, 0)
                    or n != retained + values["entered"]
                    or previous.get(kind, 0) != retained + values["departed"]
                    or c > i or i > min(initial.get(kind, 0), n)
                    or age > n-i or (ordinal < 6 and age)
                    or (ordinal > 1 and c > previous_continuous.get(kind, 0))
                    or (ordinal == 1 and (c != n or i != n))):
                raise ValueError("Cohort conservation failure")
            if n:
                present[kind] = n
                continuous[kind] = c
        previous, previous_continuous = present, continuous
    return True
