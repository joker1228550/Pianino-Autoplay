"""Independent bounded readback for the internal Rust Full/Update candidate.

The outer packages remain unsigned. An ephemeral PNUP4 signature authenticates
only the exact inner Portable in the native test channel. Never accepts a
publisher release, installs software, opens a user profile or executes a PE.
"""
from hashlib import sha256
from collections import Counter
import argparse
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import struct
import sys
import zlib


ROOT = Path(__file__).resolve().parents[2]
PROFILE = "PianinoStudio/NeonPreview"
SCORE = "t08-tail.autoplay"
SCORE_SHA = "a34d4c949295740f8d11ca069ad85c9537260e267759bbfdbcdaa50b04e7cf15"
APP_PINS = {
    "A": dict(commit="b256717b56b2148da06ae710f828b6b07e898fd0",
              portable_sha256="9b2afe5edcd9646883badfbb3876ed52fe16cdc0f8943824b96fe46123d0fe8f",
              run_id=50586012727, sequence=16),
    "B": dict(commit="8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33",
              portable_sha256="c0b0b7853c541b1977c119bea8731684c376ba79eed0dd4f3c89a66f0ed471da",
              run_id=50612689036, sequence=17),
}
PACKAGE_NAMES = {
    "previous_full": "Previous_Full_CANDIDATE.zip",
    "full": "Pianino_Studio_3.18.7_Rust_Full_CANDIDATE.zip",
    "update": "Pianino_Studio_3.18.7_Rust_Update_CANDIDATE.zip",
}
PAYLOAD_ORDER = (
    "Pianino_Studio.exe", "pianino-profile.exe", "bank.bin", "WebView2Loader.dll",
    "README_RU.txt", "build.json", "THIRD_PARTY_NOTICES.txt", "SHA256SUMS.txt",
)
LEGACY_SCHEMA = "pianino-rust-portable-8-v1"
CURRENT_SCHEMA = "pianino-rust-portable-15-v1"
FONT_PAYLOAD_ORDER = (
    "fonts/Manrope-Bold.ttf", "fonts/Manrope-OFL.txt", "fonts/Manrope-Regular.ttf",
    "fonts/Manrope-SemiBold.ttf", "fonts/Unbounded-Medium.ttf",
    "fonts/Unbounded-OFL.txt", "fonts/font-provenance.json",
)
CURRENT_PAYLOAD_ORDER = (*PAYLOAD_ORDER[:-1], *FONT_PAYLOAD_ORDER, PAYLOAD_ORDER[-1])
PAYLOAD_ORDERS = {LEGACY_SCHEMA: PAYLOAD_ORDER, CURRENT_SCHEMA: CURRENT_PAYLOAD_ORDER}
PAYLOAD_LIMITS = {
    "Pianino_Studio.exe": 64 << 20, "pianino-profile.exe": 64 << 20,
    "bank.bin": 128 << 20, "WebView2Loader.dll": 2 << 20,
    "README_RU.txt": 64 << 10, "build.json": 64 << 10,
    "THIRD_PARTY_NOTICES.txt": 256 << 10, "SHA256SUMS.txt": 4 << 10,
    **{name: (1 << 20 if name.endswith(".ttf") else 16 << 10) for name in FONT_PAYLOAD_ORDER},
}
FRAME_NAMES = (
    "rust-candidate-full-home.png", "rust-candidate-update-library.png",
    "rust-candidate-rollback-library.png",
)
MAX_SMALL = 2 * 1024 * 1024
ORDINARY_WIDTHS = {b"PNDIAG01": 70, b"PNDIAG02": 96}
MAX_ORDINARY_JOURNAL = 73 + 256 * max(ORDINARY_WIDTHS.values())
SOURCE_FILES = (
    ".github/scripts/rust_candidate_receipt.py", ".github/scripts/rust_candidate_trial.py",
    ".github/scripts/rust_candidate_capture.py",
    ".github/scripts/rust_candidate_signatures.ps1", ".github/workflows/pianino-rust-candidate.yml",
    "Release3187Package/rust_contract.py", "Release3187Package/rust_candidate.py",
    "Release3187Package/rust_inputs.json",
    *("Release3187Upgrade/Current/" + name + ".rs" for name in
      ("manifest", "signed", "trial", "journal", "process", "supervisor", "deployment", "deployment_tests")),
    "Release3187Upgrade/Rust/selector.rs", "Release3187Upgrade/Rust/liveness.rs",
    "rust/crates/midi/src/legacy/json/reader.rs",
    "rust/crates/neon/src/trial_receipt.rs", "rust/baseline/tools/recognition_window.py",
    "rust/crates/neon/src/update_owner.rs",
    *("rust/crates/neon/src/update_owner/" + name + ".rs" for name in
      ("codec", "owner", "client", "tests")),
    "rust/crates/neon/src/update_owner_transport.rs",
    "rust/crates/neon/src/update_owner_transport/tests.rs",
    "rust/baseline/tools/diagnostic_disk.py", "rust/baseline/tools/profile_plan.py",
    "rust/fixtures/t08-tail.autoplay", "rust/rust-toolchain.toml",
    *("Release3180/Overlay/files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180/"
      + name.removeprefix("fonts/") for name in FONT_PAYLOAD_ORDER),
)
# The shared owner protocol now includes the separately negotiated update
# channel. Bind its complete source subtree even in the non-Setup helper.
SOURCE_FILES = tuple(dict.fromkeys((*SOURCE_FILES,
    "rust/crates/neon/src/update_owner/channel.rs",
    *(p.relative_to(ROOT).as_posix() for p in
      sorted((ROOT / "rust/crates/neon/src/update_owner/channel").rglob("*.rs"))),
)))
POLICY_CHANGES = (
    ("protocol", 0, "PNUP3"), ("inventory", 12, "UNBOUND"),
    ("channel", 3, "official"), ("platform", 2, "windows-arm64"),
    ("purpose", 4, "update"), ("product", 1, "PianinoStudio"),
    ("algorithm", 6, "RSA3072-SHA1-PKCS1"), ("key", 7, "0" * 64),
    ("digest", 11, "0" * 64), ("length", 10, None),
)


def require(ok, why):
    if not ok:
        raise ValueError(why)


def digest(data):
    return sha256(data).hexdigest()


def identity(value, width=64):
    require(type(value) is str and re.fullmatch(r"[0-9a-f]{%d}" % width, value),
            "invalid source or file identity")
    return value


def exact(actual, expected, label):
    require(type(actual) is type(expected), label + " type differs")
    if isinstance(expected, dict):
        require(actual.keys() == expected.keys(), label + " fields differ")
        for key in expected:
            exact(actual[key], expected[key], label + "." + key)
    elif isinstance(expected, list):
        require(len(actual) == len(expected), label + " count differs")
        for i, (a, b) in enumerate(zip(actual, expected)):
            exact(a, b, f"{label}[{i}]")
    else:
        require(actual == expected, label + " differs")


def parse_json(raw):
    def fields(pairs):
        value = {}
        for key, item in pairs:
            require(key not in value, "duplicate JSON field")
            value[key] = item
        return value

    require(len(raw) <= MAX_SMALL, "candidate JSON exceeds its bound")
    return json.loads(raw.decode("utf-8-sig"), object_pairs_hook=fields,
                      parse_constant=lambda _: (_ for _ in ()).throw(ValueError("nonfinite JSON")))


# An explicit internal acceptance run may use new, independently pinned
# producer artifacts. Historical callers keep the original immutable APP_PINS.
# Never derive these values from the package or native proof being verified.
EXPLICIT_PINS_SCHEMA = "pianino.rust-candidate.explicit-internal-pins.v1"
EXPLICIT_WORKFLOW = ".github/workflows/pianino-current-native-update.yml"


def validate_application_pins(raw, commit):
    identity(commit, 40)
    require(0 < len(raw) <= 8192, "invalid explicit pin size")
    doc = parse_json(raw)
    require(type(doc) is dict and set(doc) == {"schema", "scope", "proof_commit", "slots"},
            "invalid explicit pin document")
    exact(doc["schema"], EXPLICIT_PINS_SCHEMA, "explicit pin schema")
    exact(doc["scope"], "internal-test-only", "explicit pin scope")
    exact(doc["proof_commit"], commit, "explicit pin proof commit")
    slots = doc["slots"]
    require(type(slots) is dict and set(slots) == {"A", "B"}, "expected exactly A and B")
    for pin in slots.values():
        require(type(pin) is dict and set(pin) == {"commit", "portable_sha256", "run_id", "sequence"},
                "invalid explicit application pin")
        identity(pin["commit"], 40)
        identity(pin["portable_sha256"])
        require(type(pin["run_id"]) is int and 0 < pin["run_id"] < 2**63,
                "invalid explicit run identity")
        require(type(pin["sequence"]) is int and 1 <= pin["sequence"] < 2**63,
                "invalid explicit internal sequence")
    a, b = slots["A"], slots["B"]
    require(b["sequence"] == a["sequence"] + 1, "nonconsecutive internal sequence")
    require(all(a[key] != b[key] for key in ("commit", "portable_sha256", "run_id")),
            "identical or reused producer identity")
    return slots


def configure_application_pins(path, commit):
    global APP_PINS, SOURCE_FILES
    require(EXPLICIT_WORKFLOW not in SOURCE_FILES, "explicit pins already configured")
    path = Path(path)
    metadata = path.lstat()
    require(stat.S_ISREG(metadata.st_mode) and not getattr(metadata, "st_file_attributes", 0) & 0x400
            and 0 < metadata.st_size <= 8192, "invalid explicit pin file")
    with path.open("rb") as stream:
        raw = stream.read(8193)
    require(len(raw) == metadata.st_size, "explicit pin file changed during read")
    pins = validate_application_pins(raw, commit)
    require((ROOT / EXPLICIT_WORKFLOW).is_file(), "missing explicit proof workflow")
    APP_PINS = pins
    SOURCE_FILES = (*SOURCE_FILES, EXPLICIT_WORKFLOW)


def safe_relative(name):
    require(type(name) is str and 0 < len(name) <= 240, "invalid evidence path")
    path = PurePosixPath(name)
    require(not path.is_absolute() and str(path) == name and ".." not in path.parts
            and not any(c in name for c in ("\\", ":", "\0")), "unsafe evidence path")
    return path


def load_file(folder, row, maximum=MAX_SMALL):
    path = folder.joinpath(*safe_relative(row["file"]).parts)
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= maximum,
            "missing or oversized evidence: " + row["file"])
    data = path.read_bytes()
    exact(len(data), row["bytes"], "evidence length")
    exact(digest(data), identity(row["sha256"]), "evidence SHA-256")
    return data


def fixture_files():
    """One deliberately synthetic, checksummed and portable native library."""
    score = (ROOT / "rust/fixtures" / SCORE).read_bytes()
    require(digest(score) == SCORE_SHA and len(score) == 748, "tiny score source changed")
    managed = f"pn-import-1-1-0/{SCORE_SHA}.autoplay"
    title = "Проверка обновления · одна партия".encode("utf-8")
    name = managed.encode("ascii")
    index = (b"PNMUSIC5PNMUSIC1" + struct.pack("<QIIQB", 2, 1, 0, 1, 0)
             + bytes.fromhex(SCORE_SHA) + struct.pack("<I", len(title)) + title
             + struct.pack("<I", len(name)) + name)
    keys = b"PNSHORT1" + struct.pack("<53H", 117, 115, 114, *([0] * 50))
    return {
        PROFILE + "/shortcuts.v1": keys + sha256(keys).digest(),
        PROFILE + "/Music/music.pnlib": index + sha256(index).digest(),
        PROFILE + "/Music/" + managed: score,
        "User-preserved/opaque-new-format.json": b'{"synthetic":true,"unknownFutureData":1.2300e+02}\r\n',
        "User-preserved/original.txt": "Синтетический файл владельца; сохранить точно.\r\n".encode("utf-8"),
    }


def ordinary_diagnostic(name, raw, process):
    """The one real ordinary startup journal; never a general extra-file rule."""
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from diagnostic_disk import records

    pid(process)
    match = re.fullmatch(re.escape(PROFILE) +
                         r"/Diagnostics/runtime/session-([0-9a-f]{32})-([0-9a-f]{8})-00\.pndiag", name)
    require(match is not None and int(match[1], 16) > 0 and int(match[2], 16) == process,
            "ordinary journal path is not bound to the actual child PID")
    width = ORDINARY_WIDTHS.get(raw[:8])
    require(width is not None and 73 + 2 * width <= len(raw) <= 73 + 256 * width
            and (len(raw) - 73) % width == 0
            and raw[8:28] == bytes.fromhex(APP_PINS["B"]["commit"])
            and raw[28:33] == bytes([3, 18, 7, 1, 1]) and int.from_bytes(raw[33:41], "little") > 0,
            "ordinary journal source, version or Windows x64 header differs")
    events, tail = records(raw)
    require(not tail and len(events) >= 2 and events[0][0] == 1 and events[-1][0] == 3
            and all(e[0] == 2 for e in events[1:-1]), "ordinary journal did not close fully")
    for at in range(73, len(raw), width):
        frame = raw[at:at + width]
        phase, mode, dpi, backend, buffer = struct.unpack_from("<BBHBI", frame, 17)
        volume, midi, queue_phase, queue_items, flags, speed, lost = struct.unpack_from("<BBBHHBI", frame, 26)
        require(phase <= 9 and mode <= 4 and (dpi == 0 or 48 <= dpi <= 768)
                and backend <= 2 and buffer <= 1_000_000 and volume <= 100 and midi <= 4
                and (queue_phase <= 9 or queue_phase == 255)
                and (queue_items <= 10_000 or queue_items == 65535)
                and flags & ~0x01ff == 0 and (speed == 0 or 25 <= speed <= 200) and lost == 0,
                "ordinary journal state is not in its documented finite domain")
        if width == 96:
            # The typed V2 parser has verified clock and hashes. Ordinary
            # startup must not contain any manual route/finding/comment.
            require(frame[46:64] == bytes(18), "manual detail in ordinary startup journal")
    return dict(pid=process, source_commit=APP_PINS["B"]["commit"], records=len(events),
                first_kind=1, last_kind=3)


def verify_rsa(public, payload, signature):
    """Independent public-only RSA-3072 PKCS#1 v1.5 SHA-256 verification."""
    require(len(public) == len(signature) == 384 and public[0] >= 128,
            "wrong internal RSA3072 key/signature length")
    modulus = int.from_bytes(public, "big")
    value = int.from_bytes(signature, "big")
    require(0 < value < modulus and modulus & 1, "invalid RSA signature integer")
    tail = bytes.fromhex("3031300d060960864801650304020105000420") + sha256(payload).digest()
    expected = b"\0\1" + b"\xff" * (384 - len(tail) - 3) + b"\0" + tail
    require(pow(value, 65537, modulus).to_bytes(384, "big") == expected,
            "internal PNUP4 signature does not authenticate the original bytes")


def payload_order(files, schema=None):
    """Independent exact contracts; legacy proofs never inherit new members."""
    require(type(files) is dict, "Portable payload map differs")
    if schema is None:
        schema = next((key for key, order in PAYLOAD_ORDERS.items()
                       if len(files) == len(order) and set(files) == set(order)), None)
    require(type(schema) is str and schema in PAYLOAD_ORDERS, "unsupported Portable proof schema")
    order = PAYLOAD_ORDERS[schema]
    require(len(files) == len(order) and set(files) == set(order), "exact Portable payload set differs")
    return order


def inventory(files, schema=None):
    order = payload_order(files, schema)
    prefix = "PNFILES2\n" if order == PAYLOAD_ORDER else "PNFILES3\n"
    raw = prefix + "".join(f"{digest(files[name])}  {name}\n" for name in order)
    return digest(raw.encode("ascii"))


def _ordinary_payload_path(path, directory):
    meta = path.lstat()
    require((stat.S_ISDIR(meta.st_mode) if directory else stat.S_ISREG(meta.st_mode))
            and not stat.S_ISLNK(meta.st_mode)
            and not getattr(meta, "st_file_attributes", 0) & 0x400,
            "retained payload path is not ordinary: " + str(path))
    return meta


def _payload_directory(path, expected):
    """List at most the exact known root/font entries, without recursion."""
    _ordinary_payload_path(path, True)
    seen = set()
    with os.scandir(path) as entries:
        for entry in entries:
            require(entry.name in expected and entry.name not in seen, "unexpected retained directory member")
            seen.add(entry.name)
            _ordinary_payload_path(path / entry.name, expected[entry.name])
    require(seen == set(expected), "incomplete retained directory")


def retained_files(folder, expected, schema=None):
    """Read only one complete bounded release, retaining canonical relative paths."""
    order = payload_order(expected, schema)
    folder = Path(folder)
    require(".." not in folder.parts, "unsafe retained release path")
    folder = folder.absolute()
    for directory in (*reversed(folder.parents), folder):
        _ordinary_payload_path(directory, True)
    roots = {name: False for name in order if "/" not in name}
    fonts = {name.split("/", 1)[1]: False for name in order if name.startswith("fonts/")}
    if fonts:
        roots["fonts"] = True

    def check_tree():
        _payload_directory(folder, roots)
        if fonts:
            _payload_directory(folder / "fonts", fonts)

    check_tree()
    require(all(type(expected[name]) is bytes and 0 < len(expected[name]) <= PAYLOAD_LIMITS[name]
                for name in order) and sum(len(expected[name]) for name in order) <= 256 << 20,
            "expected retained payload exceeds its bound")
    values = {}
    for name in order:
        path = folder.joinpath(*PurePosixPath(name).parts)
        before = _ordinary_payload_path(path, False)
        require(before.st_size == len(expected[name]), "retained payload length differs: " + name)
        with path.open("rb") as stream:
            opened = os.fstat(stream.fileno())
            require(stat.S_ISREG(opened.st_mode) and (opened.st_dev, opened.st_ino) == (before.st_dev, before.st_ino),
                    "retained payload changed before read")
            raw = stream.read(len(expected[name]) + 1)
        after = _ordinary_payload_path(path, False)
        require((after.st_dev, after.st_ino, after.st_size) == (before.st_dev, before.st_ino, before.st_size),
                "retained payload changed during read")
        exact(raw, expected[name], "retained exact payload " + name)
        values[name] = raw
    check_tree()
    return values


def stage_mutation_label(name):
    return "stage-mutated-" + name.replace("/", "-").replace(".", "-")


def package_inputs(paths):
    """Read both Full candidates and their bound Update without extracting PE."""
    sys.path.insert(0, str(ROOT / "Release3187Package"))
    from rust_contract import read_candidate

    parsed = {}
    for role, slot, kind in (("previous_full", "A", "full"), ("full", "B", "full"),
                             ("update", "B", "update")):
        path = Path(paths[role]).resolve()
        pin = APP_PINS[slot]
        raw = path.read_bytes()
        kwargs = dict(expected_commit=pin["commit"])
        if role == "update":
            kwargs.update(previous=parsed["previous_full"].portable,
                          previous_sequence=APP_PINS["A"]["sequence"],
                          minimum_sequence=APP_PINS["A"]["sequence"])
        candidate = read_candidate(path, digest(raw), **kwargs)
        require(candidate.manifest["kind"] == kind
                and candidate.manifest["release_sequence"] == pin["sequence"]
                and candidate.portable.sha256 == pin["portable_sha256"],
                "wrong pinned Full/Update application or sequence")
        require(candidate.portable.inventory_sha256 == inventory(candidate.portable.files, candidate.portable.schema),
                "independent versioned Portable inventory differs")
        parsed[role] = candidate
    require(parsed["full"].portable.raw == parsed["update"].portable.raw,
            "Full/Update contain different target application bytes")
    return parsed


def package_rows(parsed):
    return {role: dict(file=PACKAGE_NAMES[role], bytes=len(value.raw), sha256=value.sha256,
                       kind=value.manifest["kind"], sequence=value.manifest["release_sequence"],
                       target=value.manifest["target"], previous=value.manifest["previous"])
            for role, value in parsed.items()}


def signature_inputs(parsed, commit):
    identity(commit, 40)
    packets = []
    for slot, role in (("A", "previous_full"), ("B", "full")):
        candidate = parsed[role]
        portable = candidate.portable
        fields = ["PNUP4", "PianinoStudio.Rust", "windows-x86_64", "internal-test",
                  "portable", "3.18.7", "RSA3072-SHA256-PKCS1", "@ANCHOR@",
                  str(APP_PINS[slot]["sequence"]), portable.source_commit,
                  str(len(portable.raw)), portable.sha256, inventory(portable.files, portable.schema), ""]
        packets.append(dict(name=slot, slot=slot, policy="valid", fields=fields))
        for label, at, replacement in POLICY_CHANGES:
            altered = list(fields)
            altered[at] = str(len(portable.raw) + 1) if replacement is None else replacement
            packets.append(dict(name=f"{slot}-{label}", slot=slot, policy=label, fields=altered))
    return dict(schema="pianino.rust-candidate.signature-inputs.v1", commit=commit,
                packages=package_rows(parsed), packets=packets)


def verify_signatures(folder, parsed, commit):
    record = parse_json((folder / "rust-candidate-signatures.json").read_bytes())
    expected_flags = dict(schema="pianino.rust-candidate.signatures.v1", commit=commit,
                          scope="ephemeral-internal-PNUP4-inner-portable-only",
                          outer_packages_signed=False, publisher_key_used=False,
                          private_key_exported=False, publication_ready=False)
    for key, value in expected_flags.items():
        exact(record.get(key), value, "signature receipt " + key)
    public = load_file(folder, record["public"], 384)
    require(len(public) == 384 and record["public"]["file"] == "rust-candidate-public.bin",
            "wrong ephemeral public key")
    inputs = parse_json(load_file(folder, record["input"]))
    expected = signature_inputs(parsed, commit)
    exact(inputs, expected, "signature input provenance")
    anchor = digest(public)
    rows = record["envelopes"]
    require(len(rows) == len(expected["packets"]) == 22, "incomplete signed controls")
    for row, packet in zip(rows, expected["packets"]):
        exact({key: row[key] for key in ("name", "slot", "policy")},
              {key: packet[key] for key in ("name", "slot", "policy")}, "envelope identity")
        fields = [anchor if field == "@ANCHOR@" else field for field in packet["fields"]]
        body = load_file(folder, row["manifest"], 2048)
        require(body == "\n".join(fields).encode("ascii"), "signed original PNUP4 bytes differ")
        verify_rsa(public, body, load_file(folder, row["signature"], 384))
    return record


def png(raw, width, height, scene):
    require(scene in ("home", "library-selected-one"), "unknown native capture scene")
    require(raw.startswith(b"\x89PNG\r\n\x1a\n") and len(raw) >= 45, "missing native PNG")
    offset, kinds, image = 8, [], bytearray()
    while offset < len(raw):
        require(offset + 12 <= len(raw), "truncated PNG")
        size, = struct.unpack_from(">I", raw, offset)
        kind = raw[offset + 4:offset + 8]
        body = raw[offset + 8:offset + 8 + size]
        require(len(body) == size and offset + 12 + size <= len(raw), "truncated PNG chunk")
        crc, = struct.unpack_from(">I", raw, offset + 8 + size)
        require(zlib.crc32(kind + body) & 0xffffffff == crc, "native PNG CRC differs")
        kinds.append(kind)
        if kind == b"IHDR":
            exact(struct.unpack(">IIBBBBB", body), (width, height, 8, 2, 0, 0, 0), "PNG format")
        elif kind == b"IDAT":
            image.extend(body)
        elif kind == b"IEND":
            require(size == 0 and offset + 12 == len(raw), "PNG trailing bytes")
        offset += size + 12
    require(kinds[0] == b"IHDR" and kinds[-1] == b"IEND" and kinds.count(b"IHDR") == 1,
            "PNG structure differs")
    require(640 <= width <= 1920 and 400 <= height <= 1080, "unexpected native client size")
    cap = height * (width * 3 + 1)
    decoder = zlib.decompressobj()
    pixels = decoder.decompress(image, cap + 1)
    require(len(pixels) == cap and decoder.eof and not decoder.unused_data
            and not decoder.unconsumed_tail, "PNG raster size differs")
    require(all(pixels[i * (width * 3 + 1)] == 0 for i in range(height)), "unexpected PNG filter")
    colors = Counter()
    selected_pixels = 0
    for row in range(height):
        scan = pixels[row * (width * 3 + 1) + 1:(row + 1) * (width * 3 + 1)]
        colors.update(zip(scan[::3], scan[1::3], scan[2::3]))
        if scene == "library-selected-one" and 150 <= row < 187:
            region = scan[36 * 3:(width - 36) * 3]
            selected_pixels += sum(rgb == (40, 39, 75) for rgb in zip(region[::3], region[1::3], region[2::3]))
    require(len(colors) >= 16, "blank native window image")
    palette = {name: colors[rgb] for name, rgb in (
        ("background", (8, 9, 20)), ("surface", (20, 22, 43)),
        ("border", (43, 48, 75)), ("cyan", (68, 255, 223)))}
    require(palette["background"] > 1000 and palette["border"] > 30 and palette["cyan"] > 20,
            "native frame lost its shared Neon palette")
    scene_region = None
    if scene == "home":
        require(palette["surface"] > 1000, "Home frame lost its surface palette")
    else:
        require(selected_pixels > ((width - 72) * 37) // 2,
                "selected Library row does not dominate its exact rendered rectangle")
        scene_region = dict(rect=[36, 150, width - 36, 187], rgb=[40, 39, 75], pixels=selected_pixels)
    return dict(colors=len(colors), palette=palette, scene_region=scene_region)


TRIALS = (
    ("ordinary-full", "B", "first", "Accepted"),
    ("previous-trial", "A", "first", "Accepted"),
    ("update-trial", "B", "first", "Accepted"),
    ("selected-candidate", "B", "launch-selected", "PreviouslyAccepted"),
    ("rollback", "A", "launch-selected", "PreviouslyAccepted"),
    ("failures-previous", "A", "first", "Accepted"),
    ("early-exit-first", "B", "first", "RetryManually"),
    ("early-exit-manual-retry", "B", "manual-retry", "Previous"),
    ("automatic-fallback", "A", "launch-selected", "PreviouslyAccepted"),
    ("bad-index", "B", "first", "RetryManually"),
    ("bad-keys", "B", "first", "RetryManually"),
    ("crash-prepid-retry", "B", "first", "Accepted"),
    ("crash-resumed-retry", "B", "manual-retry", "Accepted"),
)
OBSERVATIONS = (
    ("full-home", "B", False),
    ("previous-trial-home", "A", False), ("previous-trial-library", "A", True),
    ("update-trial-home", "B", False), ("update-trial-library", "B", True),
    ("selected-candidate-library", "B", True), ("rollback-library", "A", True),
    ("failures-previous-home", "A", False), ("failures-previous-library", "A", True),
    ("early-exit-first-home", "B", False), ("early-exit-manual-retry-home", "B", False),
    ("automatic-fallback-library", "A", True),
    ("bad-index-home", "B", False), ("bad-index-library", "B", False),
    ("bad-keys-home", "B", False), ("bad-keys-library", "B", True),
    ("crash-prepid-retry-home", "B", False), ("crash-prepid-retry-library", "B", True),
    ("crash-resumed-home", "B", False),
    ("crash-resumed-retry-home", "B", False), ("crash-resumed-retry-library", "B", True),
)
PROFILE_STAGES = ("initial", "ordinary-full", "updated-and-rolled-back", "two-exits",
                  "damaged-state-refused", "crash-prepid", "crash-recorded", "crash-resumed", "finished")
SELECTIONS = {"initial-selection": "A", "candidate-selection": "B", "manual-rollback": "A",
              "rollback-retained": "A", "two-exits-selection": "A"}
STATE_STAGES = (
    "ordinary-full-waiting", "ordinary-full-finished", "previous-trial-waiting", "previous-trial-finished",
    "initial-selection", "update-trial-waiting", "update-trial-finished", "candidate-selection",
    "selected-candidate-waiting", "selected-candidate-finished", "manual-rollback",
    "rollback-waiting", "rollback-finished", "rollback-retained", "failures-previous-waiting",
    "failures-previous-finished", "early-exit-first-waiting", "early-exit-first-finished",
    "early-exit-manual-retry-waiting", "early-exit-manual-retry-finished", "two-exits-selection",
    "automatic-fallback-waiting", "automatic-fallback-finished", "bad-index-waiting", "bad-index-finished",
    "bad-keys-waiting", "bad-keys-finished", "crash-prepid-pending", "crash-prepid-recovered",
    "crash-prepid-retry-waiting", "crash-prepid-retry-finished", "crash-recorded-pending",
    "crash-recorded-recovered", "crash-resumed-pending", "crash-resumed-recovered",
    "crash-resumed-retry-waiting", "crash-resumed-retry-finished",
)


def pid(value):
    require(type(value) is int and 0 < value < 2 ** 32, "invalid actual process ID")
    return value


def ready_frame(raw, package, process, nonce):
    identity(package)
    pid(process)
    identity(nonce, 32)
    require(int(nonce, 16) != 0 and raw ==
            f"PNREADY1 {package} {process} {nonce} profile index library-open\n".encode("ascii"),
            "raw child acknowledgement identity differs")


def journal(files):
    """Reconstruct durable state independently from exact saved native bytes."""
    allowed = {"profile.identity", "launch.pending", "selection", "rollback"}
    records = {slot: [] for slot in APP_PINS}
    pending = None
    require(re.fullmatch(rb"PNPROFILE1 [0-9a-f]{64}\n", files.get("profile.identity", b"")),
            "missing exact profile binding")
    for name, raw in files.items():
        if name in allowed:
            continue
        match = re.fullmatch(r"([0-9a-f]{64})\.([0-3])\.trial", name)
        require(match is not None, "unexpected updater journal record")
        package, number = match.groups()
        slots = [s for s, pin in APP_PINS.items() if pin["portable_sha256"] == package]
        require(len(slots) == 1, "journal references another package")
        fields = raw.decode("ascii").split()
        require(len(fields) == 6 and fields[0] == "PNTRIAL1" and fields[1] == package
                and fields[2] == number and fields[5] in ("Started", "Ready", "EarlyExit"),
                "invalid native trial journal frame")
        process, nonce = int(fields[3]), fields[4]
        pid(process)
        identity(nonce, 32)
        require(int(nonce, 16) != 0 and raw ==
                f"PNTRIAL1 {package} {number} {process} {nonce} {fields[5]}\n".encode("ascii"),
                "noncanonical native trial journal")
        records[slots[0]].append((int(number), process, nonce, fields[5]))
    routes = {}
    for slot, values in records.items():
        values.sort()
        require([r[0] for r in values] == list(range(len(values))), "torn or missing native trial record")
        accepted, seen = False, set()
        for number, process, nonce, event in values:
            require(not accepted, "record appended after acceptance")
            if number % 2 == 0:
                require(event == "Started" and nonce not in seen, "reused nonce or terminal without start")
                seen.add(nonce)
            else:
                require(values[number - 1][1:3] == (process, nonce) and event in ("Ready", "EarlyExit"),
                        "terminal record acknowledges another attempt")
                accepted = event == "Ready"
        routes[slot] = ("Accepted" if accepted else "Waiting" if len(values) % 2 else
                        "Trial" if not values else "RetryManually" if len(values) == 2 else "Previous")
    if "launch.pending" in files:
        match = re.fullmatch(rb"PNLAUNCH2 ([0-9a-f]{64}) ([0-9a-f]{32}) (Trial|Accepted)\n", files["launch.pending"])
        require(match is not None, "invalid current launch intent")
        package, nonce, kind = (part.decode("ascii") for part in match.groups())
        require(int(nonce, 16) != 0 and package in [p["portable_sha256"] for p in APP_PINS.values()], "unbound launch intent")
        pending = dict(package=package, nonce=nonce, kind=kind)
    for name, last in (("selection", None), ("rollback", "RESTORE")):
        if name not in files:
            continue
        prefix = f"PNSLOT1 {APP_PINS['A']['portable_sha256']} {APP_PINS['B']['portable_sha256']} "
        choices = [last] if last else ["A", "B"]
        require(files[name] in [(prefix + choice + "\n").encode("ascii") for choice in choices],
                "selection points to another installation or package")
    return dict(records=records, routes=routes, pending=pending, files=files)


def command_labels(schema=LEGACY_SCHEMA):
    require(type(schema) is str and schema in PAYLOAD_ORDERS, "unsupported native command schema")
    labels = []
    for slot in ("A", "B"):
        labels.extend(["verify-" + slot] + [f"verify-{slot}-{key}" for key, _, _ in POLICY_CHANGES])
        labels.extend(f"verify-{slot}-{key}" for key in
                      ("same-sequence", "older-sequence", "wrong-package", "swapped-signature",
                       "changed-payload", "changed-signature", "changed-public"))
    labels += ["stage-valid-before"]
    labels += [stage_mutation_label(name) for name in PAYLOAD_ORDERS[schema]]
    labels += ["stage-missing-" + name.replace(".", "-") for name in ("WebView2Loader.dll", "THIRD_PARTY_NOTICES.txt")]
    labels += ["stage-unexpected-file", "stage-valid-after", "stage-held-leases", "full-start",
               "previous-trial-duplicate", "initial-selection", "update-trial-duplicate", "candidate-selection",
               "manual-rollback", "rollback-retained", "failures-previous-duplicate", "early-exit-first-duplicate",
               "early-exit-first-recover", "automatic-retry-refused", "early-exit-manual-retry-duplicate",
               "two-exits-recover", "third-trial-refused", "two-exits-selection",
               "bad-index-duplicate", "bad-keys-duplicate"]
    for phase in ("prepid", "recorded", "resumed"):
        labels += [f"crash-{phase}-recover", f"crash-{phase}-recover-again"]
        if phase != "recorded":
            labels.append(f"crash-{phase}-retry-duplicate")
    return labels


def verified_line(slot):
    pin = APP_PINS[slot]
    return f"VERIFIED {pin['sequence']} {pin['commit']} {pin['portable_sha256']}"


def basename(value):
    require(type(value) is str and value and "\0" not in value, "invalid recorded command argument")
    return value.replace("\\", "/").rsplit("/", 1)[-1]


def renamed(value, name):
    return value[:-len(basename(value))] + name


def _verify_commands(document, folder, parsed):
    rows = document["commands"]
    schema = parsed["full"].portable.schema
    exact([r["label"] for r in rows], command_labels(schema), "exact native command coverage")
    require(len(rows) == (75 if schema == LEGACY_SCHEMA else 82), "native command count changed")
    by_name = {r["label"]: r for r in rows}
    anchor = digest((folder / "signatures/rust-candidate-public.bin").read_bytes())
    bases = {}
    for slot in ("A", "B"):
        argv = by_name["verify-" + slot]["argv"]
        require(type(argv) is list and len(argv) == 7, "native verifier argument count differs")
        exact([basename(argv[i]) for i in (0, 2, 3, 4, 5)],
              ["current-signed.exe", "rust-candidate-public.bin", f"rust-candidate-{slot}.manifest",
               f"rust-candidate-{slot}.sig", f"portable-{slot}.zip"], "native verifier input paths")
        exact([argv[1], argv[6]], [anchor, str(APP_PINS[slot]["sequence"] - 1)], "native trust anchor/floor")
        bases[slot] = argv
    valid_stage = by_name["stage-valid-before"]["argv"]
    exact(valid_stage, [bases["B"][0], "--hold", valid_stage[2], *bases["B"][1:]], "native staged verifier inputs")
    require(basename(valid_stage[2]) == "Altered-stage", "mutation stage is not isolated")
    for row in rows:
        label, argv = row["label"], row["argv"]
        stdout = load_file(folder, row["stdout"], 8192)
        stderr = load_file(folder, row["stderr"], 8192)
        expected_code, expected_out, refusal = 0, b"", False
        if label.startswith("verify-"):
            slot = label[7]
            base = bases[slot]
            suffix = label[9:] if len(label) > 8 else ""
            expected = list(base)
            if suffix:
                expected_code = 3
            else:
                expected_out = (verified_line(slot) + "\n").encode("ascii")
            if suffix in {p[0] for p in POLICY_CHANGES}:
                expected[3] = renamed(base[3], f"rust-candidate-{slot}-{suffix}.manifest")
                expected[4] = renamed(base[4], f"rust-candidate-{slot}-{suffix}.sig")
            elif suffix in ("same-sequence", "older-sequence"):
                expected[6] = str(APP_PINS[slot]["sequence"] + int(suffix == "older-sequence"))
            elif suffix == "wrong-package":
                expected[5] = bases["B" if slot == "A" else "A"][5]
            elif suffix == "swapped-signature":
                expected[4] = bases["B" if slot == "A" else "A"][4]
            elif suffix in ("changed-payload", "changed-signature", "changed-public"):
                at = {"changed-payload": 3, "changed-signature": 4, "changed-public": 2}[suffix]
                name = f"{slot}-{suffix}.bin"
                require(basename(argv[at]) == name, "wrong tamper input path")
                expected[at] = argv[at]
                original = (folder / "signatures" / basename(base[at])).read_bytes()
                require((folder / "invalid" / name).read_bytes() == bytes([original[0] ^ 1]) + original[1:],
                        "native negative did not receive the original-byte mutation")
            exact(argv, expected, label + " arguments")
        elif label.startswith("stage-"):
            expected = list(valid_stage)
            if label == "stage-held-leases":
                require(basename(argv[2]) == "Studio-B", "lease did not protect the actual candidate slot")
                expected[2] = argv[2]
            exact(argv, expected, label + " arguments")
            if label in ("stage-valid-before", "stage-valid-after", "stage-held-leases"):
                expected_out = (verified_line("B") + "\n").encode("ascii")
            else:
                expected_code = 3
        elif label == "full-start":
            exact([basename(a) for a in argv], ["Pianino_Studio.exe", "--ci"], "clean Full invocation")
        else:
            require(basename(argv[0]) == "current-supervisor.exe", "wrong native supervisor role")
            if label in SELECTIONS:
                require(len(argv) == 13 and argv[1] == ("rollback" if label == "manual-rollback" else "select"),
                        "selection did not use its native route")
                slot = SELECTIONS[label]
                expected_out = (verified_line("A") + "\n" + verified_line("B")
                                + f"\nSELECTED {slot} {APP_PINS[slot]['portable_sha256']}\n").encode("ascii")
            else:
                require(len(argv) == 10, "single-slot native route arguments differ")
                if label.endswith("-duplicate"):
                    expected_code, refusal = 3, True
                elif label in ("automatic-retry-refused", "third-trial-refused"):
                    expected_code, refusal = 3, True
                    require(argv[1] == ("first" if label == "automatic-retry-refused" else "manual-retry"),
                            "automatic/third retry used another route")
                    expected_out = (verified_line("B") + "\n").encode("ascii")
                else:
                    require(argv[1] == "recover", "recovery used a launching route")
                    terminal = ("Previous" if label == "two-exits-recover" else
                                "Trial" if label.startswith("crash-prepid-") else "RetryManually")
                    expected_out = (verified_line("B") + "\n" + terminal + "\n").encode("ascii")
        exact(row["exit_code"], expected_code, label + " native exit")
        exact(stdout, expected_out, label + " native stdout")
        if refusal:
            require(stderr.startswith(b"PNUP4 refused: ") and stderr.endswith(b"\n")
                    and len(stderr) < 1024 and b"STARTED" not in stderr, "missing native refusal diagnostic")
        else:
            exact(stderr, b"", label + " native stderr")


def _verify_crashes(document, states, folder):
    rows = document["helper_crashes"]
    exact([r["phase"] for r in rows], ["prepid", "recorded", "resumed"], "atomic launch fault boundaries")
    for row in rows:
        phase, process, helper = row["phase"], pid(row["child_pid"]), pid(row["helper_pid"])
        require(process != helper and type(row["helper_exit_code"]) is int and row["helper_exit_code"] != 0,
                "fault helper was not interrupted independently")
        require(type(row["child_exit_code"]) is int and 0 <= row["child_exit_code"] < 2 ** 32,
                "owned child exit code was not observed")
        exact(row["child_alive_before_helper_loss"], True, "owned child initially alive")
        exact(row["child_signalled"], True, "actual retained child handle signalled")
        require(type(row["child_exit_observed_ns"]) is int and 0 <= row["child_exit_observed_ns"] < 10_000_000_000,
                "bounded Job cleanup was not observed")
        require(len(row["argv"]) == 10 and basename(row["argv"][0]) == "current-fault.exe"
                and row["argv"][1] == "first", "fault used another helper or launch route")
        exact(row["image_sha256"], document["packages"]["full"]["target"]["files"][0]["sha256"], "fault child executable")
        expected = [verified_line("B")]
        if phase == "resumed":
            expected.append(f"STARTED {process}")
        expected.append(f"PAUSED {phase} {process}")
        exact(load_file(folder, row["stdout"], 8192), ("\n".join(expected) + "\n").encode("ascii"), "raw fault boundary")
        exact(load_file(folder, row["stderr"], 8192), b"", "fault helper stderr")
        before, after = (states[f"crash-{phase}-{s}"] for s in ("pending", "recovered"))
        pending = before["pending"]
        require(pending is not None and pending["kind"] == "Trial"
                and pending["package"] == APP_PINS["B"]["portable_sha256"], "missing durable crash intent")
        nonce = pending["nonce"]
        exact(before["records"]["A"], [], "unrelated crash slot")
        exact(after["records"]["A"], [], "unrelated recovered slot")
        require(after["pending"] is None, "recovery left a dead owned launch intent")
        if phase == "prepid":
            exact(before["records"]["B"], [], "pre-PID journal is empty")
            exact(after["records"]["B"], [], "pre-PID recovery did not invent Started")
            exact(after["routes"]["B"], "Trial", "pre-PID recovery route")
        else:
            exact(before["records"]["B"], [(0, process, nonce, "Started")], "durable suspended/resumed PID")
            exact(after["records"]["B"], [(0, process, nonce, "Started"), (1, process, nonce, "EarlyExit")],
                  "crash recovery acknowledged no library")
            exact(after["routes"]["B"], "RetryManually", "crash recovery route")
        if phase == "resumed":
            observation = next(r for r in document["observations"] if r["step"] == "crash-resumed-home")
            require(observation["pid"] == process, "resumed HWND belonged to another child")


def _verify_frames(document, trials, folder):
    rows = document["captures"]
    exact([r["file"] for r in rows], list(FRAME_NAMES), "actual native frame coverage")
    for row, label, step in zip(rows, ("ordinary-full", "update-trial", "rollback"),
                                ("ordinary-full-home", "update-trial-library", "rollback-library")):
        require(row["step"] == step and row["pid"] == trials[label]["pid"]
                and row["capture"] == "PrintWindow-owned-client", "capture is not from the acknowledged owned HWND")
        require(type(row["width"]) is int and type(row["height"]) is int, "invalid native PNG geometry")
        scene = "home" if label == "ordinary-full" else "library-selected-one"
        exact(row["scene"], scene, "explicit capture scene")
        raw = load_file(folder, row, 8 << 20)
        observed_pixels = png(raw, row["width"], row["height"], scene)
        exact({key: row[key] for key in observed_pixels}, observed_pixels, "actual PNG scene pixels")
        require(row["theme"] == "neon" and row["capture_flags"] in (1, 3), "unexpected native capture contract")
        if label != "ordinary-full":
            observation = next(r for r in document["observations"] if r["step"] == step)
            exact(observation["client"], [row["width"], row["height"]], "observed/captured owned client geometry")
    full = next(r for r in document["observations"] if r["step"] == "full-home")
    clean = next(r for r in document["clean_exits"] if r["label"] == "full-start")
    require(full["pid"] == clean["pid"], "clean Full observation/exit process differ")


def _verify_stage_controls(document, parsed):
    expected = []
    portable = parsed["full"].portable
    files = portable.files
    order = payload_order(files, portable.schema)
    for name in order:
        original = files[name]
        expected.append(dict(label=stage_mutation_label(name), file=name,
                             operation="flip-first-byte", before_sha256=digest(original),
                             after_sha256=digest(bytes([original[0] ^ 1]) + original[1:])))
    for name in ("WebView2Loader.dll", "THIRD_PARTY_NOTICES.txt"):
        expected.append(dict(label="stage-missing-" + name.replace(".", "-"), file=name,
                             operation="remove", before_sha256=digest(files[name]), after_sha256=None))
    exact(document["mutations"], expected, "exact versioned stage mutation controls")
    exact(document["lease_denials"], [dict(file=name, proof_api="CreateFileW", desired_access=0xC0000000,
                                         share_mode=7, creation_disposition=3, winerror=32)
                                     for name in ("portable-B.zip", *order)],
          "actual protected Portable and exact payload sharing violations")
    directories = []
    if portable.schema == CURRENT_SCHEMA:
        directories = [dict(file=name, proof_api="CreateFileW", desired_access=0x10000,
                            share_mode=7, creation_disposition=3,
                            flags_and_attributes=0x02000000, winerror=32)
                       for name in ("Studio-B", "Studio-B/fonts")]
    exact(document.get("directory_lease_denials", []), directories,
          "actual retained root and fonts directory sharing violations")


def verify(path, packages, commit):
    identity(commit, 40)
    folder = path.parent
    document = parse_json(path.read_bytes())
    flags = dict(schema="pianino.rust-candidate.native.v1", commit=commit, synthetic_profile=True,
                 profile_songs=1, migration_claimed=False, physical_input=False, physical_audio=False,
                 inference=False, user_playlist_used=False, outer_packages_signed=False,
                 publisher_signature_verified=False, production_installer=False, release_accepted=False,
                 application_ci_mode=True, ordinary_helper_verified=True, packages_unchanged=True, passed=True)
    for key, expected in flags.items():
        exact(document.get(key), expected, "native scope " + key)
    parsed = package_inputs(packages)
    exact(document["application_inputs"], APP_PINS, "application source pins")
    exact(document["packages"], package_rows(parsed), "candidate package binding")
    signatures = verify_signatures(folder / "signatures", parsed, commit)
    require(len(document["source_manifest"]) == len(SOURCE_FILES), "source evidence incomplete")
    for row, name in zip(document["source_manifest"], SOURCE_FILES):
        require(row["path"] == name and row["file"] == "source/" + name,
                "unexpected frozen proof dependency")
        require(load_file(folder, row) == (ROOT / name).read_bytes(), "proof source differs from the checked-out verifier")
    helper_names = {"normal": ("current-normal.exe", []),
                    "instrumented": ("current-supervisor.exe", ["current_native_proof"]),
                    "fault": ("current-fault.exe", ["current_native_proof", "current_trial_fault"]),
                    "verifier": ("current-signed.exe", [])}
    exact(set(document["helpers"]), set(helper_names), "helper roles")
    for role, (name, cfg) in helper_names.items():
        row = document["helpers"][role]
        require(row["file"] == name and row["cfg"] == cfg, "wrong native helper build role")
        raw = load_file(folder.parent / "helpers", row, 32 << 20)
        require(raw[:2] == b"MZ" and len(raw) > 1000, "missing exact native helper")
    compiler = load_file(folder, document["compiler"]).decode("utf-8-sig")
    require("rustc 1.88.0" in compiler and "host: x86_64-pc-windows-msvc" in compiler,
            "native helper compiler identity differs")
    require(len(document["profile_inventories"]) == len(PROFILE_STAGES), "profile preservation stages missing")
    fixture = fixture_files()
    ordinary = document["ordinary_diagnostic"]
    require(ordinary["file"] == "profiles/ordinary-full/" + ordinary["path"],
            "ordinary journal was not exported from its first completed startup")
    ordinary_raw = load_file(folder, ordinary, MAX_ORDINARY_JOURNAL)
    ordinary_pid = document["trials"][0]["pid"]
    exact({key: ordinary[key] for key in ("pid", "source_commit", "records", "first_kind", "last_kind")},
          ordinary_diagnostic(ordinary["path"], ordinary_raw, ordinary_pid), "observed ordinary diagnostic journal")
    for stage, value in zip(PROFILE_STAGES, document["profile_inventories"]):
        require(value["stage"] == stage, "profile preservation order differs")
        expected = fixture if stage == "initial" else {**fixture, ordinary["path"]: ordinary_raw}
        require(len(value["files"]) == len(expected), "profile file count differs")
        rows = {row["path"]: load_file(folder, row) for row in value["files"]}
        exact(rows, expected, "raw synthetic profile bytes " + stage)
    exact([row["stage"] for row in document["states"]], list(STATE_STAGES), "exact raw native state coverage")
    states = {}
    for row in document["states"]:
        require(row["stage"] not in states, "duplicate raw native state")
        raw = {item["path"]: load_file(folder, item, 1024) for item in row["files"]}
        require(len(raw) == len(row["files"]), "duplicate journal file")
        states[row["stage"]] = journal(raw)
    require(len(states) == 37 and len({s["files"]["profile.identity"] for s in states.values()}) == 1,
            "incomplete state coverage or profile identity changed")
    for label, slot in SELECTIONS.items():
        state = states[label]
        require(state["pending"] is None and state["routes"][slot] == "Accepted", "selected unacknowledged slot")
        exact(state["files"].get("selection"),
              f"PNSLOT1 {APP_PINS['A']['portable_sha256']} {APP_PINS['B']['portable_sha256']} {slot}\n".encode("ascii"),
              "durable native selection " + label)
        require(("rollback" in state["files"]) == (label in ("manual-rollback", "rollback-retained")),
                "manual rollback intent was lost or invented")
    require(len(document["trials"]) == len(TRIALS), "missing real native trial")
    trials, nonces = {}, set()
    for row, (label, slot, mode, terminal) in zip(document["trials"], TRIALS):
        exact([row[k] for k in ("label", "slot", "mode", "terminal")], [label, slot, mode, terminal], "trial identity")
        process, helper_pid = pid(row["pid"]), pid(row["helper_pid"])
        require(process != helper_pid, "helper is not the actual application child")
        ordinary = label == "ordinary-full"
        exact(row["application_ci_mode"], not ordinary, "ordinary/instrumented application")
        exact(row["metrics_observed"], not ordinary, "ordinary metric scope")
        expected_helper = helper_names["normal" if ordinary else "instrumented"][0]
        require(Path(row["argv"][0].replace("\\", "/")).name == expected_helper,
                "trial used another helper")
        require(row["argv"][1] == mode and len(row["argv"]) == (13 if mode == "launch-selected" else 10),
                "trial native route/argument count differs")
        if mode != "launch-selected":
            exact([basename(row["argv"][i]) for i in (4, 5, 6, 7, 8)],
                  [f"Studio-{slot}", "rust-candidate-public.bin", f"rust-candidate-{slot}.manifest",
                   f"rust-candidate-{slot}.sig", f"portable-{slot}.zip"], "trial signed package inputs")
            exact(row["argv"][9], str(APP_PINS[slot]["sequence"] - 1), "trial trusted floor")
        exact(row["helper_exit_code"], 0, "native helper terminal exit")
        portable = parsed["previous_full" if slot == "A" else "full"].portable
        exact(row["image_sha256"], digest(portable.files["Pianino_Studio.exe"]), "actual child executable")
        raw = load_file(folder, row["stdout"], 8192)
        exact(load_file(folder, row["stderr"], 8192), b"", "native helper stderr")
        start = states[label + "-waiting"]
        end = states[label + "-finished"]
        pending = start["pending"]
        require(pending is not None and pending["package"] == APP_PINS[slot]["portable_sha256"], "missing observed child launch intent")
        nonce = pending["nonce"]
        require(nonce not in nonces, "one-time challenge reused across launches")
        nonces.add(nonce)
        require(end["pending"] is None, "child exited but current launch intent remains")
        if mode == "launch-selected":
            require(pending["kind"] == "Accepted" and start["routes"][slot] == end["routes"][slot] == "Accepted",
                    "selected relaunch was not previously acknowledged")
            require(start["records"] == end["records"] and "ready" not in row, "selected relaunch forged a new receipt")
            expected = [verified_line("A"), verified_line("B"), f"SELECTED {slot} {APP_PINS[slot]['portable_sha256']}",
                        f"STARTED {process}", "EXIT 0"]
        else:
            require(pending["kind"] == "Trial" and start["routes"][slot] == "Waiting"
                    and start["records"][slot][-1][1:] == (process, nonce, "Started"), "waiting trial identity differs")
            expected = [verified_line(slot), f"STARTED {process}"]
            require(end["routes"][slot] == terminal, "saved terminal route differs")
            previous = start["records"][slot]
            require(end["records"][slot][:-1] == previous
                    and end["records"]["B" if slot == "A" else "A"] == start["records"]["B" if slot == "A" else "A"],
                    "trial rewrote an earlier durable journal record")
            if terminal == "Accepted":
                ready = load_file(folder, row["ready"], 160)
                ready_frame(ready, APP_PINS[slot]["portable_sha256"], process, nonce)
                require(end["records"][slot][-1][1:] == (process, nonce, "Ready"), "journal did not persist the real acknowledgement")
                expected += [ready.decode("ascii").rstrip("\n"), "ACCEPTED", "EXIT 0"]
            else:
                require("ready" not in row and row["child_exit_code"] == 91
                        and end["records"][slot][-1][1:] == (process, nonce, "EarlyExit"), "early exit promoted a trial")
                expected += [terminal, f"EXIT {row['child_exit_code']}"]
        exact(raw, ("\n".join(expected) + "\n").encode("ascii"), "actual supervisor stdout")
        if terminal in ("Accepted", "PreviouslyAccepted"):
            exact(row["child_exit_code"], 0, "clean child exit")
        if label == "update-trial":
            require(type(row["idle_before_action_ns"]) is int and 32_000_000_000 <= row["idle_before_action_ns"] < 180_000_000_000,
                    "late real acknowledgement was not exercised")
        else:
            exact(row["idle_before_action_ns"], 0, "unexpected idle scope")
        trials[label] = row
    for label, row in trials.items():
        expected_replay = trials["update-trial"]["ready"]["sha256"] if label.startswith("early-exit-") else None
        exact(row["foreign_stdin_sha256"], expected_replay, "foreign late frame was not exercised")
    require(len(document["observations"]) == len(OBSERVATIONS), "missing positive native UI observations")
    for row, (step, slot, library) in zip(document["observations"], OBSERVATIONS):
        damaged_keys = step.startswith("bad-keys-")
        expected = dict(step=step, slot=slot, home=1, notes=0, frame=0, audio=0,
                        library_open=int(library), library_count=1 if library else -1,
                        library_rows=1 if library else -1, library_marked=1 if library else -1,
                        library_current=0 if library else -1,
                        binding_error=int(damaged_keys),
                        bindings=[113, 114, 115] if step == "full-home" or damaged_keys else [117, 115, 114])
        exact({key: row[key] for key in expected}, expected, "observed application state")
        pid(row["pid"])
        require(type(row["client"]) is list and len(row["client"]) == 2
                and all(type(x) is int and 400 <= x <= 1920 for x in row["client"]), "invalid client geometry")
        label = step.removesuffix("-home").removesuffix("-library")
        if label in trials:
            require(row["pid"] == trials[label]["pid"], "UI observation belongs to another process")
    _verify_commands(document, folder, parsed)
    _verify_crashes(document, states, folder)
    expected_exits = [("full-start", "B")] + [(name, slot) for name, slot, _, terminal in TRIALS
                                                if terminal in ("Accepted", "PreviouslyAccepted")]
    require(len(document["clean_exits"]) == len(expected_exits) == 10, "clean native exits missing")
    for row, (label, slot) in zip(document["clean_exits"], expected_exits):
        exact([row["label"], row["slot"], row["code"]], [label, slot, 0], "clean exit")
        pid(row["pid"])
        if label in trials:
            require(row["pid"] == trials[label]["pid"], "clean exit belongs to another process")
    _verify_frames(document, trials, folder)
    _verify_stage_controls(document, parsed)
    return dict(schema="pianino.rust-candidate.summary.v1", commit=commit, passed=True,
                candidate_commit=APP_PINS["B"]["commit"], previous_commit=APP_PINS["A"]["commit"],
                candidate_portable_sha256=APP_PINS["B"]["portable_sha256"],
                native_commands=len(command_labels(parsed["full"].portable.schema)),
                native_trials=13, observations=21, native_frames=3,
                raw_states=37, profile_inventories=9, profile_songs=1, clean_exits=10,
                protected_profile_files=5, ordinary_runtime_journals=1,
                job_crash_boundaries=3, signed_envelopes=22,
                staged_file_mutations=len(payload_order(parsed["full"].portable.files)) + 2,
                actual_read_lease_denials=len(payload_order(parsed["full"].portable.files)) + 1,
                ordinary_helper_verified=True,
                source_files=len(SOURCE_FILES), internal_anchor_sha256=signatures["public"]["sha256"],
                inner_signature="ephemeral-PNUP4-only", outer_packages_signed=False,
                production_installer=False, release_accepted=False, user_playlist_used=False,
                receipt_sha256=digest(path.read_bytes()),
                **({"actual_directory_lease_denials": 2}
                   if parsed["full"].portable.schema == CURRENT_SCHEMA else {}))


def self_test():
    """Small protocol/parser controls; these are not native execution evidence."""
    rejected = 0

    def rejects(call):
        nonlocal rejected
        try:
            call()
        except (ValueError, KeyError, TypeError, UnicodeError, struct.error):
            rejected += 1
        else:
            raise AssertionError("damaged bounded evidence was accepted")

    # Explicit pins are validated independently from native proof/package
    # inputs. Validate both normal and negative cases without changing defaults.
    import copy
    explicit_commit = "e" * 40
    explicit = dict(schema=EXPLICIT_PINS_SCHEMA, scope="internal-test-only",
                    proof_commit=explicit_commit, slots=copy.deepcopy(APP_PINS))
    def encode(value):
        return json.dumps(value, allow_nan=False).encode("utf-8")
    exact(validate_application_pins(encode(explicit), explicit_commit), APP_PINS,
          "explicit historical-shaped application pins")
    for field, value in (("schema", "unknown"), ("scope", "production"),
                         ("proof_commit", "f" * 40), ("extra", True)):
        changed = copy.deepcopy(explicit)
        changed[field] = value
        rejects(lambda changed=changed: validate_application_pins(encode(changed), explicit_commit))
    for field, value in (("commit", "bad"), ("portable_sha256", "0"),
                         ("run_id", True), ("run_id", 0), ("sequence", False),
                         ("sequence", explicit["slots"]["A"]["sequence"] + 2)):
        changed = copy.deepcopy(explicit)
        changed["slots"]["B"][field] = value
        rejects(lambda changed=changed: validate_application_pins(encode(changed), explicit_commit))
    for field in ("commit", "portable_sha256", "run_id"):
        changed = copy.deepcopy(explicit)
        changed["slots"]["B"][field] = changed["slots"]["A"][field]
        rejects(lambda changed=changed: validate_application_pins(encode(changed), explicit_commit))
    rejects(lambda: validate_application_pins(b'{"schema":1,"schema":2}', explicit_commit))
    rejects(lambda: validate_application_pins(b" " * 8193, explicit_commit))
    package, nonce, process = APP_PINS["B"]["portable_sha256"], "1234567890abcdef" * 2, 4217
    ready = f"PNREADY1 {package} {process} {nonce} profile index library-open\n".encode("ascii")
    ready_frame(ready, package, process, nonce)
    for data in (ready[:-1], ready + b"\n", ready.replace(b"4217", b"4218"),
                 ready.replace(b"library-open", b"window-open"), ready.replace(package.encode(), b"0" * 64)):
        rejects(lambda data=data: ready_frame(data, package, process, nonce))
    base = {"profile.identity": b"PNPROFILE1 " + b"a" * 64 + b"\n"}

    def record(number, event, token=nonce):
        return f"PNTRIAL1 {package} {number} {process} {token} {event}\n".encode("ascii")

    first = {**base, package + ".0.trial": record(0, "Started")}
    waiting = {**first, "launch.pending": f"PNLAUNCH2 {package} {nonce} Trial\n".encode("ascii")}
    exact(journal(base)["routes"]["B"], "Trial", "empty bounded journal")
    exact(journal(waiting)["routes"]["B"], "Waiting", "actual Started journal")
    accepted = {**first, package + ".1.trial": record(1, "Ready")}
    exact(journal(accepted)["routes"]["B"], "Accepted", "matched acknowledgement journal")
    early = {**first, package + ".1.trial": record(1, "EarlyExit")}
    exact(journal(early)["routes"]["B"], "RetryManually", "first failed attempt")
    second_nonce = "e" * 32
    twice = {**early, package + ".2.trial": record(2, "Started", second_nonce),
             package + ".3.trial": record(3, "EarlyExit", second_nonce)}
    exact(journal(twice)["routes"]["B"], "Previous", "second failed attempt")
    for value in (
        {**first, package + ".1.trial": record(1, "Ready", "f" * 32)},
        {**base, package + ".1.trial": record(1, "Ready")},
        {**accepted, package + ".2.trial": record(2, "Started", second_nonce)},
        {**early, package + ".2.trial": record(2, "Started")},
        {**waiting, "launch.pending": waiting["launch.pending"] + b"\n"},
        {**first, package + ".0.trial": record(0, "Started").replace(b"4217", b"0")},
        {**first, "untracked": b"unknown"},
        {**base, "selection": b"PNSLOT1 " + b"0" * 64 + b" A\n"},
    ):
        rejects(lambda value=value: journal(value))
    public = bytes.fromhex(
        'de511acce463db2d942570ba169e9821bacdbcaf5afd3e5f74bc7c2f4fd0e7927a927e9dbdc59fff63e5991fc14e147f'
        '87ccc792abdd0826d97e6486154d76918318c84427f5e6de993bcec8578d4b0cf9fb5cf062b0f90e49d4feb288a46f27'
        '4bdc692bf7060cabfc98c35824226020aa14d4ab1c81121f396be284bde41b9b35d385106ee9a43d0099c25ef57aa0da'
        'db1d78e11dce61cfdde30a9caadf8d4d6d305a7d6e7c4c893152c2fa885cf481d09f5230d2f49d27da574a804fc5451d'
        '28b81e0bebbe5aed024f1ff028cfa30597b3936472ce1f935e3ddb25813d07e5384586332d5fda754d8d527a48b24860'
        '31dd826c88eea244dcf72d650d4d0254cfa205a97f51dfa3064852f862bd38cd7541ef9aab8698a27b281794c0de4e06'
        'fe4706ebcd5df81cd436b17c711872d0f9b870f59f14d6b2a2653b2f344bcddbf9080a77a5b72e415ae358b467199d89'
        '44d0dc02b275336adce3685efffeda1547030e0af7406f36d4c2818e6e064efdc2647b2e5947d34f4e75bbf75a9ffda3')
    signature = bytes.fromhex(
        'aa5ffd7676f7930a271244da44abbd71622a1a7b65462e3b599563daf21edc7809ff20e333d21c045684f40930bcfabb'
        '2bb60546ed5c5f84f0a5c6f1a301b470a7568a813846000bd1b13e6f58b0422a32a928f0bd5238090da75e9a718b0ed4'
        '29f8ab784cd88e4019e65e62e03e93c10d21d8590f789c79a4b096de3da517298d2e34c6595ee9fc3b216d5b52b8bd96'
        '1f8a073ebf44429c7b6d2d0428b0738f19e975d1b84232de5cad4631e394393862f25690e07086c9d533c18f1b83917e'
        '26e7bd753f945e6e178cb0fadf998b51a9ed66dcb829211c893bc858a9a19bef462c9ec3a9f65b6b011f4b3e99c6b25e'
        '1c04cb055326d22d2c06be6c3be0e0c3b2548cc692240141d47b234e92f160786e0d3d09943b4f050a6f68757fa5f3a2'
        'ce91a34709cd7837c15cab7fbe4070f9bb039bd31ea4a246b721a0384d7e90452c435bed5f70e549580718aa2e1796cf'
        '035a16293637c1829fb42e0d7b5bec1a7b78790679c66e7edc6f88fb804cd1feeb23c3c37a7c3fe2331c7476fdddd2ba')
    payload = b"PNUP4 bounded public verification self-test\n"
    verify_rsa(public, payload, signature)
    rejects(lambda: verify_rsa(public, payload + b"x", signature))
    rejects(lambda: verify_rsa(public, payload, bytes([signature[0] ^ 1]) + signature[1:]))
    rejects(lambda: verify_rsa(public[:-1], payload, signature))
    rejects(lambda: parse_json(b'{"passed":true,"passed":false}'))
    rejects(lambda: parse_json(b'{"count":NaN}'))
    for name in ("../outside", "/absolute", "C:/outside", "a\\b", "a/../b", "a//b"):
        rejects(lambda name=name: safe_relative(name))
    rejects(lambda: exact(True, 1, "strict type"))
    fixture = fixture_files()
    require(len(fixture) == 5 and len(fixture[PROFILE + "/shortcuts.v1"]) == 146, "bounded fixture changed")
    for name in (PROFILE + "/shortcuts.v1", PROFILE + "/Music/music.pnlib"):
        raw = fixture[name]
        require(sha256(raw[:-32]).digest() == raw[-32:], "synthetic profile checksum differs")
    diagnostic_name = PROFILE + f"/Diagnostics/runtime/session-{'1' * 32}-{process:08x}-00.pndiag"
    for magic, width in ORDINARY_WIDTHS.items():
        header = magic + bytes.fromhex(APP_PINS["B"]["commit"]) + bytes([3, 18, 7, 1, 1]) + struct.pack("<Q", 1)

        def diagnostic_event(number, kind, volume=50, *, clock=None, routes=0):
            body = struct.pack("<QQBBBHBIBBBHHBI", number, 1, kind, 0, 0, 96, 0, 0,
                               volume, 0, 255, 65535, 2, 100, 0)
            if magic == b"PNDIAG02":
                body += struct.pack("<Q", number if clock is None else clock) + routes.to_bytes(16, "little") + bytes(2)
            return body + sha256(body).digest()

        prefix = header + sha256(header).digest()
        first = diagnostic_event(1, 1)
        closed = prefix + first + diagnostic_event(2, 3)
        exact(ordinary_diagnostic(diagnostic_name, closed, process)["records"], 2, "complete typed startup journal")
        rejects(lambda: ordinary_diagnostic(diagnostic_name, closed, process + 1))
        rejects(lambda: ordinary_diagnostic(diagnostic_name, closed[:-1], process))
        rejects(lambda: ordinary_diagnostic(diagnostic_name, closed[:-1] + bytes([closed[-1] ^ 1]), process))
        wrong_header = header[:8] + bytes(20) + header[28:]
        rejects(lambda: ordinary_diagnostic(diagnostic_name, wrong_header + sha256(wrong_header).digest() + closed[73:], process))
        rejects(lambda: ordinary_diagnostic(diagnostic_name, prefix + first + diagnostic_event(2, 2), process))
        rejects(lambda: ordinary_diagnostic(diagnostic_name, prefix + first + diagnostic_event(2, 3, 101), process))
        # Exact 256-record bound, not a free-form added-file allowance.
        full = prefix + first + b"".join(diagnostic_event(i, 2) for i in range(2, 256)) + diagnostic_event(256, 3)
        exact(ordinary_diagnostic(diagnostic_name, full, process)["records"], 256, "bounded full journal")
        rejects(lambda: ordinary_diagnostic(diagnostic_name, prefix + first + b"".join(
            diagnostic_event(i, 2) for i in range(2, 257)) + diagnostic_event(257, 3), process))
        if magic == b"PNDIAG02":
            rejects(lambda: ordinary_diagnostic(diagnostic_name, prefix + first + diagnostic_event(2, 3, clock=0), process))
            rejects(lambda: ordinary_diagnostic(diagnostic_name, prefix + first + diagnostic_event(2, 3, routes=1), process))
    for schema, count in ((LEGACY_SCHEMA, 75), (CURRENT_SCHEMA, 82)):
        labels = command_labels(schema)
        require(len(labels) == len(set(labels)) == count and len(STATE_STAGES) == 37,
                "versioned native proof coverage changed")
    return dict(passed=True, scope="bounded-parser-only-no-native-claim", negative_controls=rejected,
                rsa_public_verification=True, journal_routes=5, synthetic_profile_files=5,
                complete_ordinary_diagnostic=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--self-test", action="store_true")
    modes.add_argument("--signature-inputs", action="store_true")
    modes.add_argument("--proof", type=Path)
    parser.add_argument("--packages", type=Path)
    for option in ("previous-full", "full", "update", "output"):
        parser.add_argument("--" + option, type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--application-pins", type=Path,
                        help="explicit independently prepared internal-test pins; not native proof input")
    args = parser.parse_args()
    if args.self_test:
        require(args.application_pins is None, "self-test uses immutable historical controls")
        value = self_test()
    else:
        identity(args.commit, 40)
        if args.application_pins is not None:
            configure_application_pins(args.application_pins, args.commit)
        if args.signature_inputs:
            require(all((args.previous_full, args.full, args.update, args.output)) and not args.packages,
                    "signature inputs require three exact candidate paths and a new output")
            value = signature_inputs(package_inputs(dict(previous_full=args.previous_full, full=args.full,
                                                         update=args.update)), args.commit)
        else:
            require(args.packages is not None and not any((args.previous_full, args.full, args.update)),
                    "readback requires the delivered package directory")
            value = verify(args.proof.resolve(), {role: args.packages / name for role, name in PACKAGE_NAMES.items()}, args.commit)
    raw = json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x", encoding="utf-8", newline="\n") as stream:
            stream.write(raw)
    if args.signature_inputs:
        print(f"RUST_CANDIDATE_SIGNATURE_INPUTS {len(value['packets'])} packets; commit={args.commit}")
    else:
        print(raw, end="")


if __name__ == "__main__":
    main()
