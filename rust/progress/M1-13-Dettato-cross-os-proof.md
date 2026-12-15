# Dettato · canonical cross-platform source proof and actual dual-worker route check

15.12.2026. Parent `c9a24afd2560d9e1334a3c61717925da6f33d31d`. T18 OPEN.

## Readback: Windows failure localized

[49515297496/job 152440264069](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515297496/job/152440264069), exact 32a2760, and source-equivalent [49515067331/job 152439457154](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515067331/job/152439457154) both failed AFTER the real original-weight durable queue and CPU checkpoint isolation passed. Raw logs checked. Both resumed exactly one committed segment, computed one, preserved historical attempt, verified four notes and the held note across 16 s, pitch and offset F1=1 on the synthetic seam fixture. Original source SHA 50d11a6e43fe6fe0ed24e12fa74fc0e6a0818e3cbfeedd60f094ad2a6c5ddc8f, MIDI f6d3dc5845378eb8ef02be0086d2814aa42c6d82d5fe662f4cb7e0e9efe96127, portable checkpoint manifest 4299d7c5a1b760b0078a9b25f6f096adbc2c0b4670ffbb1dd6c3e1072cb05f0d, segments 0b08a08172c0dd261c69f1cd33040297c0a5f1ce0a2595d89292b8154012bbde and c64fa2610aee5941b9c06efd0fd14c99b809a0909c36576ef2a8690634b627b9 exact across both runs. Explicit interruption/recovery/export, original graphs and cross-target restore refusal passed; actual native generic/AVX2 real A/B never reached because source proof equality failed.

Pinned source acquisition/verification succeeded on Windows, but corpus JSON SHA 8106316bf239680182a371dc7988dc1f8eed27c6c3281202ab00c2ece3d0d538 vs prior Linux 64001825123e2c84c56325b23f75c57c0eae6614062948715d089720b61907e7. Inspected stage_corpus calling a text-mode writer without explicit newline. Default Windows CRLF changes byte SHA even if JSON semantics are identical. This is a concrete serialization defect and the likely source of failed equality; the old Windows proof file was not retained, so do not claim it is the only differing field until actual exact comparison succeeds.

## Fix without weakening the source gate

Write canonical UTF-8 LF at the producer (stage_corpus), preserving historical Linux JSON key order/indent/float formatting. No rewrite of prior evidence, no normalization of SHA or comparison bypass. New strict cross-OS checker uses existing local WAV/CSV/PCM verifier again, requires all old/new proof fields including original pair and excerpt hashes, geometry, annotation and corpus byte hash exact, prior commit and known historical corpus SHA. Bounded field-path differences report any remaining mismatch; no source mutation or acceptance. Add explicit CRLF-vs-LF regression using generated staged corpus; two strict difference tests. Combined Windows/Linux Python matrix now includes 72 tests (platform/dependency skips possible).

Reorder existing Windows original-weight queue workflow: generic capability check, pinned real source re-acquisition and exact source-proof check BEFORE building and running the costly queue/model A/B. Same full durable queue, original weights, specialized isolation and host A/B remain mandatory when applicable. Retain source proof even on failure. No duplicate Linux real inference triggered by this source/tool patch. Previous job already running is left intact.

## Dual worker route proof

Extend existing actual Windows portable CLI probe to optional specialized worker. Two exact, distinct x64 PE bytes in pinned test inventory; portable worker plans fresh/checkpoint target based on actual capability and refuses missing resume, stale attempt, altered pin and either tampered worker; queue bytes unchanged. Test fixture copies only temporary internal binaries, never executes the selected worker. Existing specialized process separately checks inventory and refuses portable checkpoint restore. Run this new dual inventory proof in the already combined Windows original-weight workflow, no extra Windows runner. Ordinary UI/automatic worker launch remains unchanged pending actual Windows full-host evidence and trusted package binding.

## QA

[49516826448](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49516826448) corrected planner Ubuntu full Debug/Release/Clippy/lab SUCCESS and format SUCCESS; Windows still active at initial read. [49515297561](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515297561) previous integrated Windows render SUCCESS. New strict source and dual worker check pending. No claim of completed Windows AVX2 speedup, no package or production activation. Main/stable unchanged.
