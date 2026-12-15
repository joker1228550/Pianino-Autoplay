"""Reconstruct cluster membership from the 2382 decision stream, without inference."""
import hashlib
import json
import math
from pathlib import Path
import sys

from dettato_linkage_probe import compare, read, require


def replay(report, n=260, expected_groups=7, *, states=None):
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
        if states is not None:
            # Snapshot the full discrete state before deciding, including retired
            # groups. Matching live counts alone cannot demonstrate convergence.
            state = (live.copy(), tuple(chain), frozenset(closed))
            states.append((state, live[i], live[j]))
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
    x, y = [], []
    ga, ma, ta = replay(a, states=x)
    gb, mb, tb = replay(b, states=y)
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
    result["boundary"] = boundary(x, y, ga, gb, result)
    return result


def boundary(x, y, ga, gb, result):
    """Locate different choices from equal states, then verify the actual unions."""
    equal = [p[0] == q[0] for p, q in zip(x, y)]
    choices = [i for i, same in enumerate(equal) if same and x[i][2] != y[i][2]]
    require(choices, "No differing neighbour from an identical state")
    events = []
    for i in choices:
        resume = next((k for k in range(i + 1, len(equal)) if equal[k]), None)
        events.append(dict(index_zero_based=i, active=len(x[i][0][0]),
                           sizes=[len(x[i][1]), len(x[i][2]), len(y[i][2])],
                           next_equal_state_zero_based=resume))
    move = events[-1]["index_zero_based"]
    left, right = x[move][2], y[move][2]
    pair = x[move][1]
    require(pair == y[move][1] and events[-1]["next_equal_state_zero_based"] is None,
            "Not a persistent branch")
    for trace, key, neighbour in [(x, "linux", left), (y, "windows", right)]:
        t = result[key]["decision_zero_based"]
        require(t >= move and set(trace[t][1:]) == {pair, neighbour},
                "Incompatible union differs from the disputed choice")
    def owner(groups, members):
        return next(g for g in groups if members <= g)
    first, second = owner(ga, left), owner(ga, right)
    require(pair <= first and first != second and
            (set(ga) - {first, second}) | {first - pair, second | pair} == set(gb),
            "Moving the disputed set does not explain the entire partition")
    return dict(choices=events, transferred_rows=len(pair),
                linux_sizes=[len(first), len(second)],
                windows_sizes=[len(first - pair), len(second | pair)],
                final_note_identity_proven=False, numerical_root_proven=False)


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
