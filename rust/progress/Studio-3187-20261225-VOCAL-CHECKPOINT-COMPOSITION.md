# Studio 3.18.7 · 25 декабря 2026 · P09 vocal / T18 checkpoint

Base `e83217056541d75c9e007845505c24febd9ebcf7`; product registry remains `5380ad1c108e77fdc87c7394012090a729c45fb1`. No final release.

## Exact predecessors

32f763a5 12/12 and 6a9fa76c 16/16 software workflows SUCCESS. M0 verify succeeded; six closure jobs skipped in each. Each stock import 128/128 in ZIP, folder and Rust folder. Independent retained archive readback, 2325 ZIP CRC, 570 PNG CRC/SHA/dimensions/inflated scanlines, 104 mandatory captures/19 groups, 15 Portable files, nine refused negative controls for each exact candidate:
- `32f763a59cd42e2b5c11e87b562c2f7dc8e64939` [M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51728003351), archive 17826827937, 84986553 B SHA 45d883867a35fe00236a9d3196a708f1ad266f8681828d1651016f1fce3f2666; [independent readback](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51734392490), Portable SHA 3bffc28b7bb7a1d9d83de7283a92dd092dab99b6602545c95e961c65353a25e2, receipt SHA d845ccb3cc3faff25fa234eaea84c80d8a16ac88a9297e118bd5fae681d87a22.
- `6a9fa76c367f704092f0b17422979765039c7d2f` [M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51730629794), archive 17828916212, 84984637 B SHA 75ae848653863e9c8b0231b4107cc807600cb41c010469e67ade56929194e02b; [independent readback](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51735208338), Portable SHA 63d24dc81cc251fe685fbee2fe3317c4aa216982665a7198a632253c76844863, receipt SHA 9efeb0ff3f1b64361048357233672ea2d4167f841b187cb1a003547d5d119f30.

## MIDI preflight

`e4e5ab8b` three focused workflows successful (dual OS core, bundle and signed-model fixture with independent readbacks). Four exact successor Rust blobs replaced the same four verified MIDI blobs in 6a9; new `e8321705` 14/16 successful workflows at observation. No physical MIDI acceptance.

## P09 local MP3 preview

[51734851018](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51734851018) 2/2 SUCCESS on `2306b0e483153b71b440b9998c4d0c62e0a054f7`. Newer pause/seek revokes initial/resume priming ticket, preserves consumed cursor after discard, terminal failed audition cannot reopen; cleanup can retry. Linux 54 output +249 P09 tests, Windows 65 output +298 P09 +27 owner tests. Strict Clippy. Existing running pump not newly guarded by this ticket; no physical device or game acceptance.

## T18 durable checkpoint

[51735263695](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51735263695) 2/2 SUCCESS `c32facd4082a5c2014af409c7c32c97e3f6f591b`. Exact legacy bytes and SHA; cooperative checks every 256 notes / 64 KiB, stable descriptor reads, cancellation before first write or after committed atomic transaction with counters updated. 177 recognition tests/OS, 68 Linux and 69 Windows worker tests; strict lint. Dense 200k-note historical bytes and 4097-note cancellation at each codec boundary. Initial formatter failure 51735138771 corrected. [Actual original four-graph 17s interruption/recovery vs fresh](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51735320262): in_progress. [Stronger recovered-prefix test child](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51735609567): in_progress; initial fmt-only failure 51735504500, test-only child not included. No change to weights, thresholds or format; no quality acceptance.

## Composition

[820ec2b06dfc6e1c9502313b1926fdf4f2bb7bee](https://github.com/joker1228550/Pianino-Autoplay/commit/820ec2b06dfc6e1c9502313b1926fdf4f2bb7bee), six source/test Rust blobs exactly match the two passing parents, 9 CI-only branch filters. 1/18 workflows successful at observation. Registry unchanged. T18 strict 26/30, T34 strict 50/1000, physical Windows/audio/MIDI/Majestic, owner, private corpus and signing remain open.

## Follow-up test-only lint

51735609567 Linux 177 recognition +68 durable worker tests passed, including strengthened actual recovered-prefix test; strict Clippy rejected three unnecessary error.to_string() comparisons. Changed only those comparisons to direct String equality, commit `9b8b80b3253bfe5d437293049806003ff2252846`, new runs 51736272892: queued/pending. No relaxed lint, no source production change; original failure remains recorded. Combined 820ec2b0 does not include the unverified test-only child.
