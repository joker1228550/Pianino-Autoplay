"""Advance setup pins only from completed, reviewed block I Portable evidence."""
import argparse
import json
from pathlib import Path

from i_artifact_readback import VERIFIED_H_PIN, native_evidence, visual_reviews


def prepare(repo, application_report, run_metadata):
    report = json.loads(application_report.read_bytes())
    assert report['schema'] == 'pianino.studio3187.block-i-application-readback.v1'
    assert report['passed'] is True and report['visual_review_complete'] is True
    assert report['portable']['rebuilt_identical_members'] == 8
    assert report['portable']['checked_internal_sha256'] == 7
    assert report['build']['commit'] == report['source_commit']
    assert report['build']['catalog_transfer']['passed'] is True
    assert report['build']['catalog_transfer']['commit'] == report['source_commit']
    assert report['build']['legacy_timing_oracle']['cases'] == 216
    run = native_evidence(run_metadata, report['source_commit'])
    prefix = run_metadata.name[:-len('-run.json')]
    visual_reviews(report, run_metadata.with_name(prefix), {
        'root': application_report.parent / 'i-root-ui-review.json',
        'independent': application_report.parent / 'i-ui-review.json'}, 'application')
    path = repo / 'Release3187Package/rust_setup_inputs.json'
    pins = json.loads(path.read_bytes())
    old = pins['slots']['B']
    assert old == VERIFIED_H_PIN, 'setup B must still identify the verified block-H Portable'
    pins['slots'] = {'A': old, 'B': dict(commit=report['source_commit'],
        portable_sha256=report['portable']['sha256'], run_id=run['run_id'], run_attempt=run['attempt'], sequence=11)}
    path.write_text(json.dumps(pins, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(pins, ensure_ascii=False))
    return pins


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('repo', type=Path)
    p.add_argument('application_report', type=Path)
    p.add_argument('run_metadata', type=Path)
    a = p.parse_args()
    prepare(a.repo, a.application_report, a.run_metadata)
