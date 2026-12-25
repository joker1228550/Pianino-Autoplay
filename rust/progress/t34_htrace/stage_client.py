"""Source-bound diagnostic annotation of the existing managed UIA calls."""
import hashlib
from pathlib import Path
import queue
import subprocess
import threading
import time

from binding import require

INPUTS = {
    "accessibility_client.cs": "e534ee57cef65d231af655cd86ef10762e759e5310c25ca56abc7f1bed9581fe",
    "accessibility_client.ps1": "bf97699eeb744094b7963d4d4ca96df575c376122c6d7cbb1c9b6f1a320d42d8",
}
STACK_LIMIT_CHARS = 4096
STAGES = ("find", "operation", "pattern", "invoke")


def render_sources(baseline):
    """Preserve every UIA call; annotate only the currently thrown exception."""
    originals = {}
    for name, digest in INPUTS.items():
        path = Path(baseline) / name
        require(path.is_file() and not path.is_symlink(), "stage client source is missing or linked")
        raw = path.read_bytes()
        require(hashlib.sha256(raw).hexdigest() == digest, "stage client source differs: " + name)
        originals[name] = raw.decode("utf-8")

    cs = originals["accessibility_client.cs"]
    marker = "    public static object Action(string operation, string id, string text, double number)\n"
    require(cs.count(marker) == 1 and cs.endswith("    }\n}\n"), "managed Action source shape differs")
    start = cs.index(marker)
    action = cs[start:-2]
    header, body = action.split("    {\n", 1)
    require(body.endswith("    }\n"), "managed Action body shape differs")
    body = body[:-6]
    find = "        AutomationElement element = Find(id);\n"
    invoke = '            case "invoke": ((InvokePattern)element.GetCurrentPattern(InvokePattern.Pattern)).Invoke(); break;\n'
    require(body.count(find) == body.count(invoke) == 1, "managed Action call shape differs")
    body = body.replace(find, find + '        actionStage = "operation";\n')
    body = body.replace(invoke,
        '            case "invoke":\n'
        '                actionStage = "pattern";\n'
        '                InvokePattern pattern = (InvokePattern)element.GetCurrentPattern(InvokePattern.Pattern);\n'
        '                actionStage = "invoke";\n'
        '                pattern.Invoke();\n'
        '                break;\n')
    body = "".join("    " + line if line.strip() else line for line in body.splitlines(keepends=True))
    annotated = (header + '    {\n        string actionStage = "find";\n        try\n        {\n'
                 + body + '        }\n        catch (Exception error)\n        {\n'
                 '            error.Data["pianino_uia_action_stage"] = actionStage;\n'
                 '            throw;\n        }\n    }\n')
    generated_cs = cs[:start] + annotated + "}\n"

    ps = originals["accessibility_client.ps1"]
    cause = "            while ($null -ne $cause.InnerException) { $cause = $cause.InnerException }\n"
    require(ps.count(cause) == 1, "managed exception unwrap shape differs")
    ps = ps.replace(cause,
        "            $actionStage = $null\n"
        "            while ($true) {\n"
        "                if ($cause.Data.Contains('pianino_uia_action_stage')) {\n"
        "                    $actionStage = [string]$cause.Data['pianino_uia_action_stage']\n"
        "                }\n"
        "                if ($null -eq $cause.InnerException) { break }\n"
        "                $cause = $cause.InnerException\n"
        "            }\n")
    selection = "            if ($cause.Data.Contains('pianino_uia_selection')) {\n"
    require(ps.count(selection) == 1, "managed exception response shape differs")
    ps = ps.replace(selection,
        "            if ($null -ne $actionStage) { $response.action_stage = $actionStage }\n"
        "            $originalStack = [string]$cause.StackTrace\n"
        "            $response.exception_stack_chars = $originalStack.Length\n"
        f"            $response.exception_stack_truncated = $originalStack.Length -gt {STACK_LIMIT_CHARS}\n"
        f"            $response.exception_stack = $originalStack.Substring(0, [Math]::Min($originalStack.Length, {STACK_LIMIT_CHARS}))\n"
        + selection)
    return {"accessibility_client.cs": generated_cs.encode("utf-8"),
            "accessibility_client.ps1": ps.encode("utf-8")}


def source_receipt(generated):
    return {"schema": "pianino.t34-uia-stage-source.v1", "folder": "stage-client-source",
            "inputs": INPUTS.copy(), "generated": {
                name: {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
                for name, raw in generated.items()},
            "stages": list(STAGES), "stack_limit_chars": STACK_LIMIT_CHARS,
            "additional_uia_reads": 0, "action_retries": 0}


def prepare_generated(baseline, output):
    generated = render_sources(baseline)
    folder = Path(output) / "stage-client-source"
    folder.mkdir()
    for name, raw in generated.items():
        (folder / name).write_bytes(raw)
    return folder / "accessibility_client.ps1", source_receipt(generated)


def client_class(base, baseline):
    class StageClient(base):
        def __init__(self, output, evidence, *, startup_timeout=12, command_limit=256):
            # Only launch-path selection differs from the original transport
            # constructor. _read, call, finish, cleanup and request limits are
            # inherited from the SHA-bound baseline Client unchanged.
            require(type(startup_timeout) is int and 1 <= startup_timeout <= 60,
                    "UIA bootstrap timeout must be bounded")
            require(type(command_limit) is int and command_limit in self.supported_limits,
                    "UIA command budget must be explicit and bounded")
            script, evidence["stage_client"] = prepare_generated(baseline, output)
            self.command_limit = command_limit
            self.evidence = evidence
            self.path = Path(output) / "accessibility-client-transcript.jsonl"
            self.log = self.path.open("xb")
            self.errors = (Path(output) / "accessibility-client-stderr.txt").open("xb")
            self.lines = queue.Queue(maxsize=2)
            self.process = None
            started = time.monotonic()
            startup = dict(phase="client-bootstrap", timeout_ms=startup_timeout * 1000,
                           startup_ms=0, pid=None, exit_code=None, ready=False)
            self.evidence["client_startup"] = startup
            try:
                self.process = subprocess.Popen(
                    ["powershell.exe", "-NoLogo", "-NoProfile", "-NonInteractive", "-Mta",
                     "-File", str(script), "-MaxCommands", str(command_limit)],
                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.errors)
                startup["pid"] = self.process.pid
                self.reader = threading.Thread(target=self._read, daemon=True)
                self.reader.start()
                remaining = max(0, started + startup_timeout - time.monotonic())
                ready = self.receive(timeout=remaining, phase="client bootstrap")
                startup["startup_ms"] = int((time.monotonic() - started) * 1000)
                startup["exit_code"] = self.process.poll()
                require(startup["startup_ms"] <= startup["timeout_ms"], "UIA bootstrap exceeded its deadline")
                require(ready == self.ready_message, "real MTA UIA client did not initialize")
                self.evidence["client"] = ready
                startup["ready"] = True
            except BaseException as error:
                startup["startup_ms"] = int((time.monotonic() - started) * 1000)
                startup["exit_code"] = self.process.poll() if self.process is not None else None
                startup["error"] = f"{type(error).__name__}: {error}"
                self.cleanup()
                raw = Path(self.errors.name).read_bytes()
                startup["stderr"] = dict(file=Path(self.errors.name).name, bytes=len(raw),
                                           sha256=hashlib.sha256(raw).hexdigest())
                raise

        def receive(self, *args, **kwargs):
            response = super().receive(*args, **kwargs)
            self.last_response = response
            return response

    return StageClient
