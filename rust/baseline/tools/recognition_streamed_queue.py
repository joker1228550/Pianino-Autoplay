"""Measure large retained sources against the immutable previous native worker.

Only generated PCM16 and existing synthetic codec fixtures. Compare exact
plan, diagnosis, all saved files and retry after the external source is removed.
The measured scope is preparation/queue, not model inference.
"""
import json
from pathlib import Path
import statistics
import sys
import tempfile

from recognition_input_efficiency import command, measured, snapshot, file_digest, make_wave, summary, require, digest
from recognition_options_receipt import BASIC_DEFAULT, DETTATO_DEFAULT

FIXTURES = Path(__file__).resolve().parents[2] / "fixtures"

def run(old, new, output):
    output.mkdir(parents=True, exist_ok=False)
    results = []
    with tempfile.TemporaryDirectory(prefix="pianino-streamed-queue-") as d:
        root = Path(d)
        # Long originals with tiny/medium excerpts, plus compressed inputs.
        specs = [
            ("long-44100.wav", 44100, 1, 1200, 601000001, 611000001, BASIC_DEFAULT, None),
            ("long-96000.wav", 96000, 2, 360, 200100001, 230100001, DETTATO_DEFAULT, None),
            ("stereo.ogg", 0, 0, 0, 10001, 750001, DETTATO_DEFAULT, FIXTURES/"p09/stereo-22050.ogg"),
        ]
        if sys.platform == "win32":
            specs += [
                ("native.flac", 0, 0, 0, 10001, 30001, BASIC_DEFAULT, FIXTURES/"p09/synthetic.flac"),
                ("native.mp4", 0, 0, 0, 10001, 30001, DETTATO_DEFAULT, FIXTURES/"recognition/synthetic-aac.mp4"),
            ]
        for index,(name,rate,channels,seconds,first,last,options,fixture) in enumerate(specs):
            source = root/name
            if fixture is None:
                make_wave(source,rate,channels,seconds)
            else:
                source.write_bytes(fixture.read_bytes())
            original_hash = file_digest(source)
            workers = [old,new]
            queues = [root/f"queue-{index}-{tag}" for tag in ("old","new")]
            init = "--recognition-dettato-audio-init" if options == DETTATO_DEFAULT else "--recognition-audio-init"
            for worker,queue in zip(workers,queues):
                command(worker,init,queue)
            args = [("--recognition-options-plan-inspect",q,source,first,last,options) for q in queues]
            before = [snapshot(q) for q in queues]
            expected = [command(w,*a) for w,a in zip(workers,args)]
            require(expected[0] == expected[1], "Changed plan or diagnostic")
            plans = [[],[]]
            for trial in range(3):
                for i in (trial%2,1-trial%2):
                    raw, stats = measured(workers[i],*args[i])
                    require(raw == expected[0], "Repeated plan changed")
                    plans[i].append(stats)
            require([snapshot(q) for q in queues] == before, "Preview mutated queue")
            canonical=expected[0].split(b"PIANINO-SOURCE-PROBE-1\n",1)[0]
            approval=canonical.split(b"plan.sha256=",1)[1].strip().decode("ascii")
            require(len(approval)==64,"Invalid approval")
            job=approval[:32]
            adds=[]
            for i in range(2):
                raw,stats=measured(workers[i],"--recognition-options-add",queues[i],job,source,
                                   approval,first,last,options)
                require(b"status=queued" in raw and b"activation=none" in raw,"Wrong state")
                adds.append(stats)
            require(snapshot(queues[0]) == snapshot(queues[1]),"Changed durable job bytes")
            require(file_digest(source)==original_hash,"Original altered")
            saved=[q/"jobs"/job/("source"+source.suffix) for q in queues]
            require(all(file_digest(p)==original_hash for p in saved),"Original not retained")
            source_size=source.stat().st_size
            selected_size=(queues[1]/"jobs"/job/"input.wav").stat().st_size
            source.unlink()
            # Existing queued attempts can be cancelled/retried using only
            # retained source and input, without the original external file.
            retries=[]
            for i in range(2):
                command(workers[i],"--recognition-cancel",queues[i],job,1)
                raw,stats=measured(workers[i],"--recognition-retry",queues[i],job,1)
                require(b"status=queued" in raw,"Retry failed")
                retries.append(stats)
            require(snapshot(queues[0])==snapshot(queues[1]),"Changed retry inventory")
            results.append(dict(name=name,source_bytes=source_size,selected_bytes=selected_size,
                                source_sha256=original_hash,plan_sha256=digest(expected[0]),
                                exact_plan=True,exact_inventory=True,exact_retry=True,
                                plan_old=summary(plans[0]),plan_new=summary(plans[1]),
                                plan_trials=plans,add_old=adds[0],add_new=adds[1],
                                retry_old=retries[0],retry_new=retries[1]))
    report=dict(schema="pianino.streamed-queue.native.v1",cases=results,
                baseline_sha256=file_digest(old),candidate_sha256=file_digest(new),
                measured_scope="plan/add/retry native process; not inference",actual_inference=False)
    (output/"check.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(report))

if __name__=="__main__":
    require(len(sys.argv)==4,"baseline worker candidate worker proof directory")
    run(*(Path(p).resolve() for p in sys.argv[1:]))
