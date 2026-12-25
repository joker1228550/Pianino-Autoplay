"""One unchanged reuse50 workload with exact loaded-module metadata sidecars."""
import argparse
import hashlib
import json
from pathlib import Path
import re

from binding import PRODUCT, RUN, harness_binding, require, retained_binding, sha, source_binding
from capture import make_workload
from controller import Controller, inventory, self_test
from module_identity import NativeModules, collect

MAX_SIDECAR_BYTES = 2 * 1024 * 1024
MAX_CAPTURE_BYTES = 32 * 1024 * 1024


class MetadataController(Controller):
    def __init__(self, cdb, owned, output):
        self.module_entries = []
        self.module_bytes = 0
        super().__init__(cdb, owned, output)

    def verify_paused(self):
        require(not self.running and not self.closed and self.process is not None
                and self.process.poll() is None, "module identity requires the owned stopped debugger")
        self.owned.live()
        require(self.owned.debugged(), "module identity lost the owned debugger attachment")

    def _collect(self, start, phase, seconds=30):
        frame = super()._collect(start, phase, seconds)
        folder = self.output / "module-identities"
        folder.mkdir(exist_ok=True)
        record = {"pid": self.owned.process.pid, "image_sha256": self.owned.image_sha256,
                  "nonce": self.nonce, "frame": {key: frame[key] for key in
                    ("ordinal", "phase", "file", "bytes", "sha256")},
                  "status": "incomplete"}
        try:
            self.verify_paused()
            record["identity"] = collect(NativeModules(self.owned), self.verify_paused)
            self.verify_paused()
            record["status"] = "complete"
        except BaseException as error:
            record.update(status="failed", error=f"{type(error).__name__}: {error}"[:512])
            raise
        finally:
            raw = (json.dumps(record, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
            require(0 < len(raw) <= MAX_SIDECAR_BYTES
                    and self.module_bytes + len(raw) <= MAX_CAPTURE_BYTES, "module sidecar byte bound")
            name = f'{frame["ordinal"]:02d}-{phase}.json'
            with (folder / name).open("xb") as stream:
                stream.write(raw)
            self.module_bytes += len(raw)
            self.module_entries.append({"file": name, "bytes": len(raw),
                "sha256": hashlib.sha256(raw).hexdigest(), "status": record["status"],
                "ordinal": frame["ordinal"], "phase": phase, "frame_sha256": frame["sha256"]})
            self.save_module_index()
        return frame

    def save_module_index(self):
        data = {"schema": "pianino.t34-module-sidecars.v1", "pid": self.owned.process.pid,
                "image_sha256": self.owned.image_sha256, "nonce": self.nonce,
                "detached": self.closed, "entries": self.module_entries,
                "bytes": self.module_bytes, "root_cause_proven": False, "full_T34_accepted": False}
        (self.output / "module-identities/index.json").write_text(
            json.dumps(data, indent=2) + "\n", encoding="utf-8")

    def finish(self):
        super().finish()
        self.save_module_index()


def workload(repo):
    Base = make_workload(repo)

    class ModuleCycles(Base):
        def open_debugger(self):
            return MetadataController(self.cdb, self.debug_target, self.output / "debugger")

    return ModuleCycles


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "retained", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("proof_commit")
    args = parser.parse_args()
    require(re.fullmatch(r"[0-9a-f]{40}", args.proof_commit), "exact proof commit required")
    args.output.mkdir(parents=True, exist_ok=True)
    require(not (args.output / "result.json").exists(), "module diagnostic output already used")
    result = {"schema": "pianino.t34-module-capture.v1", "status": "incomplete",
              "product_commit": PRODUCT, "proof_commit": args.proof_commit,
              "original_strict_run": RUN, "diagnostic_only": True, "strict_gate_unchanged": True,
              "root_cause_proven": False, "full_T34_accepted": False,
              "comparative_performance_accepted": False, "same_vm_match_to_prior_run": False,
              "build_performed": False, "installation_performed": False,
              "requested_transition_delays_ms": {"exit_ms": 0, "ready_ms": 0},
              "symbol_lookup": {"status": "not-requested", "symbols_loaded": False,
                                "download_performed": False, "exact_resolution_claimed": False}}
    code = 1
    try:
        result["source"] = source_binding(args.repo)
        result["retained"] = retained_binding(args.retained)
        result["harness_manifest"] = harness_binding(args.repo)
        result["harness_files"] = {p.name: sha(p) for p in sorted(Path(__file__).parent.glob("*.py"))}
        cdb, result["debugger"] = inventory(args.output)
        if cdb is None:
            result.update(status="unavailable", reason="native x64 CDB is not installed")
            code = 2
        else:
            result["helper"] = self_test(cdb, args.output)
            folder = args.output / "reuse"
            folder.mkdir()
            evidence = workload(args.repo)(args.retained, folder, cdb, "reuse", args.proof_commit,
                                          delays={"exit_ms": 0, "ready_ms": 0}).run()
            result["arm"] = {"file": "reuse/diagnostic-export/htrace-arm.json",
                "sha256": sha(folder / "diagnostic-export/htrace-arm.json"), "status": evidence["trace_status"]}
            index = folder / "diagnostic-export/debugger/module-identities/index.json"
            result["module_index"] = {"file": "reuse/diagnostic-export/debugger/module-identities/index.json",
                                      "sha256": sha(index), "bytes": index.stat().st_size}
            retained_binding(args.retained)
            result["status"] = "complete"
            code = 0
    except BaseException as error:
        result.update(status="failed", error=f"{type(error).__name__}: {error}"[:1024])
    finally:
        (args.output / "result.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: result[key] for key in
          ("status", "product_commit", "proof_commit", "root_cause_proven", "full_T34_accepted")}))
    raise SystemExit(code)


if __name__ == "__main__":
    main()
