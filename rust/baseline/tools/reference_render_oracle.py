"""Bounded, independent oboe oracle for the unchanged 12-note Dettato fixture.

The timbre, wavetable, attack, decay and release formulas come from the pinned
legacy PianoPcmRenderer. Absolute phase/decay and PCM quantization are the Rust
preview contract: this does not assert whole .NET mixed-PCM byte equivalence.
No Rust executable, audio device, model or downloaded asset is used here.
"""
import hashlib
import io
import math
import struct
import wave

from dettato_eval import inspect_native_smf

MIDI_SHA = "66d5eef9f42a2da89b4b01d69caf3fffbd00c263f1a3f24be804ce3213ff8f1b"
LEGACY_PATH = "Tower Unite Instrument Autoplayer/Core/PianoPcmRenderer.cs"
LEGACY_SHA = "1439b74ad75714619bb25164f1a2de51d1712e5a1a9602b37b0f017519a351e4"
RATE, FRAMES, TABLE, RELEASE = 44100, 352800, 2048, 5292


def require(value, message):
    if not value:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]


def legacy_source(data):
    require(sha(data) == LEGACY_SHA, "legacy synth formula source differs")
    return {"path": LEGACY_PATH, "bytes": len(data), "sha256": LEGACY_SHA}


def fixture(data):
    require(len(data) == 184 and sha(data) == MIDI_SHA, "original Dettato MIDI differs")
    score = inspect_native_smf(data, 8)
    require(score["tracks"] == [
        {"kind": "conductor", "end_tick": 76800, "notes": 0},
        {"kind": "pitched", "port": 0, "channel": 0, "program": 68,
         "end_tick": 76800, "notes": 12}], "original oboe route differs")
    return score


def piano_counterfactual(data):
    original = fixture(data)
    require(data[56:59] == b"\0\xc0\x44" and data.count(b"\0\xc0\x44") == 1,
            "ambiguous original program change")
    derived = data[:58] + b"\0" + data[59:]
    require([i for i, (a, b) in enumerate(zip(data, derived)) if a != b] == [58],
            "counterfactual changes more than the program")
    piano = inspect_native_smf(derived, 8)
    # The independent reader verifies every note, clock and route. Only the
    # program is normalized for this comparison, never the archived source.
    piano["tracks"][1]["program"] = 68
    for note in piano["notes"]:
        note["program"] = 68
    require(original == piano, "counterfactual changes note or timing semantics")
    return derived


def oboe_wav(data):
    score = fixture(data)
    mix = [0.0] * FRAMES
    waves = {}
    rows = []
    for note in score["notes"]:
        on_tick, off_tick = (round(note[key] * 9600) for key in ("on", "off"))
        # Direct rational clock conversion, before any microsecond rounding.
        start, off = (tick * RATE // 9600 for tick in (on_tick, off_tick))
        require(0 <= start < off < off + RELEASE <= FRAMES, "oboe frame bounds")
        pitch, velocity = note["pitch"], note["velocity"]
        frequency = 440.0 * math.pow(2.0, (pitch - 69.0) / 12.0)
        if pitch not in waves:
            harmonics = max(1, min(8, int(RATE * 0.48 / frequency)))
            weights = [1.0 / h if h % 2 else 0.0 for h in range(1, harmonics + 1)]
            normalizer = sum(weights)
            waves[pitch] = [f32(sum(math.sin(i * (2.0 * math.pi / TABLE) * h) * w
                                      for h, w in enumerate(weights, 1)) / normalizer)
                            for i in range(TABLE)]
        table = waves[pitch]
        step = frequency * TABLE / RATE
        # Existing Rust piano master headroom stays unchanged. Only the new
        # synth voice compensates it to retain the legacy 0.32 amplitude.
        amplitude = 0.32 * math.pow(velocity / 127.0, 1.55) / f32(0.65)
        for age in range(off + RELEASE - start):
            phase = age * step % TABLE
            index = int(phase)
            fraction = phase - index
            sample = table[index] * (1.0 - fraction) + table[(index + 1) % TABLE] * fraction
            sample = f32(sample * amplitude * math.exp((-0.07 / RATE) * age)
                         * min(age / (RATE * 0.010), 1.0))
            at = start + age
            envelope = f32((RELEASE - min(max(at - off, 0), RELEASE)) / RELEASE)
            sample = f32(f32(sample * envelope) * envelope)
            mix[at] = f32(mix[at] + sample)
        rows.append({"pitch": pitch, "velocity": velocity, "on_tick": on_tick,
                     "off_tick": off_tick, "start_frame": start, "off_frame": off,
                     "end_frame": off + RELEASE})
    pcm = bytearray()
    peak = 0
    for sample in mix:
        value = f32(f32(sample * f32(0.65)) * 32767.0)
        # Rust f32::round uses ties away from zero, unlike Python round.
        value = math.floor(value + 0.5) if value >= 0 else math.ceil(value - 0.5)
        require(-32768 <= value <= 32767, "oboe oracle clips")
        peak = max(peak, abs(value))
        pcm.extend(struct.pack("<h", value))
    output = io.BytesIO()
    with wave.open(output, "wb") as audio:
        audio.setparams((1, 2, RATE, FRAMES, "NONE", "not compressed"))
        audio.writeframes(pcm)
    wav = output.getvalue()
    return wav, {"method": "independent pinned legacy family-8 formulas with explicit Rust PCM contract",
                 "rate_hz": RATE, "channels": 1, "sample_bits": 16, "frames": FRAMES,
                 "port": 0, "channel": 0, "program": 68, "family": 8,
                 "attack_frames": 441, "release_frames": RELEASE, "decay_per_second": 0.07,
                 "phase_decay": "absolute age, preserving seek determinism",
                 "quantization": "f32 voice/envelope/sum/headroom; PCM16 ties away from zero",
                 "legacy_mixed_pcm_bit_parity_claimed": False,
                 "physical_listening_claimed": False, "notes": rows,
                 "wav_sha256": sha(wav), "wav_bytes": len(wav), "peak": peak}


def verify_wav(actual, expected):
    require(len(actual) == FRAMES * 2 + 44, "oboe WAV length differs")
    require(actual == expected, "oboe full WAV differs from independent formula oracle")


def negative_controls(data, source, expected, piano):
    changed = bytearray(expected)
    changed[44 + 44100 * 2] ^= 1
    controls = {
        "piano_cannot_satisfy_oboe": lambda: verify_wav(piano, expected),
        "one_changed_pcm_byte": lambda: verify_wav(bytes(changed), expected),
        "truncated_wav": lambda: verify_wav(expected[:-1], expected),
        "wrong_program_source": lambda: fixture(piano_counterfactual(data)),
        "changed_note_source": lambda: fixture(data[:62] + bytes([data[62] ^ 1]) + data[63:]),
        "changed_legacy_source": lambda: legacy_source(source + b"\n"),
    }
    rejected = []
    for name, check in controls.items():
        try:
            check()
        except ValueError:
            rejected.append(name)
        else:
            raise ValueError("negative control unexpectedly accepted: " + name)
    return rejected
