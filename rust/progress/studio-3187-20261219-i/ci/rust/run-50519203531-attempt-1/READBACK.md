# Independent Rust CI readback — block I

Run [50519203531](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50519203531), attempt 1, completed **successfully** for push commit `8eeefa43727607adec65411cc19b424454f18f70`.

Repository: `joker1228550/Pianino-Autoplay`. Branch: `implementation/neon-studio-20261207`. Workflow: `.github/workflows/pianino-rust3187.yml`. Final connector readback: `2026-12-19T17:58:55.165Z`.

## Independent workspace recount

| Profile | Passed | Failed | Ignored | Summary groups |
| --- | ---: | ---: | ---: | ---: |
| linux_debug | 1815 | 0 | 28 | 49 |
| linux_release | 1815 | 0 | 28 | 49 |
| windows_debug | 2003 | 0 | 32 | 49 |
| windows_release | 2003 | 0 | 32 | 49 |

Each OS contributes exactly one Debug and one Release `cargo test --workspace` section, identified by its matrix CSV marker. All four profiles have zero measured and filtered tests. These profiles are reported separately and are not added into a unique-test total. The 10 Linux and 15 Windows nonworkspace diagnostic/focused summaries are retained as exclusions and are not added to the workspace counts.

## Exact jobs

| Job | ID | Result |
| --- | ---: | --- |
| format | [155880512775](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50519203531/job/155880512775) | success |
| rust (ubuntu-24.04) | [155880512978](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50519203531/job/155880512978) | success |
| rust (windows-2022) | [155880513017](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50519203531/job/155880513017) | success |
| numeric-review | [155884523978](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50519203531/job/155884523978) | success |

The metadata check binds run ID, attempt, repository, branch, workflow, exact commit, all four job IDs and their successful conclusions. Every retained raw log contains the exact checkout commit. The report includes ordered per-target summaries, source line numbers and all raw metadata/log SHA-256 values.

## Reproduce the offline recount

```sh
python -B /workspace/scratch/a6f351180446/i-ci/recount_ci.py \
  /workspace/scratch/a6f351180446/i-ci/run-50519203531-attempt-1 \
  --run 50519203531 --commit 8eeefa43727607adec65411cc19b424454f18f70 \
  --attempt 1 --block I
```

`rust-ci-recount.json` SHA-256: `539490e6ed038fc023ddba151aad081b999c15534fdc349280769c9f3b27dc74`.

## Retention and limits

The six raw files are `rust-run.json`, `rust-jobs.json`, `format.log`, `rust-linux.log`, `rust-windows.log` and `numeric-review.log`. They were obtained through authenticated GitHub connector GETs. Connector-returned text was re-encoded as UTF-8 without changing the BOM or line endings, including CRLF in the Windows log. The connector performs HTTP decoding; a separate comparison against raw HTTP/binary response bytes was not performed. `acquisition.json` records exact endpoints, job IDs, transport and hashes.

The helper has four passing local Python regression tests against retained H evidence; `../helper-self-test.log` is the original log of that local test run. Those tests are not new Rust tests and are not part of the table above.

This work launched no CI or rerun, changed no repository source and used no direct-host GitHub network or TLS bypass. It verifies the specified Rust workflow and retained logs. It makes no claim about Native/Portable run 50519203545, UI screenshots, physical Windows 10 hardware, game integration, audio output, signing, or full-size trials.
