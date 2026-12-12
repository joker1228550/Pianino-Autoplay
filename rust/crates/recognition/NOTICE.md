# Pianino Studio · Basic Pitch

Basic Pitch 0.4.0, Copyright 2022 Spotify AB, [Apache License 2.0](BasicPitch-Apache-2.0.txt). [Pinned upstream source](https://github.com/spotify/basic-pitch/tree/fa5997af0a8210982619003269994a1be25eddf3).

The Rust implementation adapts the window and note algorithms from Pianino Studio 3.18.7 and Spotify Basic Pitch. Changes include a fixed CPU evaluation plan for the ICASSP 2022 ONNX graph, bounded audio reading, source clock reconstruction, cancellable processing and Rust MIDI writers. The supplied evaluator accepts only the original model with SHA-256 `2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec`. Model weights are separate and are not embedded in this crate.
