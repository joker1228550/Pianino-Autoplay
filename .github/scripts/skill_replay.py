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


def exercise_key(offset):
    # Rebuild the five MIDI events from PPQ=100, 500000 us/quarter, gap=190.
    domain = b"PianinoStudio.NeonAssist.FixedLocal.v1"
    data = bytes([len(domain)]) + domain + struct.pack("<idi", 1, offset, 5)
    for i,(pitch,start,length,owner) in enumerate([
            (48,100,20,1), (60,100,40,0), (61,330,25,0),
            (48,545,20,1), (60,545,20,0)],1):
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


if __name__=="__main__":
    matrix, panels = load("skills"), load("F-timings")
    skills(matrix)
    timings(panels)
    new, measured = load("G-skills"), load("G-timings")
    window(new)
    candidate_timings(measured)
    observer = load("G-observer")
    paired(observer)
    tests = [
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
