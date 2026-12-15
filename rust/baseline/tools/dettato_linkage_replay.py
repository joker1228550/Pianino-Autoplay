"""Reconstruct cluster membership from the 2382 decision stream, without inference."""
import hashlib
import json
import math
from pathlib import Path
import sys

from dettato_linkage_probe import compare, read, require


def replay(report, n=260, expected_groups=7):
    """Check the live chain and weights, preserving every accepted member set."""
    live = {i: frozenset([i]) for i in range(n)}
    chain, merges, closed = [], [], []
    threshold = None
    for t, step in enumerate(report["trace"]):
        require(len(live) == step["active"] and len(live) > 1 and t < n * n, "Invalid active count")
        if not chain:
            chain.append(min(live))
        i = chain[-1]
        # Follow the deterministic chain. Only an active neighbour can match.
        prefix = f'{report["commit"]}/{i}/'.encode()
        j = next((k for k in live if k != i and
                  hashlib.sha256(prefix + str(k).encode()).hexdigest() == step["edge"]), None)
        require(j is not None and step["sizes"] == [len(live[i]), len(live[j])],
                "Unreachable edge or wrong cluster weights")
        d, delta, gap = (step[k] for k in ("distance", "cutoff_delta", "runner_up_gap"))
        require(all(type(v) in (int, float) and math.isfinite(v) for v in (d, delta))
                and d >= 0 and d > delta and (gap is None if len(live) == 2 else
                    type(gap) in (int, float) and math.isfinite(gap) and gap >= 0),
                "Invalid decision margin")
        if threshold is None:
            threshold = d - delta
        require(math.isclose(threshold, d - delta, rel_tol=1e-13, abs_tol=1e-15),
                "Cutoff changed inside one window")
        if len(chain) < 2 or chain[-2] != j:
            require(step["action"] == "follow" and j not in chain, "Impossible chain")
            chain.append(j)
            continue
        del chain[-2:]
        left, right = live.pop(i), live.pop(j)
        if delta > 0:
            require(step["action"] == "cut", "Above-cutoff merge")
            closed.extend([left, right])
        else:
            require(step["action"] == "merge", "Spurious cut")
            live[min(i, j)] = left | right
            merges.append((left | right, t))
    groups = closed + list(live.values())
    require(len(live) <= 1 and len(groups) == expected_groups and len(merges) == n - expected_groups
            and sum(map(len, groups)) == n, "Incomplete replay")
    return groups, merges, threshold


def analyze(a, b):
    (ga, ma, ta), (gb, mb, tb) = replay(a), replay(b)
    require(math.isclose(ta, tb, rel_tol=1e-13, abs_tol=1e-15), "Different cutoffs")
    require(set(ga) != set(gb), "Expected distinct original partitions")
    result = dict(common_groups=len(set(ga) & set(gb)), cutoff=ta,
                  pairs_disagree=sum(len(g)*(len(g)-1)//2 for g in ga+gb) -
                  sum(len(x & y)*(len(x & y)-1) for x in ga for y in gb))
    for source, groups, merges, other in [(a, ga, ma, gb), (b, gb, mb, ga)]:
        # The first union that cannot fit inside any final group on the other OS.
        k, t = next((k, t) for k, (members, t) in enumerate(merges)
                    if not any(members <= group for group in other))
        result[source["platform"]] = dict(group_sizes=sorted(map(len, groups)),
            first_incompatible_merge_zero_based=k, decision_zero_based=t,
            decision=source["trace"][t])
    return result


if __name__ == "__main__":
    control = read(Path(sys.argv[1]))
    paths = [Path(p) for p in sys.argv[2:]]
    if "trace_sha256" in control:
        for key, path in zip(("linux", "windows"), paths, strict=True):
            raw = path.read_bytes().rstrip(b"\r\n")
            require(hashlib.sha256(raw).hexdigest() == control["trace_sha256"][key],
                    "Changed frozen trace")
    linux, windows = map(read, paths)
    frozen = control["receipt"]
    require(compare(linux, windows, frozen["commit"]) == frozen, "First divergence changed")
    for side in (linux, windows):
        key = side["platform"]
        require(side["midi_sha256"] == control["midi_sha256"][key], "Wrong MIDI fingerprint")
    result = analyze(linux, windows)
    if "partition" in control:
        require(result == control["partition"], "Partition replay changed")
    print("LINKAGE_PARTITION", json.dumps(result, allow_nan=False))
