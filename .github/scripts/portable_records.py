"""Compare migrated data to a retained 3.18.7 store before and after new records."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "rust/scripts"))
from check_performance_import import MAIN, BACKUP, CS, encoded, entry


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def decode(raw):
    envelope = json.loads(raw)
    data = envelope["Snapshot"]
    check(envelope["Version"] == 1 and
          hashlib.sha256(data.encode()).hexdigest() == envelope["Sha256"], "unsealed history")
    return json.loads(data)


def build(work):
    src = CS.read_text(encoding="utf-8-sig")
    # Keep validation, ranking, storage, recovery and duplicate detection unchanged.
    src = (src[:src.index("internal sealed class PerformanceChartIdentity3187")] +
           src[src.index("internal sealed class PerformanceHistoryEntry3187"):])
    src = (src[:src.index("internal static PerformanceHistoryEntry3187 FromCompleted")] +
           src[src.index("internal static void Validate(PerformanceHistoryEntry3187"):])
    src += r"""
namespace Tower_Unite_Instrument_Autoplayer.Core {
    internal class Replay {
        static void Main(string[] args) {
            var store = new PerformanceHistoryStore3187(args[0]);
            var input = new JavaScriptSerializer().Deserialize<PerformanceHistoryEntry3187[]>(
                File.ReadAllText(args[1], Encoding.UTF8));
            foreach (var e in input)
                Console.Write(store.Append(e) ? "1" : "0");
            var final = new PerformanceHistoryStore3187(args[0]).Load();
            if (final.Recovered || final.Recent.Length != int.Parse(args[2]))
                throw new InvalidDataException();
        }
    }
}
"""
    path = work / "Replay.cs"
    path.write_text(src, encoding="utf-8-sig")
    exe = work / "Replay.exe"
    compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    subprocess.run([compiler, "/nologo", "/r:System.Web.Extensions.dll", "/out:"+str(exe), path],
                   check=True, timeout=60)
    return exe


def improve(exe, local):
    """Score actual local note events, then exercise recovery from a torn main."""
    import time
    from portable_ranked import switch, read
    from portable_practice import Studio
    root = local / "series/Records"
    main = root / MAIN
    bak = root / BACKUP
    original, prior = read(main)
    best = prior["Recent"][0]["Chart"]
    for index in range(2):
        if index:
            main.write_bytes(b"broken")
        with Studio(exe, local, 100) as app:
            app.wait(app.locate, "positive score")
            app.message(app.hwnd, 7)
            switch(app)
            app.tap(0x71)
            app.wait(lambda: app.phase() == "Playing", "ranked replay")
            for ms in (500, 1500):
                deadline = time.monotonic()+5
                while app.metric(0) < (ms-4)*441//10:
                    check(time.monotonic()<deadline, "score cursor stalled")
                    time.sleep(.002)
                data = (16 << 16) | 1
                app.message(app.hwnd, 0x100, 0x51, data)
                app.message(app.hwnd, 0x101, 0x51, data | 0xc0000000)
            app.wait(lambda: app.phase()=="Finished", "ranked result")
            points = app.metric(3)
            check(points>0 and app.metric(1)==2 and app.metric(7)==0, "input score")
        _, after = read(main)
        winner = after["Recent"][0]
        check(winner["Chart"]==best and winner["Score"]==points and winner in after["Records"]
              and after["Recent"][1:]==prior["Recent"] and bak.read_bytes()==original,
              "best not replaced or invalid recovery")
        print("PORTABLE_BEST_PASS", index, points, "two attacks on the real clock")


def virtual_reference(exe, ranked, work):
    # Windows run 49690678127: same MIDI through MidiImporter,
    # PerformanceSongAnalysis, tempo, conservative planner and identity.
    charts = [
        "044816693c225e62f2797a1c8f6475f69f87463645d067c5c00f04a20521d52b",
        "74074a98453cc4e2765f44088a86c2c927f4cd96abc43719bef67216bba98158",
        "2ca057d10f74df2db64291566455d4048140dbe138b83b93ce29ad7d8298ccda",
        "3351b725d722466a9855687b8772e9ae44b0de2b908b245b579d8afec7701f21",
    ]
    folder = ranked / "virtual/Records"
    current, backup = [decode((folder / path).read_bytes()) for path in (MAIN, BACKUP)]
    check([v["Chart"] for v in current["Recent"]] == charts and
          [v["Chart"] for v in backup["Recent"]] == charts[1:], "legacy Virtual keys")
    events = work / "virtual.json"
    events.write_text(json.dumps(current["Recent"][::-1], ensure_ascii=False), encoding="utf-8")
    dest = work / "Virtual replay"
    answers = subprocess.check_output([exe, dest, events, "4"], timeout=30).decode("ascii")
    check(answers == "1111" and decode((dest / MAIN).read_bytes()) == current and
          decode((dest / BACKUP).read_bytes()) == backup, "Virtual .NET replay mismatch")
    print("PORTABLE_VIRTUAL_NET_PASS", answers, "four legacy keys, two generations")
    # Seed an isolated profile with the old two-attack result. Identical
    # song titles must not join different owners or rewrite the past.
    from portable_ranked import Virtual
    older = "cf18c2aa7e8d38dfa2d9241defc72fe39dc50420de88366abf16228673c505c1"
    old = dict(entry(21), Chart=older, Song=current["Recent"][-1]["Song"],
               Score=200, Perfect=2, BestCombo=2, ExpectedAttacks=2, UserNotes=2, ProgramNotes=2)
    local = work / "Разные партии"
    profile = local / "virtual/Records"
    profile.mkdir(parents=True)
    (local/"Повтор.mid").write_bytes((ranked/"Повтор.mid").read_bytes())
    seed = encoded([old], [old])
    (profile/MAIN).write_bytes(seed)
    with Virtual(ranked/"Pianino_Studio.exe", local, 100) as app:
        app.wait(app.locate, "old chart profile")
        app.message(app.hwnd, 7)
        app.tap(0x71)
        app.wait(lambda: app.phase()=="Finished", "new conservative take")
        app.wait(lambda: (profile/MAIN).read_bytes()!=seed, "separate chart")
    saved = decode((profile/MAIN).read_bytes())
    new, previous = saved["Recent"]
    check(previous == old and new["Chart"]==charts[-1] and new["Song"]==old["Song"]
          and new["UserNotes"]==1 and old in saved["Records"] and new in saved["Records"]
          and len(saved["Records"])==2 and (profile/BACKUP).read_bytes()==seed,
          "older chart was rewritten or joined")
    events.write_text("[]", encoding="ascii")
    subprocess.run([exe, profile, events, "2"], check=True, timeout=30)
    print("PORTABLE_SEPARATE_KEYS_PASS same title, different voices, old winner preserved")


def test(root, work):
    importer = root / "Студия B/pianino-profile.exe"
    exe = build(work)
    chart = "bf1273b3b560791202ee25a51e3c11481561467e6823311bc5b847c03d5fa3b3"
    def score(n, points, hits, combo, wrong=0):
        return dict(entry(n), Chart=chart, Level=2, Score=points, BestCombo=combo,
                    Perfect=hits, Miss=2-hits, Wrong=wrong, UserNotes=3, ExpectedAttacks=2)

    recent = [entry(i) for i in range(500, 0, -1)]
    origin = work / "Рекорды"
    origin.mkdir()
    (origin / MAIN).write_bytes(encoded(recent, [entry(1)]))
    events = [
        score(501,100,1,1,1), score(502,100,1,1), score(503,100,2,1),
        score(504,100,2,2), score(505,100,2,2), score(506,99,2,2),
        score(507,101,1,1,1), score(507,300,2,2),
    ]
    feed = work / "events.json"
    feed.write_text(json.dumps(events, ensure_ascii=False), encoding="utf-8")
    decisions = subprocess.check_output([exe, origin, feed, "500"], timeout=60).decode("ascii")
    check(decisions == "11110010", "wrong tie or duplicate behavior: "+decisions)
    files = [origin / MAIN, origin / BACKUP]
    main, backup = [p.read_bytes() for p in files]
    for data, latest, winner in ((main,507,507), (backup,506,504)):
        record = decode(data)
        check([e["Id"] for e in record["Recent"]] ==
              [f"{i:032x}" for i in range(latest,latest-500,-1)], "wrong recent order")
        check(record["Records"] == [entry(1), events[winner-501]], "incorrect best score")
    for tag, source, expected in [
        ("valid",main,[main,backup]), ("fallback",main[:-1],[backup,backup]),
    ]:
        files[0].write_bytes(source)
        dest = work / tag
        subprocess.run([importer, "--import-performance", origin, dest], check=True,
                       timeout=30, capture_output=True)
        check([p.read_bytes() for p in files] == [source,backup], "original was changed")
        check([(dest / p.name).read_bytes() for p in files] == expected, "migrated bytes differ")
        feed.write_text("[]", encoding="ascii")
        subprocess.run([exe, dest, feed, "500"], check=True, timeout=30)
    from portable_ranked import verify, virtual_keys
    packed = root / "candidate/Pianino_Studio_3.18.7_Rust_Portable.zip"
    ranked = work / "Исполнение"
    verify(packed, ranked, historical=(
        "3e236598d5e25bd64905c8ffe6cfba80ea66b33050d1a641db716b0c29ca7ca8",
        "dd0df5669e8d311122fee3d10b12f2aa64180fff"))
    virtual_keys(ranked / "Pianino_Studio.exe", ranked)
    virtual_reference(exe, ranked, work)
    improve(ranked / "Pianino_Studio.exe", ranked)
    results = ranked / "series/Records"
    primary = (results / MAIN).read_bytes()
    prior = (results / BACKUP).read_bytes()
    native = decode(primary)
    # First read the exact two Rust snapshots with the retained .NET binary.
    subprocess.run([exe, results, feed, "6"], check=True, timeout=30)
    check((results / MAIN).read_bytes() == primary and (results / BACKUP).read_bytes() == prior,
          "reading the native history mutated its bytes")
    # Replay the actual takes oldest-first. A tie is retained only in Recent.
    feed.write_text(json.dumps(native["Recent"][::-1], ensure_ascii=False), encoding="utf-8")
    replay = work / "Повтор"
    answers = subprocess.check_output([exe, replay, feed, "6"], timeout=30).decode("ascii")
    check(answers == "111101" and decode((replay/MAIN).read_bytes()) == native
          and decode((replay/BACKUP).read_bytes()) == decode(prior), "native and .NET differ")
    print("PORTABLE_RANKED_NET_PASS", answers, "two matching generations")
    print("PORTABLE_RECORDS_PASS .NET decisions", decisions,
          "500 recent, two ordered records, old and new winners, backup and re-read")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        test(Path(sys.argv[1]).resolve(), Path(tmp))
