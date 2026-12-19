"""Read exact native setup artifacts with the committed readers; never run PE files."""
import argparse
import hashlib
import importlib
import json
from pathlib import Path
import subprocess
import sys

from i_artifact_readback import (checked_file, checked_setup_pins, native_evidence,
    record, sha, trusted_python_sources)


def verified_source_manifest(repo, folder, commit, manifest, expected_paths):
    """Bind every retained setup source to both the checkout and the Git object."""
    assert isinstance(manifest, list), 'setup source manifest must be a list'
    assert [row['path'] for row in manifest] == list(expected_paths), 'setup source coverage differs'
    assert len({row['path'] for row in manifest}) == len(manifest), 'duplicate setup source'
    verified = []
    for row in manifest:
        name = row['path']
        assert row['file'] == 'source/' + name, 'setup source path rebound'
        raw = checked_file(folder, row)
        current = checked_file(repo, dict(row, file=name))
        exact = subprocess.check_output(['git', 'show', commit + ':' + name], cwd=repo)
        assert raw == current == exact, 'retained/current/Git setup source differs: ' + name
        verified.append(dict(path=name, bytes=len(exact), sha256=sha(exact)))
    return verified


def run(repo, proof_root, kit, commit, application_report, output):
    sources = trusted_python_sources(repo, commit)
    # Setup has its own Python trust boundary in addition to the application reader.
    for name in subprocess.check_output(['git', 'ls-tree', '-r', '--name-only', commit, '--', '.github/scripts'], cwd=repo).decode().splitlines():
        if name.endswith('.py'):
            exact = subprocess.check_output(['git', 'show', commit + ':' + name], cwd=repo)
            assert (repo / name).read_bytes() == exact, 'setup reader differs from Git: ' + name
    sys.path.insert(0, str(repo / '.github/scripts'))
    reader = importlib.import_module('rust_setup_receipt')
    path = proof_root / 'proof/rust-setup-native.json'
    value = json.loads(path.read_bytes())
    git_sources = verified_source_manifest(repo, path.parent, commit,
        value['source_manifest'], reader.SOURCE_FILES)
    summary = reader.verify(path, commit)
    assert summary['passed'] is True
    assert summary['profile_files'] == 7 and summary['profile_snapshots'] == 8
    assert summary['legacy_timing_setting_preserved'] is True
    app = json.loads(application_report.read_bytes())
    assert app.get('schema') == 'pianino.studio3187.block-i-application-readback.v1' and app.get('passed') is True, 'successful block-I application readback required'
    portable = app['portable']
    assert [row['file'] for row in portable['files']] == [
        'Pianino_Studio.exe', 'bank.bin', 'WebView2Loader.dll', 'README_RU.txt',
        'build.json', 'pianino-profile.exe', 'THIRD_PARTY_NOTICES.txt', 'SHA256SUMS.txt'], 'exact eight-file Portable readback required'
    assert portable['rebuilt_identical_members'] == 8 and portable['checked_internal_sha256'] == 7, 'Portable member/checksum readback incomplete'
    pins = json.loads((repo / 'Release3187Package/rust_setup_inputs.json').read_bytes())
    native = native_evidence(application_report.parent / 'i-native-run.json', app['source_commit'])
    checked_setup_pins(pins['slots'], app, native)
    assert summary['application_commits'] == {s: pins['slots'][s]['commit'] for s in 'AB'}
    expected = {'Pianino_Studio_Setup.exe', 'README_RU.md', 'build.json', 'SHA256SUMS.txt'}
    assert {p.name for p in kit.iterdir()} == expected and all(p.is_file() for p in kit.iterdir())
    checks = (kit / 'SHA256SUMS.txt').read_text(encoding='utf-8-sig').splitlines()
    assert len(checks) == 3
    names = []
    for line in checks:
        digest, name = line.split('  ', 1)
        assert name in expected - {'SHA256SUMS.txt'}
        assert hashlib.sha256((kit / name).read_bytes()).hexdigest() == digest
        names.append(name)
    assert names == ['Pianino_Studio_Setup.exe', 'README_RU.md', 'build.json']
    ordinary = reader.common.load_file(path.parent, value['helpers']['ordinary'], 16 << 20)
    assert (kit / 'Pianino_Studio_Setup.exe').read_bytes() == ordinary
    assert (kit / 'README_RU.md').read_bytes() == (repo / 'Release3187Upgrade/Current/SETUP_RU.md').read_bytes()
    meta = json.loads((kit / 'build.json').read_text(encoding='utf-8-sig'))
    assert meta == dict(schema='pianino.rust-setup.kit.v1', setup_commit=commit,
        channel_configured=False, publisher_signature_verified=False, public_release=False,
        payload_included=False, runtime_trust_override=False)
    captures = []
    capture_items = [dict(row['image'], label=row['label']) for row in value['appearance']] + value['captures']
    assert len(capture_items) == 8 and len({row['file'] for row in capture_items}) == 8
    for item in capture_items:
        data = reader.common.load_file(path.parent, item, 8 << 20)
        assert data == (path.parent / item['file']).read_bytes()
        captures.append(dict(**record(path.parent / item['file'], 'proof/' + item['file']),
            width=item['width'], height=item['height'], label=item.get('label', 'updated-application'),
            root_reviewed=False, independently_reviewed=False))
    assert len(captures) == 8
    report = dict(schema='pianino.studio3187.block-i-setup-readback.v1', passed=True,
        setup_commit=commit,
        source_tree=subprocess.check_output(['git', 'rev-parse', commit + '^{tree}'], cwd=repo).decode().strip(),
        summary=summary, application_pins=pins['slots'], source_files=len(value['source_manifest']),
        frozen_sources=value['source_manifest'], source_git_manifest=git_sources,
        verified_application_run=native, python_sources_before_execution=sources,
        receipt=record(path, 'proof/rust-setup-native.json'),
        ordinary_kit=dict(files=[record(kit / name) for name in sorted(expected)],
            checked_internal_sha256=3, ordinary_helper_identical=True, metadata=meta),
        native_observations=len(value['observations']), native_wizard_states=len(value['ui']), native_appearance_states=len(value['appearance']),
        captures=captures, visual_review_complete=False, artifact_programs_executed=False,
        ordinary_channel_configured=False, publisher_trust=False, release_accepted=False)
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps(dict(summary=summary, source_files=len(value['source_manifest']),
        python_sources=len(sources), ordinary_files=4, ordinary_checksums=3, captures=len(captures)), ensure_ascii=False))


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('repo', type=Path)
    p.add_argument('proof_root', type=Path)
    p.add_argument('kit', type=Path)
    p.add_argument('commit')
    p.add_argument('application_report', type=Path)
    p.add_argument('output', type=Path)
    a = p.parse_args()
    run(a.repo, a.proof_root, a.kit, a.commit, a.application_report, a.output)
