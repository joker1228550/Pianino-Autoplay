"""Independent pins for the new explicit default job contract.

No Rust execution is used to construct these expected binary64 encodings.
Historical CLI jobs and their original MIDI goldens remain separate contracts.
"""
import math
import re
import struct

BASIC_DEFAULT = "PNRO1:basic-pitch:3fe0000000000000:3fd3333333333333:4054000000000000:21:108:1:1:1:2"
DETTATO_DEFAULT = "PNRO1:dettato-native:pinned-config:1:2"
BASIC_CUSTOM = "PNRO1:basic-pitch:3fe4cccccccccccd:3fd0000000000000:405f600000000000:48:84:0:0:0:3"
# Existing real P06 source/outcome retained by successful native A/B. Native
# source frames differ from downsampled Basic Pitch inference samples.
P06_INPUT_SHA = "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f"
P06_INPUT_BYTES = 967598
P06_SOURCE_RATE = 44100
P06_SOURCE_FRAMES = 483777
P06_MODEL_SAMPLES = 241889


def defaults(engine):
    if engine == "basic-pitch":
        return BASIC_DEFAULT
    if engine == "dettato-native":
        return DETTATO_DEFAULT
    raise ValueError("Unknown explicit recognition engine")


def parse_options(text):
    """Independent bounded reader; binary64 is decoded with Python's struct."""
    if not isinstance(text, str) or not text.isascii() or len(text) > 256:
        raise ValueError("Unbounded recognition options")
    parts = text.split(":")
    if parts[:2] == ["PNRO1", "basic-pitch"] and len(parts) == 11:
        values = []
        for raw, low, high in zip(parts[2:5], (.05, .05, 20), (.95, .95, 1000)):
            if not re.fullmatch("[0-9a-f]{16}", raw):
                raise ValueError("Noncanonical recognition binary64")
            value, = struct.unpack(">d", bytes.fromhex(raw))
            if not math.isfinite(value) or not low <= value <= high:
                raise ValueError("Recognition numeric option is outside its bound")
            values.append(value)
        if (any(not re.fullmatch("[1-9][0-9]*", raw) for raw in (parts[5], parts[6], parts[10]))
                or not 21 <= int(parts[5]) <= int(parts[6]) <= 108
                or not 1 <= int(parts[10]) <= 8
                or any(raw not in ("0", "1") for raw in parts[7:10])):
            raise ValueError("Invalid recognition MIDI, boolean or CPU option")
        return dict(engine="basic-pitch", onset=values[0], frame=values[1], minimum_ms=values[2],
                    midi_min=int(parts[5]), midi_max=int(parts[6]), infer=parts[7] == "1",
                    melodia=parts[8] == "1", quiet_tail=parts[9] == "1", threads=int(parts[10]))
    if (len(parts) == 5 and parts[:3] == ["PNRO1", "dettato-native", "pinned-config"]
            and parts[3] in ("0", "1") and re.fullmatch("[1-8]", parts[4])):
        return dict(engine="dettato-native", quiet_tail=parts[3] == "1", threads=int(parts[4]))
    raise ValueError("Unknown recognition options version or engine")
