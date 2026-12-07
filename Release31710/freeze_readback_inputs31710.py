#!/usr/bin/env python3
"""Freeze permanent readback pins from actual signed release files; no network."""
import argparse
import base64
from pathlib import Path
import xml.etree.ElementTree as ET

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding, rsa

from readback_contract31710 import FEED_URL, HARNESS_FILES, validate_inputs, BASELINE_VERSION
from upgrade_contract31710 import (VERSION, CHANNEL_SHA, KEY_SHA,
    inspect_update, public_drive_url, read, require, sha, valid_sha, verify_feed_shape, write_new)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('package', 'package-identity', 'signed-feed', 'signing-receipt', 'channel', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    args = parser.parse_args()
    helpers = Path(__file__).resolve().parent
    identity, receipt = read(args.package_identity), read(args.signing_receipt)
    require(identity.get('schema') == 'pianino-release-package31710-v1' and identity.get('version') == VERSION
            and identity.get('package_sha256') == sha(args.package) and identity.get('package_bytes') == args.package.stat().st_size
            and valid_sha(identity.get('source_tree_sha256')) and valid_sha(identity.get('native_candidate_report_sha256'))
            and identity.get('published') is False, 'READBACK_PACKAGE_IDENTITY_REJECTED')
    require(inspect_update(args.package, VERSION, identity['application_sha256']) == identity['runtime_files_sha256'],
            'READBACK_PACKAGE_BYTES_REJECTED')
    require(receipt.get('schema') == 'pianino-staged-signature31710-v1' and receipt.get('version') == VERSION
            and receipt.get('signature_verified') is True and receipt.get('private_key_exported') is False
            and receipt.get('published') is False and receipt.get('public_key_xml_sha256') == KEY_SHA
            and receipt.get('feed_sha256') == sha(args.signed_feed) and receipt.get('feed_bytes') == args.signed_feed.stat().st_size
            and all(receipt.get(key) == identity[key] for key in ('package_sha256', 'package_bytes', 'application_sha256')),
            'READBACK_SIGNING_RECEIPT_REJECTED')
    require(sha(args.channel) == CHANNEL_SHA, 'READBACK_ORIGINAL_TRUST_CHANGED')
    xml = ET.fromstring(read(args.channel)['PublicKeyXml'])
    modulus = int.from_bytes(base64.b64decode(xml.findtext('Modulus'), validate=True), 'big')
    exponent = int.from_bytes(base64.b64decode(xml.findtext('Exponent'), validate=True), 'big')
    envelope = read(args.signed_feed, 200000)
    rsa.RSAPublicNumbers(exponent, modulus).public_key().verify(
        base64.b64decode(envelope['Signature'], validate=True), base64.b64decode(envelope['Payload'], validate=True),
        padding.PKCS1v15(), hashes.SHA256())
    pins = {'schema': 'pianino-permanent-readback-inputs31710-v1', 'version': VERSION, 'baseline_version': BASELINE_VERSION,
            'candidate_source_tree_sha256': identity['source_tree_sha256'],
            'candidate_native_report_sha256': identity['native_candidate_report_sha256'],
            'application_sha256': identity['application_sha256'], 'package_identity_sha256': sha(args.package_identity),
            'signing_receipt_sha256': sha(args.signing_receipt),
            'feed': {'url': FEED_URL, 'sha256': sha(args.signed_feed), 'bytes': args.signed_feed.stat().st_size},
            'package': {'url': public_drive_url(receipt['package_url']), 'sha256': sha(args.package), 'bytes': args.package.stat().st_size},
            'harness_files_sha256': {name: sha(helpers / name) for name in sorted(HARNESS_FILES)},
            'private_key_included': False, 'publication_performed': False}
    verify_feed_shape(args.signed_feed, pins)
    write_new(args.output, pins)
    validate_inputs(args.output, helpers)
    print('PERMANENT_READBACK_INPUTS_FROZEN_NO_NETWORK_OR_PUBLICATION')


if __name__ == '__main__':
    main()

