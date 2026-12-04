#!/usr/bin/env python3
"""Sign a verified 3.17.8 candidate feed locally with the unchanged Piano key.

The output is a staged descriptor for native acceptance. This helper performs
no network access, upload, channel replacement, or publication authorization.
"""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import sys

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding

from release_package3178 import (APP, VERSION, CHANNEL_SHA, PUBLIC_KEY_SHA,
                                 inspect_update, read, require, sha, write_new)

PREVIOUS_FEED_SHA = '22b81e2416c2bd1eacf0a8f5b71e583e7e170ab67ad559a3399c8609e855f839'
PREVIOUS_PACKAGE_SHA = 'd62ff0094096678527d85bf92087e9cbfd1711a2659720a1d33bea8466bea24a'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('package', 'package-identity', 'channel', 'previous-feed', 'private-key', 'notes-file', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--package-url', required=True)
    parser.add_argument('--publisher-source', type=Path, required=True)
    args = parser.parse_args()
    publisher = args.publisher_source.resolve(strict=True)
    require(sha(publisher / 'publish_signed_release.py') == '463cc3f0effff4bbaff9d819d96f656bc7415219a68b17dcece01346e14d6f13', 'Publisher source identity differs')
    require(sha(publisher / 'publish_drive_release.py') == '57b15f549972c4d0bc4711bcb0ae8c31bea026ca1577538b3cc5d321adc653dc', 'Publisher source identity differs')
    sys.path.insert(0, str(publisher))
    from publish_signed_release import create_envelope, load_author_key, public_key_xml
    from publish_drive_release import drive_uc_file_id
    package, output = args.package.resolve(strict=True), args.output.resolve()
    require(not output.exists(), 'Choose a fresh staging output')
    identity = read(args.package_identity)
    require(identity.get('schema') == 'pianino-update-stage3178-v1' and identity.get('version') == VERSION
            and identity.get('package_sha256') == sha(package) and identity.get('package_bytes') == package.stat().st_size
            and identity.get('published') is False, 'Package staging identity differs')
    manifest = inspect_update(package, expected_app_sha=identity['application_sha256'])
    require(identity['runtime_files_sha256'] == {item['Path']: item['Sha256'] for item in manifest['Files']},
            'Package identity does not bind all runtime bytes')
    require(sha(args.channel) == CHANNEL_SHA and sha(args.previous_feed) == PREVIOUS_FEED_SHA,
            'Expected unchanged official channel and observed signed 3.17.6 predecessor')
    channel = read(args.channel)
    require(channel['FeedUrl'] == 'https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb',
            'This is not the Piano stable channel')
    key_path = args.private_key.resolve(strict=True)
    source = Path(__file__).resolve().parents[1]
    require(not key_path.is_relative_to(source), 'Keep private signing material outside the source tree')
    if os.name != 'nt':
        require(key_path.stat().st_mode & 0o077 == 0, 'Private signing key permissions must be 0600 or stricter')
    key = load_author_key(key_path, output)
    public = public_key_xml(key)
    require(public == channel['PublicKeyXml'] and hashlib.sha256(public.encode()).hexdigest() == PUBLIC_KEY_SHA,
            'The author key does not match the embedded public key')
    previous = read(args.previous_feed)
    payload = base64.b64decode(previous['Payload'], validate=True)
    key.public_key().verify(base64.b64decode(previous['Signature'], validate=True), payload,
                            padding.PKCS1v15(), hashes.SHA256())
    predecessor = json.loads(payload)
    require(predecessor.get('Product') == 'PianinoStudio' and predecessor.get('Version') == '3.17.6.0'
            and predecessor.get('Sha256') == PREVIOUS_PACKAGE_SHA, 'Signed predecessor differs')
    drive_uc_file_id(args.package_url)
    require(args.notes_file.resolve(strict=True) != key_path, 'Invalid release notes source')
    notes = args.notes_file.read_text(encoding='utf-8-sig')
    # This channel uses anonymous public UC downloads. GoogleDriveFileId is
    # reserved by the published client for the distinct API-media transport.
    envelope, feed = create_envelope(package, args.package_url, key, notes)
    require('GoogleDriveFileId' not in feed and 'GoogleDriveResourceKey' not in feed,
            'Anonymous public release must not select API-media transport')
    key.public_key().verify(base64.b64decode(envelope['Signature']), base64.b64decode(envelope['Payload']),
                            padding.PKCS1v15(), hashes.SHA256())
    output.mkdir(parents=True)
    write_new(output / 'latest.json', envelope)
    receipt = {'schema': 'pianino-staged-signature3178-v1', 'version': VERSION,
               'package_sha256': feed['Sha256'], 'package_bytes': feed['Length'],
               'application_sha256': identity['application_sha256'], 'package_url': args.package_url,
               'public_key_xml_sha256': PUBLIC_KEY_SHA, 'previous_feed_sha256': PREVIOUS_FEED_SHA,
               'feed_sha256': sha(output / 'latest.json'), 'feed_bytes': (output / 'latest.json').stat().st_size,
               'signature_verified': True, 'native_upgrade_verified': False,
               'published': False, 'publication_ready': False, 'private_key_exported': False}
    write_new(output / 'signing-receipt3178.json', receipt)
    print(json.dumps(receipt, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()

