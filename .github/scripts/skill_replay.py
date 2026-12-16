"""Recalculate the archived 3.18.7 skill and timing measurements offline."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[2]/"rust/progress"
ARCHIVE = "Studio-3187-20261216-"
ZIP = "e3638fd416125cf97df1366ed29e0fd2374f3dbfbc6ef094b8c81754bc3ce7b7"


ZIP_G = "c50c3de4c71539b6e2c90963080785da7765088947af87ac8bf76b56a16ecf3a"
RUNS_G = {"build":49702320956,"windows":49704309290,"charts":49704026372,"portable":49704026409}


ZIP_H = "adc9d3b82299c57bd9614cf7a0edaf2027302abef492353d5c1d1098e510c667"
MEASURE_RUNS = {"selection":49738295421,"history":49738295485,"portable":49738295477}


def check(ok, why):
    if not ok:
        raise ValueError(why)


def load(suffix):
    return json.loads((ROOT/(ARCHIVE+suffix+".json")).read_text(encoding="utf-8"))


def repeat_key(level, rate, offset, roles):
    # Reconstruct the two MIDI pairs directly from PPQ 100 and 500000 us per beat.
    domain = b"PianinoStudio.NeonAssist.FixedLocal.v1"
    data = bytes([len(domain)]) + domain + struct.pack("<idi", level, offset, 4)
    scale = 100.0/rate
    check(len(roles)==4, "repeated chord length")
    for i, role in enumerate(roles):
        pitch, key, position = (48,56,7) if i%2==0 else (60,84,14)
        data += struct.pack("<qiiiiddi?",i+1,pitch,key,0,position,(500 if i<2 else 1500)*scale,
                            100*scale,int(role=="P"),True)
    return hashlib.sha256(data).hexdigest()


def skills(s):
    check(s["zip_sha256"]==ZIP and s["program"]=="966b42d4c89b6097db454088ac15731823385d61" and
          s["physical_device_verified"] is s["full_T11_accepted"] is
          s["full_T13_accepted"] is s["release_accepted"] is False, "source or scope")
    names = ["precise","chord","wide","bounded","stable","rolled","noisy"]
    check(s["index"]==names and set(s["profiles"])==set(names), "profile set")
    songs = ["timed.autoplay","t05-dusk.autoplay","chords-100.mid","chords-96.mid",
             "chords-64.mid","repeated.mid","duet-120.mid","duet-97.mid"]
    pairs = excluded = 0
    check(len(s["cases"])==s["measured_cases"]==1120, "missing cases")
    for song in songs:
        for speed in [100,85,70,50]:
            for level in range(5):
                for i,name in enumerate(names):
                    digest, roles = s["cases"][f"{song}/{speed}/{level}/{i}"]
                    check(roles and set(roles)<={"P","U"}, "owners")
                    if len(set(roles))==1:
                        check(digest=="EXCLUDED", "false ranking")
                        excluded += 1
                        continue
                    check(len(digest)==64 and len(bytes.fromhex(digest))==32, "key")
                    if song=="repeated.mid":
                        offset = s["profiles"][name]["TimingOffsetMs"]
                        check(digest==repeat_key(level,speed,offset,roles), "independent replay")
                        pairs += 1
    check(excluded==s["excluded"]==215 and pairs==105, "incomplete matrix")
    for n,trial in enumerate(s["trials"],1):
        name,speed,i = trial["name"],trial["speed"],trial["index"]
        key,roles = s["cases"][f"{name}/{speed}/1/{i}"]
        offset = s["profiles"][names[i]]["TimingOffsetMs"]
        check(trial["count"]==n and trial["key"]==key and trial["voices"]==roles and
              trial["offset_us"]==round(offset*1000) and
              (trial["points"],trial["misses"])==((300,0) if n==4 else (0,roles.count("U"))),
              "saved attempts")
    check(len(s["trials"])==5 and s["trials"][3]["key"]==s["trials"][4]["key"] and
          len(s["exercise_runs"])==3 and s["refusals"]==15 and
          s["csv_rows"]==9 and s["focus_stop_preserved"] is True, "exchange coverage")
    for i,(name,key,roles) in enumerate(s["exercise_runs"],4):
        check(names[i]==name and [key,roles]==s["cases"][f"chords-100.mid/100/1/{i}"],
              "wrong exercise")
    check(s["run"]==49699191896 and s["base_cases"]==160 and s["base_app_runs"]==32,
          "wrong run")
    print("SKILL_REVIEW_PASS",len(s["cases"]),excluded,pairs)


def timings(data, expected_zip=ZIP):
    host = data["environment"]
    check(host["candidate_sha256"]==expected_zip and host["physical_playback_verified"] is
          host["full_T24_accepted"] is host["full_T34_accepted"] is False, "timing scope")
    counts = {"review":1000,"cancel_import":100,"practice_500":50,
              "cancel_clear_500":50,"rollback_library":50}
    for panel in data["panels"]:
        n = counts.pop(panel["mode"])
        check(panel["cycles"]==n and panel["warmup"]==20 and panel["dpi"]==96 and
              len(panel["samples"])==1+n//10, "wrong sample count")
        for kind in ("open","close"):
            raw = panel[kind+"_ns"]
            check(len(raw)==n and all(type(t) is int and t>0 for t in raw),"raw intervals")
            values = sorted(raw)
            def at(q):
                return values[(n*q+99)//100-1]
            limit = at(75)+1.5*(at(75)-at(25))
            expected = dict(median=sum(values[n//2-1:n//2+1])/2e6,p95=at(95)/1e6,p99=at(99)/1e6,
                            maximum=values[-1]/1e6,upper_fence=limit/1e6,
                            outliers=[i for i,t in enumerate(raw,1) if t>limit])
            check(panel["latency_ms"][kind]==expected,"incorrect distribution")
    check(not counts,"missing panel")
    print("TIMING_REVIEW_PASS 2500")


def exercise_key(offset, gap=190):
    # Rebuild the five MIDI events from PPQ=100, 500000 us/quarter, gap=190.
    domain = b"PianinoStudio.NeonAssist.FixedLocal.v1"
    data = bytes([len(domain)]) + domain + struct.pack("<idi", 1, offset, 5)
    for i,(pitch,start,length,owner) in enumerate([
            (48,100,20,1), (60,100,40,0), (61,140+gap,25,0),
            (48,165+2*gap,20,1), (60,165+2*gap,20,0)],1):
        key, pos = (56,7) if pitch==48 else (84,14)
        data += struct.pack("<qiiiiddi?",i,pitch,key,int(pitch==61),pos,
                            start*5,length*5,owner,True)
    return hashlib.sha256(data).hexdigest()


def window(s):
    check(s["zip_sha256"]==ZIP_G and s["program"]=="975de2d299f4d5c14f44a66f18b13995c8b44950" and
          s["runs"]==RUNS_G and s["release_accepted"] is s["full_T11_accepted"] is
          s["full_T13_accepted"] is False, "wrong G candidate")
    old = load("skills")
    ref = old["profiles"]["stable"]
    check([exercise_key(ref["TimingOffsetMs"]),"PUUPU"]==old["cases"]["chords-100.mid/100/1/4"],
          "independent .NET reference")
    # The import fixture is a BOM-prefixed JSON with the original property order.
    source = b"\xef\xbb\xbf"+json.dumps(ref).encode()
    check(hashlib.sha256(source).hexdigest()==s["import_sha256"], "passive copy")
    trial = s["window"]
    doc = trial["profile"]
    check(trial["mode"]=="zip" and trial["physical_keyboard_verified"] is False
          and trial["saved_attempts"]==2 and trial["records"]==1, "scope or history")
    check(doc.keys()==ref.keys() and all(doc[k]==ref[k] for k in ref if k not in
          ("TimingOffsetMs","TimingSpreadMs","TestedUtc","RepeatGapMs")), "exercise result")
    check(-250<=doc["TimingOffsetMs"]<=250 and 0<=doc["TimingSpreadMs"]<=100
          and 70<=doc["RepeatGapMs"]<=350 and exercise_key(doc["TimingOffsetMs"])==trial["chart"],
          "reconstructed chart")
    check(s["matrix"]==dict(measured=len(old["cases"]),excluded=old["excluded"],
          profiles=len(old["profiles"]),refusals=15,csv_rows=9,base_cases=160,
          base_app_runs=32,identical_to_F=True), "coverage")
    check(sorted(x["file"] for x in s["frames"])==
          ["failed.png","instructions.png","notes.png","retry.png","review.png"] and
          len({x["sha256"] for x in s["frames"]})==5 and all(
          x["owned_rgb_match"] is True and x["colors"]>=16 and
          ((850<=x["width"]<900 and 500<=x["height"]<=554) if x["file"]=="retry.png"
          else (x["width"],x["height"])==(1144,691)) and len(bytes.fromhex(x["sha256"]))==32
          for x in s["frames"]), "frame set")
    print("WINDOW_REPLAY_PASS",trial["chart"])


def candidate_timings(data):
    timings(data, ZIP_G)


def paired(data):
    check(data["observer_only"] is True and data["full_T34_accepted"] is False and
          data["run"]==49704481094 and data["program"]=="975de2d299f4d5c14f44a66f18b13995c8b44950" and
          data["zip_sha256"]==ZIP_G, "wrong time source")
    check([b["interval_ms"] for b in data["blocks"]]==[50,1,1,50], "order")
    def summary(values):
        s = sorted(values)
        return {"median":(s[24]+s[25])/2e6,"p95":s[47]/1e6,"max":s[49]/1e6}
    for block in data["blocks"]:
        start, end, observations = (block[k] for k in ("open_ns","close_ns","checks_and_wait_ns"))
        check(len(start)==len(end)==len(observations)==50 and
              all(type(x) is int and x>0 for x in start+end), "pair length or time")
        check(all(type(n) is int and n>0 and type(t) is int and 0<t<=raw
                  for (n,t),raw in zip(observations,start)), "wait outside opening")
        waits = [t for _,t in observations]
        other = [t-w for t,w in zip(start,waits)]
        check(block["timing_ms"]==dict(open=summary(start),close=summary(end),
              wait=summary(waits),other=summary(other)), "invalid paired summary")
    print("PAIRED_REVIEW_PASS 200")


def stats(raw):
    n=len(raw)
    values=sorted(raw)
    def at(percent):
        return values[(n*percent+99)//100-1]
    fence=at(75)+1.5*(at(75)-at(25))
    return dict(median=sum(values[n//2-1:n//2+1])/2e6,p95=at(95)/1e6,p99=at(99)/1e6,
                maximum=values[-1]/1e6,upper_fence=fence/1e6,
                outliers=[i for i,t in enumerate(raw,1) if t>fence])


ZIP_I = "3e236598d5e25bd64905c8ffe6cfba80ea66b33050d1a641db716b0c29ca7ca8"
PROGRAM_I = "dd0df5669e8d311122fee3d10b12f2aa64180fff"
WORKFLOW_I = "1162d04aea230368e95b50b3a1aaca5f9a7ed159"
RUNS_I = {"history":49741480109,"portable":49741480126}


def verify_series(series, counts, group):
    for p in series["panels"]:
        mode = p["mode"]
        check(mode in counts and counts.pop(mode)==p["cycles"]==50 and p["warmup"]==20
              and p["dpi"]==96 and len(p["samples"])==6, "incomplete cycles")
        for i,limit in enumerate((8,4,4)):
            seq = [snapshot[i] for snapshot in p["samples"]]
            check(seq[-1]<=seq[0]+limit and not all(a<b for a,b in zip(seq,seq[1:])),
                  "growing resources")
        check(p["samples"][-1][3]*10<=p["samples"][0][3]*11,"growing memory")
        for side in ("open","close"):
            raw=p[side+"_ns"]
            check(len(raw)==50 and all(type(v) is int and v>0 for v in raw) and
                  stats(raw)==p["latency_ms"][side],"bad distribution")
        if group=="selection":
            continue
        check(len(p["wait"])==50 and all(n>=1 and 0<t<=total for (n,t),total in
              zip(p["wait"],p["open_ns"])), "observer interval")
        if mode.startswith("previous_"):
            check("stages_ns" not in p, "invented prior instrumentation")
            continue
        points=p["stages_ns"]
        check(len(points)==50 and all(0<a<=b<=c<=total+50000 for (a,b,c),total
              in zip(points,p["open_ns"])), "non-monotonic clock")
        check(p["internal_ms"]==dict(worker=stats([a for a,b,c in points]),
              dispatch=stats([b-a for a,b,c in points]),draw=stats([c-b for a,b,c in points]),
              submitted=stats([c for a,b,c in points])),"incorrect internal stages")
    check(not counts,"missing measurement")


SPECTRUM_DIGEST = "dbfa7a55c20dc0410ea92a5126ee381f5e18e9a7b4cca5b4c2814d4b979742d4"


def verify_original(evidence):
    check(evidence["source"]=="musicnet-2628-10718-1249246" and evidence["window"]==0
          and evidence["archive_run"]==49735785476 and evidence["run"]==49740614769
          and evidence["repeat"]==49741225072 and evidence["production_engine_changed"]
          is evidence["new_inference"] is evidence["full_T18_accepted"]
          is evidence["release_accepted"] is False, "wrong scope of spectral replay")
    check(evidence["empty_filters"]==93 and evidence["negative_zeroes"]==93*2550
          and evidence["refused_diagnostic"]==49740982242,"wrong treatment of signed zero")
    sizes={"pcm":1632000}
    different = set()
    for mode in ("stock","long","short","both"):
        for length,count in [(2048,425),(512,288)]:
            label = f"{mode}_{length}_"
            bins=length//2+1
            sizes.update({label+k:n for k,n in {"roots":0,"filters":0,"window":4*length,
                          "complex":8*2550*bins,"energy":4*2550*bins,"bands":4*2550*count}.items()})
            if mode not in ("both","long" if length==2048 else "short"):
                different.update(label+k for k in ("roots","complex","energy"))
                if length==2048:
                    different.add(label+"bands")
        for stage in ("native_log","portable_log","native","pcen_only","log_only","portable"):
            sizes[mode+"_"+stage]=26438400
            if not stage.startswith("portable"):
                different.add(mode+"_"+stage)
    for host in ("linux","windows"):
        stream = evidence[host]
        check(stream.keys()==sizes.keys() and all(n==sizes[k] and len(bytes.fromhex(h))==32
              for k,(n,h) in stream.items()), "bad window size or digest")
        for k,row in stream.items():
            if not k.startswith("stock_"):
                continue
            for mode in ("long","short","both"):
                suffix=k[6:]
                moved = suffix in ("2048_roots","2048_complex","2048_energy","2048_bands") and mode!="short"
                moved |= suffix in ("512_roots","512_complex","512_energy") and mode!="long"
                check((row!=stream[mode+"_"+suffix])==moved, "unexpected root effect")
                if moved:
                    check(stream[mode+"_"+suffix]==stream["both_"+suffix],"inconsistent control")
    observed = {k for k in sizes if evidence["linux"][k]!=evidence["windows"][k]}
    check(different==observed==set(evidence["diff"]) and len(evidence["diff"])==len(observed),
          "wrong OS comparison")
    steps={}
    for host in ("linux","windows"):
        pairs=evidence["distances"][host]
        check([i for i,d in pairs]==sorted({i for i,d in pairs}) and
              all(type(i) is int and 0<=i<1083750 and type(d) is int
                  and 0<abs(d)<2**31 for i,d in pairs),"bad band indices")
        steps[host]=dict(pairs)
    a,b=steps["windows"],steps["linux"]
    delta={i:a.get(i,0)-b.get(i,0) for i in set(a)|set(b) if a.get(i,0)!=b.get(i,0)}
    check(delta and evidence["summary"]==dict(total=1083750,cells=len(delta),first=min(delta),
          frames=len({i//425 for i in delta}),bins=len({i%425 for i in delta}),
          max_steps=max(map(abs,delta.values()))),"incorrect changed band summary")
    check(delta=={35600:-1} and divmod(min(delta),425)==(evidence["frame"],evidence["band"]),
          "wrong frame or band")
    check(hashlib.sha256(json.dumps(evidence,sort_keys=True,separators=(",",":")).encode()).hexdigest()
          ==SPECTRUM_DIGEST,"different archive")
    print("SPECTRUM_REVIEW_PASS",len(delta),len(sizes))


def verify_i(data):
    check(data["program"]==PROGRAM_I and data["zip_sha256"]==ZIP_I
          and data["comparison"]==ZIP_H and data["runs"]==RUNS_I
          and data["release_accepted"] is False, "wrong wake comparison")
    for group in ("history","portable"):
        series = data[group]
        env = series["environment"]
        check(env["candidate_sha256"]==ZIP_I and int(env["run"])==RUNS_I[group]
              and env["workflow_commit"]==WORKFLOW_I and env["physical_playback_verified"]
              is env["full_T24_accepted"] is env["full_T34_accepted"] is False, "wrong host")
    timings(data["portable"], ZIP_I)
    names = [f"{mode}_{i}_confirm_{k}_{ms}" for i,mode in
             enumerate(("base","timer","wake","wake","timer","base"))
             for k,ms in enumerate((50,1) if i<3 else (1,50))]
    panels = data["history"]["panels"]
    check([p["mode"] for p in panels]==names, "incorrect mirrored order")
    verify_series(data["history"], dict.fromkeys(names,50), "history")
    for mode in ("base","timer","wake"):
        series = [row for p in panels if p["mode"].startswith(mode+"_") for row in p["stages_ns"]]
        check(len(series)==200 and data["aggregates"][mode]==dict(
              dispatch=stats([b-a for a,b,c in series]),painted=stats([c for a,b,c in series])),
              "changed summary")
    print("NOTIFICATION_REVIEW_PASS 200 prior, 200 muted, 200 enabled")


def verify_h(data):
    check(data["program"]=="fa162c19f910eafe43b27b85359934630da6f36c" and data["zip_sha256"]==ZIP_H
          and data["release_accepted"] is data["physical_input"] is data["full_T18_accepted"]
          is data["full_T34_accepted"] is False, "wrong H scope")
    selected = data["choice"]
    ref = load("skills")["profiles"]["stable"]
    offset = ref["TimingOffsetMs"]
    check(selected["mode"]=="zip" and selected["physical_input"] is False and
          selected["keys"]==[exercise_key(offset,191),exercise_key(offset)] and
          selected["sha256"]==hashlib.sha256(b"\xef\xbb\xbf"+json.dumps(ref).encode()).hexdigest(),
          "edited score identity or import")
    doc=data["attempt"]["profile"]
    check(doc.keys()==ref.keys() and all(doc[k]==ref[k] for k in ref if k not in
          ("TimingOffsetMs","TimingSpreadMs","TestedUtc","RepeatGapMs")) and
          -250<=doc["TimingOffsetMs"]<=250 and 0<=doc["TimingSpreadMs"]<=100 and
          70<=doc["RepeatGapMs"]<=350, "different exercise")
    check(data["attempt"]["mode"]=="zip" and data["attempt"]["physical_keyboard_verified"] is False
          and data["attempt"]["saved_attempts"]==3 and data["attempt"]["records"]==1
          and data["attempt"]["chart"]==exercise_key(data["attempt"]["profile"]["TimingOffsetMs"]),
          "different saved exercise")
    check(set(data["frames"])=={"active.png","baseline.png","imported.png","instructions.png",
          "failed.png","review.png","retry.png","notes.png"}, "incomplete frame set")
    check(len({v["sha256"] for v in data["frames"].values()})==8, "duplicated capture")
    for name,frame in data["frames"].items():
        dims=(864,515) if name in ("baseline.png","active.png","retry.png") else (1144,691)
        check(frame["file"]==name and frame["owned_rgb_match"] is True and
              (frame["width"],frame["height"])==dims and len(bytes.fromhex(frame["sha256"]))==32,
              "frame mismatch")
    check(data["equivalent_cases"]==1120 and data["excluded"]==215 and
          data["comparison"]==ZIP_G and data["measure_runs"]==MEASURE_RUNS, "missing baseline")
    for group in ("selection","history","portable"):
        series = data[group]
        env = series["environment"]
        check(env["candidate_sha256"]==ZIP_H and int(env["run"])==MEASURE_RUNS[group]
              and env["physical_playback_verified"] is env["full_T24_accepted"] is
              env["full_T34_accepted"] is False, "different host or candidate")
        if group=="portable":
            timings(series, ZIP_H)
            continue
        counts = {"skill_file":50,"skill_ready":50,"skill_reset":50}
        if group=="history":
            counts={prefix+f"confirm_{i}_{ms}":50 for prefix in ("","previous_")
                    for i,ms in enumerate((50,1,1,50))}
        verify_series(series, counts, group)
    print("PROFILE_AND_HISTORY_PASS 2 edited chart keys, 150 choice and 400 paired cycles")


if __name__=="__main__":
    matrix, panels = load("skills"), load("F-timings")
    skills(matrix)
    timings(panels)
    new, measured = load("G-skills"), load("G-timings")
    window(new)
    candidate_timings(measured)
    observer = load("G-observer")
    paired(observer)
    current = load("H")
    verify_h(current)
    latest = load("I")
    verify_i(latest)
    spectrum = load("I-power")
    verify_original(spectrum)
    tests = [
        (verify_original, spectrum, ["new_inference"], True),
        (verify_original, spectrum, ["summary","total"], 100),
        (verify_original, spectrum, ["distances","linux",0,1], 0),
        (verify_original, spectrum, ["linux","long_2048_bands",1], "0"*64),
        (verify_original, spectrum, ["windows","short_512_filters",1], "0"*64),
        (verify_i, latest, ["aggregates","wake","painted","median"], 0),
        (verify_i, latest, ["program"], "0"*40),
        (verify_i, latest, ["comparison"], "0"*64),
        (verify_i, latest, ["release_accepted"], True),
        (verify_i, latest, ["history","environment","physical_playback_verified"], True),
        (verify_i, latest, ["history","panels",4,"mode"], "timer_1_confirm_0_50"),
        (verify_i, latest, ["history","panels",0,"stages_ns",0,1], 0),
        (verify_i, latest, ["history","panels",2,"internal_ms","dispatch","median"], -1),
        (verify_i, latest, ["history","panels",11,"wait",3,0], 0),
        (verify_i, latest, ["portable","panels",1,"open_ns",7], -1),
        (verify_h, current, ["program"],"0"*40),
        (verify_h, current, ["comparison"],ZIP_H),
        (verify_h, current, ["choice","keys",0],current["choice"]["keys"][1]),
        (verify_h, current, ["choice","sha256"],"0"*64),
        (verify_h, current, ["attempt","saved_attempts"],2),
        (verify_h, current, ["attempt","profile","TimingOffsetMs"],-205),
        (verify_h, current, ["frames","active.png","owned_rgb_match"],False),
        (verify_h, current, ["full_T34_accepted"],True),
        (verify_h, current, ["selection","panels",0,"open_ns",0],-1),
        (verify_h, current, ["history","panels",4,"stages_ns",0,0],0),
        (verify_h, current, ["history","panels",7,"internal_ms","draw","p95"],0),
        (verify_h, current, ["history","panels",0,"wait",0,1],-1),
        (verify_h, current, ["portable","environment","full_T24_accepted"],True),
        (paired, observer, ["blocks",2,"interval_ms"], 50),
        (paired, observer, ["blocks",3,"timing_ms","other","p95"], 0),
        (paired, observer, ["blocks",0,"checks_and_wait_ns",3,1], -1),
        (paired, observer, ["full_T34_accepted"], True),
        (candidate_timings, measured, ["environment","candidate_sha256"], ZIP),
        (candidate_timings, measured, ["panels",0,"close_ns",0], -1),
        (window, new, ["import_sha256"], "0"*64),
        (window, new, ["window","mode"], "debug"),
        (window, new, ["window","chart"], "0"*64),
        (window, new, ["window","profile","TimingOffsetMs"], 100.625),
        (window, new, ["window","profile","VerifiedChords"], []),
        (window, new, ["window","saved_attempts"], 1),
        (window, new, ["window","physical_keyboard_verified"], True),
        (window, new, ["frames",2,"owned_rgb_match"], False),
        (window, new, ["matrix","identical_to_F"], False),
        (window, new, ["release_accepted"], True),
        (skills, matrix, ["cases","repeated.mid/100/1/3",0], "0"*64),
        (skills, matrix, ["profiles","precise","TimingOffsetMs"], -12.346),
        (skills, matrix, ["trials",4,"points"], 300),
        (skills, matrix, ["physical_device_verified"], True),
        (skills, matrix, ["exercise_runs",1,1], "0"*64),
        (skills, matrix, ["csv_rows"], 8),
        (timings, panels, ["panels",0,"open_ns",1], 0),
        (timings, panels, ["panels",1,"latency_ms","close","p99"], 0),
        (timings, panels, ["environment","full_T34_accepted"], True),
    ]
    for verify, original, path, change in tests:
        mutated = deepcopy(original)
        target = mutated
        for field in path[:-1]:
            target = target[field]
        target[path[-1]] = change
        try:
            verify(mutated)
        except ValueError:
            continue
        raise ValueError(f"Unnoticed corruption {path}")
    print("REPLAY_NEGATIVE_PASS",len(tests))
