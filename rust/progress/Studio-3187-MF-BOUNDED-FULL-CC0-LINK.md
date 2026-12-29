# Full CC0 native MP3 acquisition — candidate only

Baseline C35 c93ead567b7360d22d45aea4da3d1199ad59de94 full author CC0 MP3 (2,806,765 bytes, SHA256
ee72aba0c12284fd6b93c2c947ad4e012540330abcaf24375ea07ee2ca89052c) was received completely but refused by its native PCM guard (run 52619336920, artifact 18186017077; no destination/queued job). Guard-preserving observation
run 52620065482, artifact 18184534753, found one valid aligned 313,344-byte stereo float32 sample
(39,168 frames, stride 8, one IMFMediaBuffer, duration 8,881,633×100ns, flags 0) after
5,537,136 decoded frames. The 256 KiB limit had been conflated with Media Foundation's packet size.

Candidate fixes native recognition only. Small packets keep the bounded existing contiguous path.
For a larger valid native packet, retain the existing COM buffer references and their validated
lengths, maximum count 4096 and absolute PCM packet limit 512 MiB; no whole-packet allocation or
contiguous conversion. Read in ≤4096-frame aligned output blocks, including unaligned internal
buffer boundaries; each subcopy checks locked current length/capacity and cancellation. Preserve
exact bytes, finite float checks, channel/rate and EOS ordering. Invalid lengths, non-finite data,
invalid count/capacity and cancellation still refuse/poison the decoder. P09 mono path is unchanged.

Diagnostic receipt reports oversized frame/block geometry on explicitly enabled test environment
only. The full CC0 native link workflow verifies original file digest, complete bounded validation,
repeat read-only whole-source native PCM hash and geometry, no queue activation, no overwrite and
no partial publication. All audio and scratch data are local to the ephemeral runner, no media
artifact is retained. No model inference or real hardware acceptance is claimed.
