"""Narrow compatibility rule for the pinned legacy runtime inventory.

The existing inventory still rejects links, nonempty state and changed/missing
code. UpdateDownloadCache's persistent zero-byte lease is the only new path.
Neither the pinned source nor any runtime/profile file is modified.
"""
from hashlib import sha256
from pathlib import Path

COMMON_SHA256 = '2ec87b63bb2fd69b9e9860b2ac96df9144fc5095c6ed8abc732ed3b15023cdf9'
ORIGINAL_PATTERN = r'Cache/profiles/[0-9a-f]{32}/(?:temporary/)?\.pianino-cache\.lock'
UPDATE_PATTERN = r'Cache/profiles/[0-9a-f]{32}/(?:(?:temporary|updates)/)?\.pianino-cache\.lock'
EMPTY_SHA256 = sha256(b'').hexdigest()


def install(common):
    """Keep the exact predecessor functions and extend only their path grammar."""
    if (sha256(Path(common.__file__).read_bytes()).hexdigest() != COMMON_SHA256
            or common.EMPTY_CACHE_LOCK_PATTERN not in (ORIGINAL_PATTERN, UPDATE_PATTERN)
            or common.EMPTY_CACHE_LOCK_SHA256 != EMPTY_SHA256):
        raise ValueError('Legacy runtime inventory source or empty-lock contract changed')
    common.EMPTY_CACHE_LOCK_PATTERN = UPDATE_PATTERN
