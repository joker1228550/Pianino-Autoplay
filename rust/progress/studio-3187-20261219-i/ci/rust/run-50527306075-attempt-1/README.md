# Independent Rust CI readback — block I, candidate 9a5e631

Run [50527306075](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50527306075), attempt 1, completed **successfully** for push commit `9a5e6316158607cd95200c7d0a14501c996e3bf2`.

Repository: `joker1228550/Pianino-Autoplay`. Branch: `implementation/neon-studio-20261207`. Workflow: `.github/workflows/pianino-rust3187.yml`. Final connector readback: `2026-12-19T19:12:54.421Z`.

## Independent workspace recount

| Profile | Passed | Failed | Ignored | Summary groups |
| --- | ---: | ---: | ---: | ---: |
| linux_debug | 1815 | 0 | 28 | 49 |
| linux_release | 1815 | 0 | 28 | 49 |
| windows_debug | 2003 | 0 | 32 | 49 |
| windows_release | 2003 | 0 | 32 | 49 |

Exactly one Debug and one Release cargo test --workspace section per OS is selected by its matrix CSV marker. All profiles have zero measured and filtered tests. Profiles are not summed into a unique-test total. The 10 Linux and 15 Windows nonworkspace diagnostic/focused summaries are retained as exclusions and not added.

## Exact successful jobs

| Job | ID | Result |
| --- | ---: | --- |
| rust (ubuntu-24.04) | [155905722744](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50527306075/job/155905722744) | success |
| format | [155905722940](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50527306075/job/155905722940) | success |
| rust (windows-2022) | [155905722967](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50527306075/job/155905722967) | success |
| numeric-review | [155908513688](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50527306075/job/155908513688) | success |

Metadata binds exact repository, branch, workflow, commit, run, attempt and all four successful job IDs. Every retained raw log contains the exact checkout commit. The report retains ordered per-target summaries with source line numbers and SHA-256 of all raw metadata/log files.

## Reproduce offline

```sh
python -B /workspace/scratch/a6f351180446/i-ci/recount_ci.py \
  /workspace/scratch/a6f351180446/i-ci/run-50527306075-attempt-1 \
  --run 50527306075 --commit 9a5e6316158607cd95200c7d0a14501c996e3bf2 \
  --attempt 1 --block I
```

Report SHA-256: `b1c8b3455e6375c806bb2efbf733d823e29d6b994baec2c738b0586e4b25edad`.

## Preserved history and limits

All four earlier candidate directories remain unchanged. The three previous successful reports and the cancelled run superseded.json were checked against their previously recorded SHA-256 values, and all 23 retained raw files were reverified. Cancelled run 50524532668 still has no workspace recount or PASS claim; its numeric-review job log GET returned 404 BlobNotFound.

Acquisition used only authenticated GitHub connector GETs. The six raw files are rust-run.json, rust-jobs.json, format.log, rust-linux.log, rust-windows.log and numeric-review.log. Connector-returned content was re-encoded as UTF-8 without changing BOM or line endings, including Windows CRLF. Raw HTTP/binary response bytes were not independently compared. acquisition.json retains endpoints, job IDs, fetch times, hashes and prior-report receipts.

The helper previously passed four local Python regression tests against retained H evidence; ../helper-self-test.log remains retained. Those tests were not rerun or added to Rust totals. Focused proof checks from other workflows are likewise not included in the table.

No CI/rerun, PE or test suite was launched; repository sources were not changed. This is a Rust CI readback. Native run 50527306003 is outside this task. Previous public native failures remain failures; this report does not convert them into acceptance or claim physical Windows 10/game/audio, signing, live network or full-size trials.
