#!/usr/bin/env python3
"""Check the two concrete Windows assembly outputs for the folded-helper fix.

Usage: python check_codegen.py OLD.s NEW.s
This is a compiler-output check, never a native-execution receipt.
"""
from pathlib import Path
import re
import sys


def functions(path):
    lines = Path(path).read_text(encoding="utf-8").splitlines()
    result = {}
    for name in ("retained_allocation", "released_allocation"):
        starts = [index for index, line in enumerate(lines)
                  if re.fullmatch(r"\S*" + name + r"\S*:", line)]
        if len(starts) != 1:
            raise ValueError("expected one actual procedure: " + name)
        begin = starts[0]
        end = next(index for index in range(begin + 1, len(lines))
                   if lines[index].strip() == ".seh_endproc")
        result[name] = "\n".join(lines[begin:end + 1]) + "\n"
    return result


def verify(old_path, new_path):
    old, new = functions(old_path), functions(new_path)
    for name, tag in (("retained_allocation", 11), ("released_allocation", 29)):
        if not re.search(r"jmpq\s+\*__imp_HeapAlloc", old[name]) or "TAG" in old[name]:
            raise ValueError("old output did not reproduce the observed dead-store/tail-call shape")
        call = re.search(r"callq\s+\*__imp_HeapAlloc", new[name])
        store = re.search(r"movl\s+\$" + str(tag) + r",[^\n]*TAG", new[name])
        if not call or not store or call.start() >= store.start():
            raise ValueError("new function lost its actual call or distinct post-allocation store")
        if "retq" not in new[name] or re.search(r"jmpq\s+\*__imp_HeapAlloc", new[name]):
            raise ValueError("new allocating frame was tail-called away")
    return old, new


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("expected OLD.s NEW.s")
    before, after = verify(*sys.argv[1:])
    for label, rows in (("BEFORE", before), ("AFTER", after)):
        print(label)
        for name, body in rows.items():
            print(name)
            print(body)
    print("PASS: both actual calls retain distinct post-allocation stores and returning frames")
    print("native_execution=false")
