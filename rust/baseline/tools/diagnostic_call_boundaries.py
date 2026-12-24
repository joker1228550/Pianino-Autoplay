"""CI-only independent validation of aggregate actual API observations."""
from diagnostic_route_attribution import PHASES, COUNT

SITES = ("return_raw", "host", "disconnect", "listening", "structure",
         "automation", "property", "window_map")
FIELDS = ("calls", "nested", "observed", "unavailable", "increases", "decreases",
          "added", "removed")
OBSERVATIONS = tuple((cycle, phase) for cycle in (1, 2, 10, COUNT) for phase in PHASES)


def validate(rows, phases, pid):
    expected = {(row["cycle"], row["phase"]): row for row in phases}
    if len(rows) != len(OBSERVATIONS):
        raise ValueError("Incomplete API observations")
    previous = {s: dict.fromkeys(FIELDS, 0) for s in SITES}
    for row, (cycle, phase) in zip(rows, OBSERVATIONS):
        if (set(row) != {"cycle", "phase", "pid", "values"}
                or (row["cycle"], row["phase"]) != (cycle, phase)
                or row["pid"] != pid or expected[(cycle, phase)]["pid"] != pid
                or set(row["values"]) != set(SITES)):
            raise ValueError("Wrong owned API observation")
        for site in SITES:
            values = row["values"][site]
            if set(values) != set(FIELDS) or any(type(v) is not int or not 0 <= v <= 10**9
                                                 for v in values.values()):
                raise ValueError("Invalid API counter")
            delta = {k: v-previous[site][k] for k, v in values.items()}
            for counts in (values, delta):
                if (min(counts.values()) < 0
                        or counts["calls"] != counts["nested"]+counts["observed"]+counts["unavailable"]
                        or counts["increases"]+counts["decreases"] > counts["observed"]
                        or counts["added"] < counts["increases"]
                        or counts["removed"] < counts["decreases"]
                        or (counts["added"] > 0) != (counts["increases"] > 0)
                        or (counts["removed"] > 0) != (counts["decreases"] > 0)):
                    raise ValueError("API counter conservation failure")
            previous[site] = values
    return previous
