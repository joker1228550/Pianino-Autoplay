"""Read passive type-only evidence; missing owner counters are never zeroes."""
import argparse
from pathlib import Path

from portable_journal_handles_receipt import verify_types as verify, write_report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--portable-sha256", required=True)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    write_report(args.report, verify(args.archive, args.evidence, args.commit, args.portable_sha256))
