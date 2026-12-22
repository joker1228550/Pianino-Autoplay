# P09/T43/T34 — exact recent compressed PCM seeking and cancellation

Base b03a75dd (aggregate PR #31). Add 512 Ki-frame (at most 1 MiB raw PCM) contiguous history to the verified native MP3/FLAC/system and OGG routes, both playback and audition. Backward seeks in the window replay exact decoded bytes and continue from the original cursor; cold seeks preserve old reopen/discard contract. No persistent copies, no changed normalization, no changed timing, no external decoder. Keep uncached ExactStream as independent oracle. Test 700,000-frame history, cache eviction, partial mixed hit/decoder reads, EOF, cancel clearing and 96 mixed random partitions. No actual latency claim until measured.

Also re-use the existing thread wakeup for live UI/Stop commands and refuse arming immediately after monitor-open cancellation, before PCM preparation. Old native routes, strict T34/T24 and physical T43 gates remain unchanged. No release. New test and formatter/build checks are required for this exact SHA.

## Verified recognition integration

PR #30 `41b00c065a8a77fa0314cb5c979e3c059b4359eb` completed format/Windows/Linux [51181611506](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51181611506) SUCCESS; development fast-forwarded to the exact source. Its three changed files do not overlap the aggregate candidate; retain the exact blobs and ancestry. New aggregate still needs its own checks. Applied actual pinned Rust formatter output from job 158082730408.
