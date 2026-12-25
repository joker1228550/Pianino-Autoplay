"""Owned IPC helper: one actual unnamed Event, no Studio or user file access."""
import ctypes as C
from ctypes import wintypes as W
import json
import os
import sys


def main():
    if os.name != "nt":
        raise SystemExit("Windows helper only")
    kernel = C.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateEventW
    create.argtypes = [C.c_void_p, W.BOOL, W.BOOL, W.LPCWSTR]
    create.restype = W.HANDLE
    close = kernel.CloseHandle
    close.argtypes = [W.HANDLE]
    close.restype = W.BOOL
    handle = None

    def reply(value):
        print(json.dumps(value, sort_keys=True), flush=True)

    reply({"ready": True, "pid": os.getpid(), "schema": "pianino.htrace-helper.v1"})
    try:
        for ordinal in range(1, 17):
            raw = sys.stdin.buffer.readline(4097)
            if not raw or len(raw) > 4096 or not raw.endswith(b"\n"):
                raise ValueError("bounded helper command unavailable")
            request = json.loads(raw)
            op = request.get("op")
            if set(request) != {"op"}:
                raise ValueError("invalid helper command")
            if op == "open" and handle is None:
                handle = create(None, False, False, None)
                if not handle:
                    raise OSError(C.get_last_error(), "CreateEventW failed")
                reply({"ok": True, "ordinal": ordinal, "handle": int(handle)})
            elif op == "close" and handle is not None:
                if not close(handle):
                    raise OSError(C.get_last_error(), "CloseHandle failed")
                handle = None
                reply({"ok": True, "ordinal": ordinal})
            elif op == "ping":
                reply({"ok": True, "ordinal": ordinal, "pid": os.getpid()})
            elif op == "quit" and handle is None:
                reply({"ok": True, "ordinal": ordinal})
                return
            else:
                raise ValueError("invalid helper transition")
        raise ValueError("helper command bound")
    finally:
        if handle is not None:
            close(handle)


if __name__ == "__main__":
    main()
