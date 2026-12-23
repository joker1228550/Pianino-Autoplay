"""A read-only synchronization point for asynchronous native UIA Invoke.

Every folder/mode change invalidates the previous import proposal. Wait for the
real new generation AND a fresh public UIA tree before another action. Never
retry an Invoke, restore a revoked ticket, or synthesize a successful reply.
"""
from pathlib import PureWindowsPath
import re
import time
from accessibility_receipt import require, tree

def expected_state(nodes, ident, kind, value):
    node=nodes.get(ident,{})
    if not node.get("enabled") or node.get("offscreen"):
        return False
    help_text=node.get("help","")
    if kind=="opens-field":
        target=nodes.get(value,{})
        return target.get("enabled") is True and not target.get("offscreen")
    if kind=="selected":
        return help_text.startswith("Выбранный комплект.")
    if kind=="direction":
        return help_text=="Выбранное направление переноса"
    path=PureWindowsPath(help_text)
    folder=path.is_absolute() and path.name==value
    if kind=="saved-folder":
        proceed=nodes.get("import.proceed",{})
        return (folder and proceed.get("enabled") is True
                and not proceed.get("offscreen") and 10000 in proceed.get("patterns",[]))
    return kind=="folder" and folder

def transient_snapshot(response):
    return (response.get("ok") is False and response.get("error")==
            "System.Windows.Automation.ElementNotAvailableException"
            and response.get("hresult")==-2147220991)

def after_invoke(proof,label,ident,kind,value):
    proof.owned()
    before=proof.metric(857)
    require(before>=0 and proof.metric(850)==1,"import initial owner revision")
    proof.invoke(label,ident)
    action=len(proof.evidence["commands"])
    proof.wait(lambda:proof.metric(857)>before and proof.metric(852)==0,
               "completed import command "+label,25)
    for attempt in range(20):
        proof.owned()
        response=proof.call(f"barrier_{label}_snapshot_{attempt}","snapshot",allow_error=True)
        if response.get("ok") is True:
            nodes=tree(response["result"],proof.process.pid)
            after=proof.metric(857)
            if expected_state(nodes,ident,kind,value) and after>before:
                proof.evidence.setdefault("transition_barriers",[]).append(
                    dict(label=label,action=action,command=len(proof.evidence["commands"]),
                         before=before,after=after,pid=proof.process.pid,hwnd=int(proof.hwnd)))
                return
        else:
            require(transient_snapshot(response),"unexpected import snapshot error")
        time.sleep(.025)
    raise ValueError("import state was never published after "+label)

def validate_retry(commands,index,replies,steps,barriers):
    # index is the one-based transcript ordinal; only the immediately
    # following bounded read may recover ENA. No product action is replayed.
    label=commands[index-1]["label"]
    match=re.fullmatch(r"(.+)_snapshot_(\d+)",label)
    allowed=set(steps)|{"barrier_"+x[0] for x in barriers}
    require(match is not None and match[1] in allowed and int(match[2])<19
            and transient_snapshot(replies[index]) and index<len(commands)
            and commands[index]["request"]=={"op":"snapshot"}
            and commands[index]["label"]==match[1]+"_snapshot_"+str(int(match[2])+1),
            "transient read not followed by a fresh actual snapshot")

def verify_barriers(report,commands,snapshots,owner,spec,*,bindings=None):
    rows=report.get("transition_barriers",[])
    require(len(rows)==len(spec),"missing actual import completion barriers")
    previous=0
    for row,(label,ident,kind,value) in zip(rows,spec):
        require(set(row)=={"label","action","command","before","after","pid","hwnd"}
                and row["label"]==label and row["pid"]==owner["pid"] and row["hwnd"]==owner["hwnd"]
                and all(type(row[k]) is int for k in ("action","command","before","after"))
                and 0<=row["before"]<row["after"]
                and previous<row["action"]<row["command"]<=len(commands)
                and row["command"] in snapshots,
                "invalid actual import barrier identity/revision")
        action=commands[row["action"]-1]
        observation=commands[row["command"]-1]
        require(action["label"]==label and action["request"]["op"]=="invoke"
                and action["request"]["id"]==ident
                and observation["label"].startswith("barrier_"+label+"_snapshot_")
                and (bindings is None or bindings.get(row["action"])==bindings.get(row["command"])==
                     (owner["pid"],owner["hwnd"]))
                and all(c["request"]["op"]=="snapshot" for c in commands[row["action"]:row["command"]])
                and expected_state(snapshots[row["command"]],ident,kind,value),
                "import action did not yield its actual new visible state")
        previous=row["command"]


def owned_barriers(report,commands,replies,groups):
    """Bind every declared transition to its actual owned UIA transcript."""
    owners={row["label"]:row for row in report["processes"]}
    rows=report.get("transition_barriers",[])
    expected=[spec[0] for specs in groups.values() for spec in specs]
    require([row.get("label") for row in rows]==expected,
            "import transition coverage or order differs")
    active=None
    bindings,snapshots={},{}
    for index,command in enumerate(commands,1):
        request=command["request"]
        if request["op"]=="bind":
            active=(request["pid"],request["hwnd"])
        if active is not None:
            bindings[index]=active
        if command["label"].startswith("barrier_") and replies[index].get("ok") is True:
            require(request["op"]=="snapshot" and active is not None,"import barrier lacks owner")
            snapshots[index]=tree(replies[index]["result"],active[0])
    for label,specs in groups.items():
        names={spec[0] for spec in specs}
        verify_barriers({"transition_barriers":[row for row in rows if row["label"] in names]},
                        commands,snapshots,owners[label],specs,bindings=bindings)
