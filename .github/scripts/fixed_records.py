"""Run the retained Framework implementation. No application data or network."""
from pathlib import Path
import os
import subprocess
import tempfile

core = Path("Release3187/Overlay/files/Tower Unite Instrument Autoplayer/Core")
notes = (core / "Performance3187.cs").read_text(encoding="utf-8-sig")
store = (core / "PerformanceHistory3187.cs").read_text(encoding="utf-8-sig")
harness = Path(__file__).with_name("FixedRecords.cs")


def section(text, start, end):
    if text.count(start) != 1 or text.count(end) != 1:
        raise ValueError("Reference boundary changed")
    return text[text.index(start):text.index(end)]


# Only compile self-contained definitions. Exclude the UI-facing FromCompleted.
identity = section(store, "internal sealed class PerformanceChartIdentity3187",
                   "internal sealed class PerformanceHistoryEntry3187")
trace = identity.replace("PerformanceChartIdentity3187", "TraceIdentity")
trace = trace.replace("new BinaryWriter(stream,", "new BinaryWriter(Probe.Payload,")
trace = trace.replace("stream.FlushFinalBlock();",
                      "Probe.Payload.WriteTo(stream);stream.FlushFinalBlock();")
entry = section(store, "internal sealed class PerformanceHistoryEntry3187",
                "internal static PerformanceHistoryEntry3187 FromCompleted")
compare = section(store, "private static bool Better(", "internal bool Append(")
pieces = [
    store.split("// Exact chart identity")[0].replace("using System.Web.Script.Serialization;", ""),
    section(notes, "internal enum NoteOwner3187", "internal enum HitGrade3187"),
    section(notes, "internal sealed class PerformanceNote3187", "// Practice uses"),
    section(notes, "internal sealed class PerformanceAssignment3187",
            "internal static class PerformancePlanner3187"),
    identity, trace, entry, "}", "internal static partial class Probe {", compare, "}", "}"
]
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = root / "Reference.cs"
    source.write_text("\n".join(pieces), encoding="utf-8-sig")
    compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    exe = root / "Reference.exe"
    subprocess.run([compiler, "/nologo", "/checked+", "/out:" + str(exe), source, harness], check=True)
    data = subprocess.check_output([exe], timeout=30).decode("ascii").splitlines()
    for line in data:
        print("FIXED_REFERENCE", line)
    frozen = Path("rust/crates/assist/tests/fixed3187.txt").read_text(encoding="ascii")
    if len(data) != 8 or data != frozen.splitlines():
        raise ValueError("FixedLocal.v1 reference bytes or ranking changed")

from fixed_sessions import check_sessions

check_sessions(notes, store, section, compiler)
