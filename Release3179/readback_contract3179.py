#!/usr/bin/env python3
"""Independent public pins for the permanent-feed read-only acceptance gate."""
from pathlib import Path

from upgrade_contract3179 import (VERSION,
    KEY_SHA, public_drive_url, read, require, sha, valid_sha)

# Full installation/rollback covers the user's 3.17.6 client. Independently
# verify the current 3.17.8 client's transport against the permanent channel.
BASELINE_VERSION = '3.17.8.0'
BASELINE = {
    'url': 'https://drive.google.com/uc?export=download&id=19JmWdqZyMqoBAF8oNVBSggmUNoG-6LJ1',
    'sha256': '3c66c7b00198270aaaad142658d06c62d68d13879132a07dad33c3db9483c846', 'bytes': 24405490,
}
BASELINE_APP_SHA = '914945ee171b67bb069bd65d2e4cba00b88b5edfb499dc8837c277cf1e165685'
BASELINE_UPDATER_SHA = '946bd3346a788a0c6068f232109ea778dd5237574fe66d78038be599d8e2c1c8'

FEED_URL = 'https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb'
HARNESS_FILES = {
    'upgrade_contract3179.py', 'download_public3179.py', 'readback_contract3179.py',
    'freeze_readback_inputs3179.py', 'run_permanent_readback3179.py',
    'VerifyPermanentReadback3179.cs', 'pianino-permanent-readback3179.yml',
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
    require(pins['schema'] == 'pianino-permanent-readback-inputs3179-v1'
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
    result = {'schema': 'pianino-permanent-readback3179-v1', 'status': 'FAIL', 'passed': False,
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

