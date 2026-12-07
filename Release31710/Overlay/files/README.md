# Pianino Studio 3.17.10

Pianino Studio is a Windows .NET Framework 4.8 application for musical import, local preview and keyboard performance in a selected game window.

Version 3.17.10 adds F3 pause/resume for the active performance, physical manual piano input that waits for the required note or chord on the main and preview pages, and a separate click-through HUD over the selected game window. The HUD shows all 61 piano keys (C2–C7), falling notes and red feedback for physical key presses. It does not inject a DLL, modify the game process or synthesize notes in manual mode. The main preview volume remains immediately available. Default controls are F2 start, F3 pause/resume and F4 stop; custom controls are retained.

Start with the [3.17.10 Russian guide](README_3.17.10_RU.md) and [3.17.10 changelog](CHANGELOG_3.17.10.md). Native Windows evidence is distributed with the matching release and is separate from tests inside a real game.

## Retained features

Version 3.17.0 adds background audio-to-MIDI transcription from a single YouTube video or a local audio file. The optional Windows x64 module uses a pinned Basic Pitch ONNX model on the CPU, with one durable queue, cancellation, retry, preview, library import and MIDI export. Audio remains local during recognition. Mixed songs produce approximate note transcriptions, not exact instrument separation or replicas of vocals and recording effects.

Recognition preserves absolute note timing and initial/trailing silence without implicit quantization or slowdown. App playback takes priority over the background worker. The Sources page now has eight reviewed sites, local search, format filters and responsive cards. Six entries provide MIDI; access requirements are described separately. Existing 3.16.3 painting, large-score and verified previous-version cleanup work remains included. PreserveTempo remains the default for game playback.

Quick actions (Ctrl+K), the playback queue, original MIDI, recorded acoustic piano samples, pause/resume, seeking, the library and keyboard playback remain included. The piano bank and PCM renderer are unchanged from 3.15.1. Opening a recent composition or reconnecting a game does not start audio or keyboard output.

Historical 3.17.0 documentation: the [Russian release guide](README_3.17.0_RU.md), [changelog](CHANGELOG_3.17.0.md), [technical report](Report_3.17.0_RU.md) and [Windows acceptance scenarios](Windows_acceptance_3.17.0_RU.md). Earlier versioned reports are historical records, not the acceptance results of this build.

The existing signed Google Drive update channel and author public key are retained. The update payload contains application files and excludes user compositions, playlists, settings and profiles. No separate sound bank, channel JSON or public key is required.

Validation is recorded per build. Earlier reports describe their own environments; refer to the matching 3.17.10 Windows evidence for this build. A recording-sink timing run is not a measurement of a real game's input acceptance. Allocation counts are not retained RAM or process working set.

Application, audio-bank and optional recognition-component notices and source provenance are included; see SongRecognitionWorker/THIRD_PARTY_NOTICES.md for the model, Python, ONNX Runtime and FFmpeg components. Update instructions are inside the application and the current release guide. The existing [recovery guide](Recovery_3.14.0_RU.md) describes recovery mechanisms retained by this release.
