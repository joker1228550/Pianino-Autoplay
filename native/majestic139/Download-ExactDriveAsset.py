"""Download one already-authorized Drive EXE and check its exact identity.

Allows at most one ordinary large-file confirmation and three same-file
redirects. Login, quota, permission and malware denial pages are failures.
No credentials, game data, or updater signing key are needed.
"""
import argparse
import hashlib
from html.parser import HTMLParser
import http.cookiejar
import json
from pathlib import Path
import re
import time
import urllib.error
import urllib.parse
import urllib.request


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, response, code, message, headers, target):
        return None


class Confirmation(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.forms, self.current, self.text, self.password = [], None, [], False

    def handle_starttag(self, tag, attributes):
        attributes = dict(attributes)
        if tag == "form":
            self.current = {"id": attributes.get("id"), "method": attributes.get("method", "get").lower(),
                            "action": attributes.get("action", ""), "fields": []}
            self.forms.append(self.current)
        if tag == "input":
            self.password |= attributes.get("type", "").lower() == "password"
            if self.current is not None and attributes.get("type", "").lower() == "hidden" and attributes.get("name"):
                self.current["fields"].append((attributes["name"], attributes.get("value", "")))

    def handle_endtag(self, tag):
        if tag == "form":
            self.current = None

    def handle_data(self, text):
        self.text.append(text)


def allowed_url(url, file_id):
    try:
        parts = urllib.parse.urlsplit(url)
        query = urllib.parse.parse_qs(parts.query, keep_blank_values=True, max_num_fields=20)
        return (parts.scheme == "https" and not parts.username and not parts.password and not parts.fragment
                and parts.port in (None, 443)
                and (parts.hostname, parts.path) in {("drive.google.com", "/uc"), ("drive.usercontent.google.com", "/download")}
                and query.get("id") == [file_id] and query.get("export") == ["download"]
                and set(query) <= {"id", "export", "confirm", "uuid", "at", "authuser", "resourcekey"}
                and all(len(values) == 1 and len(values[0]) <= 8192 for values in query.values()))
    except ValueError:
        return False


def next_confirmation(html, source_url, file_id):
    page = Confirmation()
    page.feed(html.decode("utf-8", errors="replace"))
    words = " ".join(page.text).casefold()
    denied = ("download quota", "quota exceeded", "too many users have viewed or downloaded", "download limit exceeded",
              "you need access", "access denied", "request access", "permission denied", "do not have permission",
              "unable to access", "infected with a virus", "infected file", "malware detected", "virus detected",
              "violates our terms of service", "flagged as abusive", "sign in to continue", "please sign in", "you must sign in")
    if page.password or any(phrase in words for phrase in denied):
        raise ValueError("Drive denied the download; no alternate access route is permitted")
    normal = ("can't scan this file for viruses", "cannot scan this file for viruses", "too large for google to scan for viruses")
    if not any(phrase in words for phrase in normal):
        raise ValueError("Drive returned an unrecognized HTML page")
    candidates = []
    for form in page.forms:
        if form["method"] != "get" or form["id"] != "download-form":
            continue
        action = urllib.parse.urlsplit(urllib.parse.urljoin(source_url, form["action"]))
        fields = urllib.parse.parse_qsl(action.query, keep_blank_values=True) + form["fields"]
        url = urllib.parse.urlunsplit((action.scheme, action.netloc, action.path, urllib.parse.urlencode(fields), action.fragment))
        if len(fields) == len(dict(fields)) and dict(fields).get("confirm") and allowed_url(url, file_id):
            candidates.append(url)
    if len(candidates) != 1:
        raise ValueError("No unique ordinary same-file download confirmation was present")
    return candidates[0]


def download(config, role, destination):
    item = config[role]
    file_id, expected_sha, expected_bytes = item["driveFileId"], item["sha256"], item["bytes"]
    if (not isinstance(file_id, str) or not re.fullmatch(r"[A-Za-z0-9_-]{10,200}", file_id)
            or "REPLACE" in file_id or not re.fullmatch(r"[a-f0-9]{64}", expected_sha)
            or type(expected_bytes) is not int or not 1024 <= expected_bytes <= 256 * 1024 * 1024):
        raise ValueError("Unresolved or invalid exact-input configuration")
    target = Path(destination)
    if target.exists():
        raise ValueError("The download destination already exists; do not overwrite previous evidence")
    target.parent.mkdir(parents=True, exist_ok=True)
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()), NoRedirect())
    url = "https://drive.usercontent.google.com/download?" + urllib.parse.urlencode({"id": file_id, "export": "download"})
    confirmed, redirects, deadline = False, 0, time.monotonic() + 180
    for attempt in range(5):
        if time.monotonic() >= deadline or not allowed_url(url, file_id):
            raise ValueError("Download exceeded its deadline or left the exact authorized Drive file")
        request = urllib.request.Request(url, headers={"User-Agent": "MajesticCache-ExactNativeValidation/1.0"})
        try:
            response = opener.open(request, timeout=30)
        except urllib.error.HTTPError as error:
            response = error
        temporary = target.with_name(target.name + ".attempt" + str(attempt))
        digest, size, preview = hashlib.sha256(), 0, bytearray()
        with response, temporary.open("xb") as output:
            status, content_type, location = response.status, response.headers.get_content_type(), response.headers.get("Location")
            while True:
                if time.monotonic() >= deadline:
                    raise TimeoutError("Exact-input download exceeded 180 seconds")
                block = response.read(1024 * 1024)
                if not block:
                    break
                size += len(block)
                if size > max(expected_bytes, 1024 * 1024):
                    raise ValueError("Response exceeded the exact expected input size")
                output.write(block)
                digest.update(block)
                preview.extend(block[:max(0, 1024 * 1024 - len(preview))])
        actual_sha = digest.hexdigest()
        if status == 200 and size == expected_bytes and actual_sha == expected_sha and preview[:2] == b"MZ":
            temporary.replace(target)
            print(json.dumps({"role": role, "status": "VERIFIED", "bytes": size, "sha256": actual_sha,
                              "normalConfirmationUsed": confirmed, "sameFileRedirects": redirects}))
            return
        is_html = content_type in ("text/html", "application/xhtml+xml") or preview.lstrip().lower().startswith((b"<!doctype html", b"<html"))
        if status in (301, 302, 303, 307, 308) and location and redirects < 3:
            url = urllib.parse.urljoin(url, location)
            redirects += 1
        elif status == 200 and is_html and size <= 1024 * 1024 and not confirmed:
            url = next_confirmation(preview, url, file_id)
            confirmed = True
        else:
            raise ValueError("Exact EXE download failed: HTTP %s, %s bytes, content type %s" % (status, size, content_type))
        temporary.unlink()
    raise ValueError("Exact-input download exceeded its bounded follow-up count")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", type=Path, required=True)
    parser.add_argument("--role", choices=("baseline", "fixed"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    arguments = parser.parse_args()
    try:
        download(json.loads(arguments.config.read_text(encoding="utf-8-sig")), arguments.role, arguments.output)
    except Exception as error:
        print(json.dumps({"role": arguments.role, "status": "FAIL", "errorType": type(error).__name__, "error": str(error)}))
        raise SystemExit(1)
