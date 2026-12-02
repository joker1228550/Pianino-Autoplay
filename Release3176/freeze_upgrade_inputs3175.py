#!/usr/bin/env python3
"""Freeze public upgrade inputs from accepted local bytes. No network or signing."""
import argparse
import base64
from pathlib import Path
import xml.etree.ElementTree as ET

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding, rsa

from release_package3175 import verify_evidence
from upgrade_contract3175 import (VERSION, BASELINE_VERSION, CHANNEL_SHA, HARNESS_FILES,
    inspect_update, public_drive_url, read, require, sha, validate_inputs, verify_feed_shape, write_new)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('source', 'evidence', 'package', 'package-identity', 'signed-feed', 'signing-receipt', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--feed-url', required=True)
    args = parser.parse_args()
    helpers = Path(__file__).resolve().parent
    source, evidence = args.source.resolve(strict=True), args.evidence.resolve(strict=True)
    runtime, candidate = verify_evidence(source, evidence)
    identity, receipt = read(args.package_identity), read(args.signing_receipt)
    require(identity.get('schema') == 'pianino-update-stage3175-v1' and identity.get('version') == VERSION
            and identity.get('package_sha256') == sha(args.package)
            and identity.get('package_bytes') == args.package.stat().st_size
            and identity.get('application_sha256') == runtime['Tower Unite Instrument Autoplayer.exe']
            and identity.get('source_identity_sha256') == sha(evidence / 'source-identity.json')
            and identity.get('native_candidate_report_sha256') == sha(evidence / 'candidate-report.json'), 'Package evidence differs')
    require(receipt.get('schema') == 'pianino-staged-signature3175-v1' and receipt.get('version') == VERSION
            and receipt.get('signature_verified') is True and receipt.get('published') is False
            and receipt.get('private_key_exported') is False and receipt.get('feed_sha256') == sha(args.signed_feed)
            and receipt.get('feed_bytes') == args.signed_feed.stat().st_size
            and receipt.get('package_sha256') == identity['package_sha256']
            and receipt.get('package_bytes') == identity['package_bytes']
            and receipt.get('application_sha256') == identity['application_sha256'], 'Staged signing receipt differs')
    require(inspect_update(args.package, VERSION, identity['application_sha256']) == identity['runtime_files_sha256'], 'Package runtime differs')
    channel_path = source / 'Release/update-channel.json'
    require(sha(channel_path) == CHANNEL_SHA, 'Original public trust anchor changed')
    key_xml = ET.fromstring(read(channel_path)['PublicKeyXml'])
    modulus = int.from_bytes(base64.b64decode(key_xml.findtext('Modulus'), validate=True), 'big')
    exponent = int.from_bytes(base64.b64decode(key_xml.findtext('Exponent'), validate=True), 'big')
    envelope = read(args.signed_feed)
    rsa.RSAPublicNumbers(exponent, modulus).public_key().verify(
        base64.b64decode(envelope['Signature'], validate=True), base64.b64decode(envelope['Payload'], validate=True),
        padding.PKCS1v15(), hashes.SHA256())
    pins = {'schema': 'pianino-upgrade-inputs3175-v1', 'version': VERSION, 'baseline_version': BASELINE_VERSION,
            'candidate_source_tree_sha256': read(evidence / 'source-identity.json')['candidate_tree_sha256'],
            'candidate_native_report_sha256': sha(evidence / 'candidate-report.json'),
            'candidate_build_identity_sha256': sha(evidence / 'Build/build-identity.json'),
            'application_sha256': identity['application_sha256'],
            'feed': {'url': public_drive_url(args.feed_url), 'sha256': sha(args.signed_feed), 'bytes': args.signed_feed.stat().st_size},
            'package': {'url': public_drive_url(receipt['package_url']), 'sha256': sha(args.package), 'bytes': args.package.stat().st_size},
            'harness_files_sha256': {name: sha(helpers / name) for name in sorted(HARNESS_FILES)},
            'private_key_included': False, 'publication_performed': False}
    verify_feed_shape(args.signed_feed, pins)
    write_new(args.output, pins)
    validate_inputs(args.output, helpers)
    print('UPGRADE_INPUTS_FROZEN_NO_PUBLICATION')


if __name__ == '__main__':
    main()

