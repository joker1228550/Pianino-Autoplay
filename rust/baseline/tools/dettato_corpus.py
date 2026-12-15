#!/usr/bin/env python3
"""Stage a local, annotated WAV corpus for the independent Dettato CPU gate.

Use only with recordings you are authorised to analyse. There are no network
requests, no downloads, no published audio or model weights. The caller
supplies the source classification and complete, independently checked truth.
By default only single-context excerpts are accepted; --long explicitly
stages full compositions for evaluate-long, with no network or artifact upload.
"""
import argparse
import csv
from bisect import bisect_left, bisect_right
from collections import Counter
from contextlib import ExitStack, contextmanager
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import struct
import tempfile
import wave

from dettato_eval import (LOCK, digest, pinned_files, require, verify_file,
                          verify_models, write_json, read_json)

SCHEMA = "pianino-dettato-local-corpus-v1"
STEM_SCHEMA = "pianino-dettato-stem-mix-v1"
URMP_SCHEMA = "pianino-dettato-urmp-import-v1"
# Official URMP instrument abbreviations mapped to zero-based GM.
# Saxophone subtype is unspecified in the documentation, so do not guess.
URMP_PROGRAMS = dict(vn=40, va=41, vc=42, db=43, fl=73, ob=68, cl=71,
                     bn=70, tpt=56, hn=60, tbn=57, tba=58)
URMP_SOURCE = "https://labsites.rochester.edu/air/projects/URMP.html"
MUSICNET_SOURCE = "https://zenodo.org/records/5120004"
MUSICNET_SCHEMA = "pianino-dettato-musicnet-import-v1"
MAX_CASES = 64
MAX_SECONDS = 16
MAX_LONG_SECONDS = 1800
MAX_TOTAL_BYTES = 4 * 1024**3
MAX_NOTES = 20000
NOTE_FIELDS = {"on", "off", "pitch", "program", "drum", "velocity"}


def copy_exact(source, destination, size, expected):
    require(not source.is_symlink() and source.is_file(), "Source must be a regular file")
    with source.open("rb") as inp, destination.open("xb") as out:
        h = sha256()
        seen = 0
        while True:
            block = inp.read(min(1024 * 1024, size - seen + 1))
            if not block:
                break
            seen += len(block)
            require(seen <= size, "Source exceeds declared size")
            h.update(block)
            out.write(block)
        require(seen == size and h.hexdigest() == expected, "Source changed during staging")
    verify_file(destination, size, expected)


def wav_geometry(path, long=False):
    require(not path.is_symlink() and path.is_file(), "WAV must be a regular file")
    size = path.stat().st_size
    limit = MAX_LONG_SECONDS if long else MAX_SECONDS
    require(44 <= size <= limit * 192000 * 4 + 1024 * 1024, "WAV size outside local corpus bounds")
    with wave.open(str(path), "rb") as w:
        channels, width, rate, frames, compression, _ = w.getparams()
        require(channels in (1, 2) and width == 2 and compression == "NONE"
                and 8000 <= rate <= 192000 and 0 < frames <= rate * limit
                and (not long or frames > rate * MAX_SECONDS),
                "Use mono/stereo PCM16 WAV, 8–192 kHz, within selected duration bounds")
        left = frames
        while left:
            n = min(left, 8192)
            require(len(w.readframes(n)) == n * channels * width, "Truncated PCM")
            left -= n
    return size, rate, frames / rate


def valid_truth(notes, duration):
    require(isinstance(notes, list) and len(notes) <= MAX_NOTES, "Invalid truth note count")
    for row in notes:
        require(isinstance(row, dict) and set(row) == NOTE_FIELDS, "Invalid truth note fields")
        require(type(row["on"]) in (int, float) and type(row["off"]) in (int, float)
                and math.isfinite(row["on"]) and math.isfinite(row["off"])
                and 0 <= row["on"] < row["off"] <= duration, "Truth note outside source clock")
        for field, low, high in (("pitch", 0, 127), ("program", 0, 127), ("velocity", 1, 127)):
            require(type(row[field]) is int and low <= row[field] <= high,
                    "Invalid truth " + field)
        require(type(row["drum"]) is bool and (not row["drum"] or row["program"] == 0),
                "Invalid drum routing")


def description(value, label):
    require(isinstance(value, str) and 1 <= len(value) <= 512
            and all(c.isprintable() for c in value), "Invalid " + label)
    return value


def read_manifest(path, long=False):
    require(not path.is_symlink() and path.is_file() and path.stat().st_size <= 32 * 1024 * 1024,
            "Invalid local manifest")
    data = read_json(path)
    require(isinstance(data, dict) and set(data) == {"schema", "cases"}
            and data["schema"] == SCHEMA, "Unknown corpus schema")
    cases = data["cases"]
    require(isinstance(cases, list) and 1 <= len(cases) <= MAX_CASES, "Invalid corpus size")
    ids = set()
    prepared = []
    total_bytes = 0
    for case in cases:
        fields = {"id", "file", "source_sha256", "kind", "provenance", "annotation", "truth"}
        require(isinstance(case, dict) and fields <= set(case) <= fields | {"velocity_truth","dataset"},
                "Invalid corpus case fields")
        dataset = case.get("dataset", "urmp" if str(case["id"]).startswith("urmp-") else "unspecified")
        require(dataset in ("urmp","musicnet","unspecified"), "Unknown source dataset")
        # URMP solos were disclosed as training material by Dettato.
        # Neither dataset labels nor a test split prove model holdout.
        training_exposure = "known-dataset-overlap" if dataset=="urmp" else "unverified"
        velocity_truth = case.get("velocity_truth", "annotation")
        require(velocity_truth in ("annotation","not-annotated")
                and (long or velocity_truth=="annotation"),
                "Unknown velocity annotation is supported only by the long evaluation")
        name = case["id"]
        require(isinstance(name, str) and re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}", name)
                and name not in ids, "Invalid or duplicate case ID")
        ids.add(name)
        filename = case["file"]
        require(isinstance(filename, str) and Path(filename).name == filename
                and "/" not in filename and "\\" not in filename
                and filename.lower().endswith(".wav"), "Use a WAV basename next to the manifest")
        source = path.parent / filename
        checksum = case["source_sha256"]
        require(isinstance(checksum, str) and re.fullmatch(r"[0-9a-f]{64}", checksum),
                "Expected exact WAV SHA-256")
        size, rate, duration = wav_geometry(source, long)
        total_bytes += size
        require(total_bytes <= MAX_TOTAL_BYTES, "Corpus exceeds 4 GiB local WAV budget")
        require(digest(source) == checksum, "WAV SHA-256 mismatch")
        require(case["kind"] in ("recorded", "sampled-render"), "Explicit source kind required")
        provenance = description(case["provenance"], "source provenance")
        annotation = description(case["annotation"], "complete annotation provenance")
        valid_truth(case["truth"], duration)
        row = dict(id=name, file=name + ".wav", source_sha256=checksum, rate=rate,
                   seconds=duration, kind=case["kind"], provenance=provenance,
                   annotation=annotation, truth=case["truth"], velocity_truth=velocity_truth,
                   dataset=dataset, training_exposure=training_exposure)
        prepared.append((source, size, row))
    return prepared


def stage_corpus(work, prepared, long=False):
    folder = work / "corpus"
    folder.mkdir()
    rows = []
    for source, size, row in prepared:
        target = folder / row["file"]
        copy_exact(source, target, size, row["source_sha256"])
        _, rate, duration = wav_geometry(target, long)
        require(rate == row["rate"] and duration == row["seconds"], "Staged WAV geometry changed")
        rows.append(row)
    # This byte hash is part of the cross-platform source proof. Python's
    # default text-mode newline translation produces CRLF on Windows.
    # Keep the historical Linux serialization exactly, on every OS.
    with (work / "evidence" / "corpus.json").open("x", encoding="utf-8", newline="\n") as out:
        json.dump(rows, out, indent=2, ensure_ascii=False, allow_nan=False)
        out.write("\n")


def prepare(work, models, manifest, long=False):
    require(not work.exists(), "Use a new isolated work directory")
    require(not models.is_symlink() and models.is_dir(), "Expected a local model directory")
    # Validate every input before creating the destination.
    prepared = read_manifest(manifest, long)
    verify_models(models)
    work.mkdir()
    (work / "evidence").mkdir()
    stage_corpus(work, prepared, long)
    target_models = work / "models"
    target_models.mkdir()
    for name, _, filename, size, checksum in pinned_files():
        folder = target_models / name
        folder.mkdir(exist_ok=True)
        copy_exact(models / name / filename, folder / filename, size, checksum)
    rows = verify_models(target_models)
    write_json(work / "evidence" / "weights.json", dict(
        verified=True, lock_sha256=LOCK, files=rows, total_bytes=sum(r["bytes"] for r in rows),
        acquired="local-verified-copy"))
    print("M1_DETTATO_LOCAL_CORPUS_STAGED", len(prepared),
          "full compositions" if long else "single-context cases")


def mix_stems(manifest, output, long=False):
    """Build an annotated source from aligned, independently labelled stems.

    No source separation, resampling, normalisation or generated labels.
    The supplied provenance/annotation is a caller assertion, not verified
    physical instrument identity. Never send source material to CI.
    """
    require(not output.exists() and not output.is_symlink(), "Use a new mix destination")
    require(manifest.is_file() and not manifest.is_symlink()
            and manifest.stat().st_size<=32*1024*1024, "Invalid stem manifest")
    manifest_sha = digest(manifest)
    data = read_json(manifest)
    require(digest(manifest)==manifest_sha, "Stem manifest changed while reading")
    require(isinstance(data,dict) and set(data)=={
        "schema","id","kind","provenance","annotation","stems"}
        and data["schema"]==STEM_SCHEMA, "Unknown stem manifest schema")
    name = data["id"]
    require(isinstance(name,str) and re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}",name),
            "Invalid mix ID")
    require(data["kind"] in ("recorded","sampled-render"), "Declare source kind")
    provenance = description(data["provenance"],"mix provenance")
    annotation = description(data["annotation"],"independent annotation")
    stems = data["stems"]
    require(isinstance(stems,list) and 2<=len(stems)<=8, "Use 2–8 aligned stems")
    paths, hashes, gains, truth, sources = [], set(), [], [], []
    geometry = None
    total_bytes = 0
    groups = set()
    for stem in stems:
        require(isinstance(stem,dict) and set(stem)=={
            "file","source_sha256","gain_permille","truth"}, "Invalid stem fields")
        filename = stem["file"]
        require(isinstance(filename,str) and Path(filename).name==filename
                and "/" not in filename and chr(92) not in filename
                and filename.lower().endswith(".wav"), "Use a local WAV basename")
        path = manifest.parent/filename
        checksum = stem["source_sha256"]
        require(isinstance(checksum,str) and re.fullmatch(r"[0-9a-f]{64}",checksum)
                and checksum not in hashes and path not in paths, "Duplicate or invalid stem")
        size,rate,duration = wav_geometry(path,long)
        total_bytes += size
        require(total_bytes<=MAX_TOTAL_BYTES and digest(path)==checksum, "Stem budget or SHA mismatch")
        with wave.open(str(path),"rb") as f:
            require(f.getnchannels()==1, "Stem mixing requires mono PCM16")
            observed = (f.getframerate(),f.getnframes())
        require(geometry is None or geometry==observed, "Stem clocks are not aligned")
        geometry = observed
        gain = stem["gain_permille"]
        require(type(gain) is int and 1<=gain<=1000, "Invalid fixed stem gain")
        valid_truth(stem["truth"],duration)
        group = {(n["drum"],n["program"]) for n in stem["truth"]}
        require(len(group)==1 and not group.intersection(groups),
                "Each stem needs one distinct independently labelled program or drum group")
        groups.update(group)
        paths.append(path)
        hashes.add(checksum)
        gains.append(gain)
        truth.extend(stem["truth"])
        sources.append(dict(file=filename,source_sha256=checksum,bytes=size,
                            gain_permille=gain,notes=len(stem["truth"])))
    require(sum(gains)<=1000, "Total gain must be at most 1000 permille; no clipping")
    require(sum(not drum for drum,_ in groups)>=2, "Need two distinct pitched program labels")
    rate,frames = geometry
    valid_truth(truth,frames/rate)
    truth.sort(key=lambda n:(n["on"],n["drum"],n["program"],n["pitch"],n["off"],n["velocity"]))
    require(digest(manifest)==manifest_sha, "Stem manifest changed before mixing")
    output.mkdir()
    pending = output/(name+".pending.wav")
    target = output/(name+".wav")

    def scaled(value):
        # Integer nearest, ties to even, including negative PCM samples.
        quotient,remainder = divmod(value,1000)
        return quotient+int(remainder>500 or remainder==500 and quotient%2!=0)

    peak = 0
    with ExitStack() as stack:
        readers = [stack.enter_context(wave.open(str(path),"rb")) for path in paths]
        stream = stack.enter_context(pending.open("xb"))
        writer = stack.enter_context(wave.open(stream,"wb"))
        writer.setparams((1,2,rate,0,"NONE","not compressed"))
        for reader in readers:
            require((reader.getnchannels(),reader.getsampwidth(),reader.getframerate(),
                     reader.getnframes(),reader.getcomptype())==(1,2,rate,frames,"NONE"),
                    "Stem geometry changed")
        left = frames
        while left:
            count = min(left,8192)
            raw = [reader.readframes(count) for reader in readers]
            require(all(len(block)==count*2 for block in raw), "Truncated stem")
            chunks = [struct.unpack("<"+"h"*count,block) for block in raw]
            out = [scaled(sum(v*g for v,g in zip(values,gains))) for values in zip(*chunks)]
            require(all(-32768<=v<=32767 for v in out), "Clipping is not allowed")
            peak = max(peak,max(map(abs,out),default=0))
            writer.writeframesraw(struct.pack("<"+"h"*count,*out))
            left -= count
    require(digest(manifest)==manifest_sha and all(digest(path)==row["source_sha256"]
            for path,row in zip(paths,sources)), "Source or manifest changed during mixing")
    require(wav_geometry(pending,long)[1:]==(rate,frames/rate), "Mixed WAV clock changed")
    require(not target.exists(), "Mix target already exists")
    pending.rename(target)
    checksum = digest(target)
    result = dict(id=name,file=target.name,source_sha256=checksum,kind=data["kind"],
                  provenance=provenance,annotation=annotation,truth=truth)
    write_json(output/"mix-receipt.json",dict(schema=STEM_SCHEMA,manifest_sha256=manifest_sha,
        source_kind_declared=data["kind"],source_files=sources,rate=rate,frames=frames,
        peak_pcm16=peak,total_gain_permille=sum(gains),source_sha256=checksum,
        program_groups=[dict(drum=drum,program=program) for drum,program in sorted(groups)],
        resampled=False,normalised=False,labels_generated=False,real_recordings_accepted=False))
    write_json(output/"corpus.json",dict(schema=SCHEMA,cases=[result]))
    read_manifest(output/"corpus.json",long)
    print("M1_DETTATO_LOCAL_STEM_MIX",name,len(stems),"stems",len(truth),"annotated notes")


def import_urmp(piece, output):
    """Stage an already obtained URMP performance, never download data.

    Official Notes files are onset seconds / frequency Hz / duration seconds.
    Only distinct, unambiguous GM families are admitted; same-instrument
    source identity and saxophone subtype need a separate annotation schema.
    Original 48 kHz PCM24 mono mixture is converted to PCM16 by retaining
    the upper 16 bits, without resampling or gain changes.
    """
    require(piece.is_dir() and not piece.is_symlink(), "Expected an extracted local URMP piece")
    require(not output.exists() and not output.is_symlink(), "Use a new import directory")
    parts = piece.name.split("_")
    require(len(parts) in (4,5,6,7) and re.fullmatch(r"(0[1-9]|[1-3][0-9]|4[0-4])",parts[0])
            and re.fullmatch(r"[A-Za-z0-9]+",parts[1]), "Invalid URMP piece directory name")
    codes = parts[2:]
    require(all(code in URMP_PROGRAMS for code in codes)
            and len({URMP_PROGRAMS[code] for code in codes})==len(codes),
            "Use distinct documented GM instruments (no ambiguous sax or same-program tracks)")
    mix = piece/("AuMix_"+piece.name+".wav")
    require(mix.is_file() and not mix.is_symlink()
            and 44 <= mix.stat().st_size <= 128*48000*3+1024*1024,
            "Missing or oversized URMP mixture")
    mix_hash = digest(mix)
    with wave.open(str(mix),"rb") as reader:
        geometry = (reader.getnchannels(),reader.getsampwidth(),reader.getframerate(),
                    reader.getnframes(),reader.getcomptype())
    channels,width,rate,frames,compression = geometry
    require((channels,width,rate,compression)==(1,3,48000,"NONE")
            and 16*rate<frames<=128*rate, "Use an original 16–128 s URMP PCM24 mono mix")
    duration = frames/rate
    truth, sources = [], []
    for i,code in enumerate(codes,1):
        path = piece/(f"Notes_{i}_{code}_{parts[0]}_{parts[1]}.txt")
        require(path.is_file() and not path.is_symlink()
                and 0<path.stat().st_size<=2*1024*1024, "Missing URMP note annotations")
        checksum = digest(path)
        rows = []
        previous = -1.
        for line in path.read_text(encoding="ascii").splitlines():
            if not line.strip():
                continue
            fields = line.split()
            require(len(fields)==3, "Expected URMP onset / Hz / duration")
            on,hz,length = map(float,fields)
            require(all(math.isfinite(v) for v in (on,hz,length))
                    and on>=previous and hz>0 and length>0 and 0<=on<on+length<=duration,
                    "Invalid URMP annotation on source clock")
            pitch = round(69+12*math.log2(hz/440.))
            require(0<=pitch<=127, "URMP pitch outside MIDI range")
            previous = on
            rows.append(dict(on=on,off=on+length,pitch=pitch,program=URMP_PROGRAMS[code],
                             drum=False,velocity=64))
        require(rows and digest(path)==checksum, "Empty or changed URMP annotation")
        truth.extend(rows)
        sources.append(dict(file=path.name,sha256=checksum,program=URMP_PROGRAMS[code],notes=len(rows)))
    valid_truth(truth,duration)
    truth.sort(key=lambda n:(n["on"],n["program"],n["pitch"],n["off"]))
    name = "urmp-"+parts[0]+"-"+parts[1].lower()
    require(re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}",name), "URMP case ID too long")
    output.mkdir()
    pending = output/(name+".pending.wav")
    target = output/(name+".wav")
    with wave.open(str(mix),"rb") as reader, pending.open("xb") as stream:
        require((reader.getnchannels(),reader.getsampwidth(),reader.getframerate(),
                 reader.getnframes(),reader.getcomptype())==geometry,"URMP mix geometry changed")
        with wave.open(stream,"wb") as writer:
            writer.setparams((1,2,rate,0,"NONE","not compressed"))
            left = frames
            while left:
                count = min(left,8192)
                raw = reader.readframes(count)
                require(len(raw)==3*count, "Truncated URMP mix")
                pcm = bytearray(2*count)
                pcm[0::2],pcm[1::2] = raw[1::3],raw[2::3]
                writer.writeframesraw(pcm)
                left -= count
    require(digest(mix)==mix_hash and all(digest(piece/row["file"])==row["sha256"] for row in sources),
            "URMP source changed while staging")
    require(wav_geometry(pending,True)[1:]==(rate,duration), "URMP source clock changed")
    pending.rename(target)
    checksum = digest(target)
    case = dict(id=name,file=target.name,source_sha256=checksum,kind="recorded",
                provenance="URMP: "+piece.name+"; "+URMP_SOURCE,
                annotation="Original per-track Notes: onset/Hz/duration; nearest MIDI pitch; velocity not annotated",
                velocity_truth="not-annotated",dataset="urmp",truth=truth)
    write_json(output/"urmp-receipt.json",dict(schema=URMP_SCHEMA,source=URMP_SOURCE,
        mixture=dict(file=mix.name,sha256=mix_hash),annotations=sources,
        rate=rate,frames=frames,source_sha256=checksum,conversion="pcm24-upper-16-bits",
        resampled=False,normalised=False,velocity_truth="not-annotated",
        velocity_placeholder=64,training_exposure="known-dataset-overlap",
        heldout_confirmed=False,real_recordings_accepted=False))
    write_json(output/"corpus.json",dict(schema=SCHEMA,cases=[case]))
    read_manifest(output/"corpus.json",True)
    print("M1_DETTATO_URMP_IMPORTED",name,len(codes),"instrument groups",len(truth),"annotated notes")


@contextmanager
def musicnet_audio(path):
    """Read the original clock; float WAV uses the existing soundfile dependency."""
    try:
        reader = wave.open(str(path),"rb")
    except wave.Error:
        reader = None
    if reader is not None:
        with reader:
            channels,width,rate,frames,compression,_ = reader.getparams()
            require(rate==44100 and channels in (1,2) and width in (2,3,4)
                    and compression=="NONE", "Invalid MusicNet PCM geometry")
            def read(first,count):
                reader.setpos(first)
                raw = reader.readframes(count)
                require(len(raw)==count*channels*width, "Truncated MusicNet PCM")
                if width==2:
                    return raw
                out = bytearray(count*channels*2)
                out[0::2],out[1::2] = raw[width-2::width],raw[width-1::width]
                return bytes(out)
            yield channels,frames,"pcm-upper-16-bits" if width>2 else "pcm16-exact",read
    else:
        try:
            import soundfile as sf
            import numpy as np
        except ImportError as exc:
            raise ValueError("Float WAV requires the existing soundfile and numpy evaluation dependencies") from exc
        with sf.SoundFile(str(path)) as reader:
            channels,frames = reader.channels,reader.frames
            require(reader.format=="WAV" and reader.subtype in ("FLOAT","DOUBLE")
                    and reader.samplerate==44100 and channels in (1,2), "Invalid MusicNet float WAV")
            def read(first,count):
                reader.seek(first)
                values = reader.read(count,dtype="float64",always_2d=True)
                require(values.shape==(count,channels) and np.isfinite(values).all()
                        and np.max(np.abs(values),initial=0.)<=1.,
                        "Truncated, nonfinite or out-of-range MusicNet float PCM")
                return np.clip(np.rint(values*32768),-32768,32767).astype("<i2").tobytes()
            yield channels,frames,"float-to-pcm16-nearest-even",read


def musicnet_source(root, track):
    require(root.is_dir() and not root.is_symlink(),"Use a local MusicNet root")
    require(isinstance(track,str) and re.fullmatch(r"[0-9]{4}",track), "Invalid MusicNet track ID")
    audio = root/"test_data"/(track+".wav")
    labels = root/"test_labels"/(track+".csv")
    for path in (audio,labels):
        require(path.is_file() and not path.is_symlink() and not path.parent.is_symlink(),
                "Expected original MusicNet test WAV/CSV pair")
    require(44<=audio.stat().st_size<=MAX_LONG_SECONDS*44100*8+1024*1024
            and 0<labels.stat().st_size<=32*1024*1024,"MusicNet source size outside bounds")
    return audio,labels


def musicnet_notes(labels,total):
    with labels.open("r",encoding="utf-8-sig",newline="") as stream:
        rows = csv.reader(stream)
        require(next(rows,None)==["start_time","end_time","instrument","note",
                                 "start_beat","end_beat","note_value"], "Unexpected MusicNet CSV schema")
        for i,row in enumerate(rows):
            require(i<200000 and len(row)==7 and all(re.fullmatch(r"[0-9]+",v) for v in row[:4]),
                    "Invalid MusicNet note row")
            on,off,program,pitch = map(int,row[:4])
            require(0<=on<off<=total and 1<=program<=128 and 0<=pitch<=127,
                    "MusicNet note outside source or GM range")
            yield on,off,program-1,pitch


def clean_excerpt_windows(events,total,target_frames=48*44100,limit=8):
    """Deterministic, bounded annotation-only planning; no recognition scores.

    Merge strictly overlapping note intervals so cut points never bisect a
    note. Equal endpoints remain safe. Greedy nonoverlapping windows target
    the requested duration; not an exhaustive search for every legal slice.
    """
    require(type(total) is int and 0<total<=MAX_LONG_SECONDS*44100
            and type(target_frames) is int and 16*44100<target_frames<=128*44100
            and type(limit) is int and 1<=limit<=MAX_CASES,"Invalid excerpt planning bounds")
    require(len(events)<=200000,"Too many MusicNet notes")
    components = []
    for on,off,program,pitch in sorted(events):
        require(0<=on<off<=total and 0<=program<=127 and 0<=pitch<=127,"Invalid planned note")
        if components and on<components[-1][1]:
            group = components[-1]
            group[1] = max(group[1],off)
            group[2][program] += 1
            group[3] += 1
        else:
            components.append([on,off,Counter({program:1}),1])
    ends = [g[1] for g in components]
    windows = []
    i = 0
    while i<len(components) and len(windows)<limit:
        start = components[i][0]
        lo = bisect_right(ends,start+16*44100,i)
        hi = bisect_right(ends,start+128*44100,lo)
        if lo==hi:
            i += 1
            continue
        at = bisect_left(ends,start+target_frames,lo,hi)
        options = [j for j in (at-1,at) if lo<=j<hi]
        j = min(options,key=lambda k:(abs(ends[k]-start-target_frames),ends[k]))
        counts = Counter()
        for group in components[i:j+1]:
            counts.update(group[2])
        notes = sum(counts.values())
        if len(counts)>=2 and notes<=MAX_NOTES:
            windows.append(dict(first_frame=start,last_frame=ends[j],
                                seconds=(ends[j]-start)/44100,notes=notes,
                                program_counts=[dict(program=k,notes=v)
                                                for k,v in sorted(counts.items())]))
        # Bound the work by advancing beyond the inspected interval,
        # even if it contained only one instrument.
        i = j+1
    return windows


def plan_musicnet(root,output,track,target_seconds=48,limit=8):
    audio,labels = musicnet_source(root,track)
    require(not output.exists() and not output.is_symlink(),"Use new plan directory")
    require(type(target_seconds) is int and 17<=target_seconds<=128,"Target seconds outside bounds")
    audio_hash,labels_hash = digest(audio),digest(labels)
    with musicnet_audio(audio) as (_,total,conversion,_):
        events = list(musicnet_notes(labels,total))
    windows = clean_excerpt_windows(events,total,target_seconds*44100,limit)
    require(digest(audio)==audio_hash and digest(labels)==labels_hash,
            "MusicNet source changed while planning")
    output.mkdir()
    write_json(output/"musicnet-plan.json",dict(schema="pianino-dettato-musicnet-plan-v1",
        track=track,mixture_sha256=audio_hash,annotations_sha256=labels_hash,source_frames=total,
        rate=44100,conversion=conversion,target_seconds=target_seconds,
        windows=windows,selection="annotation-only-greedy-nonoverlapping",
        exhaustive=False,heldout_confirmed=False,real_recordings_accepted=False))
    print("M1_DETTATO_MUSICNET_PLAN",track,len(windows),"clean annotated windows")


def import_musicnet(root, output, track, first, last):
    """Import an authorized original MusicNet test pair without guessing labels.

    Start/end are exact 44.1 kHz source samples. Refuse cut-through notes,
    keep the source clock, use one-based MusicNet GM -> zero-based MIDI.
    No source downloads, network, gain adjustment, or fabricated velocities.
    """
    require(not output.exists() and not output.is_symlink(),"Use new output")
    audio,labels = musicnet_source(root,track)
    audio_hash,labels_hash = digest(audio),digest(labels)
    with musicnet_audio(audio) as (channels,total,conversion,read):
        require(type(first) is int and type(last) is int and 0<=first<last<=total<=MAX_LONG_SECONDS*44100
                and 16*44100<last-first<=128*44100, "Use an exact 16–128 s MusicNet sample interval")
        truth = []
        for on,off,program,pitch in musicnet_notes(labels,total):
            if off<=first or on>=last:
                continue
            require(on>=first and off<=last, "Excerpt cuts an annotated note; choose clean endpoints")
            truth.append(dict(on=(on-first)/44100,off=(off-first)/44100,pitch=pitch,
                              program=program,drum=False,velocity=64))
        require(len({n["program"] for n in truth})>=2,"Choose an excerpt with multiple annotated GM programs")
        valid_truth(truth,(last-first)/44100)
        truth.sort(key=lambda n:(n["on"],n["program"],n["pitch"],n["off"]))
        name = f"musicnet-{track}-{first}-{last}"
        output.mkdir()
        pending = output/(name+".pending.wav")
        target = output/(name+".wav")
        with pending.open("xb") as stream, wave.open(stream,"wb") as writer:
            writer.setparams((channels,2,44100,0,"NONE","not compressed"))
            for pos in range(first,last,8192):
                writer.writeframesraw(read(pos,min(8192,last-pos)))
    require(digest(audio)==audio_hash and digest(labels)==labels_hash,
            "MusicNet source changed while staging")
    require(wav_geometry(pending,True)[1:]==(44100,(last-first)/44100),"MusicNet excerpt clock changed")
    pending.rename(target)
    checksum = digest(target)
    case = dict(id=name,file=target.name,source_sha256=checksum,kind="recorded",
                provenance=f"MusicNet test pair {track}; {MUSICNET_SOURCE}; frames {first}:{last}",
                annotation="Original aligned CSV sample indices; GM 1-based to 0-based; velocity unavailable",
                velocity_truth="not-annotated",dataset="musicnet",truth=truth)
    write_json(output/"musicnet-receipt.json",dict(schema=MUSICNET_SCHEMA,source=MUSICNET_SOURCE,
        track=track,mixture_sha256=audio_hash,annotations_sha256=labels_hash,
        source_frames=total,first=first,last=last,rate=44100,source_sha256=checksum,
        conversion=conversion,resampled=False,normalised=False,clipped_notes=False,
        velocity_placeholder=64,training_exposure="unverified",heldout_confirmed=False,
        real_recordings_accepted=False))
    write_json(output/"corpus.json",dict(schema=SCHEMA,cases=[case]))
    read_manifest(output/"corpus.json",True)
    print("M1_DETTATO_MUSICNET_IMPORTED",name,len(truth),"annotated notes")


def self_test():
    from dettato_eval import fixture, note
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        wav = root / "recording.wav"
        truth = [note(.1, .4, 60)]
        fixture(wav, 16000, 1., truth)
        case = dict(id="test-clip", file=wav.name, source_sha256=digest(wav),
                    kind="sampled-render", provenance="test fixture, not a recording",
                    annotation="generated complete truth", truth=truth)
        manifest = root / "corpus.json"
        def set_case(value):
            manifest.write_text(json.dumps(dict(schema=SCHEMA, cases=[value])), encoding="utf-8")
        set_case(case)
        prepared = read_manifest(manifest)
        work = root / "work"
        work.mkdir()
        (work / "evidence").mkdir()
        stage_corpus(work, prepared)
        row = read_json(work / "evidence" / "corpus.json")[0]
        assert row["kind"] == "sampled-render" and row["rate"] == 16000 and row["seconds"] == 1.
        assert digest(work / "corpus" / row["file"]) == case["source_sha256"]
        for bad in (dict(case, source_sha256="0" * 64), dict(case, file="../recording.wav"),
                    dict(case, truth=[note(.2, 1.1, 60)]), dict(case, kind="unknown"),
                    dict(case, truth=[dict(truth[0], drum="false")])):
            set_case(bad)
            try:
                read_manifest(manifest)
            except ValueError:
                pass
            else:
                raise AssertionError("Invalid corpus accepted")
        set_case(case)
        before = wav.read_bytes()
        try:
            stage_corpus(work, prepared)
        except FileExistsError:
            pass
        else:
            raise AssertionError("Existing corpus overwritten")
        assert wav.read_bytes() == before
        # A long input is rejected by the old path, not silently clipped.
        long_wav = root / "long.wav"
        long_truth = [note(15.7,16.4,60)]
        fixture(long_wav, 8000, 17., long_truth)
        set_case(dict(case,file=long_wav.name,source_sha256=digest(long_wav),truth=long_truth))
        try:
            read_manifest(manifest)
        except ValueError:
            pass
        else:
            raise AssertionError("Long WAV accepted by short-context staging")
        long_prepared = read_manifest(manifest, True)
        long_work = root / "long-work"
        long_work.mkdir()
        (long_work / "evidence").mkdir()
        stage_corpus(long_work,long_prepared,True)
        assert read_json(long_work / "evidence" / "corpus.json")[0]["seconds"] == 17.
        set_case(case)
        try:
            read_manifest(manifest,True)
        except ValueError:
            pass
        else:
            raise AssertionError("Short WAV accepted by full-composition staging")
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        def stem(name,samples,program):
            path = root/(name+".wav")
            with wave.open(str(path),"wb") as w:
                w.setparams((1,2,8000,0,"NONE","not compressed"))
                w.writeframes(struct.pack("<"+"h"*len(samples),*samples))
            return dict(file=path.name,source_sha256=digest(path),gain_permille=500,
                        truth=[note(.1,.4,60+program%12,program=program)])
        a = stem("a",[1,-1,3,-3]*2000,0)
        b = stem("b",[0,0,2,-2]*2000,71)
        data = dict(schema=STEM_SCHEMA,id="mix-test",kind="sampled-render",
                    provenance="synthetic unit fixture",annotation="independent unit annotation",
                    stems=[a,b])
        manifest = root/"stems.json"
        def save(obj):
            manifest.write_text(json.dumps(obj),encoding="utf-8")
        save(data)
        output = root/"mix"
        mix_stems(manifest,output)
        with wave.open(str(output/"mix-test.wav"),"rb") as w:
            assert struct.unpack("<4h",w.readframes(4))==(0,0,2,-2)
        row = read_manifest(output/"corpus.json")[0][2]
        assert row["seconds"]==1. and {n["program"] for n in row["truth"]}=={0,71}
        for bad in (dict(data,stems=[a,dict(b,gain_permille=501)]),
                    dict(data,stems=[a,dict(b,source_sha256="0"*64)]),
                    dict(data,stems=[a,dict(b,truth=[note(.1,.4,60)])]),
                    dict(data,stems=[a,dict(b,file="../b.wav")]),
                    dict(data,stems=[a,a])):
            save(bad)
            try:
                mix_stems(manifest,root/"bad")
            except ValueError:
                pass
            else:
                raise AssertionError("Invalid stem mix accepted")
            assert not (root/"bad"/"corpus.json").exists()
        save(data)
        try:
            mix_stems(manifest,output)
        except ValueError:
            pass
        else:
            raise AssertionError("Existing mix overwritten")
        assert digest(root/a["file"])==a["source_sha256"]
        assert digest(root/b["file"])==b["source_sha256"]
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        piece = root/"01_Jupiter_vn_vc"
        piece.mkdir()
        mix = piece/"AuMix_01_Jupiter_vn_vc.wav"
        pcm = bytes.fromhex("000080 ffffff 000000 ffff7f")
        with wave.open(str(mix),"wb") as w:
            w.setparams((1,3,48000,0,"NONE","not compressed"))
            w.writeframes(pcm*(17*48000//4))
        a = piece/"Notes_1_vn_01_Jupiter.txt"
        b = piece/"Notes_2_vc_01_Jupiter.txt"
        a.write_text("0.5 440 0.25\\n15.8 440 0.5\\n".replace("\\n","\n"),encoding="ascii")
        b.write_text("1 220 0.25\n16.2 220 0.3\n",encoding="ascii")
        output = root/"urmp"
        import_urmp(piece,output)
        row = read_manifest(output/"corpus.json",True)[0][2]
        assert row["seconds"]==17 and row["velocity_truth"]=="not-annotated"
        assert {n["program"] for n in row["truth"]}=={40,42}
        assert {n["pitch"] for n in row["truth"]}=={57,69}
        assert len(row["truth"])==4
        with wave.open(str(output/row["file"]),"rb") as reader:
            assert struct.unpack("<4h",reader.readframes(4))==(-32768,-1,0,32767)
        receipt = read_json(output/"urmp-receipt.json")
        assert receipt["mixture"]["sha256"]==digest(mix)
        assert not receipt["real_recordings_accepted"]
        for invalid in ("1 0 0.2\n","1 440 50\n","1 440\n","1 440 0.2\n0 440 0.2\n"):
            b.write_text(invalid,encoding="ascii")
            try:
                import_urmp(piece,root/"invalid")
            except ValueError:
                pass
            else:
                raise AssertionError("Invalid URMP annotation accepted")
            assert not (root/"invalid"/"corpus.json").exists()
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        (root/"test_data").mkdir()
        (root/"test_labels").mkdir()
        audio = root/"test_data"/"1234.wav"
        labels = root/"test_labels"/"1234.csv"
        with wave.open(str(audio),"wb") as w:
            w.setparams((1,2,44100,0,"NONE","not compressed"))
            w.writeframes(bytes.fromhex("0180")*(19*44100))
        header = "start_time,end_time,instrument,note,start_beat,end_beat,note_value\n"
        body = "100,1000,1,60,0,1,Quarter\n44100,88200,1,60,1,1,Quarter\n706000,720000,41,69,2,1,Quarter\n"
        labels.write_text(header+body,encoding="ascii")
        output = root/"musicnet"
        import_musicnet(root,output,"1234",44100,18*44100)
        row = read_manifest(output/"corpus.json",True)[0][2]
        assert row["seconds"]==17. and row["dataset"]=="musicnet"
        assert row["training_exposure"]=="unverified" and row["velocity_truth"]=="not-annotated"
        assert [n["program"] for n in row["truth"]]==[0,40] and row["truth"][0]["on"]==0.
        with wave.open(str(output/row["file"]),"rb") as r:
            assert r.getnframes()==17*44100 and r.readframes(1)==bytes.fromhex("0180")
        plan_musicnet(root,root/"plan","1234",17,2)
        plan = read_json(root/"plan"/"musicnet-plan.json")
        assert len(plan["windows"])==1 and not plan["heldout_confirmed"]
        selected = plan["windows"][0]
        import_musicnet(root,root/"planned","1234",selected["first_frame"],selected["last_frame"])
        assert len(read_manifest(root/"planned"/"corpus.json",True)[0][2]["truth"])==selected["notes"]
        s = 44100
        events = [(0,18*s,0,60),(17*s,20*s,40,64),(20*s,22*s,0,67),
                  (40*s,42*s,40,70),(42*s,64*s,0,65)]
        choices = clean_excerpt_windows(events,64*s,20*s,3)
        assert choices and all(not (on<w["first_frame"]<off or on<w["last_frame"]<off)
                               for w in choices for on,off,_,_ in events)
        assert not clean_excerpt_windows([(0,129*s,0,60),(1,130*s,40,65)],130*s)
        for bad in (body+"43000,45000,41,64,0,1,Quarter\n",
                    body.replace("41,69","0,69"),body.replace("720000","9999999")):
            labels.write_text(header+bad,encoding="ascii")
            try:
                import_musicnet(root,root/"bad","1234",44100,18*44100)
            except ValueError:
                pass
            else:
                raise AssertionError("Invalid MusicNet source accepted")
            assert not (root/"bad").exists()
    print("M1_DETTATO_LOCAL_CORPUS_SELF_TEST_PASS")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("self-test", "prepare", "mix-stems", "import-urmp", "import-musicnet", "plan-musicnet"))
    p.add_argument("--target-seconds",type=int,default=48)
    p.add_argument("--max-windows",type=int,default=8)
    p.add_argument("--track")
    p.add_argument("--first-frame",type=int)
    p.add_argument("--last-frame",type=int)
    p.add_argument("--piece", type=Path, help="Extracted local URMP piece directory")
    p.add_argument("--work", type=Path)
    p.add_argument("--models", type=Path)
    p.add_argument("--manifest", type=Path)
    p.add_argument("--long", action="store_true")
    a = p.parse_args()
    if a.action == "self-test":
        self_test()
    elif a.action == "plan-musicnet":
        require(a.work is not None and a.piece is not None and a.track is not None
                and a.models is None and a.manifest is None
                and a.first_frame is None and a.last_frame is None,
                "Specify local MusicNet --piece, --track and new --work")
        plan_musicnet(a.piece.absolute(),a.work.absolute(),a.track,a.target_seconds,a.max_windows)
    elif a.action == "import-musicnet":
        require(a.work is not None and a.piece is not None and a.track is not None
                and a.first_frame is not None and a.last_frame is not None
                and a.models is None and a.manifest is None,
                "Specify --piece (MusicNet root), --track, --first-frame, --last-frame and new --work")
        import_musicnet(a.piece.absolute(),a.work.absolute(),a.track,a.first_frame,a.last_frame)
    elif a.action == "import-urmp":
        require(a.work is not None and a.piece is not None
                and a.models is None and a.manifest is None,
                "Specify --piece and a new --work")
        import_urmp(a.piece.absolute(),a.work.absolute())
    elif a.action == "mix-stems":
        require(a.work is not None and a.manifest is not None and a.models is None,
                "Specify --manifest and a new --work, not --models")
        mix_stems(a.manifest.absolute(),a.work.absolute(),a.long)
    else:
        require(all(x is not None for x in (a.work, a.models, a.manifest)), "Specify all three paths")
        prepare(a.work.absolute(), a.models.absolute(), a.manifest.absolute(), a.long)


if __name__ == "__main__":
    main()
