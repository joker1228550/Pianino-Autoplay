"""Public music-only fixture for the native Full gate, never the user's music.

The normal Portable packer pins these resources before publishing its first
archive. The later Full workflow must retain that Portable byte for byte.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

if __package__:
    from . import current_delivery as current
else:
    import current_delivery as current

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
import music_profile_fixture as fixture

SCOPE = "public-music-only-full-native-fixture-v2"


def source_files():
    values = fixture.source_files()
    backup = next(name for name in values if name.endswith(".json.bak"))
    previous = json.loads(values[backup])
    previous.update(Revision=0, Artist="Архивный автор")
    values[backup] = current._json(previous)
    return values


def music_result(raw, published):
    pattern = (rb"PIANINO-MUSIC-TRANSFER-1\nmanifest_sha256=([0-9a-f]{64})\n"
        rb"scope=music-only\nactive=1\ntrash=2\noptional_auto_missing=1\n"
        rb"files=([1-9][0-9]*)\npublished=" + (b"true" if published else b"false")
        + rb"\nsettings_migrated=false\nautoplay=false\n")
    match = re.fullmatch(pattern, raw)
    current.contract.require(match is not None and 3 <= int(match[2]) <= 32,
                             "real music-only fixture receipt differs")
    return match[1].decode()


def run(companion, argv):
    environment = {key: value for key, value in os.environ.items()
                   if not key.upper().startswith(("PIANINO_", "PN_CURRENT_"))}
    result = subprocess.run([str(companion), *map(str, argv)], env=environment,
        stdin=subprocess.DEVNULL, capture_output=True, timeout=60, check=False)
    current.contract.require(result.returncode == 0 and not result.stderr and len(result.stdout) <= 4096,
                             "real companion refused public Full fixture: " + argv[0])
    return result


def prepare(companion, output, receipt):
    companion, output, receipt = (Path(path).absolute() for path in (companion, output, receipt))
    current.contract.require(not output.exists() and not receipt.exists(), "fixture outputs must be new")
    source = output.parent / "public-full-music-source"
    package = output.parent / "public-full-music-transfer"
    current.contract.require(not source.exists() and not package.exists(), "fixture source/package must be new")
    originals = source_files()
    source.mkdir()
    for name, raw in originals.items():
        target = source / name
        target.parent.mkdir(parents=True, exist_ok=True)
        current._write_new(target, raw)
    app, local = source / "App", source / "Local"
    local.mkdir()
    (app / "UserData/workspace/metadata/covers").mkdir()
    preview = run(companion, ["--preview-legacy-music", app, local])
    origin = music_result(preview.stdout, False)
    exported = run(companion, ["--export-legacy-music", app, local, origin, package])
    current.contract.require(music_result(exported.stdout, True) == origin,
                             "music preview and export differ")
    result = run(companion, ["--prepare-personal-current-bundle", package, output])
    manifest, archive = current.prepared_resources(output)
    parsed = current.resource_manifest(manifest)
    pin = dict(schema="pianino-current-bundle-v2", manifest_bytes=len(manifest),
               manifest_sha256=current.contract.digest(manifest))
    summary = current.inspect_resources(current._json({"current_bundle": pin}), manifest, archive)
    current.contract.require((parsed["schema"], summary["tracks"], summary["trash"],
        summary["optional_auto_missing"], summary["metadata_files"], summary["package_manifest_sha256"])
        == (pin["schema"], 1, 2, 1, 2, origin), "real rich Full fixture scope differs")
    expected = ("PNCURRENT2\n" + "".join(f"{key}={value}\n" for key, value in summary.items())
                + "published=true\nEND PNCURRENT2\n").encode()
    current.contract.require(result.stdout == expected, "actual fixture preparation receipt differs")
    actual = {path.relative_to(source).as_posix(): path.read_bytes()
              for path in source.rglob("*") if path.is_file()}
    current.contract.require(actual == originals, "fixture preparation changed its source")
    value = dict(schema="pianino.full.public-fixture.v2", scope=SCOPE,
        synthetic_fixture=True, user_playlist=False, personal_music_used=False,
        active=1, trash=2, pending_queue=1, metadata_files=2,
        public_fixture_only=True, personal_full_accepted=False,
        companion_sha256=current.contract.digest(current.contract.bounded_file(companion, 64 << 20)),
        current_bundle=pin, initial_music=summary, source_manifest=[dict(path=name, bytes=len(raw),
            sha256=current.contract.digest(raw)) for name, raw in sorted(originals.items())],
        actual_commands=[dict(command=command, stdout=item.stdout.decode("ascii"), exit_code=item.returncode)
            for command, item in (("--preview-legacy-music", preview), ("--export-legacy-music", exported),
                                  ("--prepare-personal-current-bundle", result))])
    current._write_new(receipt, current._json(value))
    return value


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("companion", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("receipt", type=Path)
    args = parser.parse_args()
    print(json.dumps(prepare(args.companion, args.output, args.receipt), ensure_ascii=False, sort_keys=True))
