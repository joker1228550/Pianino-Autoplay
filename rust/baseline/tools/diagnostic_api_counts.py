"""CI-only actual UIA API counters. Never infer kernel allocation identity."""
METRICS = {"listener_probe": 1008, "return_calls": 1010, "host_calls": 1011,
           "host_failures": 1012, "listener_yes": 1013, "raise_structure": 1014,
           "raise_focus": 1015, "raise_property": 1016, "raise_invoked": 1017,
           "raise_selection": 1018, "raise_text": 1019, "raise_failures": 1020,
           "variant_failures": 1021}
RAISES = ("raise_structure", "raise_focus", "raise_property", "raise_invoked",
          "raise_selection", "raise_text")


def validate(phases, rows):
    if not phases or len(phases) != len(rows):
        raise ValueError("Incomplete API observation")
    previous = dict.fromkeys(METRICS, 0)
    for phase, row in zip(phases, rows):
        if set(row) != {"cycle", "phase", "pid", "counters"} or any(
                row[k] != phase[k] for k in ("cycle", "phase", "pid")):
            raise ValueError("Changed observation identity")
        c = row["counters"]
        if (set(c) != set(METRICS) or any(type(v) is not int or not 0 <= v <= 10**9
                for v in c.values()) or any(c[k] < previous[k] for k in METRICS)
                or c["listener_yes"] > c["listener_probe"]
                or c["host_failures"] > c["host_calls"]
                or c["raise_failures"] > sum(c[k] for k in RAISES)
                or (not c["listener_yes"] and sum(c[k] for k in RAISES))):
            raise ValueError("Invalid cumulative API counters")
        previous = c
    return True
