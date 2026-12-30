#!/usr/bin/env python3
"""Replay exact C37 failed focused native product bytes, corrected QA reader only."""
from pathlib import Path, PurePosixPath
from hashlib import sha256
import argparse, json, os, subprocess, zipfile
from accessibility_receipt import require
from draft_transfer_inputs import inventory as font_inventory

COMMIT = "14b10632f0394c4ddcb350e11a632700611ce98f"
RUN = 52814379374
ARTIFACT = 18266907616
SIZE = 38145601
OUTER = "ca205df0257540d6ba0c1121352e6470d5a2519461cff2163764314f158ab195"
PE = "28f63e96a993199ad4da56c47027ae8bf615f66e1656066b902c340d72f2c656"
WORKER = "8a6f05a9907597d41632ac3caf81cb9317542c1c9752197ac134cc322daee043"
BANK = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
FIXTURE_EXE = "485ae9de3dcfdb466589fef3e8b2706c63ef23807dc495fb5bef38c336ed0596"
CHECK = "8459b2cebeeb82b646073bcc55edff75eceaabcb0846dea2b5275af91ff04661"
INPUTS = "030bdaf8863fe475dd31f473684a2f7d63652401dcb33158b6232a3ce097895f"
PRODUCER = "893a9b22651a465f2d08293857deff187df3aafb37c0ec501a35400aff5847f3"
CLOSURE = "afbccf92504e60616183731db4d0126627a6956399979bcb553e3ee4ca77acef"
SCHEMA="pianino.recognition-output.retained-c37-focused.v1"
ROOT = Path(__file__).resolve().parents[3]
QA_CHANGED = {"rust/baseline/tools/recognition_output_receipt.py",
              "rust/baseline/tools/recognition_output_window.py"}

def digest(raw): return sha256(raw).hexdigest()
def json_bytes(value): return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()
def fsha(path): return digest(Path(path).read_bytes())
def check_path(name):
    p=PurePosixPath(name)
    require(p.as_posix()==name and not p.is_absolute() and all(v not in ("..",".") for v in p.parts)
            and "\\" not in name and ":" not in name,"Unsafe retained artifact path")
    return p

def validate_binding(info, commit, exe, bank, worker, fixture):
    require(commit==COMMIT and info==dict(schema=SCHEMA,source_commit=COMMIT,
      producer=dict(run=RUN,artifact=ARTIFACT,bytes=SIZE,sha256=OUTER),
      original_failed_check_sha256=CHECK,original_focused_inputs_sha256=INPUTS,
      staged_focused_inputs_sha256=INPUTS,original_fixture_producer_sha256=PRODUCER,
      original_source_closure_count=992,original_source_closure_sha256=CLOSURE,
      fixture_exe_sha256=FIXTURE_EXE,rebuilt=False,production_acceptance=False),
      "Retained C37 focused producer identity")
    require(fsha(exe)==PE and fsha(bank)==BANK and fsha(worker)==WORKER and fsha(fixture)==FIXTURE_EXE,
        "Retained C37 exact physical PE/writer/bank bytes")

def stage(root):
    root.mkdir()
    proof=root/"proof"; proof.mkdir(); (proof/"window").mkdir()
    archived=root/"producer.zip"
    subprocess.run(["curl","--fail","--silent","--show-error","--location","--max-time","120",
          "--header","Authorization: Bearer "+os.environ["GH_TOKEN"],
          "--header","Accept: application/vnd.github+json","--output",str(archived),
          f"https://api.github.com/repos/joker1228550/Pianino-Autoplay/actions/artifacts/{ARTIFACT}/zip"],
          check=True,capture_output=True)
    require(archived.stat().st_size==SIZE and fsha(archived)==OUTER,"Outer retained producer ZIP differs")
    with zipfile.ZipFile(archived) as archive:
        require(archive.testzip() is None,"Retained ZIP CRC failure")
        files=[e.filename for e in archive.infolist() if not e.is_dir()]
        require(len(set(files))==len(files),"Retained ZIP duplicate names")
        raw=archive.read("window/recognition-output/check.json")
        require(digest(raw)==CHECK,"Original failed check identity")
        check=json.loads(raw)
        require(check["commit"]==COMMIT and check["passed"] is False and check["error"]=="ValueError: recognition child native class"
                and check["exe_sha256"]==PE and check["worker_sha256"]==WORKER and check["bank_sha256"]==BANK,
                "Wrong original failure scope")
        panel=check["observations"][0]["panel"];controls=panel["controls"]
        require(len(controls)==38 and controls["202"]["class"]=="Button" and controls["202"]["enabled"] is True
            and panel["geometry"]["overlaps"]==0,"Original native engine help role witness changed")
        source=check["source_files"]
        require(len(source)==992 and digest(json.dumps(source,sort_keys=True,separators=(",",":")).encode())==CLOSURE,
                "Original source closure differs")
        names=[str(check_path(v["file"])) for v in source]
        require(len(set(names))==len(names) and QA_CHANGED.issubset(names),"Original source inventory mismatch")
        # Independently check each original source blob against exact C37, and
        # every retained original path outside the explicitly corrected reader/window
        # against this proof checkout. No product source changes permitted.
        stream=subprocess.check_output(["git","cat-file","--batch"],
            input="".join(f"{COMMIT}:{name}\n" for name in names).encode(),cwd=ROOT)
        i=0
        for desc,name in zip(source,names):
            end=stream.index(b"\n",i);hdr=stream[i:end].split()
            require(len(hdr)==3 and hdr[1]==b"blob","Missing exact original source blob")
            length=int(hdr[2]);i=end+1
            blob=stream[i:i+length];i+=length+1
            require(desc["bytes"]==length and desc["sha256"]==digest(blob),"Retained original source differs")
            if name not in QA_CHANGED:require((ROOT/name).read_bytes()==blob,"Replay changed original source: "+name)
        require(i==len(stream),"Retained original source stream differs")
        inputs=archive.read("inputs.json")
        require(inputs==archive.read("window/recognition-output/focused-inputs.json") and digest(inputs)==INPUTS,
            "Original focused inputs were not byte-identical")
        producer_raw=archive.read("logs/fixture-producer.json")
        require(digest(producer_raw)==PRODUCER,"Original cfg(test) producer bytes changed")
        producer=json.loads(producer_raw)
        require(producer["commit"]==COMMIT and producer["exit_code"]==0 and producer["exe_sha256"]==FIXTURE_EXE,
            "Original cfg(test) fixture producer identity differs")
        logs={"logs/fixture-producer.json"}
        for key in ("compiler_artifacts","stdout","stderr"):
            desc=producer[key]
            require(Path(desc["file"]).name==desc["file"],"Producer log not flat")
            name="logs/"+desc["file"]
            data=archive.read(name)
            require(len(data)==desc["bytes"] and digest(data)==desc["sha256"],"Original log changed")
            logs.add(name)
        for name in files:
            if name=="inputs.json" or name.startswith(("bin/","native-fixture/")) or name in logs:
                path=proof/check_path(name);path.parent.mkdir(parents=True,exist_ok=True)
                with path.open("xb") as dst:dst.write(archive.read(name))
    input_doc=json.loads((proof/"inputs.json").read_bytes());bin_dir=proof/"bin"
    require(input_doc["commit"]==COMMIT and input_doc["exe_sha256"]==PE and input_doc["worker_sha256"]==WORKER
        and input_doc["bank_sha256"]==BANK and input_doc["loader_sha256"]==fsha(bin_dir/"WebView2Loader.dll")
        and input_doc["fonts"]==font_inventory(bin_dir/"fonts"),"Original focused assets changed")
    info=dict(schema=SCHEMA,source_commit=COMMIT,producer=dict(run=RUN,artifact=ARTIFACT,bytes=SIZE,sha256=OUTER),
      original_failed_check_sha256=CHECK,original_focused_inputs_sha256=INPUTS,staged_focused_inputs_sha256=INPUTS,
      original_fixture_producer_sha256=PRODUCER,original_source_closure_count=992,original_source_closure_sha256=CLOSURE,
      fixture_exe_sha256=FIXTURE_EXE,rebuilt=False,production_acceptance=False)
    validate_binding(info,COMMIT,bin_dir/"pianino-neon.exe",bin_dir/"piano.bin",
                     bin_dir/"pianino-profile.exe",bin_dir/"recognition-fixture-tests.exe")
    (proof/"retained-product.json").write_bytes(json_bytes(info))
    print(json.dumps(info,sort_keys=True))

if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root",type=Path)
    stage(parser.parse_args().root)
