# Independent Rust CI readback — block I, corrected proof source

Run [50521786708](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50521786708), attempt 1, completed **successfully** for push commit `061570f6fe552cd10af2456e54ddd5d0995307e8`.

Repository: `joker1228550/Pianino-Autoplay`. Branch: `implementation/neon-studio-20261207`. Workflow: `.github/workflows/pianino-rust3187.yml`. Final connector readback: `2026-12-19T18:24:23.309Z`.

## Independent workspace recount

| Profile | Passed | Failed | Ignored | Summary groups |
| --- | ---: | ---: | ---: | ---: |
| linux_debug | 1815 | 0 | 28 | 49 |
| linux_release | 1815 | 0 | 28 | 49 |
| windows_debug | 2003 | 0 | 32 | 49 |
| windows_release | 2003 | 0 | 32 | 49 |

Each OS contributes exactly one Debug and one Release cargo test --workspace section, identified by its matrix CSV marker. All four profiles have zero measured and filtered tests. Profiles are reported separately and are not added into a unique-test total. The 10 Linux and 15 Windows nonworkspace diagnostic/focused summaries are retained as exclusions and are not added to workspace counts.

## Exact jobs

| Job | ID | Result |
| --- | ---: | --- |
| rust (ubuntu-24.04) | [155888562461](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50521786708/job/155888562461) | success |
| rust (windows-2022) | [155888562624](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50521786708/job/155888562624) | success |
| format | [155888562682](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50521786708/job/155888562682) | success |
| numeric-review | [155892833413](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50521786708/job/155892833413) | success |

The metadata check binds run ID, attempt, repository, branch, workflow, exact commit, all four job IDs and their successful conclusions. Every retained raw log contains the exact checkout commit. The report includes ordered per-target summaries, source line numbers and all raw metadata/log SHA-256 values.

## Reproduce the offline recount

```sh
python -B /workspace/scratch/a6f351180446/i-ci/recount_ci.py \
  /workspace/scratch/a6f351180446/i-ci/run-50521786708-attempt-1 \
  --run 50521786708 --commit 061570f6fe552cd10af2456e54ddd5d0995307e8 \
  --attempt 1 --block I
```

`rust-ci-recount.json` SHA-256: `5908b12046052284ed5363ab9a101928ab34ae96b35c75c3934ef44dcaa1fcee`.

## Retention and limits

The six raw files are rust-run.json, rust-jobs.json, format.log, rust-linux.log, rust-windows.log and numeric-review.log. They were obtained through authenticated GitHub connector GETs. Connector-returned text was re-encoded as UTF-8 without changing BOM or line endings, including CRLF in the Windows log. The connector performs HTTP decoding; a separate comparison against raw HTTP/binary response bytes was not performed. Acquisition metadata records exact endpoints, job IDs, fetch times, transport and hashes.

Previous Rust run 50519203531 remains retained in ../run-50519203531-attempt-1/. Its report SHA-256 is unchanged (539490e6ed038fc023ddba151aad081b999c15534fdc349280769c9f3b27dc74) and all six retained raw files were reverified against that report. This readback does not replace or erase its source/run identity.

The helper previously passed four local Python regression tests against retained H evidence. The original ../helper-self-test.log remains available. Those tests were not rerun for this readback, are not Rust tests and are excluded from the table above.

This work launched no CI or rerun, executed no PE, changed no repository source and used no direct-host GitHub network or TLS bypass. It verifies only the specified Rust workflow and retained logs; no Native/Portable, UI screenshot, physical Windows 10, game, audio, signing or full-size acceptance claim is made.
