# Pianino Studio · Basic Pitch

Basic Pitch 0.4.0, Copyright 2022 Spotify AB, [Apache License 2.0](BasicPitch-Apache-2.0.txt). [Pinned upstream source](https://github.com/spotify/basic-pitch/tree/fa5997af0a8210982619003269994a1be25eddf3).

The Rust implementation adapts the window and note algorithms from Pianino Studio 3.18.7 and Spotify Basic Pitch. Changes include a fixed CPU evaluation plan for the ICASSP 2022 ONNX graph, bounded audio reading, source clock reconstruction, cancellable processing and Rust MIDI writers. The supplied evaluator accepts only the original model with SHA-256 `2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec`. Model weights are separate and are not embedded in this crate.

## Dettato

Dettato 2.0.1 by KobiMusic, Apache License 2.0 (same license text linked above), [pinned upstream](https://github.com/kobimusic/dettato/tree/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a). Adaptations: bounded Rust intermediate stages, local verified SafeTensors, sparse HCQT and CPU LaneNet operators with explicit tensor layouts. The trained weights remain separate resources. Synthetic test tensors are not shipped models.

## Research-only logarithm compatibility

The research-feature/test-only `src/dettato/frontend/log_compat.rs` adapts the scalar single-precision logarithm and its 16-entry table from Arm Limited, copyright 2017–2018, MIT license. The exact source is the [musl logf.c](https://android.googlesource.com/platform/external/musl/+/e8035c3f686db07475eb947494e2d5765c33c958/src/math/logf.c) and [logf_data.c](https://android.googlesource.com/platform/external/musl/+/e8035c3f686db07475eb947494e2d5765c33c958/src/math/logf_data.c) at revision `e8035c3f686db07475eb947494e2d5765c33c958` (blobs `7ee5d7fe623d6ef97204207c81ebd9f04e99b878` and `857221f790157836a49e014abf4d7989522c3773`). Rust adaptation: explicit IEEE-754 bit constants, fixed split/fused evaluation for comparison, returned special values without C floating-environment/errno side effects. Full MIT notice is embedded in the file. No linked library, dependency, default policy or redistribution of model weights. This is a compatibility candidate, not an assertion of historical glibc equivalence.
