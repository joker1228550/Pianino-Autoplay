"""Bounded independent T24 resource localization, not a new acceptance gate.

Report actual changes in process counters at verified sequential transport/HUD
states. Numeric NT type indices are local to one runner; never infer object
names, claim a particular component leaked, or turn a failed screen into PASS.
"""
import statistics

from accessibility_receipt import require

PHASES=("before-start","playing","paused","resumed","stopped","hud-open","hud-cancelled")
COUNTERS=("private_bytes","working_set_bytes","handles","gdi","user_objects","cpu_100ns")
FIELDS=set(COUNTERS)|{"cycle","phase","pid","elapsed_ms","handle_types"}


def summarize_cycles(rows):
    require(9<=len(rows)<=6000,"Missing resource cycles")
    return [dict(cycle=r["cycle"],elapsed_ms=r["elapsed_ms"],
                 **{k:r[k] for k in COUNTERS}) for r in rows]


def histogram(row):
    value=row["handle_types"]
    require(isinstance(value,dict) and value.get("status") in
            ("observed","unavailable","invalid-snapshot","bounded-refusal"),
            "Unknown phase handle histogram status")
    if value["status"]=="observed":
        require(set(value)=={"status","count","by_type"} and
                type(value["count"]) is int and 0<value["count"]<=16384
                and isinstance(value["by_type"],dict)
                and all(isinstance(k,str) and k.isdecimal() and 0<int(k)<=65535
                        and type(v) is int and v>0 for k,v in value["by_type"].items())
                and sum(value["by_type"].values())==value["count"],
                "Invalid bounded phase handle histogram")
        return value["by_type"]
    if value["status"]=="unavailable":
        require(set(value)=={"status","ntstatus"} and
                isinstance(value["ntstatus"],str) and len(value["ntstatus"])==8 and
                all(c in "0123456789abcdef" for c in value["ntstatus"]),
                "Invalid unavailable NT status")
    else:
        require(set(value)=={"status"},"Unexpected histogram fields")
    return None


def summarize_phases(phases,cycles,pid):
    require(type(pid) is int and pid>0 and 9<=len(cycles)<=16
            and len(phases)==len(cycles)*len(PHASES),"Incomplete bounded localization")
    groups=[]
    previous_cpu=previous_elapsed=-1
    for i,cycle in enumerate(cycles,1):
        group=phases[(i-1)*len(PHASES):i*len(PHASES)]
        require(cycle["cycle"]==i and cycle["pid"]==pid,"Cycle owner changed")
        for name,row in zip(PHASES,group):
            require(set(row)==FIELDS and row["phase"]==name and
                    row["cycle"]==i and row["pid"]==pid and
                    all(type(row[k]) is int and row[k]>=0 for k in COUNTERS+("elapsed_ms",))
                    and row["handles"]>0 and row["private_bytes"]>0
                    and row["cpu_100ns"]>=previous_cpu and row["elapsed_ms"]>=previous_elapsed,
                    "Wrong resource phase, order, owner or counter")
            histogram(row)
            previous_cpu=row["cpu_100ns"]
            previous_elapsed=row["elapsed_ms"]
        require(group[-1]["elapsed_ms"]<=cycle["elapsed_ms"]
                and group[-1]["cpu_100ns"]<=cycle["cpu_100ns"]
                and group[0]["elapsed_ms"]>=cycle["elapsed_ms"]-cycle["action_ms"]-1,
                "Phase observation outside its actual native cycle")
        if i>1:
            require(group[0]["elapsed_ms"]>=cycles[i-2]["elapsed_ms"]
                    and group[0]["cpu_100ns"]>=cycles[i-2]["cpu_100ns"],
                    "Phase overlaps previous settled cycle")
        groups.append(group)

    def transitions(label,pairs):
        result=dict(transition=label,observations=len(pairs),counters={})
        for key in COUNTERS:
            values=[b[key]-a[key] for a,b in pairs]
            result["counters"][key]=dict(median=statistics.median(values),
                minimum=min(values),maximum=max(values),positive=sum(v>0 for v in values),
                negative=sum(v<0 for v in values))
        types=[(histogram(a),histogram(b)) for a,b in pairs]
        available=[(a,b) for a,b in types if a is not None and b is not None]
        result["handle_type_pairs_observed"]=len(available)
        ids=sorted({k for a,b in available for k in (set(a)|set(b))},key=int)
        result["numeric_handle_type_net_delta"]={
            k:sum(b.get(k,0)-a.get(k,0) for a,b in available) for k in ids}
        return result

    # Preserve the original three-cycle warmup and same-cycle observations.
    stable=groups[3:]
    adjacent=[transitions(a+" -> "+b,[(g[j],g[j+1]) for g in stable])
              for j,(a,b) in enumerate(zip(PHASES,PHASES[1:]))]
    adjacent.append(transitions("settled -> next before-start",
                                [(a[-1],b[0]) for a,b in zip(stable,stable[1:])]))
    return dict(cycles=len(groups),phase_observations=len(phases),warmup_cycles=3,
                transitions=adjacent,root_cause_proven=False,
                physical_acceptance=False,full_T24_accepted=False)
