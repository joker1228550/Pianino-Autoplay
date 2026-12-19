# Independent Rust CI readback — block I, latest candidate

Run [50524906885](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50524906885), attempt 1, completed **successfully** for push commit `ef4bb52aff0e5ea9441c6d6eb7117bb0f3b1c903`.

Repository: `joker1228550/Pianino-Autoplay`. Branch: `implementation/neon-studio-20261207`. Workflow: `.github/workflows/pianino-rust3187.yml`. Final connector readback: `2026-12-19T18:53:12.285Z`.

## Independent workspace recount

| Profile | Passed | Failed | Ignored | Summary groups |
| --- | ---: | ---: | ---: | ---: |
| linux_debug | 1815 | 0 | 28 | 49 |
| linux_release | 1815 | 0 | 28 | 49 |
| windows_debug | 2003 | 0 | 32 | 49 |
| windows_release | 2003 | 0 | 32 | 49 |

Exactly one Debug and one Release cargo test --workspace section per OS is selected by its matrix CSV marker. All four profiles have zero measured and filtered tests. Profiles are not added into a unique-test total. The 10 Linux and 15 Windows nonworkspace diagnostic/focused summaries are retained as exclusions and not added.

## Exact jobs

| Job | ID | Result |
| --- | ---: | --- |
| rust (windows-2022) | [155898502758](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50524906885/job/155898502758) | success |
| format | [155898503095](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50524906885/job/155898503095) | success |
| rust (ubuntu-24.04) | [155898503159](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50524906885/job/155898503159) | success |
| numeric-review | [155902080384](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50524906885/job/155902080384) | success |

Metadata binds exact repository, branch, workflow, commit, run, attempt and all four successful job IDs. Every retained raw log contains the exact checkout commit. The report contains ordered per-target summaries with source line numbers and SHA-256 of all six raw files.

## Reproduce offline

```sh
python -B /workspace/scratch/a6f351180446/i-ci/recount_ci.py \
  /workspace/scratch/a6f351180446/i-ci/run-50524906885-attempt-1 \
  --run 50524906885 --commit ef4bb52aff0e5ea9441c6d6eb7117bb0f3b1c903 \
  --attempt 1 --block I
```

Report SHA-256: `c7c2bfb2e78a9d21d1a787cad1048e9dfa041d63fd51e7fff53d146136e32ba3`.

## Prior evidence remains immutable

The reports and all raw files for successful Rust runs 50519203531 and 50521786708 were reverified against their earlier SHA-256 values and remain unchanged.

Rust run 50524532668, source 68a1e534645d7f55368d0326ce34837457855e3e, is retained separately as cancelled/superseded. Its exact run/jobs metadata and three available job logs are in ../run-50524532668-attempt-1/. The numeric-review log request returned HTTP 404 BlobNotFound; no empty replacement log was created. Its superseded.json contains no workspace counts and no PASS claim. No recount was run for that cancelled workflow.

## Transport and limits

All network acquisition used authenticated GitHub connector GETs. The six raw files are rust-run.json, rust-jobs.json, format.log, rust-linux.log, rust-windows.log and numeric-review.log. Connector-returned content was re-encoded as UTF-8 without changing BOM or line endings, including Windows CRLF. A separate comparison with raw HTTP/binary response bytes was not performed. acquisition.json records endpoints, job IDs, fetch times, raw-file hashes and preserved prior reports.

The helper previously passed four local Python regression tests against retained H evidence; ../helper-self-test.log is retained. Those tests were not rerun or added to Rust totals.

No CI/rerun, PE or test suite was launched, and repository sources were not changed. This is a Rust workflow readback. Native/Portable run 50524906859, PNG visual acceptance, physical Windows 10/game/audio, signing and full-size trials are outside this task.
