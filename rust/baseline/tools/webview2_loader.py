"""Verify and copy the pinned Microsoft SDK loader; never install a runtime."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[2] / "vendor" / "webview2-loader"
VERSION = "1.0.4402.50"
LOADER_SHA256 = "aab9cedc175f7c4173a864e4d8b5708ccde7a2bd5fd07ea7365e85944e6aaff3"
LICENSE_SHA256 = "0af8f1b807512aae39c2ac1aa4d0cae65cabecb6fd554b8439a5162a0d6eca55"


def verified():
    loader = (ROOT / "x64" / "WebView2Loader.dll").read_bytes()
    license_text = (ROOT / "LICENSE.txt").read_bytes()
    metadata = json.loads((ROOT / "UPSTREAM.json").read_text(encoding="utf-8"))
    if (metadata.get("package") != "Microsoft.Web.WebView2"
            or metadata.get("version") != VERSION
            or len(loader) != 195424
            or sha256(loader).hexdigest() != LOADER_SHA256
            or sha256(license_text).hexdigest() != LICENSE_SHA256):
        raise ValueError("WebView2 SDK loader or license does not match the pinned upstream bytes")
    offset, = struct.unpack_from("<I", loader, 60)
    if (loader[:2] != b"MZ" or loader[offset:offset + 4] != b"PE\0\0"
            or struct.unpack_from("<H", loader, offset + 4)[0] != 0x8664
            or struct.unpack_from("<H", loader, offset + 24)[0] != 0x20B
            or not struct.unpack_from("<H", loader, offset + 22)[0] & 0x2000):
        raise ValueError("expected pinned Windows x64 PE32+ DLL")
    return loader, license_text.decode("utf-8")


def install_loader(directory):
    loader, _ = verified()
    target = directory / "WebView2Loader.dll"
    if not directory.is_dir():
        raise ValueError("existing executable directory required")
    if target.exists():
        if target.read_bytes() != loader:
            raise ValueError("refusing to overwrite a different WebView2Loader.dll")
    else:
        with target.open("xb") as stream:
            stream.write(loader)
    if target.read_bytes() != loader:
        raise ValueError("WebView2 loader copy failed readback")
    print(f"WEBVIEW2_LOADER_VERIFIED sdk={VERSION} sha256={LOADER_SHA256}; installed runtime only")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    install_loader(parser.parse_args().directory)
