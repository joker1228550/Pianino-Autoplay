#!/usr/bin/env python3
"""Independent Windows native-equivalence performance study, not historical admission."""
import argparse
import json
from pathlib import Path

import dettato_lto_recorded as recorded
import dettato_instrument_scope as scope
import dettato_eval as ev


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action",choices=("stage","measure","readback"))
    for k in ("root","work","host","thin-host","host-receipt","evidence"):
        parser.add_argument("--"+k,type=Path)
    a=parser.parse_args()
    if a.action=="stage":
        recorded.stage(a.root,a.work)
    elif a.action=="measure":
        recorded._measure(a.root,a.work,a.host,a.thin_host,a.host_receipt,True)
    else:
        report=recorded._readback(a.evidence,True)
        saved=scope.read_json(a.evidence/"windows-native-lto-result.json",32*1024*1024)
        ev.require(json.dumps(report,sort_keys=True,allow_nan=False)==
                   json.dumps(saved,sort_keys=True,allow_nan=False),"Independent native result differs")
        ev.require(report["exact_historical_midi"] is False
                   and report["real_recording_candidate_qualifies"] is False
                   and report["historical_admission_overridden"] is False,
                   "Windows native evidence may not satisfy historical gate")
        print("WINDOWS_NATIVE_LTO_READBACK_PASS",json.dumps({
            k:report[k] for k in ("windows_native_candidate_qualifies","exact_historical_midi",
                                 "real_recording_candidate_qualifies")}),flush=True)


if __name__=="__main__":
    main()
