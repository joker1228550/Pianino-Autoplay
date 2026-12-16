"""Independent arithmetic and optional raw-artifact checks. Never approve a release."""
from copy import deepcopy
import hashlib
import json
import math
from pathlib import Path
import sys

from grouper_inputs import PINS, OS, PIN, probe, require
from grouper_pcm import LOCK
from dettato_frontend_inference_study import REAL_CASE, WINDOWS_REAL, FIXED
from dettato_tick_risk_original import FIXED as ORIGINAL_CORPUS, read, digest

REPORT = Path(__file__).resolve().parents[2] / "rust/progress/Studio-3187-20261216.json"


def verify(r):
    for record in [r,r["inputs"],*r["exchange"].values(),r["pairs2628"],r["pcen"]]:
        require(record["full_T18_accepted"] is record["release_accepted"] is False,
                "Invalid approval")
    require(r["thresholds_changed"] is r["pairs2628"]["thresholds_changed"] is False,
            "Thresholds changed")
    src = r["inputs"]
    require(src["case"] == PIN["case"] and src["identical_window_pcm"] is False and
            src["comparison"]["geometry"]["different"] == 0 and
            src["comparison"]["raw"]["first"] == [11,38,205] and
            src["comparison"]["normalized"]["different"] == 260, "Lost preconditions")
    lin,win = [r["pcm"][os] for os in OS]
    require(lin["source"] == win["source"] and lin["mono"] == win["mono"] and
            lin["native"][-1] != win["native"][-1] and
            lin["weights"] == win["weights"] == win["native"] and
            lin["portable"] == win["portable"] and
            r["pcen"]["pcm"] == win["native"][-1], "PCM controls changed")
    for os in OS:
        original = src["origins"][os]
        swap = r["exchange"][os]
        other = OS[1-OS.index(os)]
        require(original["sha256"] == LOCK[os] and
                original["midi"] == swap["own"] == PINS["midi_sha256"][os] and
                swap["host"] == os and swap["opposite"] == other and
                swap["target"] == PINS["midi_sha256"][other] and
                swap["observed"] == PINS["midi_sha256"]["linux"] and
                swap["steps"] == 761 and swap["forced_neighbour"] is False and
                swap["trace_equal"] is swap["routes_equal"] is False and
                swap["differences"]["pcm"] == swap["differences"]["hcqt"] == 0 and
                swap["differences"]["pcen"] == 1, "Unverified directional result")
    song = r["pairs2628"]
    require(song["case"] == REAL_CASE and song["native"] == WINDOWS_REAL and
            song["historical"] == FIXED[REAL_CASE][-1] and song["pairs"]["gm"] == 0 and
            song["pairs"]["delta_ticks"] == 1, "Wrong 2628 identity")
    for key,n,hits in [("pitch",365,236),("program",363,235),("within_gm",290,190)]:
        m = song["pairs"]["checks"][key]
        require(m["pairs"] == n and m["offset_hits"] == hits and m["changed_errors"] == 1 and
                m["offset_pass"] is False and len(bytes.fromhex(m["ordered_pairs_sha256"])) == 32 and
                math.isclose(m["error_delta_ms"],1000/9600,abs_tol=1e-11,rel_tol=0) and
                math.isclose(m["difference_ms"],1000/9600/n,abs_tol=1e-11,rel_tol=0) and
                m["difference_ms"] == m["historical_mae_ms"]-m["native_mae_ms"],
                "Unexplained offset error")


COMMON = REPORT.with_name("Studio-3187-20261216-common.json")
HOST_HASH = {
    "linux": "b5142abe3ad96b0bcdd25de24521b5bb1acc5137cbbf259e80c95e72e8bed5bc",
    "windows": "f6b5ea6991974eb507cabb7444824fc1b0632f8f386e17baf860a8d338e86ed9",
}


def verify_common(c):
    require(c["common_run"] == 49660521629 and c["control_run"] == 49660323230 and
            c["thresholds_changed"] is c["production_engine_changed"] is
            c["full_T18_accepted"] is c["release_accepted"] is False, "Incorrect run or decision")
    for os in OS:
        row = c[os]
        data = json.dumps(row, separators=(",", ":"), sort_keys=True, allow_nan=False)
        require(hashlib.sha256(data.encode()).hexdigest() == HOST_HASH[os], "Different host")
        require(row["host"] == os and row["source"] == ORIGINAL_CORPUS[PIN["case"]][0] and
                row["midi"] == PINS["midi_sha256"]["linux"] and row["historical_exact"] is True and
                row["forced_neighbour"] is row["release_accepted"] is row["full_T18_accepted"] is False
                and row["comparison_to_previous_log_policy"] == {"linux": True, "windows": False},
                "Unsupported inference")
    a, b = c["linux"], c["windows"]
    fields = {k: a[k] == b[k] for k in ("midi", "quality", "routes", "trace", "tick", "steps")}
    branches = {k: v == b["branches"][k] for k, v in a["branches"].items()}
    require(c["comparison"] == dict(equal=fields, branches=branches, historical=True) and
            fields["midi"] and fields["quality"] and not fields["routes"] and not fields["trace"]
            and all(branches[k] for k in ("pcm", "hcqt", "pcen", "profile_projection"))
            and not branches["combined"], "Wrong branch attribution")
    gm = c["control_gm"]
    require(gm["linux"]["matched"] == 127 and gm["windows"]["matched"] == 128 and
            all(gm["linux"][k] < gm["windows"][k] for k in ("onset_f1", "offset_f1")),
            "Reference quality changed")


GATHER = REPORT.with_name("Studio-3187-20261216-gather.json")
GATHER_HASH = {
    "linux": "b8d52853f3b07e7376297f922fb4acd3fdd7f01c10c0dc036935bdbafec4f67d",
    "windows": "a811c1bc05d7b6f76efa6b2fc5e2a767ff5b56c91f44414c1167fa78e1cae625",
}


def verify_gather(c, baseline):
    require(c["run"] == 49663488466 and c["production_engine_changed"] is
            c["thresholds_changed"] is c["full_T18_accepted"] is c["release_accepted"] is False,
            "Invalid transcriber decision")
    changed = {}
    for os in OS:
        x = c[os]
        data = json.dumps(x, separators=(",", ":"), sort_keys=True, allow_nan=False)
        require(hashlib.sha256(data.encode()).hexdigest() == GATHER_HASH[os] and
                x["transcriber_portable"] is True and x["forced_neighbour"] is False and
                x["full_T18_accepted"] is x["release_accepted"] is False and
                [s["frames"] for s in x["gather"]] == [1019, 815] and
                x["source"] == baseline[os]["source"] and x["host"] == os and
                x["comparison_to_previous_log_policy"] == baseline[os]["comparison_to_previous_log_policy"],
                "Different transcriber evidence")
        changed[os] = [k for k in ("midi","quality","trace","routes","tick")
                       if x[k] != baseline[os][k]]
        require(changed[os] == ["trace","routes"], "Changed MIDI or lost intervention")
    a, b = c["linux"], c["windows"]
    equal = [{k: x[k] == y[k] for k in ("frames","maps","hidden","stem")}
             for x,y in zip(a["gather"], b["gather"], strict=True)]
    require(equal == [dict(frames=True,maps=False,hidden=False,stem=s) for s in (False,True)] and
            c["gather_comparison"] == dict(equal=equal,changed=changed) and
            c["comparison"] == baseline["comparison"] and
            all((a["branches"][k] == b["branches"][k]) == v
                for k,v in c["comparison"]["branches"].items()), "Incorrect gather comparison")


def verify_layers(c, root=None, gather=None):
    require(c["commit"] == "d2b6324c7c746ffcac76af3ccf330e7c5969bb82" and
            c["run"] == 49670436739 and c["windows"] == 24 and
            c["hashes"] == {"linux":"da1fccd122b5ad6ae43c556ae96c77333462db28a8094ccbfb2340d227d296e6",
                            "windows":"a8799fcc1f5eee4161f761b258b9d502202c71766a83f3c12b6e241fa3dd7ad5"},
            "Wrong layer evidence")
    require(c["production_engine_changed"] is c["thresholds_changed"] is
            c["full_T18_accepted"] is c["release_accepted"] is c["all_pcm_equal"] is False,
            "Failed source control must stay rejected")
    order = ["pcm", "power", "log", "stem", "down"]
    for i in range(24):
        kind = ("attention" if i%8 in (5,6) else "gru" if i%8 == 7 else "block")
        order.append(f"layer_{i}_{kind}")
    order.extend(["restore", "refine_0", "refine_1", "hidden", "head"])
    expected = {k:list(range(1,13) if 2 <= i < 10 else range(13 if i==0 else 23 if i==1 else 24))
                for i,k in enumerate(order)}
    require(c["first"] == ["pcm"]*13 + ["power"]*10 + ["layer_5_attention"] and
            c["different"] == expected, "Changed divergence boundaries")
    if root is None:
        return
    raw = []
    for os in OS:
        data = read(root/os/"layers/common.json")
        windows = data.pop("windows")
        require(data.pop("commit") == c["commit"] and len(data.pop("executable")) == 64 and
                data == {k:v for k,v in gather[os].items() if k not in ("commit","executable")},
                "Earlier gather results changed")
        payload = json.dumps(windows,separators=(",",":")).encode()
        require(hashlib.sha256(payload).hexdigest() == c["hashes"][os] and
                [w["start"] for w in windows] == [i*32000 for n in (13,11) for i in range(n)] and
                all(list(w["stages"]) == order for w in windows), "Changed activation evidence")
        raw.append([w["stages"] for w in windows])
    pairs = list(zip(*raw, strict=True))
    require(all(a[k][0] == b[k][0] > 0 for a,b in pairs for k in order),
            "Mismatched activation sizes")
    observed = {k:[i for i,(a,b) in enumerate(pairs) if a[k][1] != b[k][1]] for k in order}
    require(observed == c["different"] and
            [next(k for k in order if a[k] != b[k]) for a,b in pairs] == c["first"],
            "Incorrect cross-host comparison")


def verify_attention(c, root=None):
    require(c["window"] == 0 and c["run"] == 49673318412 and
            c["commit"] == "aba06f3887584e884689b5de466f8c1787dd857d" and
            c["production_engine_changed"] is c["release_accepted"] is
            c["thresholds_changed"] is c["full_T18_accepted"] is False,
            "Wrong replay or approval")
    order = list(read(REPORT.with_name("Studio-3187-20261216-layers.json"))["different"])
    columns = [10,11,12,32,33]
    modes = ["native","exp","power","trig","exp_rope","sigmoid","tanh","both"]
    require(c["order"] == order and c["hash_order"] == [order[i] for i in columns] and
            list(c["equal"]) == modes and set(c["hashes"]) == set(OS), "Wrong replay schedule")
    payload = json.dumps(c["hashes"],sort_keys=True,separators=(",",":")).encode()
    require(hashlib.sha256(payload).hexdigest() == "682915e67843d7ef93f694e42e9d903a4575d40871cae380aa6088e459fdfd42",
            "Changed comparison samples")
    for mode in modes:
        a,b = [c["hashes"][side][mode] for side in OS]
        require([x==y for x,y in zip(a,b,strict=True)] == [c["equal"][mode][i] for i in columns]
                and c["equal"][mode][:10] == [False]*2 + [True]*8, "Changed layer equality")
    require(c["equal"]["native"][10:] == [False]*24 and
            c["equal"]["exp"][10:12] == [True, False] and
            all(c["equal"]["exp_rope"][10:12]), "Missing attention control")
    for mode, boundary in zip(modes, (10,11,11,12,12,12,12,33), strict=True):
        require(c["equal"][mode] == [False]*2 + [True]*(boundary-2) + [False]*(34-boundary),
                "Unexpected activation divergence")
    if root is None:
        return
    variants = []
    for side in OS:
        data = read(root/side/"attention/attention.json")
        base = read(root/side/"layers/common.json")
        rows = data["variants"]
        original = base["windows"][0]["stages"]
        require(data["host"] == side and data["commit"] == c["commit"] and
                data["source"] == base["source"] and list(rows) == modes and
                rows["native"] == original and data["full_T18_accepted"] is
                data["production_engine_changed"] is data["release_accepted"] is False,
                "Wrong original layer replay")
        for mode, row in rows.items():
            require(list(row) == order and all(row[k] == original[k] for k in order[:10]) and
                    all(row[k][0] == original[k][0] and len(bytes.fromhex(row[k][1])) == 32
                        for k in order) and
                    [row[order[i]][1] for i in columns] == c["hashes"][side][mode],
                    "Changed activation digest")
        variants.append(rows)
    left,right = variants
    require(c["equal"] == {m:[left[m][k] == right[m][k] for k in order] for m in modes},
            "Invalid cross-host replay")


def verify_review(c):
    require(c["commit"] == "6bdc7b071ad7a2c87f7f2c2baa17d36c6eca37f8" and
            c["sha256"] == "fd90ec5411ffaf75af0bb72ba2e7dcf4199a939b42f6356065bbd860aaeb03eb" and
            c["run"] == 49673072142, "Wrong portable candidate")
    samples = c["samples"]
    require(c["counters"] == ["handles","GDI","USER","private_bytes"] and len(samples) == 51 and
            samples[0] == samples[-1] == [187,47,11,49278976] and
            all(len(row)==4 and all(type(i) is int and i>0 for i in row) for row in samples),
            "Wrong resources")
    for action in ("open","close"):
        times = sorted(c[action]["ms"])
        require(len(times)==50 and all(math.isfinite(t) and t>=0 for t in times) and
                c[action]["p95"] == times[47] and c[action]["p99"] == times[49],
                "Changed timings")
    require(hashlib.sha256(json.dumps(c,separators=(",",":")).encode()).hexdigest()
            == "6d25bbdd524761a568e13246d6958a0027ae60c1b5b4c999c6f83a6a7576bef8", "Changed raw review measurements")


def verify_math(c, root=None):
    base = read(GATHER)
    replay = read(REPORT.with_name("Studio-3187-20261216-attention.json"))
    old = read(REPORT.with_name("Studio-3187-20261216-layers.json"))["different"]
    order = list(old)
    require(c["run"] == 49674085445 and c["commit"] == "092e7da66e6d08a4d4265b1bec30c7a4781ccd7d"
            and c["full_T18_accepted"] is c["production_engine_changed"] is
            c["thresholds_changed"] is c["release_accepted"] is False, "Invalid full replay")
    require(list(c["different"]) == order and
            all(c["different"][k] == old[k] for k in order[:10]), "Input control lost")
    measured = []
    for side in OS:
        row = c[side]
        require(row["host"] == side and row["commit"] == c["commit"] and
                row["source"] == base[side]["source"] and row["transcriber_portable"] is True and
                row["forced_neighbour"] is row["full_T18_accepted"] is
                row["release_accepted"] is False, "Wrong host or delivery")
        keys = ("midi","quality","historical_exact","comparison_to_previous_log_policy",
                "same_edges","steps")
        require(c["results"][side] == {k:row[k] for k in keys} and
                row["historical_exact"] == (row["midi"] == base[side]["midi"]),
                "Changed result")
        same = {k:row[k] == base[side][k] for k in
                ("midi","quality","tick","trace","routes","steps","gather")}
        require(c["unchanged"][side] == same, "Previous comparison changed")
        if root is None:
            continue
        actual = read(root/side/"math/lane-math.json")
        windows = actual.pop("windows")
        require(actual == row and len(windows) == 24, "Different archived inference")
        controls = read(root/side/"layers/common.json")["windows"]
        for w,ref in zip(windows,controls,strict=True):
            require(w["start"] == ref["start"] and list(w["stages"]) == order and
                    all(w["stages"][k] == ref["stages"][k] for k in order[:10]) and
                    all(w["stages"][k][0] == ref["stages"][k][0] and
                        len(bytes.fromhex(w["stages"][k][1])) == 32 for k in order),
                    "Changed stage input or dimensions")
        require([windows[0]["stages"][k][1] for k in replay["hash_order"][:-1]] ==
                replay["hashes"][side]["both"][:-1], "Changed window zero before the head")
        measured.append(windows)
    a,b = c["linux"],c["windows"]
    require(c["equal"] == {k:a[k]==b[k] for k in ("midi","quality","tick","trace","routes","steps")}
            and c["segments"] == [{k:x[k]==y[k] for k in ("frames","maps","stem","hidden")}
                                  for x,y in zip(a["gather"],b["gather"],strict=True)],
            "Incorrect segment or downstream agreement")
    require(set(a["branches"]) == set(b["branches"]) == set(base["linux"]["branches"]) and
            {k for k in a["branches"] if a["branches"][k]!=b["branches"][k]} ==
            {"demix","demix_projection","combined"} and
            all(c["different"][k] == list(range(1,13)) for k in order[2:]),
            "Changed remaining differences")
    if measured:
        expected = {k:[i for i,(x,y) in enumerate(zip(*measured,strict=True))
                       if x["stages"][k]!=y["stages"][k]] for k in order}
        require(c["different"] == expected, "Changed full activation comparison")
    # Pin log receipts and the cross-platform comparison even after CI expiry.
    require(study_hash(c) == "d68504f14b16008f712e356c11e9b01fcf0a0e5bd4f512f081d6399170ef1e51",
            "Altered full replay")


def study_hash(c):
    def seal(obj):
        return hashlib.sha256(json.dumps(obj,separators=(",",":"),sort_keys=True).encode()).hexdigest()
    summary = {k:v for k,v in c.items() if k not in OS}
    payload = (seal(c["linux"]) + seal(c["windows"]) + seal(summary)).encode()
    return hashlib.sha256(payload).hexdigest()


def verify_input(c, root=None):
    require(c["commit"] == "187af899a01bf62c99cccad75a28056e5d6c1e06" and c["run"] == 49675252718 and
            c["full_T18_accepted"] is c["release_accepted"] is
            c["production_engine_changed"] is c["thresholds_changed"] is False,
            "Wrong pre-inference control")
    payload = json.dumps(c,sort_keys=True,separators=(",",":")).encode()
    require(hashlib.sha256(payload).hexdigest() == "39cf25648039943d7c9c2b183d55bfaa1521e62724c421aa1dafdc76396e3338", "Changed tuning result")
    first, second = c["segments"]
    lin, win = first["locked"]["bits"]
    require(lin[:2] == win[:2] and lin[2] == win[2]+1 and
            not first["locked"]["retuned"] and second["locked"]["retuned"] and
            all(r["source"] and r["mono"] and r["wide"]["retuned"] and
                not r["wide"]["different"]["pcm"] and not r["wide"]["different"]["log"]
                for r in (first,second)), "Lost one-ULP tuning control")
    if root is None:
        return
    pair = []
    for side in OS:
        actual = read(root/side/"input/lane-input.json")
        old = read(root/side/"layers/common.json")["windows"]
        require(actual["commit"] == c["commit"] and actual["side"] == side and
                len(actual["segments"]) == 2, "Wrong input archive")
        for seg,n,offset in zip(actual["segments"],(13,11),(0,13),strict=True):
            for mode in ("locked","wide"):
                require(len(seg[mode]["windows"]) == n and len(seg[mode]["bits"]) == 3,
                        "Unexpected number of windows or parameters")
                for i,w in enumerate(seg[mode]["windows"]):
                    source = old[offset+i]["stages"]
                    require(list(w)==["pcm","power","log"] and all(w[k][0]==source[k][0] and
                            len(bytes.fromhex(w[k][1]))==32 for k in w), "Bad input dimensions")
                    if mode=="locked":
                        require(all(w[k]==source[k] for k in w), "Different original input")
        pair.append(actual["segments"])
    for expected,a,b in zip(c["segments"],*pair,strict=True):
        require(expected["source"]==(a["source"]==b["source"]) and
                expected["mono"]==(a["mono"]==b["mono"]), "Different mono input")
        for mode in ("locked","wide"):
            x,y = a[mode],b[mode]
            observed = {k:[i for i,(u,v) in enumerate(zip(x["windows"],y["windows"],strict=True))
                           if u[k]!=v[k]] for k in ("pcm","power","log")}
            require(expected[mode] == dict(bits=[x["bits"],y["bits"]],
                    retuned=x["retuned"]==y["retuned"],different=observed),
                    "Incorrect tuning differences")


def verify_ratio(c, root=None):
    old = read(REPORT.with_name("Studio-3187-20261216-lane-math.json"))
    require(c["commit"] == "9d32b812d5422281533a2fea70b06fefb095aafd" and
            c["run"] == 49675978356 and c["full_T18_accepted"] is c["release_accepted"] is
            c["thresholds_changed"] is c["production_engine_changed"] is False, "Wrong ratio study")
    fields = ("midi","quality","tick","trace","routes","steps","gather")
    order = list(old["different"])
    require(list(c["different"]) == order, "Incomplete schedule")
    measured = []
    for side in OS:
        row = c[side]
        require(row["commit"] == c["commit"] and row["host"] == side and
                row["source"] == old[side]["source"] and row["transcriber_portable"] is True and
                row["forced_neighbour"] is row["release_accepted"] is row["full_T18_accepted"] is False and
                row["historical_exact"] == (row["midi"] == old[side]["midi"]) and
                c["unchanged"][side] == {k:row[k]==old[side][k] for k in fields},
                "Invalid ratio baseline")
        if root is None:
            continue
        raw = read(root/side/"ratio/ratio.json")
        windows = raw.pop("windows")
        reference = read(root/side/"input/lane-input.json")
        expected = [w for s in reference["segments"] for w in s["wide"]["windows"]]
        baseline = read(root/side/"layers/common.json")["windows"]
        require(row==raw and len(windows)==24, "Changed ratio measurement")
        for w,inp,ref in zip(windows,expected,baseline,strict=True):
            stages = w["stages"]
            require(list(stages)==order and w["start"]==ref["start"] and
                    all(stages[k]==inp[k] for k in ("pcm","power","log")) and
                    all(stages[k][0]==ref["stages"][k][0] and len(bytes.fromhex(stages[k][1]))==32
                        for k in order), "One power did not recover the input")
        measured.append(windows)
    if measured:
        observed = {k:[i for i,(a,b) in enumerate(zip(*measured,strict=True))
                       if a["stages"][k]!=b["stages"][k]] for k in order}
        require(observed==c["different"], "Different window agreement")
    a,b = c["linux"],c["windows"]
    require(c["equal"] == {k:a[k]==b[k] for k in fields} and
            set(a["branches"])==set(b["branches"])==set(old["linux"]["branches"]) and
            c["branches"]=={k:v==b["branches"][k] for k,v in a["branches"].items()},
            "Different final agreement")
    require(all(not c["different"][k] for k in order if k!="power") and
            c["different"]["power"] == [i for i in range(24) if i!=12] and
            {k for k,v in c["branches"].items() if not v} == {"demix","demix_projection","combined"}
            and {k for k,v in c["equal"].items() if not v} == {"routes","trace"},
            "Wrong remaining differences")
    for row in (a,b):
        require(row["same_edges"] == {"linux":True,"windows":False} and row["steps"] == 761 and
                row["midi"] == PINS["midi_sha256"]["linux"] and
                row["comparison_to_previous_log_policy"] == {"linux":True,"windows":False},
                "Invalid MIDI or unsupported quality claim")
    require(study_hash(c) == "0dd305ff57e15e932994a23db504bf85a6302b6575ad7ec357f15826715a5efa",
            "Altered final study")


def archived(r, root, common, gather):
    require(read(root/"pairs/pairs.json") == r["pairs2628"] and
            read(root/"review/input-report.json") == r["inputs"], "Different original review")
    grids, scores = [], {}
    for os in OS:
        folder = root/os
        require(read(folder/"gather/common.json") == gather[os], "Changed transcriber archive")
        require(read(folder/"common/common.json") == common[os], "Different common archive")
        require(read(folder/"exchange/harmonics.json") == r["exchange"][os],
                "Different harmonic probe")
        recorded = read(folder/"pcen/pcm.json")
        require(recorded["side"] == os and recorded["evidence"] == LOCK[os] and
                all(recorded["values"][k] == r["pcm"][os][k] for k in recorded["values"]),
                "Different waveform")
        grids.append(recorded["grid"])
        tick = folder/"prior/tick-risk.json"
        require(digest(tick) == probe.CONTROL["sha256"][os + "/tick-risk.json"],
                "Wrong reference")
        row, = [x for x in read(tick)["results"] if x["case"] == PIN["case"]]
        require(row["result"]["midi_sha256"] == r["exchange"][os]["own"], "MIDI mismatch")
        scores[os] = {k:row["result"]["quality"]["program"][k] for k in
                      ("matched","onset_f1","offset_f1","onset_mae_ms","offset_mae_ms")}
        scores[os]["historical_exact"] = row["midi_historical_exact"]
        scores[os]["strict_prior"] = row["previous_strict_quality_nonregression"]
    require(scores == common["control_gm"], "Modified control measurements")
    print("MEASURED_GM",json.dumps(scores,separators=(",",":")))
    equal = {k:[m for m in range(16) if grids[0][m][i]==grids[1][m][i]]
             for i,k in enumerate(("power","initial_log","pcen","standardised"))}
    require(r["pcen"]["equal"] == equal and grids[0][15][-1] == r["pcen"]["final"],
            "Changed PCEN report")


NOTE_RUNS = {
    "demix": (49678229732, "a7a0f16b303a4d860b841473cda8c977ae7c616f", "ef3e85c6e02f134ba92c3d1aab61727e64a81905060844720fc4ca55d99cc3dd"),
    "heads": (49681606306, "290c9e3d45730fa8dc67ed5280ca6db70fadf3fe", "8e49123b16355395e882d01e3159883befebb7163aec4005ee71607a74787066"),
}


def verify_heads(c, tag, prior, root=None):
    run, commit, seal = NOTE_RUNS[tag]
    require(c["run"] == run and c["commit"] == commit and c["production_engine_changed"] is
            c["thresholds_changed"] is c["release_accepted"] is c["full_T18_accepted"] is False,
            "Unexpected NoteNet replay")
    fields = ("quality","midi","routes","trace","tick","steps")
    for side in OS:
        row, baseline = c[side], prior[side]
        require(row["host"] == side and row["commit"] == commit and
                row["historical_exact"] is row["transcriber_portable"] is True and
                row["forced_neighbour"] is row["release_accepted"] is row["full_T18_accepted"] is False
                and row["source"] == baseline["source"] and row["gather"] == baseline["gather"]
                and row["branches"]["native_demix"] == baseline["branches"]["demix"]
                and row["branches"]["native_projection"] == baseline["branches"]["demix_projection"]
                and row["steps"] == 761 and row["midi"] == PINS["midi_sha256"]["linux"]
                and row["comparison_to_previous_log_policy"] == {"linux":True,"windows":False}
                and c["unchanged"][side] == {k:row[k]==baseline[k] for k in fields},
                "Uncontrolled replay or lost regression")
        if root is not None:
            raw = read(root/side/tag/"demix.json")
            windows = raw.pop("windows")
            require(raw == row and len(windows)==24 and
                    windows == read(root/side/"ratio/ratio.json")["windows"], "Different host results")
    a,b = c["linux"],c["windows"]
    require(c["equal"] == {k:a[k]==b[k] for k in fields} and
            set(a["branches"])==set(b["branches"]) and
            c["branches"] == {k:v==b["branches"][k] for k,v in a["branches"].items()} and
            all(c["branches"][k] for k in prior["branches"]) and
            all(not c["branches"][k+"_demix"] for k in ("native","shares","energy")) and
            study_hash(c) == seal, "Inconsistent NoteNet evidence")


def verify_corpus(c, root=None):
    from dettato_tick_risk_original import PRIOR_CORPUS
    a, b = "musicnet-2628-10718-1249246", "musicnet-2416-10206-1242078"
    require(c["run"] == 49683184381 and c["commit"] == "6b4447166fc5525707dcc566c2c8cba1604932f2"
            and c["production_engine_changed"] is c["thresholds_changed"] is
            c["release_accepted"] is c["full_T18_accepted"] is False, "Wrong corpus experiment")
    for side in OS:
        require(set(c[side]) == {a, b}, "Incomplete corpus")
        if root:
            raw = read(root/side/"corpus/demix.json")
            require(raw["host"] == side and raw["commit"] == c["commit"] and
                    raw["corpus"] == PRIOR_CORPUS and raw["cases"] == c[side] and
                    raw["production_engine_changed"] is raw["thresholds_changed"] is
                    raw["release_accepted"] is raw["full_T18_accepted"] is False,
                    "Wrong archived NoteNet experiment")
        for name, count in [(a, 407), (b, 284)]:
            row = c[side][name]
            sha, _, _, reference = ORIGINAL_CORPUS[name]
            require(row["source"] == sha and row["notes"] == count and
                    (row["midi"] == reference) is (name == b) and
                    row["historical_exact"] is row["same_score"] is (name == b) and
                    row["previous_strict"] is (name == b or side == "linux") and
                    row["versus_prior_replay"] is True, "Changed reference comparison")
    for name in [a, b]:
        left, right = c["linux"][name], c["windows"][name]
        require(all(left[k] == right[k] for k in ("source","notes","midi","quality","tick"))
                and left["routes"] != right["routes"], "Changed cross-host comparison")
    require(study_hash(c) == "1b6399c3d020ee5ffde3b1dee2adcecdc0f010a1db733274952eb6bc18fe3e77",
            "Changed scratch-host measurements")


def route_evidence(corpus, root):
    """Identify reusable route archives by their complete canonical digest."""
    from dettato_routes import review
    receipts, ticks, result = [], [], {}
    for side in OS:
        folder = root/side/"prior"
        for name in ("routes.json", "tick-risk.json"):
            require(digest(folder/name) == probe.CONTROL["sha256"][side+"/"+name],
                    "Unexpected original route archive")
        receipts.append(read(folder/"routes.json"))
        ticks.append(read(folder/"tick-risk.json"))
    prior = review(*receipts, *ticks)
    for case in prior["cases"]:
        name = case["case"]
        if name not in corpus["linux"]:
            continue
        same = {}
        for side, source in zip(OS, receipts, strict=True):
            encoded = json.dumps(source["cases"][name], sort_keys=True,
                                 separators=(",",":"), allow_nan=False).encode()
            key = hashlib.sha256(encoded).hexdigest()
            same[side] = [host for host in OS if corpus[host][name]["routes"] == key]
        controls = [{k:v for k,v in segment.items() if not k.startswith("groups_")}
                    for segment in case["segments"]]
        result[name] = dict(prior_matches_scratch=same, original_comparison=controls)
        print("PRIOR_ROUTE",name,json.dumps(result[name], separators=(",",":")))
    require(set(result) == set(corpus["linux"]), "Missing original routes")
    return result


def verify_isolated(rows, corpus, root=None):
    """Review a rejected experiment. The prior traces do not describe this host."""
    from dettato_routes import compare
    from dettato_tick_risk_original import PRIOR_CORPUS
    encoded = (json.dumps(rows, indent=2, allow_nan=False)+"\n").encode()
    require(hashlib.sha256(encoded).hexdigest() ==
            "4d01e69d11f70dc8595e21e8d1fe0d100832119f79ed4b16a5d584fb48f9d623",
            "Unexpected route evidence")
    require(rows["run"] == 49691628563 and rows["baseline_run"] == corpus["run"]
            and rows["commit"] == "c7a9f5034b472da9f3248ab53170b6558fe1078b"
            and rows["release_accepted"] is rows["full_T18_accepted"] is
            rows["thresholds_changed"] is rows["production_engine_changed"] is False,
            "Wrong isolated experiment")
    names = set(corpus["linux"])
    require(set(rows["prior"]) == set(rows["scratch"]) == names,
            "Wrong case list")
    for name in names:
        require(rows["prior"][name]["prior_matches_scratch"] == {s: [] for s in OS}
                and [v["segment"] for v in rows["scratch"][name]] == [1,2],
                "Unexpected routes")
    if root is None:
        return
    require(route_evidence(corpus, root) == rows["prior"], "Original comparison changed")
    pair = []
    for side in OS:
        raw = read(root/side/"isolated/demix.json")
        require(raw["host"] == side and raw["commit"] == rows["commit"]
                and raw["corpus"] == PRIOR_CORPUS and raw["cases"] == corpus[side]
                and set(raw["observations"]) == names and
                raw["production_engine_changed"] is raw["thresholds_changed"] is
                raw["release_accepted"] is raw["full_T18_accepted"] is False,
                "Wrong replay or source")
        for name, details in raw["observations"].items():
            encoded = json.dumps(details["routes"], sort_keys=True,
                                 separators=(",",":"), allow_nan=False).encode()
            require(hashlib.sha256(encoded).hexdigest() == corpus[side][name]["routes"]
                    and len(details["routes"]) == len(details["inputs"]) == 2,
                    "Wrong isolated fingerprints")
        pair.append(raw["observations"])
    for name in names:
        x,y = [p[name] for p in pair]
        for a,b,first,second,saved in zip(x["routes"],y["routes"],x["inputs"],
                                          y["inputs"],rows["scratch"][name],strict=True):
            delta = compare(a,b,first,second)
            delta["identical_group_tables"] = a["groups"] == b["groups"]
            delta["identical_render_counts"] = all(
                a[k] == b[k] for k in ("rendered","duplicates","gm42"))
            require({k:v for k,v in delta.items() if not k.startswith("groups_")} == saved,
                    "Changed segment comparison")


def verify_flow(report, corpus, root=None):
    """Recalculate every window against the independent route captures."""
    from dettato_tick_risk_original import PRIOR_CORPUS
    require(report["run"] == 49697363856 and report["commit"] ==
            "9338010d5c7586494e2a750ed7d8ca6d38a079d6" and
            report["production_engine_changed"] is report["thresholds_changed"] is
            report["full_T18_accepted"] is report["release_accepted"] is False,
            "Incorrect trace provenance")
    require(set(report["cases"]) == set(corpus["linux"]), "Missing control")
    for case, rows in report["cases"].items():
        require(rows and [row["index"] for row in rows] == list(range(len(rows))),
                "Incomplete window list")
        for row in rows:
            require(row["notes"] > 0 and (row["linux"] != row["windows"]) == bool(row["changed"]),
                    "Inconsistent window comparison")
    encoded = json.dumps(report, sort_keys=True, separators=(",",":")).encode()
    require(hashlib.sha256(encoded).hexdigest()=="35f961e2c07fbbbe9cb118563ff4a473cabb65d1560eb240186e43e5f2b1be13", "Modified flow evidence")
    if not root:
        return
    pair = []
    for side in OS:
        raw = read(root/side/"flow/demix.json")
        prev = read(root/side/"isolated/demix.json")
        require(raw["commit"] == report["commit"] and raw["host"] == side and
                raw["cases"] == corpus[side] and raw["corpus"] == PRIOR_CORPUS and
                raw["release_accepted"] is raw["full_T18_accepted"] is
                raw["production_engine_changed"] is raw["thresholds_changed"] is False,
                "Wrong flow archive")
        require(raw["observations"].keys() == prev["observations"].keys(), "Wrong controls")
        for name, item in raw["observations"].items():
            require({k:v for k,v in item.items() if k!="flow"} == prev["observations"][name],
                    "Sensor changed decisions")
            windows = [w for route in item["routes"] for w in route["windows"]]
            require(len(windows)==len(item["flow"]), "Incomplete stage list")
            for bounds, window in zip(windows,item["flow"],strict=True):
                require(window["class"][0]==bounds["end"]-bounds["start"],
                        "Wrong real row count")
                for count, value in window.values():
                    require(0<count<=4096 and len(bytes.fromhex(value))==32, "Malformed stage")
        pair.append(raw["observations"])
    for name, expected in report["cases"].items():
        for left,right,row in zip(pair[0][name]["flow"],pair[1][name]["flow"],expected,strict=True):
            tags = "pcm notes taps scalars pitch_features power pcen demix after_demix profile after_profile after_lane after_taps norm pos".split()
            tags += sorted(k for k in left if k.startswith("block_"))
            tags += ["logits","class","emb"]
            require(set(tags)==set(left)==set(right) and
                    row["changed"]==[k for k in tags if left[k]!=right[k]] and
                    row["notes"]==left["class"][0], "Different intermediate stages")
            for side, obs in zip(OS,(left,right),strict=True):
                encoded = json.dumps(obs, sort_keys=True, separators=(",",":")).encode()
                require(hashlib.sha256(encoded).hexdigest()==row[side], "Different stage hashes")


def verify_columns(data, flow, root=None):
    """Replay each isolated column fingerprint against the previous raw pass."""
    require(data["run"]==49701569492 and data["commit"]==
            "6e293471a4dd77b6a5be1b42ba93128163234218" and data["production_engine_changed"] is
            data["thresholds_changed"] is data["full_T18_accepted"] is
            data["release_accepted"] is False, "Wrong isolated projection")
    fields = [f"column_{i:02}" for i in range(13)]+["alt_scalars","alt_features"]
    require(set(data["cases"])==set(flow["cases"]), "Missing projection case")
    for name, rows in data["cases"].items():
        require(len(rows)==len(flow["cases"][name]), "Wrong projection window count")
        for row in rows:
            require([k for k in fields if k in row["changed"]]==row["changed"]
                    and bool(row["changed"])==(row["linux"]!=row["windows"])
                    and len(row["native_equals_alt"])==2 and
                    all(type(v) is bool for v in row["native_equals_alt"]), "Wrong column summary")
    def fingerprint(value):
        return hashlib.sha256(json.dumps(value,sort_keys=True,separators=(",",":")).encode()).hexdigest()
    require(fingerprint(data)=="341bfdbd5fcbff3a9118c30a9e560a7123ab85863b162acf45173a6fcc5c1d64","Changed projection receipt")
    if root is None:
        return
    observations = {}
    for side in OS:
        before = read(root/side/"flow/demix.json")
        probe = read(root/side/"columns/demix.json")
        for key in ("host","corpus","cases","production_engine_changed","thresholds_changed",
                    "full_T18_accepted","release_accepted"):
            require(probe[key]==before[key], "Different corpus or decision")
        require(probe["commit"]==data["commit"] and
                probe["observations"].keys()==before["observations"].keys(),
                "Different source or case list")
        for name,item in probe["observations"].items():
            old = before["observations"][name]
            require(item.keys()==old.keys() and all(item[k]==old[k] for k in old if k!="flow"),
                    "Extra computation changed decisions")
            for prior,window in zip(old["flow"],item["flow"],strict=True):
                require({k:v for k,v in window.items() if k not in fields}==prior and
                        window["alt_scalars"][0]==prior["scalars"][0] and
                        all(window[k][0]==1 and len(bytes.fromhex(window[k][1]))==32
                            for k in fields if k!="alt_scalars"), "Unstable original flow")
        observations[side]=probe["observations"]
    for name, rows in data["cases"].items():
        for a,b,row in zip(observations["linux"][name]["flow"],
                           observations["windows"][name]["flow"],rows,strict=True):
            require(row["changed"]==[k for k in fields if a[k]!=b[k]] and
                    row["native_equals_alt"]==[v["pitch_features"]==v["alt_features"] for v in (a,b)]
                    and all(fingerprint({k:v[k] for k in fields})==row[s]
                            for s,v in (("linux",a),("windows",b))), "Wrong isolated features")


def verify_duration(report, corpus, root=None):
    """Recompute the isolated inference change without accepting a failed historical check."""
    def fingerprint(obj):
        return hashlib.sha256(json.dumps(obj,sort_keys=True,separators=(",",":")).encode()).hexdigest()

    def compare(a,b):
        ignore = [f"column_{i:02}" for i in range(13)]+["alt_features","alt_scalars"]
        rows = []
        for i,(x,y) in enumerate(zip(a,b,strict=True)):
            tags = "pcm notes taps scalars pitch_features power pcen demix after_demix profile after_profile after_lane after_taps norm pos".split()
            tags += sorted(k for k in x if k.startswith("block_"))
            tags += ["logits","class","emb"]
            require(set(tags+ignore)==set(x)==set(y) and all(x[k][0]==y[k][0] for k in tags),
                    "Missing duration observation")
            rows.append(dict(index=i, notes=x["class"][0], changed=[k for k in tags if x[k]!=y[k]],
                             linux=fingerprint({k:x[k] for k in tags}),
                             windows=fingerprint({k:y[k] for k in tags})))
        return rows

    require(report["run"]==49735785476 and report["commit"]=="fb9e4ca7561693872937e6da0696dde1c4d8c255" and
            report["full_T18_accepted"] is report["release_accepted"] is
            report["production_engine_changed"] is report["thresholds_changed"] is False,
            "Invalid scope or run")
    require(fingerprint(report)=="6b17c16034124d3e1ec78785dc89bfe83684ac66fbc365ae021924af88d64e0a","Wrong duration experiment")
    for name in corpus["linux"]:
        for side in OS:
            old = corpus[side][name]
            observed = report[side][name]
            require(sorted(observed["changed"])==sorted(k for k in old if old[k]!=observed["result"][k])
                    and observed["result"]["source"]==old["source"], "Different decisions")
            for row in observed["flow"]:
                require(bool(row["changed"])==(row["linux"]!=row["windows"]),"Unexpected flow digest")
    if root is None:
        return
    raw = {}
    for side in OS:
        before = read(root/side/"columns/demix.json")
        run = read(root/side/"duration/demix.json")
        require(run["commit"]==report["commit"] and run["duration_experiment"]=="ln-f64-then-f32"
                and all(run[k]==before[k] for k in ("host","corpus","full_T18_accepted","release_accepted",
                             "production_engine_changed","thresholds_changed")), "Unverified experiment")
        raw[side] = run["observations"]
        for name, case in raw[side].items():
            old = before["observations"][name]
            observed = report[side][name]
            require(case["inputs"]==old["inputs"] and run["cases"][name]==observed["result"]
                    and fingerprint(case["routes"])==observed["result"]["routes"], "New input or route")
            require(compare(old["flow"],case["flow"])==observed["flow"], "Layer replay failed")
            for a,b in zip(old["flow"],case["flow"],strict=True):
                require(all(a[k]==b[k] for k in ["pcm","notes","taps","scalars","demix","profile",
                        "power","pcen","alt_features","alt_scalars"]+[f"column_{i:02}" for i in range(13)])
                        and b["pitch_features"]==a["alt_features"],"Alternative not applied")
    for name,expected in report["cross_os"].items():
        require(compare(raw["linux"][name]["flow"],raw["windows"][name]["flow"])==expected,
                "Incorrect cross-host result")


def verify_power(data):
    """Recheck controlled effects, hashes and absence of physical acceptance."""
    keys = {f"{i}_{m}" for i in range(5) for m in ("native","common")}
    require(data["run"]==49737721071 and data["repeat"]==49738002857 and
            data["commit"]=="596d597439e987cbe9750835ad722082d27a3a28" and data["repeat_commit"]=="d6077d309f0393187c63d5abbb20ba822aa816b5"
            and data["production_engine_changed"] is data["full_T18_accepted"] is
            data["physical_audio"] is False, "Unverified power series")
    require(set(data["linux"])==set(data["windows"])==set(data["changed"])==keys,
            "Incomplete controls")
    fields = data["fields"]
    require(len(fields)==len(set(fields))==14, "Wrong checkpoint count")
    for key in sorted(keys):
        a,b=(data[side][key] for side in OS)
        require(len(a)==len(b)==len(fields) and all(len(bytes.fromhex(x))==32 for x in a+b),
                "Bad spectral digest")
        require([k for k,x,y in zip(fields,a,b) if x!=y]==data["changed"][key],
                "Inconsistent cross-platform result")
        if key.endswith("common"):
            for side,control in zip(OS,(a,b)):
                native = data[side][key.replace("common","native")]
                require(all(native[i]==control[i] for i in [0,2,3,8]),
                        "Different inputs, window, filters or short spectra")
    encoded = json.dumps(data, sort_keys=True, separators=(",",":")).encode()
    require(hashlib.sha256(encoded).hexdigest()=="3bc1c684f77a8bf9bf820067d25229c3592da8690e4faa72c9aa5e615eb00c2f","Unexpected observation")


def reject_changes(validator, source, changes):
    validator(source)
    for path, value in changes:
        changed = deepcopy(source)
        dst = changed
        *fields, key = path.split(".")
        for field in fields:
            dst = dst[field]
        dst[key] = value
        try:
            validator(changed)
        except ValueError:
            continue
        raise ValueError("Accepted alteration: "+path)


if __name__ == "__main__":
    report = read(REPORT)
    corpus = read(REPORT.with_name("Studio-3187-20261216-corpus.json"))
    reject_changes(verify_corpus, corpus, [
        ("windows.musicnet-2628-10718-1249246.previous_strict", True),
        ("linux.musicnet-2628-10718-1249246.historical_exact", True),
        ("windows.musicnet-2628-10718-1249246.same_score", True),
        ("linux.musicnet-2416-10206-1242078.notes", 283),
        ("windows.musicnet-2416-10206-1242078.routes", "0"*64),
        ("linux.musicnet-2628-10718-1249246.tick", "0"*64),
        ("windows", {}), ("run", 49681606306),
        ("full_T18_accepted", True), ("release_accepted", True),
        ("thresholds_changed", True), ("production_engine_changed", True),
    ])
    routes = read(REPORT.with_name("Studio-3187-20261216-routes.json"))
    reject_changes(lambda data: verify_isolated(data, corpus), routes, [
        ("run", 49683184381), ("baseline_run", 49691628563), ("commit", "0"*40),
        ("prior", {}), ("scratch", routes["prior"]),
        ("scratch.musicnet-2628-10718-1249246", []),
        ("scratch.musicnet-2416-10206-1242078", []),
        ("prior.musicnet-2628-10718-1249246.prior_matches_scratch.linux", ["linux"]),
        ("production_engine_changed", True), ("thresholds_changed", True),
        ("full_T18_accepted", True), ("release_accepted", True),
    ])
    if len(sys.argv) > 1:
        verify_corpus(corpus, Path(sys.argv[1]))
        verify_isolated(routes, corpus, Path(sys.argv[1]))
    print("ROUTE_REVIEW_PASS 12 negative controls, four isolated segment comparisons")
    print("CORPUS_REVIEW_PASS 12 negative controls, historical mismatch preserved")
    flow = read(REPORT.with_name("Studio-3187-20261216-flow.json"))
    reject_changes(lambda data: verify_flow(data, corpus), flow, [
        ("run", 49691628563), ("commit","0"*40), ("cases", {}),
        ("cases.musicnet-2416-10206-1242078", []),
        ("cases.musicnet-2628-10718-1249246", []),
        ("production_engine_changed", True), ("thresholds_changed", True),
        ("full_T18_accepted", True), ("release_accepted", True),
    ])
    if len(sys.argv) > 1:
        verify_flow(flow, corpus, Path(sys.argv[1]))
    print("FLOW_REVIEW_PASS 9 negative controls, both complete hosts")
    columns = read(REPORT.with_name("Studio-3187-20261216-columns.json"))
    reject_changes(lambda data: verify_columns(data, flow), columns, [
        ("run", 49697363856), ("commit","0"*40), ("cases", {}),
        ("cases.musicnet-2416-10206-1242078", []),
        ("cases.musicnet-2628-10718-1249246", []),
        ("production_engine_changed", True), ("thresholds_changed", True),
        ("full_T18_accepted", True), ("release_accepted", True),
    ])
    if len(sys.argv) > 1:
        verify_columns(columns, flow, Path(sys.argv[1]))
    print("COLUMN_REVIEW_PASS 9 negative controls, both complete hosts")
    duration = read(REPORT.with_name("Studio-3187-20261216-duration.json"))
    reject_changes(lambda data:verify_duration(data,corpus), duration, [
        ("run",0), ("commit","0"*40), ("full_T18_accepted",True), ("release_accepted",True),
        ("production_engine_changed",True), ("thresholds_changed",True), ("cross_os",{}),
        ("linux.musicnet-2628-10718-1249246.flow",[]),
        ("windows.musicnet-2416-10206-1242078.result.notes",0),
        ("windows.musicnet-2628-10718-1249246.result.historical_exact",True),
    ])
    if len(sys.argv)>1:
        verify_duration(duration,corpus,Path(sys.argv[1]))
    print("DURATION_REVIEW_PASS 10 negative controls, two hosts and two original recordings")
    power = read(REPORT.with_name("Studio-3187-20261216-power.json"))
    reject_changes(verify_power, power, [
        ("run",0), ("repeat",0), ("physical_audio",True), ("full_T18_accepted",True),
        ("production_engine_changed",True), ("linux",{}), ("windows",{}),
        ("changed.0_native",[]), ("fields",[]),
    ])
    print("POWER_REVIEW_PASS 9 negative controls, 5 signals, 14 checkpoints")
    common = read(COMMON)
    reject_changes(verify, report, [
        ("inputs.identical_window_pcm",True), ("exchange.windows.trace_equal",True),
        ("exchange.linux.observed","0"*64), ("inputs.comparison.raw.first",[]),
        ("pcm.windows.mono",[]), ("pairs2628.pairs.delta_ticks",0),
        ("pairs2628.pairs.checks.program.pairs",365), ("pairs2628.pairs.checks.pitch.difference_ms",0),
        ("thresholds_changed",True), ("release_accepted",True), ("pcen.full_T18_accepted",True),
    ])
    reject_changes(verify_common, common, [
        ("linux.midi", "0"*64), ("windows.source", "0"*64), ("windows.forced_neighbour", True),
        ("windows.comparison_to_previous_log_policy.windows", True),
        ("comparison.equal.routes", True), ("comparison.branches.pcen", False),
        ("comparison.branches.combined", True), ("control_gm.linux.matched", 128),
        ("production_engine_changed", True), ("full_T18_accepted", True), ("release_accepted", True),
    ])
    gather = read(GATHER)
    reject_changes(lambda c: verify_gather(c, common), gather, [
        ("run", 49660521629), ("windows.gather", gather["linux"]["gather"]),
        ("linux.transcriber_portable", False), ("gather_comparison.equal", []),
        ("comparison.equal.trace", True), ("full_T18_accepted", True), ("release_accepted", True),
    ])
    layers = read(REPORT.with_name("Studio-3187-20261216-layers.json"))
    reject_changes(verify_layers, layers, [
        ("run", 49663488466), ("hashes.windows", layers["hashes"]["linux"]),
        ("windows", 23), ("all_pcm_equal", True), ("different.pcm", []),
        ("different.layer_5_attention", list(range(1,13))), ("first", []),
        ("thresholds_changed", True), ("production_engine_changed", True),
        ("full_T18_accepted", True), ("release_accepted", True),
    ])
    attention = read(REPORT.with_name("Studio-3187-20261216-attention.json"))
    reject_changes(verify_attention, attention, [
        ("window", 23), ("run", 49672831945), ("order", []), ("equal.exp", [True]*34),
        ("hashes.windows", attention["hashes"]["linux"]), ("thresholds_changed", True),
        ("production_engine_changed", True), ("full_T18_accepted", True), ("release_accepted", True),
    ])
    review = read(REPORT.with_name("Studio-3187-20261216-review.json"))
    reject_changes(verify_review, review, [
        ("samples", review["samples"][:-1]), ("open.p99", 0), ("close.p95", 0),
        ("sha256", "0"*64), ("run", 49671252433), ("open.ms", review["close"]["ms"]),
    ])
    math_report = read(REPORT.with_name("Studio-3187-20261216-lane-math.json"))
    reject_changes(verify_math, math_report, [
        ("run", 49670436739), ("different.pcm", []), ("different.head", [-1]),
        ("linux.midi", "0"*64), ("windows.forced_neighbour", True), ("segments", []),
        ("windows.comparison_to_previous_log_policy.windows", None),
        ("full_T18_accepted", True), ("release_accepted", True),
        ("production_engine_changed", True), ("thresholds_changed", True),
    ])
    inputs = read(REPORT.with_name("Studio-3187-20261216-lane-input.json"))
    reject_changes(verify_input, inputs, [
        ("run", 49670436739), ("segments", []), ("production_engine_changed", True),
        ("full_T18_accepted", True), ("thresholds_changed", True), ("release_accepted", True),
    ])
    ratio = read(REPORT.with_name("Studio-3187-20261216-ratio.json"))
    reject_changes(verify_ratio, ratio, [
        ("run", 49674085445), ("different.pcm", [-1]), ("different.head", [-1]),
        ("linux.routes", "0"*64), ("windows.forced_neighbour", True), ("branches", {}),
        ("linux.same_edges.windows", True), ("windows.steps", 760),
        ("windows.comparison_to_previous_log_policy.windows", None), ("equal", {}),
        ("full_T18_accepted", True), ("release_accepted", True),
        ("production_engine_changed", True), ("thresholds_changed", True),
    ])
    for tag in NOTE_RUNS:
        study = read(REPORT.with_name("Studio-3187-20261216-"+tag+".json"))
        reject_changes(lambda c: verify_heads(c, tag, ratio), study, [
            ("linux.midi", "0"*64), ("windows.steps", 760), ("windows.routes", "0"*64),
            ("linux.same_edges", {}), ("linux.branches.combined", "0"*64),
            ("branches.native_demix", True), ("windows.forced_neighbour", True),
            ("windows.comparison_to_previous_log_policy.windows", True),
            ("full_T18_accepted", True), ("release_accepted", True),
            ("thresholds_changed", True), ("production_engine_changed", True),
        ])
        if len(sys.argv) > 1:
            verify_heads(study, tag, ratio, Path(sys.argv[1]))
        print("NOTE_REVIEW_PASS", tag, "12 negative controls")
    if len(sys.argv) > 1:
        archived(report, Path(sys.argv[1]), common, gather)
        verify_layers(layers, Path(sys.argv[1]), gather)
        verify_attention(attention, Path(sys.argv[1]))
        verify_math(math_report, Path(sys.argv[1]))
        verify_input(inputs, Path(sys.argv[1]))
        verify_ratio(ratio, Path(sys.argv[1]))
    print("RATIO_REVIEW_PASS 14 negative controls, final coefficient replay")
    print("INPUT_REVIEW_PASS 6 negative controls, two retuned segments")
    print("MATH_REVIEW_PASS 11 negative controls across all 24 windows")
    print("ATTENTION_REVIEW_PASS 9 negative controls, first window only")
    print("PANEL_REVIEW_PASS 6 negative controls, 50 paired open/close commands")
    print("LAYER_REVIEW_PASS 11 negative controls, all-PCM control rejected")
    print("GATHER_REVIEW_PASS 7 negative controls, two segments before quantization")
    print("COMMON_REVIEW_PASS 11 negative controls, strict Windows regression preserved")
    print("STUDIO_REVIEW_PASS 11 negative controls, scientific rejections preserved")
