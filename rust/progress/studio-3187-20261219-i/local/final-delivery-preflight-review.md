# Block I — independent final-delivery preflight

Date: 2026-12-19. Reviewer: `editor_timing_model`.

## Result

No unresolved blocking issue was found in the reviewed finalization path. This is a read-only readiness review, **not final native, Portable, setup, visual, or release acceptance**. The final application and setup evidence did not yet exist at the time of this review.

One concrete blocker was identified and resolved during the review: `i_update_documents.py::recount_for` originally resolved the recount producer's `recount_ci.py` descriptor beneath the individual run directory. The actual descriptor is relative to the shared `i-ci` directory. The assigned owner changed only this resolution: raw logs and run/job metadata still resolve relative to `path.parent`, while `recount_tool` resolves relative to `root / "i-ci"`. I read the resulting code and independently matched the helper's actual bytes and digest. No validation was removed.

## Reviewed source and scripts

The repository was clean at `9a5e6316158607cd95200c7d0a14501c996e3bf2`. I read the finalizer, document updater, and the application/setup evidence and setup-pin preparation dependencies. The finalizer and updater were not executed.

| Script | Bytes | SHA-256 at review |
| --- | ---: | --- |
| `i_finalize_evidence.py` | 14543 | `f59fccdbf9ba4d8c7c59603b4f043d8ec109d902b4fa8e863ea4403f98d54bf5` |
| `i_update_documents.py` | 50309 | `9aacb55144d51b7d9bd5fac5aee82f0842273f9633080578964629cd08debc1a` |
| `i_artifact_readback.py` | 17683 | `8325423757ad92c12ade4981dc2c6fb09df3d387f988550a402a87bde93c8ec1` |
| `i_setup_readback.py` | 7053 | `3543e85fb4e1cf2d1a733c9975c8979ad7d093405f3743262594c10d7cabdc20` |
| `i_prepare_setup.py` | 2086 | `9d1cd4c7492e162e4526692f9266c239474c08a04f09affe41b5f367f8a1ce9c` |

## Final Rust CI identity and count consistency

The completed readback in `i-ci/run-50527306075-attempt-1` identifies repository `joker1228550/Pianino-Autoplay`, branch `implementation/neon-studio-20261207`, workflow `.github/workflows/pianino-rust3187.yml`, run **50527306075**, attempt **1**, and source **9a5e6316158607cd95200c7d0a14501c996e3bf2**. All four jobs succeeded: Linux `155905722744`, format `155905722940`, Windows `155905722967`, numeric review `155908513688`.

| Workspace profile | Passed | Failed | Ignored | Groups |
| --- | ---: | ---: | ---: | ---: |
| Linux Debug | 1815 | 0 | 28 | 49 |
| Linux Release | 1815 | 0 | 28 | 49 |
| Windows Debug | 2003 | 0 | 32 | 49 |
| Windows Release | 2003 | 0 | 32 | 49 |

These are separate profiles. The report excludes 10 Linux and 15 Windows focused/diagnostic summaries. No focused or helper self-test total is added to these values. The recount report SHA-256 is `b1c8b3455e6375c806bb2efbf733d823e29d6b994baec2c738b0586e4b25edad`.

I re-read the recorded run/job identities and rehashed the six raw descriptors in each successful readback. No mismatch was found, including the final run's four logs and two API metadata files. The shared producer remains 11346 bytes, SHA-256 `8773d8321fe9b854aaf49f492490e11849fb9b30fa8ec4d4339c1684e13b5f42`.

The earlier four readback directories remain intact. Runs 50519203531, 50521786708, and 50524906885 remain separately recorded successful Rust workflows. Run 50524532668 remains cancelled/superseded; it has no workspace recount or workspace PASS claim. Its retained raw files and unavailable numeric-review log are explicitly described in `superseded.json`.

## Native history stays distinct from the final candidate

| Attempt | Source prefix | Native run | Public outcome | Observed boundary |
| --- | --- | ---: | --- | --- |
| 1 | `8eeefa4` | 50519203545 | Failure | 3 observations / 20 successful commands; proof expected source ID 5 where the OS source is 0; before transfer preparation |
| 2 | `061570f` | 50521786693 | Failure | 28 observations / 125 commands, last command failed; 3 clean exits, 10 project files, 6 PNG; final MIDI catalog route omitted the controls opening step |
| 3 | `68a1e53` | 50524532664 | Cancelled | Transfer step skipped after supersession; no transfer acceptance |
| 4 | `ef4bb52` | 50524906859 | Failure | 30 observations / 134 successful commands, 4 clean exits, 17 retained files including 10 projects, 6 PNG; final reader rejected actual Win32 Document/Text+Scroll at control 1303 |

The updater and finalizer retain these as **three failed runs and one cancelled run**. They do not convert attempt 4 into public success because a corrected reader subsequently passed the retained data offline. The attempt-4 visual reviews explicitly keep `native_acceptance=false`; the separate contract review records 14 actual preview node replies without claiming whole-receipt acceptance.

The attempt-2 visual blocker, the clipped rules footer, is retained as historical evidence. The attempt-4 visual reviews record the corrected geometry and no blocking visual finding, while still withholding native acceptance. Final candidate 9a5 differs from attempt 4 only in the reader, reader controls, and journal; the three-rectangle production geometry adjustment occurred earlier. The historical focused report is expressly diagnostic and bound to 8eeefa4. The finalizer does not claim whole-application equivalence from it.

## Implementation claims and documentation boundaries

The proposed document updates describe the implemented block I scope: explicit transfer of one reviewed Virtual Piano card into an already open `LegacyTextV1` editor; asynchronous preparation bound to source material and the captured editor/active-source identities; Replace/Append preview; protected manual pauses; no timing defaults treated as recommendations when metadata is absent; and one compound text-plus-rules Undo.

The text correctly keeps draft transfer separate from applying to the active music and from playback. The native stale scenario is described as combined owner/material loss plus a rules edit; the rules-only revision guard remains a separate model-test claim. The old .NET draft bridge stays a future block. PN07/08 are attributed to H, with PN05/06 unchanged and no claim that rollback makes an older build decode a newer schema.

The scripts preserve approximately **93% as an engineering estimate**, **43 main rows / 42 active routes / 0 formally accepted rows**, and the existing acceptance-row status values. The current matrix contains 43 rows. Historical G/H records are preserved; I is added as the current block. Ordinary distribution remains **UNCONFIGURED**. Physical Windows 10, game, audio, user-playlist, publisher-signature, public-release, and formal acceptance claims are withheld.

## Setup H10 → I11 and expected pending gates

Current repository setup input is still G sequence 9 → H sequence 10. This is the expected pre-finalization state. The preparation script requires current slot B to equal the independently verified H pin before changing it:

- H: commit `bcb7f61cd9cde776f33062e0f567e02b490e537b`, native run 50512419467 / attempt 1, sequence 10, Portable SHA-256 `b9fb63e604dbdbc7fd56921856e5fe3c1669583fe460c3a77fc17050f64b36c7`.
- I: sequence 11; commit, Portable digest, native run and attempt taken from the successful, visually reviewed final application report. They are not inferred from a failed historical artifact.

The setup reader and document updater independently require these exact A/B pins, seven files in all eight profile snapshots, explicit confirmation, rollback high-water preservation, and the legacy timing preference. The ordinary kit remains without a configured public channel or verified publisher trust.

At review time `i-native`, `i-application-readback.json`, and `i-setup-readback.json` were absent, as expected. Final native run 50527306003 was still being completed under the root agent's supervision. The scripts require final workflow/job success, API artifact binding, raw ZIP bytes/digests, actual application/setup receipts, Portable member checks, and two reviewers of all required final PNGs before publication. Those future gates were not represented as completed here.

## Actions and limitations

This review performed local source/metadata reads and byte hashing only. It did not run PE files, tests, workflows, reruns, finalizer/updater entry points, setup-pin mutations, commits, or repository edits. The only file created by this review is this report outside the repository. Final evidence acquisition and independent final-artifact review remain subsequent work.
