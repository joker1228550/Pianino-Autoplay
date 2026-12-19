# Independent Rust CI recount helper — block I

The generic recount_ci.py is based on the verified ../h-ci/h_recount_ci.py.
This folder is outside the repository. Every candidate retains its own evidence.

| Run / attempt | Exact source commit | Outcome |
| --- | --- | --- |
| 50519203531 / 1 | 8eeefa43727607adec65411cc19b424454f18f70 | All four jobs success; independent recount |
| 50521786708 / 1 | 061570f6fe552cd10af2456e54ddd5d0995307e8 | All four jobs success; independent recount |
| 50524532668 / 1 | 68a1e534645d7f55368d0326ce34837457855e3e | Cancelled/superseded; no counts or PASS claim |
| 50524906885 / 1 | ef4bb52aff0e5ea9441c6d6eb7117bb0f3b1c903 | All four jobs success; independent recount |
| 50527306075 / 1 | 9a5e6316158607cd95200c7d0a14501c996e3bf2 | All four jobs success; latest independent recount |

Successful directories contain six raw files, rust-ci-recount.json, acquisition.json
and READBACK.md; the latest directory also includes README.md. The cancelled
directory contains run/jobs metadata, three available logs and superseded.json.
Its numeric-review job log GET returned 404 BlobNotFound. Earlier reports/raw
files remain unchanged and their recorded SHA-256 values have been rechecked.

All successful readbacks used only GitHub connector GETs and the offline helper.
They separately report Linux Debug/Release each 1815 passed and 28 ignored;
Windows Debug/Release each 2003 passed and 32 ignored. Profiles and focused
summaries are never added together. No counts were assigned to the cancelled run.
Four prior local helper selftests passed separately. Rust CI readbacks are not
native acceptance and do not change previous public native failure outcomes.
After publication, provide the exact commit and completed successful Rust run:

```sh
python -B /workspace/scratch/a6f351180446/i-ci/recount_ci.py \
  /workspace/scratch/a6f351180446/i-ci/run-RUN-attempt-1 \
  --run RUN --commit EXACT_COMMIT_SHA --attempt 1 --block I --fetch
```

`--fetch` uses the existing authenticated `gh` CLI for GETs only. It downloads
attempt-specific run metadata, the complete four-job metadata page and all four
raw job logs. It performs no dispatch, rerun, polling, sign-in or source edit.
The CLI exits if the requested attempt is not completed successfully.

The raw files are `rust-run.json`, `rust-jobs.json`, `rust-linux.log`,
`rust-windows.log`, `format.log` and `numeric-review.log`. Existing different
raw bytes are never overwritten: use a fresh directory per run/attempt.
Job logs keep their exact bytes, including BOM and CRLF. If another authorized
API transport saves these exact files, omit `--fetch` to recount offline.

`rust-ci-recount.json` binds repository, branch, workflow, exact commit, run,
attempt and job IDs. It includes raw-file SHA-256, per-target summaries with log
line numbers, and separate Debug/Release counts for Linux and Windows. It never
sums the four profiles into a unique-test claim. Focused/ignored diagnostic
summaries outside the two workspace sections are retained as exclusions.
Optional repeated `--exclude-run ID` records separately known focused runs;
their tests are never fetched or added to workspace totals.

The workflow defaults remain `.github/workflows/pianino-rust3187.yml` on
`implementation/neon-studio-20261207` in `joker1228550/Pianino-Autoplay`.
An unexpected job set or ambiguous/missing/filtered profile section fails
verification. A workflow change requires explicit review of this contract.

Offline regression using retained H evidence:

```sh
cd /workspace/scratch/a6f351180446/i-ci
python -B -m unittest -v test_recount_ci
```

This compares every profile/target summary and excluded summary with H's
previously verified report, then rejects mismatched identity/attempt, missing
jobs, missing/duplicated sections and filtered workspace results. It launches
no Rust tests and does not modify H evidence.
