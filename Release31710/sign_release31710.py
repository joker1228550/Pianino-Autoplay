#!/usr/bin/env python3
"""Sign the exact accepted 3.17.10 package locally; no network or publication.

Uses the RSA-SHA256/PKCS#1 v1.5 envelope of Updater/publish_signed_release.py,
while retaining the original public channel and binding the native package
identity. Requires Python 3.11+ and cryptography. An encrypted PEM password is
read only from PIANINO_SIGNING_KEY_PASSWORD. Output contains exactly the public
latest.staged.json and signing-receipt.json; the author key is never copied.
"""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
from urllib.parse import parse_qsl, urlsplit
import xml.etree.ElementTree as ET
import zipfile

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding, rsa

VERSION = '3.17.10.0'
APP = 'Tower Unite Instrument Autoplayer.exe'
PACKAGE_NAME = 'Pianino_Studio_3.17.10_Update.zip'
BASELINE_FULL_SHA = 'dceb65734a8d7f8a08b0187fb91c2752b5a00b9b6aef3b6bfebfdce4e353ed83'
CHANNEL_SHA = '0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9'
KEY_SHA = 'dd56b1f18b9f81edcf45b9b2268058f4ec5c64fb85bd9359499f4ec05a4b79de'
FEED_URL = 'https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb'
BASELINE_PACKAGE_URL = 'https://drive.google.com/uc?export=download&id=1Cs7GpdNCJK33idCXxx-RmPWSmtD-e05v'
PRODUCTION_FILES = {
    'DarkUI.dll', 'DarkUI.pdb', 'Melanchall.DryWetMidi.dll',
    'Melanchall_DryWetMidi_Native32.dll', 'Melanchall_DryWetMidi_Native64.dll',
    'Microsoft.Web.WebView2.Core.dll', 'Microsoft.Web.WebView2.WinForms.dll', 'Microsoft.Web.WebView2.Wpf.dll',
    'System.Buffers.dll', 'System.Memory.dll', 'System.Numerics.Vectors.dll', 'System.Resources.Extensions.dll',
    'System.Runtime.CompilerServices.Unsafe.dll', APP, APP + '.config', 'Tower Unite Instrument Autoplayer.pdb',
    'WindowsInput.dll', 'runtimes/win-arm64/native/WebView2Loader.dll', 'runtimes/win-x64/native/WebView2Loader.dll',
    'runtimes/win-x86/native/WebView2Loader.dll', 'Pianino.Updater.exe', 'Pianino.Updater.exe.config',
    'Pianino.Updater.pdb', 'update-channel.json',
}
PROVENANCE_DIGESTS = ('source_tree_sha256', 'native_candidate_report_sha256',
                      'native_build_identity_sha256', 'visual_review_sha256')


class SigningRejected(ValueError):
    """Only a fixed diagnostic code; never a key, path or provider exception."""


def require(condition, code):
    if not condition:
        raise SigningRejected(code)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def valid_sha(value):
    return type(value) is str and re.fullmatch('[0-9a-f]{64}', value) is not None


def regular(path, maximum):
    path = Path(path).absolute()
    for ancestor in (path, *path.parents):
        info = ancestor.lstat()
        require(not ancestor.is_symlink() and not getattr(info, 'st_file_attributes', 0) & 0x400,
                'LINKED_INPUT_REJECTED')
    info = path.stat()
    require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= maximum, 'INPUT_FILE_BOUNDS_REJECTED')
    return path.resolve(strict=True)


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def same_file(first, second):
    if first == second:
        return True
    try:
        return os.path.samefile(first, second)
    except OSError:
        return False


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, 'DUPLICATE_JSON_PROPERTY')
        result[key] = value
    return result


def decode(data):
    return json.loads(data.decode('utf-8-sig'), object_pairs_hook=unique_object)


def encoded(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + '\n').encode('utf-8')


def public_package_url(value):
    require(type(value) is str and 0 < len(value) <= 512, 'PACKAGE_URL_REJECTED')
    parsed = urlsplit(value)
    pairs = parse_qsl(parsed.query, keep_blank_values=True, strict_parsing=True, max_num_fields=2)
    require(parsed.scheme == 'https' and parsed.netloc == 'drive.google.com' and parsed.path == '/uc'
            and not parsed.fragment and len(pairs) == 2 and {key for key, _ in pairs} == {'export', 'id'}
            and dict(pairs).get('export') == 'download'
            and re.fullmatch('[A-Za-z0-9_-]{1,256}', dict(pairs)['id']) is not None
            and dict(pairs)['id'] not in (dict(parse_qsl(urlsplit(FEED_URL).query))['id'],
                                         dict(parse_qsl(urlsplit(BASELINE_PACKAGE_URL).query))['id']),
            'PACKAGE_URL_REJECTED')
    return value


def read_public_channel(path):
    data = regular(path, 65536).read_bytes()
    require(digest(data) == CHANNEL_SHA, 'ORIGINAL_CHANNEL_BYTES_CHANGED')
    channel = decode(data)
    require(type(channel) is dict and channel.get('SchemaVersion') == 1 and channel.get('FeedUrl') == FEED_URL
            and type(channel.get('PublicKeyXml')) is str, 'ORIGINAL_CHANNEL_IDENTITY_REJECTED')
    xml_text = channel['PublicKeyXml']
    require(digest(xml_text.encode('utf-8')) == KEY_SHA, 'ORIGINAL_PUBLIC_KEY_CHANGED')
    xml = ET.fromstring(xml_text)
    require(xml.tag == 'RSAKeyValue' and [item.tag for item in xml] == ['Modulus', 'Exponent'],
            'ORIGINAL_PUBLIC_KEY_SHAPE_REJECTED')
    modulus = int.from_bytes(base64.b64decode(xml.findtext('Modulus'), validate=True), 'big')
    exponent = int.from_bytes(base64.b64decode(xml.findtext('Exponent'), validate=True), 'big')
    public_key = rsa.RSAPublicNumbers(exponent, modulus).public_key()
    require(2048 <= public_key.key_size <= 8192, 'ORIGINAL_PUBLIC_KEY_SIZE_REJECTED')
    return data, public_key


def inspect_package(path, expected_application_sha):
    regular(path, 64 * 1024 * 1024)
    with zipfile.ZipFile(path) as archive:
        items = archive.infolist()
        expected = {'App/' + name for name in PRODUCTION_FILES} | {'update-manifest.json'}
        require(len(items) == 25 and {item.filename for item in items} == expected
                and len({item.filename.casefold() for item in items}) == 25, 'PACKAGE_MEMBERS_REJECTED')
        require(all(not item.is_dir() and not item.flag_bits & 1 and not stat.S_ISLNK(item.external_attr >> 16)
                    and 0 <= item.file_size <= 64 * 1024 * 1024 for item in items)
                and sum(item.file_size for item in items) <= 160 * 1024 * 1024
                and archive.getinfo('update-manifest.json').file_size <= 1048576
                and archive.testzip() is None, 'PACKAGE_BOUNDS_OR_CRC_REJECTED')
        manifest = decode(archive.read('update-manifest.json'))
        require(type(manifest) is dict and set(manifest) == {'SchemaVersion', 'Product', 'Version', 'EntryPoint', 'Files'}
                and type(manifest['SchemaVersion']) is int and manifest['SchemaVersion'] == 1 and manifest['Product'] == 'PianinoStudio'
                and manifest['Version'] == VERSION and manifest['EntryPoint'] == APP
                and type(manifest['Files']) is list and len(manifest['Files']) == 24, 'PACKAGE_IDENTITY_REJECTED')
        files = {}
        for row in manifest['Files']:
            require(type(row) is dict and set(row) == {'Path', 'Length', 'Sha256'}
                    and type(row['Path']) is str and row['Path'] in PRODUCTION_FILES and row['Path'] not in files
                    and type(row['Length']) is int and 0 <= row['Length'] <= 64 * 1024 * 1024
                    and valid_sha(row['Sha256']), 'PACKAGE_MANIFEST_ROW_REJECTED')
            item = archive.getinfo('App/' + row['Path'])
            with archive.open(item) as stream:
                actual_sha = hashlib.file_digest(stream, 'sha256').hexdigest()
            require(item.file_size == row['Length'] and actual_sha == row['Sha256'], 'PACKAGE_MEMBER_BYTES_DIFFER')
            files[row['Path']] = dict(row)
        require(set(files) == PRODUCTION_FILES and files[APP]['Sha256'] == expected_application_sha
                and files['update-channel.json']['Sha256'] == CHANNEL_SHA, 'PACKAGE_APPLICATION_OR_TRUST_DIFFERS')
        return files


def validate_identity(identity, package_sha, package_bytes, files):
    require(type(identity) is dict and identity.get('schema') == 'pianino-release-package31710-v1'
            and identity.get('version') == VERSION and identity.get('phase') in ('staged-update', 'complete')
            and identity.get('signed') is False and identity.get('published') is False
            and identity.get('baseline_full_sha256') == BASELINE_FULL_SHA, 'NATIVE_PACKAGE_IDENTITY_REJECTED')
    require(identity.get('package_sha256') == package_sha and type(identity.get('package_bytes')) is int
            and identity['package_bytes'] == package_bytes
            and identity.get('application_sha256') == files[APP]['Sha256']
            and all(valid_sha(identity.get(name)) for name in PROVENANCE_DIGESTS), 'NATIVE_PROVENANCE_DIGEST_REJECTED')
    require(type(identity.get('commit')) is str and re.fullmatch('[0-9a-f]{40}', identity['commit']) is not None
            and type(identity.get('native_run_id')) in (str, int)
            and re.fullmatch('[1-9][0-9]{0,24}', str(identity['native_run_id'])) is not None,
            'NATIVE_RUN_IDENTITY_REJECTED')
    require(identity.get('runtime_files_sha256') == {name: row['Sha256'] for name, row in files.items()},
            'NATIVE_RUNTIME_IDENTITY_DIFFERS')
    rows = identity.get('production_files')
    require(type(rows) is list and len(rows) == 24
            and all(type(row) is dict and set(row) == {'Path', 'Length', 'Sha256'} for row in rows)
            and len({row['Path'] for row in rows}) == 24
            and {row['Path']: row for row in rows} == files, 'NATIVE_PRODUCTION_ROWS_DIFFER')
    artifacts = identity.get('artifacts')
    require(type(artifacts) is list and 1 <= len(artifacts) <= 4
            and all(type(row) is dict and set(row) == {'file', 'bytes', 'sha256'} for row in artifacts),
            'NATIVE_ARTIFACT_IDENTITY_REJECTED')
    package_rows = [row for row in artifacts if row.get('file') == PACKAGE_NAME]
    require(len(package_rows) == 1 and package_rows[0] == {'file': PACKAGE_NAME, 'bytes': package_bytes, 'sha256': package_sha},
            'NATIVE_UPDATE_ARTIFACT_DIFFERS')


def load_author_key(path, output, trusted_public_key):
    # Called only after all public package/trust/provenance validation. No
    # private key bytes, digest, path or password are returned in any receipt.
    path = regular(path, 65536)
    require(path != output and not path.is_relative_to(output), 'AUTHOR_KEY_INSIDE_OUTPUT_REJECTED')
    password = os.environ.get('PIANINO_SIGNING_KEY_PASSWORD')
    key = serialization.load_pem_private_key(path.read_bytes(), password.encode('utf-8') if password else None)
    require(isinstance(key, rsa.RSAPrivateKey) and 2048 <= key.key_size <= 8192, 'AUTHOR_KEY_TYPE_REJECTED')
    require(key.public_key().public_numbers() == trusted_public_key.public_numbers(), 'AUTHOR_PUBLIC_KEY_DOES_NOT_MATCH_CHANNEL')
    return key


def verify_envelope(data, public_key, expected_payload):
    envelope = decode(data)
    require(type(envelope) is dict and set(envelope) == {'SchemaVersion', 'Algorithm', 'Payload', 'Signature'}
            and envelope['SchemaVersion'] == 1 and envelope['Algorithm'] == 'RSA-SHA256', 'SIGNED_ENVELOPE_REJECTED')
    payload = base64.b64decode(envelope['Payload'], validate=True)
    require(payload == expected_payload, 'SIGNED_PAYLOAD_CHANGED')
    public_key.verify(base64.b64decode(envelope['Signature'], validate=True), payload, padding.PKCS1v15(), hashes.SHA256())


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('package', 'package-identity', 'channel', 'private-key', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--package-public-url', '--package-url', dest='package_url', required=True)
    parser.add_argument('--notes-file', type=Path)
    args = parser.parse_args(argv)
    stage = 'PUBLIC_INPUTS'
    try:
        require(sys.version_info >= (3, 11), 'PYTHON_311_REQUIRED')
        package = regular(args.package, 64 * 1024 * 1024)
        identity_path = regular(args.package_identity, 1048576)
        channel_path = regular(args.channel, 65536)
        private_identity = args.private_key.absolute().resolve()
        require(not any(same_file(path, private_identity) for path in (package, identity_path, channel_path)),
                'AUTHOR_KEY_USED_AS_PUBLIC_INPUT')
        output = args.output.absolute()
        require(not output.exists() and not output.is_symlink(), 'FRESH_OUTPUT_DIRECTORY_REQUIRED')
        for ancestor in output.parents:
            if ancestor.exists() or ancestor.is_symlink():
                info = ancestor.lstat()
                require(not ancestor.is_symlink() and not getattr(info, 'st_file_attributes', 0) & 0x400,
                        'LINKED_OUTPUT_REJECTED')
                require(stat.S_ISDIR(info.st_mode), 'OUTPUT_ANCESTOR_IS_NOT_A_DIRECTORY')
        output = output.resolve()
        package_url = public_package_url(args.package_url)
        identity_bytes = identity_path.read_bytes()
        identity = decode(identity_bytes)
        require(type(identity) is dict and valid_sha(identity.get('application_sha256')), 'APPLICATION_IDENTITY_REJECTED')
        package_sha, package_bytes = sha(package), package.stat().st_size
        channel_bytes, public_key = read_public_channel(channel_path)
        files = inspect_package(package, identity['application_sha256'])
        validate_identity(identity, package_sha, package_bytes, files)
        signer_path = regular(Path(__file__), 1048576)
        signer_sha = sha(signer_path)
        public_inputs = {package: package_sha, identity_path: digest(identity_bytes), channel_path: digest(channel_bytes),
                         signer_path: signer_sha}
        notes = ''
        if args.notes_file is not None:
            notes_path = regular(args.notes_file, 131072)
            require(not same_file(notes_path, private_identity), 'AUTHOR_KEY_USED_AS_RELEASE_NOTES')
            note_bytes = notes_path.read_bytes()
            notes = note_bytes.decode('utf-8-sig')
            require('PRIVATE KEY-----' not in notes.upper(), 'PRIVATE_KEY_PEM_IN_RELEASE_NOTES')
            public_inputs[notes_path] = digest(note_bytes)
        require(len(notes) <= 16000, 'RELEASE_NOTES_TOO_LONG')
        require(all(path != output and not path.is_relative_to(output) for path in public_inputs), 'PUBLIC_INPUT_INSIDE_OUTPUT')
        stage = 'AUTHOR_KEY'
        key = load_author_key(args.private_key, output, public_key)
        stage = 'SIGN_AND_VERIFY'
        feed = {'SchemaVersion': 1, 'Product': 'PianinoStudio', 'Version': VERSION, 'PackageUrl': package_url,
                'Length': package_bytes, 'Sha256': package_sha, 'Notes': notes}
        # Anonymous public UC transport: authenticated GoogleDrive selector
        # fields are deliberately absent, as in the verified published channel.
        payload = json.dumps(feed, ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode('utf-8')
        signature = key.sign(payload, padding.PKCS1v15(), hashes.SHA256())
        envelope = {'SchemaVersion': 1, 'Algorithm': 'RSA-SHA256',
                    'Payload': base64.b64encode(payload).decode('ascii'), 'Signature': base64.b64encode(signature).decode('ascii')}
        feed_bytes = encoded(envelope)
        verify_envelope(feed_bytes, public_key, payload)
        require(all(sha(path) == expected for path, expected in public_inputs.items()), 'PUBLIC_INPUT_CHANGED_DURING_SIGNING')
        stage = 'WRITE_VERIFIED_OUTPUT'
        output.mkdir(parents=True, exist_ok=False)
        feed_path = output / 'latest.staged.json'
        with feed_path.open('xb') as stream:
            stream.write(feed_bytes)
        require(feed_path.read_bytes() == feed_bytes, 'SIGNED_FEED_WRITE_DIFFERS')
        verify_envelope(feed_path.read_bytes(), public_key, payload)
        receipt = {'schema': 'pianino-staged-signature31710-v1', 'version': VERSION,
                   'package_url': package_url, 'package_sha256': package_sha, 'package_bytes': package_bytes,
                   'application_sha256': files[APP]['Sha256'],
                   'runtime_files_sha256': {name: row['Sha256'] for name, row in sorted(files.items())},
                   'package_identity_sha256': digest(identity_bytes), 'channel_sha256': CHANNEL_SHA,
                   'public_key_xml_sha256': KEY_SHA, 'feed_sha256': digest(feed_bytes), 'feed_bytes': len(feed_bytes),
                   'payload_sha256': digest(payload), 'signature_algorithm': 'RSA-SHA256',
                   'signer_sha256': signer_sha, 'signature_verified': True,
                   'private_key_exported': False, 'published': False}
        receipt.update({name: identity[name] for name in PROVENANCE_DIGESTS})
        require(all(sha(path) == expected for path, expected in public_inputs.items()), 'PUBLIC_INPUT_CHANGED_BEFORE_RECEIPT')
        receipt_bytes = encoded(receipt)
        receipt_path = output / 'signing-receipt.json'
        with receipt_path.open('xb') as stream:
            stream.write(receipt_bytes)
        require(receipt_path.read_bytes() == receipt_bytes, 'SIGNING_RECEIPT_WRITE_DIFFERS')
        print('STAGED_RELEASE_SIGNED_AND_VERIFIED_NO_PUBLICATION')
        print(json.dumps({'version': VERSION, 'package_sha256': package_sha,
                          'feed_sha256': receipt['feed_sha256'], 'feed_bytes': len(feed_bytes),
                          'signing_receipt_sha256': digest(receipt_bytes), 'published': False}, sort_keys=True))
        return 0
    except SigningRejected as error:
        print('STAGED_SIGNING_REJECTED_' + str(error), file=sys.stderr)
        return 1
    except Exception:
        # Provider errors can contain private file paths or sensitive PEM text.
        # Only the fixed phase is reported; no raw exception is printed.
        print('STAGED_SIGNING_FAILED_' + stage, file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
