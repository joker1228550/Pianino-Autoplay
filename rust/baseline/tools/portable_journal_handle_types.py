"""Separate passive type-only diagnostic; ordinary and full-owner gates remain."""
import argparse
from pathlib import Path

from portable_journal_handles import HandleSoak, run
from portable_journal_handles_receipt import (
    TYPE_SCHEMA, TYPE_SCOPE, TYPE_PROBE_FILE, TYPE_OBSERVATIONS_FILE, TYPE_READBACK_FILE,
    type_source, verify_types,
)


class PassiveTypeSoak(HandleSoak):
    trace_owner = False
    probe_schema, probe_scope = TYPE_SCHEMA, TYPE_SCOPE
    probe_file, observations_file, readback_file = TYPE_PROBE_FILE, TYPE_OBSERVATIONS_FILE, TYPE_READBACK_FILE
    source = staticmethod(type_source)
    readback = staticmethod(verify_types)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--portable-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    run(args.archive, args.commit, args.portable_sha256, args.output, proof_type=PassiveTypeSoak)
