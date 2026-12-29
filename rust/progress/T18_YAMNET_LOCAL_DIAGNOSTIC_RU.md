# T18: independent YAMNet AudioSet classification diagnostic, not Auto admission

Source base C35 `c93ead567b7360d22d45aea4da3d1199ad59de94`. No product, queue, model defaults, recognition semantics, or gate changed. User wants quality ahead of speed; neither a tag score nor absence of other tags certifies solo piano.

## Fixed model and runtime

Official [MediaPipe Audio Classifier](https://developers.google.com/edge/mediapipe/solutions/audio/audio_classifier) and [official LiteRT Community mirror/model card](https://huggingface.co/litert-community/MediaPipe-AudioClassifier-YAMNet): YAMNet/classification v1, Apache-2.0 embedded metadata; exact original Google Storage model `audio_classifier/yamnet/float32/1/yamnet.tflite`, SHA256 `4d8b4a53282dc83ef04e3e7dbc4fbc98082e34e44ed798e16c3a0cdd4c584faf`, 4,126,810 bytes. Exact companion labels 6,230 bytes, SHA256 `8e1267a120c1932b7273c0d0e0c5529edbb9a35512b437b1c8982baa59047051`. Actual CPU Interpreter verified input float32[15600], output float32[1,521]; 16kHz mono, internally quantized weights. Official [YAMNet evaluation](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet) multi-label 521 tags, mAP .306; not instrument exclusivity classification.

The preparation helper pins all 11 exact model/dependency artifacts (77,169,070 total downloaded bytes). CP312 Linux x86_64 `ai-edge-litert==2.5.0` wheel 20,433,151 bytes, SHA256 `6d3ece7af6b2bb80442740f0c7f65da4947501528ff34bce819abe1ac0f8300c`. Actual private CPU runtime wheels: LiteRT 2.5.0, flatbuffers25.9.23, numpy2.3.5, scipy1.17.0, ml_dtypes0.7.0, protobuf7.37.1, tqdm4.67.1, typing-extensions4.16.0. Verified official wheel metadata incorrectly declares unconditional `backports.strenum` (that wheel requires Python<3.11): initial generic install failed. Exact LiteRT wheel source has six AOT vendor modules with explicit >=3.11 stdlib enum.StrEnum branch; this diagnostic uses Interpreter CPU only, so omit the incompatible unused backport explicitly with scoped --no-deps --no-index, no overriding Requires-Python, no metadata edits, no system changes, no NPU/GPU stack. This is not a product runtime approval.

## Fixed policy, tested before results

- Separate local CPU-only process: seccomp denies socket/socketpair/connect/other socket syscalls and io_uring; closed/inherited sockets checked, EPERM socket probe before native runtime imports and audio access. Actual CPU silence smoke before source read.
- Each source pinned exact SHA, read only; 16kHz float32 diagnostic resample using SciPy polyphase (not the transcription source), clip only interpolation overshoot to model range, no normalization. Scan all of each source's actual PCM duration, windows 15,600 samples/hop 7,800; include final aligned window, short clips zero-pad. Stereo scanned independently mix,left,right; no silent disappearance from channel cancellation.
- Fixed threshold grid .2/.4/.6/.8. Positive evidence requires two successive windows **in same stream** above threshold. Never tune/select one threshold after these results. Distinct instrument families only; parent-child Guitar/Bass labels not counted as two independent instruments, violin/cello same broad bowed family. Record leaf labels separately, not a genre or parent label as an instrument. Positive evidence is not exclusive classification.
- Findings: unknown, piano-like-unknown, other-family-evidence, multiple-family-evidence. Non-piano solo is not inherently mixed. No `piano-only` certified, no engine recommendation/default change. Silence/unsupported/incomplete must not become positive classification. This is a diagnostic, not a product policy.

## Actual local run, exact helper code

Commit `a8d500db7ef07d251d1abf2c17fac98d80a88d1f`. Actual offline CPU XNNPACK inference PASS on 22 explicitly allowed rendered recordings, 2,448 real windows (all channels) plus two zero-window smoke invocations. Full aggregate report SHA256 `af87200db22ae6058530fde86336a67fedef2879eed143d9ab24dda364ee5319` retained privately; no source media, note sequence, score vectors per-window or user data enter GitHub. 7.15s summed case wall (includes first runtime resampling import), peak RSS 321,020 KiB, Linux CPU only; not a product optimization or Windows performance proof.

Sources:
- Author [Hannes Software CC0](https://hannes-software.itch.io/piano-progressions-bass-grooves-vol-1-cc0), exact ZIP SHA fd098fdf61fc692cfd13b44fcace78dec14d9d65612b6ab67a36d476f93c9c5d. 7 acoustic piano 66.657646s/396 windows, 5 electric piano 52.272458s/315 windows, 8 bass 72.797417s/435 windows. All render loops, 24-bit stereo 48kHz. The nine piano release clocks crossing loop seam are not usable as raw note-offset ground truth; this classification test uses declared instrument class, not note labels.
- Author [Keynata Commons v1.0.0 release](https://github.com/carf-coder/keynata-commons/releases/tag/v1.0.0), exact individual CC0 metadata screening passed. Rock mixed WAV SHA f3937f1ec515a5f0a203049cd1b056dc067acbe3b79dc2e4dcf1c7d3637d28ea, 137.05288 actual PCM seconds/843 windows (metadata declares composition 124.8s, actual WAV full time measured); known electric guitar+bass+piano+drums. Classical duet WAV SHA e50c6cf46d2143ab859c3c9d4e1aa71c8f16aaa364219d560629b78804a9befa, 74.753741 actual PCM seconds/459 windows (declared composition72s), known violin+cello. Both 16-bit stereo 44.1kHz and explicitly generated CC0. No user render, real PD live clip, protected music, or external inference used.

### Aggregate expected leaf-group alert counts (not exclusive accuracy)

| Diagnostic threshold | Acoustic piano (7) | Electric piano (5) | Bass (8) | Rock (4 groups) | String duet (2 groups) |
|---|---:|---:|---:|---:|---:|
| .2 | 6/7 | 5/5 | 7/8 | 4/4 | 2/2 |
| .4 | 1/7 | 5/5 | 7/8 | 3/4 | 1/2 |
| .6 | 0/7 | 5/5 | 1/8 | 1/4 | 1/2 |
| .8 | 0/7 | 5/5 | 0/8 | 0/4 | 1/2 |

- Bass sustained piano alerts 0/8 for all four thresholds, but one individual bass window piano score reaches .414062. One bass instead shows other-keyboard evidence; another has simultaneous bass and other-keyboard family evidence at .2. A single-window/absence rule is unsafe.
- .2 gives one false multiple-family and one other-family result on known acoustic-piano-only recordings (guitar evidence). At .4 one acoustic recording still false multiple-family, six unknown. Electric-piano positive evidence strong but acoustic recall collapses with threshold. Do not extrapolate a universal piano classifier.
- Rock has multiple-family evidence at .2/.4, only drums at .6 and unknown at .8. String duet both violin/cello leaf alerts at .2 but only one broad bowed family at all thresholds, explicitly not counted as two independent families. No false certification.
- Zero PCM smoke: unknown on every threshold.
- No level selected, no threshold tuning; report supports **not admitting Auto**. Native Windows packaging, cancellation, signed model manager, true live heldout and performance still unestablished. Keep manual choices and C35 current help honest. An optional native sidecar could later surface nonexclusive evidence only after proof; C35 recognition crate forbids unsafe and has no extra runtime deps. Official [LiteRT CMake](https://developers.google.com/edge/litert/build/cmake) supports Windows and Linux C runtime, but Rust tract graph/operator compatibility has not been established. No unofficial ONNX conversion.

## Reproduce locally

Use `yamnet_local_prepare.py` only with approval for pinned public model/runtime downloads; no audio/network service. Restore the existing locally authorized exact audio artifacts; do not fetch generic corpus archives. Then with private runtime in PYTHONPATH, `yamnet_local_diagnostic.py RUNTIME_DIR HANNES_ZIP ROCK_WAV DUET_WAV` writes aggregate JSON only to stdout, no music outputs. Before moving to product, repeat blind heldout by source group, including real acoustic, non-piano solos, quiet/late accompaniment, stereo cancellation, and actual Windows parity; separately compare transcription accuracy per engine. Do not change quality gate or defaults based on this development run.
