"""Observed handle generations; a numeric slot alone never identifies an object."""
from __future__ import annotations

import copy

from allocation_protocol import MAX_EVENTS, U64, integer, require


class Ledger:
    def __init__(self, pid, process_created, owner_tid):
        self.pid = integer(pid, 1, 0xffffffff, "ledger PID")
        self.process_created = integer(process_created, 1, U64, "ledger process generation")
        self.owner_tid = integer(owner_tid, 1, 0xffffffff, "ledger owner TID")
        self.pending = None
        self.events, self.generations = [], []
        self.active = {}
        self.failed = None

    def refuse(self, reason):
        self.failed = reason
        raise ValueError(reason)

    def begin(self, entry, stack=None):
        if self.failed:
            self.refuse("observer already refused: " + self.failed)
        if self.pending is not None:
            self.refuse("concurrent observed calls exceed the single hardware return slot")
        if len(self.events) >= MAX_EVENTS:
            self.refuse("observed call budget exhausted")
        require(entry["pid"] == self.pid, "ledger foreign PID")
        api = entry["api"]
        require(api in ("NtCreateEvent", "NtClose", "NtDuplicateObject"), "ledger unknown API")
        if api == "NtCreateEvent":
            require(entry["tid"] == self.owner_tid and stack is not None
                    and stack["zero_return_terminator_observed"] is True, "owner allocation lacks complete live stack")
        else:
            handle = entry["rcx"] if api == "NtClose" else entry["rdx"]
            require(handle in self.active, "untracked lifecycle call")
            if api == "NtDuplicateObject":
                # Pseudo-current-process handles are unambiguous. A real process
                # handle or cross-process duplicate needs an additional binding.
                require(entry["rcx"] == U64 and entry["r8"] == U64,
                        "duplicate process identity unavailable")
                require(entry["a7"] & ~7 == 0, "unknown duplicate flags")
        row = {"ordinal": len(self.events) + 1, "entry": copy.deepcopy(entry), "stack": copy.deepcopy(stack),
               "return": None, "state": "entered"}
        self.events.append(row)
        self.pending = row
        return row["ordinal"]

    def finish(self, returned):
        require(self.pending is not None and self.failed is None, "return without a live invocation")
        row, entry = self.pending, self.pending["entry"]
        require(all(returned[key] == entry[key] for key in ("pid", "tid", "api"))
                and returned["rsp"] == entry["rsp"] + 8 and returned["rip"] == entry["return_address"],
                "ledger return invocation mismatch")
        row["return"] = copy.deepcopy(returned)
        row["state"] = "returned"
        api = entry["api"]
        if api == "NtCreateEvent" and returned["success"]:
            self.open(returned["handle"], row["ordinal"], None)
        elif api == "NtClose" and returned["success"]:
            self.close(entry["rcx"], row["ordinal"], "NtClose-success")
        elif api == "NtDuplicateObject":
            source = self.active[entry["rdx"]]
            row["source_generation"] = source["generation"]
            # Win32 DuplicateHandle documents CLOSE_SOURCE even on failure.
            # This observer stops at NtDuplicateObject; do not invent a stronger
            # native lifetime guarantee from that wrapper's contract.
            if entry["a7"] & 1 and not returned["success"]:
                self.refuse("failed close-source duplicate leaves native lifetime unproven")
            if entry["a7"] & 1:
                self.close(entry["rdx"], row["ordinal"], "DUPLICATE_CLOSE_SOURCE")
            if returned["success"] and entry["r8"] != 0:
                require(returned["out_read"] is True, "duplicate output handle unavailable")
                self.open(returned["handle"], row["ordinal"], source["generation"])
        self.pending = None

    def open(self, handle, ordinal, alias):
        integer(handle, 1, U64 - 1, "ledger returned handle")
        if handle in self.active:
            self.refuse("active handle slot reused without an observed close")
        row = {"generation": f"{self.pid}:{self.process_created}:{len(self.generations) + 1}",
               "handle": handle, "opened_at": ordinal, "closed_at": None,
               "close_reason": None, "alias_of": alias}
        self.generations.append(row)
        self.active[handle] = row

    def close(self, handle, ordinal, reason):
        require(handle in self.active, "close of an unknown handle generation")
        row = self.active.pop(handle)
        row.update(closed_at=ordinal, close_reason=reason)

    def report(self):
        return copy.deepcopy({"schema": "pianino.t34-allocation-time.ledger.v1", "pid": self.pid,
            "process_creation_filetime": self.process_created, "owner_tid": self.owner_tid,
            "events": self.events, "generations": self.generations,
            "pending_ordinal": None if self.pending is None else self.pending["ordinal"],
            "failure": self.failed, "coverage": "selected-owner-Event-calls-and-observed-target-process-lifecycle",
            "other_thread_generations_proven": False, "external_process_closes_observed": False,
            "kernel_object_identity_proven": False, "allocator_ownership_proven": False,
            "root_cause_proven": False, "strict_T34_accepted": False})

    def complete(self):
        require(self.failed is None and self.pending is None and self.events,
                "incomplete/refused allocation observation")
        return self.report()
