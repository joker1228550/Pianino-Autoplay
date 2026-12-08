#!/usr/bin/env python3
"""Required native usability scenarios, independent of visible-control counts.

The old 7,923 floor counted each visible button repeatedly. The approved
compact interface changes that count. This contract instead requires every
profile, page, keyboard behavior, player state and retained nested fixture.
It never changes an assertion result or treats a failed record as passing.
"""
import hashlib
import json
import re

SIZES = ((1008, 660), (1280, 800), (1720, 900))
SCALES = (100, 110, 125)
DENSITIES = ('comfortable', 'compact')
PAGES = ('MainTabPage', 'SettingsTabPage', 'CustomizeTabButton', 'VirtualPianoTabPage',
         'GenreTabPage', 'NotesTabPage', 'MidiFilesTabPage', 'PianoOnlineTabPage', 'SongRecognitionTabPage3170')
SECTIONS = ('interface', 'execution', 'preview', 'library', 'storage', 'connections', 'updates')
KEYBOARD = (
    'onset highlights both key colours and the highest supported C with one invalidation',
    'one thousand unchanged chord ticks do not invalidate the keyboard',
    'pause releases every highlighted key in one update',
    'one thousand paused ticks do not repaint the keyboard',
    'resume restores held visual keys immediately',
    'changing an existing pitch array releases the old key and displays its replacement',
    'an external clear cannot leave a stale cached chord after seeking or changing views',
    'existing notation highlights remain case insensitive and repeated sets do not repaint',
    'returning from notation highlights refreshes the actual sounding chord',
    'releasing the last note clears the keyboard without changing audio or playback state')
PLAYER = (
    'changing preparation, pause, resume and long-clock captions do not move or resize controls or change fonts',
    'native text measurement fits all playback actions and clocks longer than one day without ellipsis',
    'accessible action names and complete timeline descriptions follow the actual displayed state',
    'actual preview rows are contained and do not overlap')
CATALOG = (
    'MIDI layout assertions run on the visible page',
    'the real compact catalog stays within its page width without horizontal scrolling',
    'search, content and status share the actual bounded compact root',
    'search, usable card/browser area and footer have separate nonoverlapping vertical space',
    'the catalog shares the single visible transport instead of a duplicate parked player',
    'complete status, pager and active Cancel are reachable through the actual native viewport',
    'native search remains readable and reachable at this text scale',
    'search and compact commands neither overlap nor leave their header')


def required_markers():
    markers = []
    def add(prefix, count=1):
        markers.append((prefix, count))
    for scale in SCALES:
        for density in DENSITIES:
            for width, height in SIZES:
                case = '%dx%d-text%d-%s' % (width, height, scale, density)
                add(case + ': requested client size is available on this Windows desktop')
                add(case + ': adaptive library and shared transport remain reachable')
                for page in PAGES:
                    for text in ('global update notice and its action fit the shell',
                                 'page has a visible content area', 'page has no horizontal overflow'):
                        add(case + ' / ' + page + ': ' + text)
                for section in SECTIONS:
                    add(case + ': ' + section + ' uses vertical scrolling without horizontal clipping')
                for variant in ('-catalog', '-browser-layout-fixture'):
                    for text in CATALOG:
                        add(case + variant + ': ' + text)
                for group in ('sort', 'period', 'authors'):
                    add(case + '-catalog: real filter options remain available via catalog.filter.' + group)
                for owner in ('shared transport', 'shared catalog transport', 'shared Preview transport'):
                    for text in PLAYER:
                        add(case + ' / ' + owner + ': usability3140 ' + text)
                for text in KEYBOARD:
                    add(case + ': preview3140 ' + text)
                for text in (
                    'destination, method, Start, Pause and Stop keep their logical native keyboard order',
                    'the real score menu exposes execution scope and repeat beside the shared transport',
                    'the visible scope menu keeps the exact existing scope and repeat controllers',
                    'native keyboard navigation reaches volume and timeline after the transport',
                    'catalog uses the visible shared transport while retaining its existing playback controller',
                    'catalog transport keeps keyboard access to volume and timeline',
                    'Preview uses the visible shared transport while retaining its existing playback controller',
                    'Preview transport keeps keyboard access to volume and timeline'):
                    add(case + ': usability3180 ' + text)
                add(case + ': usability3140 caption, layout and keyboard-visual fixtures preserve the document and never start game playback')
                add(case + ': production browser layout gives its fixture at least a 320dp viewport')
                add(case + ': browser status and recovery actions are separate from the viewport and fully contained')
                add(case + ': layout changes preserve the document and do not start playback')
    add('usability3180 the actual score action opens the same native context menu with all three existing scope actions')
    add('usability3140 the real menu routes composition, selection and playlist to the existing scope without editing or playing a document')
    for text in ('a wide real window shows score and library separately',
                 'a narrow real window exposes a reachable explicit library action',
                 'opening the real library drawer preserves its saved content',
                 'closing the drawer and restoring the wide layout preserves document'):
        add('usability3180 ' + text)
    for scale in SCALES:
        for size in ('normal', 'minimum'):
            add('usability3140 quick actions text%d %s window:' % (scale, size))
    for text in ('the real quick-action search finds the update screen without requesting a channel',
                 'Down in the focused quick-action search transfers focus to a real result without key injection',
                 'an empty search result cannot activate a previous action',
                 'Escape clears an unsuccessful quick-action search and keeps the chooser open',
                 'the chosen quick action returns only its route identifier to the owner'):
        add('usability3140 ' + text, 3)
    add('usability3140 quick-action fixtures preserve the composition and do not execute any routed action')
    for scale in (100, 125):
        for width, height in ((1180, 720), (1008, 601)):
            suffix = '%dx%d-text%d;' % (width, height, scale)
            add('3170 empty playlist keeps its complete measured caption below the toolbar at ' + suffix)
            add('3170 empty playlist AddFiles has a fully reachable hit target after scrolling at ' + suffix)
    for text in (
        'the real multi-selection action queues the whole ordered selection',
        'an unchanged live queue reuses its presentation instead of rebuilding rows on each refresh',
        "a saved cursor/search session does not invalidate the queue's cached presentation",
        'the owned modeless queue window remains live and preserves an unchanged selection',
        'a controlled song transition updates the current row and preserves another selected addition by its stable key',
        'removing a displayed addition leaves the current song and original collection occurrences intact',
        'no-result library search exposes an actionable empty state and a clear button',
        'resetting local search restores library rows without replacing the accepted playback queue',
        'Escape in local search clears the query without navigating away from Studio',
        'visible queue rows and action buttons remain within their layout at requested 560×440',
        'visible queue rows and action buttons remain within their layout at requested 760×600',
        'library search and queue inspection/removal do not change the document, output route, or start playback'):
        add('3140 ' + text)
    add('update-dialog layout fixtures preserve the document and do not start playback')
    add('no real browser form or WebView2 environment was created')
    add('visible checks made no keyboard, audio, catalog HTTP, sheet-fetch or queued-download attempts')
    return tuple(markers)


def verify_usability_coverage(report, application_sha256, version='3.18.0.0'):
    if not isinstance(report, dict):
        return {'schema': 'pianino-usability-coverage3180-v1', 'passed': False, 'reason': 'invalid_report'}
    records = report.get('checks')
    if not isinstance(records, list) or not all(isinstance(r, dict) and type(r.get('passed')) is bool
            and isinstance(r.get('description'), str) for r in records):
        return {'schema': 'pianino-usability-coverage3180-v1', 'passed': False, 'reason': 'invalid_checks'}
    descriptions = [r['description'] for r in records]
    markers = required_markers()
    missing = [{'prefix': prefix, 'expected': count, 'observed': sum(d.startswith(prefix) for d in descriptions)}
               for prefix, count in markers if sum(d.startswith(prefix) for d in descriptions) != count]
    expected_profiles = ['%dx%d-text%d-%s' % (w, h, scale, density)
                         for scale in SCALES for density in DENSITIES for w, h in SIZES]
    profiles = report.get('scenarios', [])
    profiles_complete = (isinstance(profiles, list) and len(profiles) == 18
        and all(isinstance(p, dict) for p in profiles)
        and [p.get('id') for p in profiles] == expected_profiles
        and all(p.get('requested_client') == p.get('actual_client') and p.get('device_dpi') == report.get('actual_device_dpi') for p in profiles))
    update_cases = set()
    for description in descriptions:
        match = re.match(r'update-dialog-(current|available|prepared)-requested(640x560|800x650)-actual\d+x\d+-text125-advanced(True|False): release notes keep at least 180dp of reading space$', description)
        if match:
            update_cases.add(match.groups())
    expected_updates = {(state, size, expanded) for state in ('current', 'available', 'prepared')
                        for size in ('640x560', '800x650') for expanded in ('True', 'False')}
    native = (report.get('schema') == 'pianino-usability3140-native-v1'
        and report.get('application_version') == version and report.get('application_sha256') == application_sha256
        and report.get('native_windows_executed') is True and report.get('window_shown') is True
        and report.get('apartment') == 'STA' and report.get('controlled_usability_fixture_executed') is True
        and all(report.get(key) == 0 for key in ('input_attempts', 'audio_attempts', 'catalog_http_attempts', 'delegated_catalog_attempts')))
    failures = sum(not r['passed'] for r in records)
    coverage_complete = not missing and profiles_complete and update_cases == expected_updates
    return {'schema': 'pianino-usability-coverage3180-v1',
        'passed': native and coverage_complete and failures == 0 and report.get('failures') == 0 and report.get('result') == 'PASS',
        'coverage_complete': coverage_complete, 'native_identity_complete': native,
        'profiles': len(profiles), 'page_profiles_required': len(PAGES) * 18,
        'keyboard_cases_required': len(KEYBOARD) * 18, 'update_dialog_cases': len(update_cases),
        'required_named_markers': len(markers), 'required_named_records': sum(n for _, n in markers),
        'recorded_checks': len(records), 'failed_checks': failures, 'missing_markers': missing,
        'marker_contract_sha256': hashlib.sha256(json.dumps(markers, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()}
