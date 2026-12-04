#!/usr/bin/env python3
"""Independent public pins for the permanent-feed read-only acceptance gate."""
from pathlib import Path

from upgrade_contract3178 import (VERSION, BASELINE_VERSION, BASELINE, BASELINE_APP_SHA,
    KEY_SHA, public_drive_url, read, require, sha, valid_sha)

FEED_URL = 'https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb'
HARNESS_FILES = {
    'upgrade_contract3178.py', 'download_public3178.py', 'readback_contract3178.py',
    'freeze_readback_inputs3178.py', 'run_permanent_readback3178.py',
    'VerifyPermanentReadback3178.cs', 'pianino-permanent-readback3178.yml',
}
CHECKS = (
    'exact_original_native_client', 'unchanged_original_official_channel_and_key',
    'exact_anonymous_permanent_feed_bytes', 'original_transport_accepts_published_signature',
    'original_client_detects_new_version', 'original_transport_downloads_exact_published_zip',
    'published_zip_binds_all_candidate_files', 'original_client_and_public_feed_unchanged',
)
PIN_DIGESTS = ('candidate_source_tree_sha256', 'candidate_native_report_sha256',
               'application_sha256', 'package_identity_sha256', 'signing_receipt_sha256')
RESULT_FLAGS = ('native_windows', 'anonymous', 'signature_verified', 'update_available',
                'package_download_verified', 'all_package_members_verified',
                'original_client_unchanged', 'inputs_unchanged')


def validate_inputs(path, helper_root=None):
    pins = read(path, 65536)
    expected = {'schema', 'version', 'baseline_version', 'feed', 'package',
                'harness_files_sha256', 'private_key_included', 'publication_performed'} | set(PIN_DIGESTS)
    require(type(pins) is dict and set(pins) == expected, 'READBACK_INPUT_FIELDS_REJECTED')
    require(pins['schema'] == 'pianino-permanent-readback-inputs3178-v1'
            and pins['version'] == VERSION and pins['baseline_version'] == BASELINE_VERSION
            and pins['private_key_included'] is False and pins['publication_performed'] is False,
            'READBACK_INPUT_IDENTITY_REJECTED')
    require(all(valid_sha(pins[key]) for key in PIN_DIGESTS), 'READBACK_INPUT_DIGEST_REJECTED')
    for role, maximum in (('feed', 200000), ('package', 64 * 1024 * 1024)):
        row = pins[role]
        require(type(row) is dict and set(row) == {'url', 'sha256', 'bytes'}
                and valid_sha(row['sha256']) and type(row['bytes']) is int and 0 < row['bytes'] <= maximum,
                'READBACK_PUBLIC_PIN_REJECTED')
        public_drive_url(row['url'])
    require(pins['feed']['url'] == FEED_URL and pins['package']['url'] not in (FEED_URL, BASELINE['url'])
            and pins['package']['sha256'] != BASELINE['sha256']
            and pins['application_sha256'] != BASELINE_APP_SHA, 'READBACK_REQUIRES_NEW_PERMANENT_RELEASE')
    helpers = pins['harness_files_sha256']
    require(type(helpers) is dict and set(helpers) == HARNESS_FILES and all(valid_sha(h) for h in helpers.values()),
            'READBACK_HARNESS_CLOSURE_REJECTED')
    root = Path(helper_root) if helper_root is not None else Path(path).parent
    require(all(sha(root / name) == expected for name, expected in helpers.items()), 'READBACK_HARNESS_CHANGED')
    return pins


def safe_summary(pins, inputs_sha256):
    # Only reviewed constants, verified public identities and booleans enter the
    # one exported JSON. No values are copied wholesale from a native/private log.
    require(valid_sha(inputs_sha256), 'READBACK_INPUT_DIGEST_REJECTED')
    result = {'schema': 'pianino-permanent-readback3178-v1', 'status': 'FAIL', 'passed': False,
              'version': VERSION, 'baseline_version': BASELINE_VERSION,
              'baseline_application_sha256': BASELINE_APP_SHA, 'public_key_xml_sha256': KEY_SHA,
              'feed': dict(pins['feed']), 'package': dict(pins['package']),
              'inputs_sha256': inputs_sha256, 'harness_files_sha256': dict(pins['harness_files_sha256']),
              'failure_stage': 'INPUTS', 'checks': {name: False for name in CHECKS},
              'installation_executed': False, 'rollback_executed': False,
              'application_entrypoint_executed': False, 'updater_entrypoint_executed': False,
              'private_profiles_exported': False, 'private_logs_exported': False,
              'publication_performed': False}
    result.update({name: pins[name] for name in PIN_DIGESTS})
    result.update({name: False for name in RESULT_FLAGS})
    return result

