"""Download a connector-issued immutable artifact URL in verified HTTP ranges."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import urllib.request


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('url')
    parser.add_argument('metadata', type=Path)
    parser.add_argument('destination', type=Path)
    args = parser.parse_args()
    meta = json.loads(args.metadata.read_bytes())
    length = meta['size_in_bytes']
    digest = meta['digest']
    require(type(length) is int and length > 0, 'invalid expected size')
    require(isinstance(digest, str) and digest.startswith('sha256:') and len(digest) == 71,
            'invalid expected digest')
    temporary = args.destination.with_name(args.destination.name + '.downloading')
    require(not args.destination.exists() and not temporary.exists(), 'download path already exists')
    block = 8 * 1024 * 1024
    ranges = [(start, min(start + block, length) - 1) for start in range(0, length, block)]
    with temporary.open('xb') as output:
        output.truncate(length)
        fd = output.fileno()

        def fetch(span):
            start, end = span
            request = urllib.request.Request(args.url, headers={'Range': f'bytes={start}-{end}'})
            with urllib.request.urlopen(request, timeout=60) as response:
                require(response.status == 206, 'server did not honor exact byte range')
                require(response.headers.get('Content-Range') == f'bytes {start}-{end}/{length}',
                        'server returned a different byte range')
                offset = start
                while offset <= end:
                    raw = response.read(min(1024 * 1024, end + 1 - offset))
                    require(bool(raw), 'truncated HTTP range')
                    view = memoryview(raw)
                    while view:
                        written = os.pwrite(fd, view, offset)
                        require(written > 0, 'failed to write range bytes')
                        offset += written
                        view = view[written:]
                require(not response.read(1), 'range contains extra bytes')
            return end - start + 1

        with ThreadPoolExecutor(max_workers=4) as pool:
            received = sum(pool.map(fetch, ranges))
            require(received == length, 'range coverage is incomplete')
        os.fsync(fd)
    actual = hashlib.sha256(temporary.read_bytes()).hexdigest()
    require(temporary.stat().st_size == length and 'sha256:' + actual == digest,
            'download does not match the exact API size and SHA-256')
    # Publish only the complete, API-matched file; never overwrite an existing path.
    os.link(temporary, args.destination)
    temporary.unlink()
    print(json.dumps({'file': args.destination.name, 'bytes': length, 'sha256': actual,
                      'api_matched': True, 'http_ranges': len(ranges), 'workers': 4}))


if __name__ == '__main__':
    main()
