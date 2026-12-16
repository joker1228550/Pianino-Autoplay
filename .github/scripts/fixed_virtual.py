"""Build the original key map, identity writer and tempo scaler on prepared voices."""
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

root = Path(sys.argv[1])


def read(name):
    file, = root.rglob(name+".cs")
    return file.read_text(encoding="utf-8-sig")


def part(src, start, end):
    if src.count(start)!=1 or src.count(end)!=1:
        raise ValueError("Source boundary changed: "+start)
    return src[src.index(start):src.index(end)]


def check(ok, why):
    if not ok:
        raise ValueError(why)


keyboard = read("PianoKeyboardLayout")
timeline = read("PerformanceTimeline3187")
notes = read("Performance3187")
history = read("PerformanceHistory3187")
playback = read("KeyboardPlaybackPlan")
check("int id = 0;" in playback and "Id = ++id" in playback, "Voice indexing changed")
# Compile just the original class body in the test namespace.
start = keyboard.index("class PianoKeyboardLayout")
keyboard = keyboard[start:keyboard.rindex("}")].rstrip()
source = [
    "using System; using System.IO; using System.Text; using System.Linq;",
    "using System.Collections.Generic; using System.Threading; using System.Security.Cryptography;",
    "namespace Tower_Unite_Instrument_Autoplayer.Core {",
    "internal static "+keyboard,
    part(notes, "internal enum NoteOwner3187", "internal enum HitGrade3187"),
    part(notes, "internal sealed class PerformanceNote3187", "internal sealed class PerformanceProfile3187"),
    part(notes, "internal sealed class PerformanceAssignment3187", "internal static class PerformancePlanner3187"),
    part(history, "internal sealed class PerformanceChartIdentity3187",
         "internal sealed class PerformanceHistoryEntry3187"),
    part(timeline, "internal static class PerformanceTimeline3187","internal static bool TryPitch("),
    """
    static void Main() {
        foreach(var pair in Keys.OrderBy(p=>p.Key)) {
            var k=pair.Value;
            Console.WriteLine("KEY {0} {1} {2} {3}",pair.Key,k.Virtual,k.Modifier,k.Position);
        }
        foreach(int speed in new[]{100,85,70,50}) {
            var notes = new PerformanceNote3187[4];
            for(int i=0;i<4;++i) {
                int pitch=(i%2==0)?48:60;
                var k=Keys[pitch];
                notes[i]=new PerformanceNote3187(i+1,pitch,k.Virtual,k.Modifier,k.Position,
                                                 i<2?500:1500,100,1,true);
            }
            var scaled=PerformanceTrainingTempo3187.Scale(notes,speed,CancellationToken.None);
            var chart=scaled.Select((n,i)=>new PerformanceAssignment3187(n,
                i%2==0?NoteOwner3187.Program:NoteOwner3187.User)).ToArray();
            Console.WriteLine("CHART {0} {1}",speed,PerformanceChartIdentity3187.Create(chart,1,0).Hash);
        }
    }
    }}
    """
]
# The restored layout uses nameof. Select Visual Studio's Roslyn compiler
# for the same .NET Framework target instead of rewriting the legacy source.
vswhere = Path(os.environ["ProgramFiles(x86)"])/"Microsoft Visual Studio/Installer/vswhere.exe"
install = subprocess.check_output([vswhere, "-latest", "-products", "*", "-requires",
    "Microsoft.Component.MSBuild", "-property", "installationPath", "-utf8"]).decode("utf-8-sig").strip()
compiler = Path(install)/"MSBuild/Current/Bin/Roslyn/csc.exe"
check(bool(install) and compiler.is_file(), "Roslyn required")
with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    path = work/"Virtual.cs"
    path.write_text("\n".join(source),encoding="utf-8-sig")
    exe = work/"Virtual.exe"
    subprocess.run([compiler,"/nologo","/checked+","/out:"+str(exe),path],check=True,timeout=45)
    lines = subprocess.check_output([exe],timeout=20).decode("ascii").splitlines()
check(len(lines)==65,"Expected 61 notes and four charts")
whites = "1234567890QWERTYUIOPASDFGHJKLZXCVBNM"
pos = -1
for pitch,line in enumerate(lines[:61],36):
    shifted = int(pitch%12 in (1,3,6,8,10))
    pos += 1-shifted
    check(line==f"KEY {pitch} {ord(whites[pos])} {shifted} {pos}",line)
for speed,line in zip((100,85,70,50),lines[61:],strict=True):
    domain = b"PianinoStudio.NeonAssist.FixedLocal.v1"
    data = bytes([len(domain)]) + domain + struct.pack("<idi",1,0.0,4)
    for i in range(4):
        pitch,key,position,owner = (60,"T",14,0) if i%2 else (48,"8",7,1)
        start = 500 if i<2 else 1500
        scale = 100.0/speed
        data += struct.pack("<qiiiiddi?",i+1,pitch,ord(key),0,position,start*scale,100*scale,owner,True)
    check(line==f"CHART {speed} {hashlib.sha256(data).hexdigest()}",line)
    print("LEGACY_"+line)
print("VIRTUAL_REFERENCE_PASS 61 mapped notes, 4 prepared chart identities")
