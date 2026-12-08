#!/usr/bin/env python3
"""Download exact public Drive bytes anonymously, with one ordinary confirmation."""
import argparse
import hashlib
from html.parser import HTMLParser
import http.cookiejar
import json
from pathlib import Path
import time
import urllib.error
import urllib.parse
import urllib.request

MAX_HTML = 1024 * 1024
ALLOWED_QUERY = {'id', 'export', 'confirm', 'uuid', 'at', 'authuser', 'resourcekey'}


def allowed_url(url, file_id):
    try:
        parts = urllib.parse.urlsplit(url)
        if parts.scheme != 'https' or parts.username or parts.password or parts.port not in (None, 443) or parts.fragment:
            return False
        query = urllib.parse.parse_qs(parts.query, keep_blank_values=True, max_num_fields=20)
    except ValueError:
        return False
    return ((parts.hostname, parts.path) in {('drive.google.com', '/uc'), ('drive.usercontent.google.com', '/download')}
            and query.get('id') == [file_id] and query.get('export') == ['download']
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
    if page.password:
        return 'login-required'
    for classification, phrases in (
        ('quota-denied', ('download quota', 'quota exceeded', 'too many users have viewed or downloaded', 'download limit exceeded')),
        ('permission-denied', ('you need access', 'access denied', 'request access', 'permission denied', 'do not have permission', 'unable to access')),
        ('malware-denied', ('infected with a virus', 'infected file', 'malware detected', 'virus detected', 'violates our terms of service', 'flagged as abusive')),
        ('login-required', ('sign in to continue', 'please sign in', 'you must sign in', 'log in to continue')),
    ):
        if any(phrase in text for phrase in phrases):
            return classification
    if any(phrase in text for phrase in ("can't scan this file for viruses", 'cannot scan this file for viruses', 'too large for google to scan for viruses')):
        return 'normal-download-confirmation'
    return 'unrecognized-html'


def confirmation_url(page, response_url, file_id):
    if html_classification(page) != 'normal-download-confirmation':
        return None
    candidates = []
    for form in page.forms:
        if form['method'] != 'get' or form['id'] != 'download-form':
            continue
        parsed = urllib.parse.urlsplit(urllib.parse.urljoin(response_url, form['action']))
        if parsed.fragment:
            continue
        fields = urllib.parse.parse_qsl(parsed.query, keep_blank_values=True) + form['fields']
        target = urllib.parse.urlunsplit((parsed.scheme, parsed.netloc, parsed.path, urllib.parse.urlencode(fields), ''))
        if allowed_url(target, file_id) and dict(fields).get('confirm') and len(fields) == len(dict(fields)):
            candidates.append(target)
    return candidates[0] if len(candidates) == 1 else None


def download(url, expected_sha, expected_bytes, target, receipt, kind, max_bytes):
    if target.exists() or receipt.exists():
        raise ValueError('Use new delivery and receipt paths')
    query = urllib.parse.parse_qs(urllib.parse.urlsplit(url).query)
    file_id = query.get('id', [None])[0]
    if not file_id or not allowed_url(url, file_id):
        raise ValueError('Only the exact supplied public Drive file is allowed')
    target.parent.mkdir(parents=True, exist_ok=True)
    record = {'schema': 'pianino-public-download3173-v1', 'url': url, 'file_id': file_id, 'expected_sha256': expected_sha,
              'expected_bytes': expected_bytes, 'anonymous': True, 'authorization_header': False, 'passed': False, 'responses': []}
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()), NoAutomaticRedirects())
    request_url = 'https://drive.usercontent.google.com/download?' + urllib.parse.urlencode({'id': file_id, 'export': 'download'})
    deadline = time.monotonic() + 180
    try:
        for attempt in range(2):
            if not allowed_url(request_url, file_id):
                raise ValueError('Unapproved endpoint or file identity')
            request = urllib.request.Request(request_url, headers={'User-Agent': 'PianoStudio-PublicUpgradeValidation/3.17.3'})
            try:
                response = opener.open(request, timeout=30)
            except urllib.error.HTTPError as error:
                response = error
            temporary = target.with_name(target.name + '.attempt' + str(attempt + 1))
            digest, count, preview = hashlib.sha256(), 0, bytearray()
            with response, temporary.open('xb') as stream:
                status, content_type, location = response.status, response.headers.get_content_type(), response.headers.get('Location')
                while True:
                    if time.monotonic() >= deadline:
                        raise TimeoutError('Bounded public delivery deadline exceeded')
                    block = response.read(1024 * 1024)
                    if not block:
                        break
                    count += len(block)
                    if count > max_bytes:
                        raise ValueError('Public response exceeds the bounded byte limit')
                    stream.write(block); digest.update(block)
                    preview.extend(block[:max(0, MAX_HTML - len(preview))])
            is_html = content_type in ('text/html', 'application/xhtml+xml') or bytes(preview).lstrip().lower().startswith((b'<!doctype html', b'<html'))
            page = DownloadPage()
            if is_html:
                page.feed(bytes(preview).decode('utf-8', errors='replace'))
            classification = html_classification(page) if is_html else ('archive' if bytes(preview[:4]) == b'PK\x03\x04' else 'data')
            observed = {'attempt': attempt + 1, 'http_status': status, 'content_type': content_type, 'bytes': count,
                        'sha256': digest.hexdigest(), 'classification': classification}
            record['responses'].append(observed); print(json.dumps(observed), flush=True)
            expected_type = bytes(preview[:4]) == b'PK\x03\x04' if kind == 'zip' else bytes(preview).lstrip().startswith(b'{')
            if status == 200 and digest.hexdigest() == expected_sha and (expected_bytes is None or count == expected_bytes) and expected_type:
                temporary.rename(target)
                record.update({'passed': True, 'sha256': digest.hexdigest(), 'bytes': count})
                return record
            if attempt != 0 or (is_html and (count > MAX_HTML or classification != 'normal-download-confirmation')):
                raise ValueError('Exact public bytes unavailable; no authentication or denial bypass is permitted')
            if status == 200 and is_html:
                follow_up = confirmation_url(page, request_url, file_id)
            elif status in (301, 302, 303, 307, 308) and location:
                candidate = urllib.parse.urljoin(request_url, location)
                follow_up = candidate if allowed_url(candidate, file_id) else None
            else:
                follow_up = None
            if follow_up is None:
                raise ValueError('No ordinary same-file redirect or confirmation')
            request_url = follow_up
        raise ValueError('Public delivery did not complete')
    except Exception as error:
        record['error_type'], record['error'] = type(error).__name__, str(error)
        raise
    finally:
        receipt.parent.mkdir(parents=True, exist_ok=True)
        with receipt.open('x', encoding='utf-8') as stream:
            json.dump(record, stream, ensure_ascii=False, indent=2); stream.write('\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--url', required=True); parser.add_argument('--sha256', required=True)
    parser.add_argument('--bytes', type=int); parser.add_argument('--max-bytes', type=int, required=True)
    parser.add_argument('--kind', choices=['zip', 'json'], required=True)
    parser.add_argument('--output', type=Path, required=True); parser.add_argument('--receipt', type=Path, required=True)
    args = parser.parse_args()
    download(args.url, args.sha256, args.bytes, args.output, args.receipt, args.kind, args.max_bytes)


