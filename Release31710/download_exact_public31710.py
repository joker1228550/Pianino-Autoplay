#!/usr/bin/env python3
# Public download/confirmation parser retained from the verified 3.17.2 workflow.
"""Download the exact public baseline, following at most one normal confirmation."""
import hashlib
from html.parser import HTMLParser
import http.cookiejar
import json
from pathlib import Path
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

FILE_ID = '1ltKMa5DsQlDIPNjGi2Z3sN2i8R7FYjEy'
EXPECTED_SHA = '97111719f7c29e8f6d9d6c4f9dd4e34ca0979df6f800d22a09095d0f35694220'
MAX_BYTES = 64 * 1024 * 1024
MAX_HTML = 1024 * 1024
ALLOWED_QUERY = {'id', 'export', 'confirm', 'uuid', 'at', 'authuser', 'resourcekey'}


def allowed_url(url):
    try:
        parts = urllib.parse.urlsplit(url)
        bad_origin = parts.scheme != 'https' or parts.username or parts.password or parts.port not in (None, 443) or parts.fragment
        query = urllib.parse.parse_qs(parts.query, keep_blank_values=True, max_num_fields=20)
    except ValueError:
        return False
    if bad_origin:
        return False
    if (parts.hostname, parts.path) not in {('drive.google.com', '/uc'), ('drive.usercontent.google.com', '/download')}:
        return False
    return (query.get('id') == [FILE_ID] and query.get('export') == ['download']
            and set(query) <= ALLOWED_QUERY and all(len(values) == 1 and len(values[0]) <= 8192 for values in query.values()))


class NoAutomaticRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, response, code, message, headers, new_url):
        return None


class DownloadPage(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.forms, self.current, self.words, self.password = [], None, [], False

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == 'form':
            self.current = {'action': attrs.get('action', ''), 'method': attrs.get('method', 'get').lower(),
                            'id': attrs.get('id', ''), 'fields': []}
            self.forms.append(self.current)
        if tag == 'input':
            self.password |= attrs.get('type', '').lower() == 'password'
            if self.current is not None and attrs.get('type', '').lower() == 'hidden' and attrs.get('name'):
                self.current['fields'].append((attrs['name'], attrs.get('value', '')))

    def handle_endtag(self, tag):
        if tag == 'form':
            self.current = None

    def handle_data(self, data):
        self.words.append(data)


def html_classification(page):
    text = ' '.join(page.words).casefold()
    denied = (
        ('quota-denied', ('download quota', 'quota exceeded', 'too many users have viewed or downloaded', 'download limit exceeded')),
        ('permission-denied', ('you need access', 'access denied', 'request access', 'permission denied', 'do not have permission', 'unable to access')),
        ('malware-denied', ('infected with a virus', 'infected file', 'malware detected', 'virus detected', 'violates our terms of service', 'flagged as abusive')),
        ('login-required', ('sign in to continue', 'please sign in', 'you must sign in', 'log in to continue')),
    )
    if page.password:
        return 'login-required'
    for classification, phrases in denied:
        if any(phrase in text for phrase in phrases):
            return classification
    if any(phrase in text for phrase in ("can't scan this file for viruses", 'cannot scan this file for viruses',
                                         'too large for google to scan for viruses')):
        return 'normal-download-confirmation'
    return 'unrecognized-html'


def confirmation_url(page, response_url):
    if html_classification(page) != 'normal-download-confirmation':
        return None
    candidates = []
    for form in page.forms:
        if form['method'] != 'get' or form['id'] != 'download-form':
            continue
        action = urllib.parse.urljoin(response_url, form['action'])
        parsed = urllib.parse.urlsplit(action)
        if parsed.fragment:
            continue
        fields = urllib.parse.parse_qsl(parsed.query, keep_blank_values=True) + form['fields']
        query = urllib.parse.urlencode(fields)
        target = urllib.parse.urlunsplit((parsed.scheme, parsed.netloc, parsed.path, query, ''))
        if allowed_url(target) and dict(fields).get('confirm') and len(fields) == len(dict(fields)):
            candidates.append(target)
    return candidates[0] if len(candidates) == 1 else None


def main(target):
    target = Path(target)
    if target.exists():
        raise ValueError('Destination already exists; preserve the earlier delivery')
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()), NoAutomaticRedirects())
    url = 'https://drive.usercontent.google.com/download?' + urllib.parse.urlencode({'id': FILE_ID, 'export': 'download'})
    deadline = time.monotonic() + 150
    for attempt in range(2):
        if not allowed_url(url):
            raise ValueError('Unapproved download endpoint, path or file ID')
        request = urllib.request.Request(url, headers={'User-Agent': 'PianoStudio-ExactBaselineValidation/1.0'})
        try:
            response = opener.open(request, timeout=30)
        except urllib.error.HTTPError as error:
            response = error
        temporary = target.with_name(target.name + '.attempt' + str(attempt))
        digest, count, preview = hashlib.sha256(), 0, bytearray()
        with response, temporary.open('xb') as stream:
            status = response.status
            content_type = response.headers.get_content_type()
            location = response.headers.get('Location')
            while True:
                if time.monotonic() >= deadline:
                    raise TimeoutError('Bounded baseline delivery deadline exceeded')
                block = response.read(1024 * 1024)
                if not block:
                    break
                count += len(block)
                if count > MAX_BYTES:
                    raise ValueError('Baseline response exceeds the bounded byte limit')
                stream.write(block); digest.update(block)
                preview.extend(block[:max(0, MAX_HTML - len(preview))])
        actual = digest.hexdigest()
        is_html = content_type in ('text/html', 'application/xhtml+xml') or bytes(preview).lstrip().lower().startswith((b'<!doctype html', b'<html'))
        page = DownloadPage()
        if is_html:
            page.feed(bytes(preview).decode('utf-8', errors='replace'))
        classification = html_classification(page) if is_html else ('archive' if bytes(preview[:4]) == b'PK\x03\x04' else 'other-response')
        print(json.dumps({'attempt': attempt + 1, 'http_status': status, 'content_type': content_type,
                          'bytes': count, 'actual_sha256': actual, 'classification': classification}), flush=True)
        if status == 200 and actual == EXPECTED_SHA and bytes(preview[:4]) == b'PK\x03\x04':
            temporary.replace(target)
            return 0
        if attempt != 0:
            raise ValueError('Exact baseline SHA did not match after the single allowed follow-up')
        if is_html and (count > MAX_HTML or classification in ('quota-denied', 'permission-denied', 'malware-denied', 'login-required')):
            raise ValueError('Baseline response is denied or exceeds the bounded confirmation page limit')
        if status == 200 and is_html:
            follow_up = confirmation_url(page, url)
        elif status in (301, 302, 303, 307, 308) and location:
            candidate = urllib.parse.urljoin(url, location)
            follow_up = candidate if allowed_url(candidate) else None
        else:
            follow_up = None
        if follow_up is None:
            raise ValueError('Baseline delivery refused: no permitted normal confirmation or same-file redirect')
        url = follow_up
    return 1


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser(description='Receive only one of the two exact public validation inputs.')
    parser.add_argument('role', choices=('source', 'playlist'))
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    pinned = json.loads(Path(__file__).with_name('inputs31710.json').read_text())[args.role]
    FILE_ID, EXPECTED_SHA = pinned['drive_id'], pinned['sha256']
    try:
        result = main(args.output)
        if result != 0:
            raise ValueError('Input delivery failed')
        if 'bytes' in pinned and args.output.stat().st_size != pinned['bytes']:
            raise ValueError('Pinned byte length mismatch')
    except Exception as error:
        print(json.dumps({'input': args.role, 'status': 'FAIL', 'error_type': type(error).__name__,
                          'reason': str(error)}), flush=True)
        raise SystemExit(1)

