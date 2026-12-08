#!/usr/bin/env python3
"""Public pins and bounded readers for the owned 3.18.1 Full -> 3.18.2 fixture."""
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import stat
from urllib.parse import parse_qsl, urlsplit
import zipfile

VERSION = '3.18.2.0'
BASELINE_VERSION = '3.18.1.0'
HOTKEY_SCENARIOS = {'default': ('F2', 'F3', 'F4'), 'custom': ('F6', 'F4', 'F3')}
APP = 'Tower Unite Instrument Autoplayer.exe'
RUNNER = 'Pianino.RegressionTests.exe'
BASELINE = {
    'url': 'https://drive.google.com/uc?export=download&id=1x7_u51AHZsyBMjp_SQabV9YWPbhyzg8X',
    'sha256': '15dadd6fcdca8ca00758c1cb5a396c6f3af66b11a0d7f2c9c87188529356b5d0', 'bytes': 28339286,
}
# Optional historical corpus comparison only. The normal native gate receives
# its original 128 songs directly from the exact published 3.18.1 Full archive.
PLAYLIST = {
    'url': 'https://drive.google.com/uc?export=download&id=1ltKMa5DsQlDIPNjGi2Z3sN2i8R7FYjEy',
    'sha256': '97111719f7c29e8f6d9d6c4f9dd4e34ca0979df6f800d22a09095d0f35694220', 'bytes': 28178973,
}
# Exact largest member of the SHA-pinned, original 128-file corpus. Its
# 4,326,633-byte Blinding Lights file is legitimately larger than 4 MiB.
PLAYLIST_MAX_MEMBER_BYTES = 4326633
BASELINE_APP_SHA = 'cf7c24598e343221a03ef3621e57c436d914393953939360b2c443f2bd56489f'
BASELINE_UPDATER_SHA = '4a4309d45ebf4d569704975a59cc1de21879f86d145f721df266343e89223b8f'
CHANNEL_SHA = '0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9'
KEY_SHA = 'dd56b1f18b9f81edcf45b9b2268058f4ec5c64fb85bd9359499f4ec05a4b79de'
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
HARNESS_FILES = {
    'upgrade_contract3182.py', 'run_upgrade3182.py', 'export_upgrade3182.py', 'VerifyNativeUpgrade3182.cs',
    'download_public3182.py', 'WindowsEnvironment3182.ps1', 'pianino-private-upgrade3182.yml',
}
CHECKS = '''native_windows_host exact_published_baseline_loaded
default_known_folders_initially_absent original_trust_accepts_exact_signed_target
original_client_reads_exact_public_signed_feed exact_original_playlist_present
original_application_uses_default_local_profile original_client_downloads_exact_signed_package
pending_package_created_by_original_api original_entrypoint_started
exact_original_helper_process_started original_helper_job_binds_parent_target_and_signature
old_app_exits_normally_for_handoff new_main_window_acknowledges_exact_health_token
local_health_acknowledgement_matches_original_handoff author_usage_warning_observed_and_dismissed
independent_helper_completes_successfully installed_target_exe_exact
original_channel_retained local_user_data_retained_with_byte_identity
local_json_results_unchanged owned_original_snapshots_preserved
local_data_marker_and_migration_completed selected_settings_profiles_keys_models_preserved
user_sentinels_preserved original_128_playlist_files_preserved
rollback_available_after_real_handoff helper_log_confirms_real_health
new_application_remains_running new_application_window_visible
new_app_closes_normally selected_values_preserved_after_shutdown
new_settings_written_to_local_profile existing_hotkeys_preserved_after_update
manual_hud_settings_preserved_after_update neon_preferences_preserved_after_update same_profile_client_relaunch_closes_normally
existing_hotkeys_preserved_after_relaunch manual_hud_settings_preserved_after_relaunch neon_preferences_preserved_after_relaunch
external_known_folders_remain_absent
original_rollback_pointer_uses_local_backup native_rollback_uses_exact_target_helper
native_rollback_job_binds_owned_parent_and_target native_rollback_parent_exits_normally
native_rollback_helper_exits_successfully native_rollback_log_confirms_completion
native_rollback_finalizes_local_state_only native_rollback_restores_exact_baseline
native_rollback_reopens_original_main_window_and_warning native_rollback_closes_original_main_window_normally
native_rollback_preserves_all_selected_and_recognition_data native_rollback_preserves_hotkeys_and_manual_hud neon_preferences_preserved_after_rollback
native_rollback_default_local_relaunch_without_overrides
rollback_local_marker_and_external_roots_preserved'''.split()
PRESERVATION = ('user_data_preserved', 'recognition_queue_preserved', 'ready_midi_preserved',
                'ready_metadata_preserved', 'interrupted_job_preserved', 'selected_tempo_settings_preserved',
                'execution_profile_preserved', 'synthetic_key_preserved', 'model_workspace_files_preserved',
                'author_usage_warning_preserved', 'rollback_user_data_preserved',
                'completed_audio_analysis_preserved', 'interrupted_audio_analysis_preserved',
                'existing_hotkeys_preserved_after_update', 'existing_hotkeys_preserved_after_relaunch',
                'manual_hud_settings_preserved', 'rollback_hotkeys_and_manual_hud_preserved',
                'neon_preferences_preserved_after_update', 'neon_preferences_preserved_after_relaunch',
                'neon_preferences_preserved_after_rollback', 'final_normal_relaunch_preserves_all_user_data')
HUD_SETTINGS = {'Enabled': False, 'CenterX': .61, 'Top': .19, 'Width': .62,
                'Height': .43, 'Scale': 1.15, 'Opacity': .74, 'LookAheadMs': 5250}
NEON_SETTINGS = {'ReducedMotion': True, 'Destination': 1, 'Method': 1}
MIGRATION = (
    'default_known_folders_initially_absent',
    'default_profile_without_overrides',
    'local_health_acknowledgement_matches_original_handoff',
    'local_user_data_retained_with_byte_identity',
    'local_json_results_unchanged',
    'owned_original_snapshots_preserved',
    'local_data_marker_and_migration_completed',
    'new_settings_written_to_local_profile',
    'external_known_folders_remain_absent',
    'original_rollback_pointer_uses_local_backup',
    'native_rollback_finalizes_local_state_only',
    'native_rollback_default_local_relaunch_without_overrides',
    'rollback_local_marker_and_external_roots_preserved',
)


def require(condition, message='PRIVATE_CONTRACT_REJECTED'):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def regular(path, maximum=160 * 1024 * 1024):
    path = Path(path)
    for ancestor in (path, *path.parents):
        info = ancestor.lstat()
        require(not ancestor.is_symlink() and not getattr(info, 'st_file_attributes', 0) & 0x400, 'Linked input')
    info = path.stat()
    require(stat.S_ISREG(info.st_mode) and 0 <= info.st_size <= maximum, 'Invalid regular file')
    return path


def sha(path):
    with regular(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def unique_object(pairs):
    value = {}
    for key, item in pairs:
        require(key not in value, 'Duplicate JSON property')
        value[key] = item
    return value


def decode_json(data):
    return json.loads(data.decode('utf-8-sig'), object_pairs_hook=unique_object)


def read(path, maximum=16 * 1024 * 1024):
    return decode_json(regular(path, maximum).read_bytes())


def write_new(path, value):
    path = Path(path)
    require(not path.exists() and not path.is_symlink(), 'Preserve previous evidence')
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('x', encoding='utf-8', newline='\n') as stream:
        json.dump(value, stream, ensure_ascii=False, sort_keys=True, indent=2)
        stream.write('\n')


def safe(name):
    require(type(name) is str and name and '\\' not in name and ':' not in name and not name.startswith('/')
            and all(part and part not in ('.', '..') and not part.endswith(('.', ' ')) for part in name.split('/')),
            'Unsafe relative path')
    return name


def file_under(root, name):
    root = Path(root).absolute()
    result = root / safe(name)
    regular(result)
    require(result.resolve().is_relative_to(root.resolve()), 'Input escaped owned root')
    return result


def inventory(root):
    root = Path(root).absolute()
    result = {}
    for directory, names, files in os.walk(root, followlinks=False):
        for name in names:
            path = Path(directory) / name
            require(not path.is_symlink() and not getattr(path.stat(), 'st_file_attributes', 0) & 0x400, 'Linked directory')
        for name in files:
            path = Path(directory) / name
            relative = safe(path.relative_to(root).as_posix())
            require(relative.casefold() not in {key.casefold() for key in result}, 'Case-colliding inventory')
            result[relative] = sha(path)
    return result


def valid_sha(value):
    return type(value) is str and re.fullmatch('[0-9a-f]{64}', value) is not None


def public_drive_url(value):
    require(type(value) is str and len(value) <= 512, 'Invalid public URL')
    parsed = urlsplit(value)
    pairs = parse_qsl(parsed.query, keep_blank_values=True, strict_parsing=True, max_num_fields=2)
    require(parsed.scheme == 'https' and parsed.netloc == 'drive.google.com' and parsed.path == '/uc'
            and not parsed.fragment and len(pairs) == 2 and dict(pairs).get('export') == 'download'
            and {key for key, _ in pairs} == {'export', 'id'}
            and re.fullmatch('[A-Za-z0-9_-]{1,256}', dict(pairs)['id']) is not None, 'Invalid public Drive URL')
    return value


def validate_inputs(path, helper_root=None):
    value = read(path, 65536)
    require(set(value) == {'schema', 'version', 'baseline_version', 'candidate_source_tree_sha256',
                           'candidate_native_report_sha256', 'candidate_build_identity_sha256', 'application_sha256',
                           'feed', 'package', 'harness_files_sha256', 'private_key_included', 'publication_performed'},
            'Unexpected input fields')
    require(value['schema'] == 'pianino-upgrade-inputs3182-v1' and value['version'] == VERSION
            and value['baseline_version'] == BASELINE_VERSION and value['private_key_included'] is False
            and value['publication_performed'] is False, 'Input identity differs')
    require(all(valid_sha(value[key]) for key in ('candidate_source_tree_sha256', 'candidate_native_report_sha256',
                                                 'candidate_build_identity_sha256', 'application_sha256')), 'Invalid input digest')
    for role, limit in (('feed', 200000), ('package', 64 * 1024 * 1024)):
        row = value[role]
        require(type(row) is dict and set(row) == {'url', 'sha256', 'bytes'} and valid_sha(row['sha256'])
                and type(row['bytes']) is int and 0 < row['bytes'] <= limit, 'Invalid public input')
        public_drive_url(row['url'])
    require(value['feed']['url'] != 'https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb'
            and value['package'] != BASELINE and value['feed']['url'] != value['package']['url'], 'Staging requires distinct new inputs')
    helpers = value['harness_files_sha256']
    require(type(helpers) is dict and set(helpers) == HARNESS_FILES and all(valid_sha(h) for h in helpers.values()),
            'Harness closure differs')
    root = Path(helper_root) if helper_root is not None else Path(path).parent
    require(all(sha(file_under(root, name)) == expected for name, expected in helpers.items()), 'Harness bytes changed')
    return value


def verify_feed_shape(path, inputs):
    envelope = read(path, 200000)
    require(envelope.get('SchemaVersion') == 1 and envelope.get('Algorithm') == 'RSA-SHA256', 'Unsupported signed envelope')
    payload = decode_json(base64.b64decode(envelope['Payload'], validate=True))
    signature = base64.b64decode(envelope['Signature'], validate=True)
    require(256 <= len(signature) <= 1024, 'Invalid signature size')
    require(payload.get('SchemaVersion') == 1 and payload.get('Product') == 'PianinoStudio'
            and payload.get('Version') == VERSION and payload.get('PackageUrl') == inputs['package']['url']
            and payload.get('Sha256') == inputs['package']['sha256'] and payload.get('Length') == inputs['package']['bytes'],
            'Signed payload identifies different candidate bytes')
    # In the published client these fields select the authenticated Drive API
    # media endpoint. An anonymous uc URL must use the ordinary HTTPS transport.
    require(all(payload.get(name) is None or type(payload.get(name)) is str and payload[name] == ''
                for name in ('GoogleDriveFileId', 'GoogleDriveResourceKey')),
            'Anonymous public UC feed must not select Drive API transport')
    return payload


def inspect_update(path, version, app_sha):
    regular(path, 64 * 1024 * 1024)
    with zipfile.ZipFile(path) as archive:
        items = archive.infolist()
        expected = {'App/' + name for name in PRODUCTION_FILES} | {'update-manifest.json'}
        require(len(items) == len(expected) and {i.filename for i in items} == expected, 'Update membership differs')
        require(all(not i.is_dir() and not i.flag_bits & 1 and not stat.S_ISLNK(i.external_attr >> 16)
                    and i.file_size <= 64 * 1024 * 1024 for i in items)
                and sum(i.file_size for i in items) <= 160 * 1024 * 1024 and archive.testzip() is None, 'Invalid update ZIP')
        manifest = decode_json(archive.read('update-manifest.json'))
        require(manifest.get('SchemaVersion') == 1 and manifest.get('Product') == 'PianinoStudio'
                and manifest.get('Version') == version and manifest.get('EntryPoint') == APP, 'Update identity differs')
        rows = manifest['Files']
        files = {row['Path']: row for row in rows}
        require(len(rows) == len(files) == 24 and set(files) == PRODUCTION_FILES, 'Manifest membership differs')
        for name, row in files.items():
            data = archive.read('App/' + safe(name))
            require(type(row['Length']) is int and len(data) == row['Length'] and digest(data) == row['Sha256'], 'Update bytes differ')
        hashes = {name: row['Sha256'] for name, row in files.items()}
        require(hashes[APP] == app_sha and hashes['update-channel.json'] == CHANNEL_SHA, 'Executable/trust anchor differs')
        return hashes


def playlist_files(archive_path):
    require(sha(archive_path) == PLAYLIST['sha256'] and Path(archive_path).stat().st_size == PLAYLIST['bytes'], 'Playlist archive differs')
    prefix = 'Pianino_Studio_3.16.3_Keyboard/App/playlist/'
    result = {}
    with zipfile.ZipFile(archive_path) as archive:
        require(archive.testzip() is None, 'Playlist archive CRC failed')
        for item in archive.infolist():
            if not item.filename.startswith(prefix) or item.is_dir():
                continue
            name = 'playlist/' + safe(item.filename[len(prefix):])
            require(name.casefold() not in {n.casefold() for n in result} and not item.flag_bits & 1
                    and not stat.S_ISLNK(item.external_attr >> 16) and item.file_size <= PLAYLIST_MAX_MEMBER_BYTES, 'Invalid playlist member')
            result[name] = archive.read(item)
    require(len(result) == 128, 'Original playlist must have 128 files')
    return result


def baseline_files(archive_path, playlist_path=None):
    """Extract only the exact Full package's runtime, marker and original songs.

    No user profile is copied or invented. The public Full already contains an
    empty portable.mode, whose unchanged bytes are part of the native contract.
    An optional, separately pinned 3.16.3 Full may verify corpus provenance.
    """
    require(sha(archive_path) == BASELINE['sha256'] and Path(archive_path).stat().st_size == BASELINE['bytes'],
            'Published 3.18.1 Full ZIP differs')
    prefix = 'Pianino_Studio_3.18.1_Neon/App/'
    with zipfile.ZipFile(archive_path) as archive:
        items = archive.infolist()
        require(len(items) == 190 and len({i.filename.casefold() for i in items}) == len(items)
                and all(safe(i.filename) and not i.is_dir() and not i.flag_bits & 1
                        and not stat.S_ISLNK(i.external_attr >> 16) and i.file_size <= 64 * 1024 * 1024 for i in items)
                and sum(i.file_size for i in items) <= 160 * 1024 * 1024 and archive.testzip() is None,
                'Invalid baseline Full ZIP')
        files = {safe(i.filename[len(prefix):]): archive.read(i)
                 for i in items if i.filename.startswith(prefix)}
    songs = {name: data for name, data in files.items() if name.startswith('playlist/')}
    require(len(songs) == 128 and all(len(data) <= PLAYLIST_MAX_MEMBER_BYTES for data in songs.values())
            and set(files) == PRODUCTION_FILES | {'portable.mode'} | set(songs),
            'Baseline Full application membership differs')
    require(digest(files[APP]) == BASELINE_APP_SHA
            and digest(files['Pianino.Updater.exe']) == BASELINE_UPDATER_SHA
            and digest(files['update-channel.json']) == CHANNEL_SHA and files['portable.mode'] == b'',
            'Baseline Full executable, trust or marker differs')
    if playlist_path is not None:
        require(songs == playlist_files(playlist_path), 'Historical original playlist bytes differ')
    return files


