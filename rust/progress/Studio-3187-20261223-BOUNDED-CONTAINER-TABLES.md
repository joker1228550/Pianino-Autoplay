# T18/T34 · bounded native AAC/MP4 admission through every metadata table

Base `3905f634d489b91762c5aac8356b9e79e0f5a049`, verified recognition development. Replace full moov allocation on local preparation, remote admission and committed-queue validation with absolute range traversal and independent 32 KiB pages for stsz/stsc/stco/co64. Keep previous slice parser as differential oracle. Preserve current source and metadata ceilings (512 MiB local, 64 MiB network), AAC-LC/AVC policy, self-contained data-reference checks, all sample byte bounds and ordering. Verify actual declared physical length, reject stale size, continue full native decoding and SHA validation in existing pipeline; no lossy conversion or model change.

Tests: real M4A/MP4 fixture oracle, deterministic 1,536 mutations, large synthetic 100,000-row fixed/variable size and 32/64-bit offset tables, 8 MiB nested ignored padding, malformed last offset, cancellation during a late table page, exact-length and metadata-limit rejection. The synthetic table is not playable audio. Measure actual bytes read and maximum read request; bounded table pages are not whole-app RSS or CPU. Existing focused codec/queue CI on Windows/Linux required before integration.

T18 quality, T24/T34 resource acceptance, T43 hardware and release remain OPEN. No public package, no gate relaxation.
