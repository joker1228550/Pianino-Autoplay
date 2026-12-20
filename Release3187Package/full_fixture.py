"""Public one-song fixture for the native Full gate, never the user's music.

The normal Portable packer pins these resources before publishing its first
archive. The later Full workflow must retain that Portable byte for byte.
"""
import argparse
import json
from pathlib import Path
import subprocess

if __package__:
    from . import current_delivery as current
    from . import test_current_delivery as fixture
else:
    import current_delivery as current
    import test_current_delivery as fixture

SCORE_SHA = "f1a54737b6b68650a7b27110043a0d8bf4c91d5274a5eea1c0ce07149c7fc403"


def prepare(companion, output, receipt):
    companion, output, receipt = (Path(path).absolute() for path in (companion, output, receipt))
    current.contract.require(not output.exists() and not receipt.exists(), "fixture outputs must be new")
    files = fixture.resource_files()
    current.contract.require(current.contract.digest(files[f"songs/{fixture.ID}.mid"]) == SCORE_SHA,
                             "public fixture source bytes differ")
    expected_manifest, expected_archive, pin = fixture.prepared_bytes(files)
    source = output.parent / "public-full-fixture.pianino.zip"
    current._write_new(source, expected_archive)
    result = subprocess.run([str(companion), "--prepare-current-bundle", str(source), str(output)],
        stdin=subprocess.DEVNULL, capture_output=True, timeout=60, check=False)
    current.contract.require(result.returncode == 0 and not result.stderr and len(result.stdout) <= 4096,
                             "real companion refused public Full fixture")
    manifest, archive = current.prepared_resources(output)
    current.contract.require((manifest, archive) == (expected_manifest, expected_archive),
                             "real fixture preparation differs from independent source")
    summary = current.inspect_resources(current._json({"current_bundle": pin}), manifest, archive)
    expected = fixture.semantic_report(summary).replace(b"published=false", b"published=true")
    current.contract.require(result.stdout == expected, "actual fixture preparation receipt differs")
    value = dict(schema="pianino.full.public-fixture.v1", synthetic_fixture=True, user_playlist=False,
        active=1, trash=0, public_fixture_only=True, personal_full_accepted=False,
        companion_sha256=current.contract.digest(current.contract.bounded_file(companion, 64 << 20)),
        current_bundle=pin, initial_music=summary, source_sha256=current.contract.digest(source.read_bytes()),
        actual_stdout=result.stdout.decode("ascii"), actual_exit_code=result.returncode)
    current._write_new(receipt, current._json(value))
    return value


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("companion", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("receipt", type=Path)
    args = parser.parse_args()
    print(json.dumps(prepare(args.companion, args.output, args.receipt), ensure_ascii=False, sort_keys=True))
