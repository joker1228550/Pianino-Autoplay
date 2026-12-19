# Independent Block H Rust CI recount

Source commit: `693e3546c1402e1c928e2e0689640e0c4c1b086a`.
Workflow: `.github/workflows/pianino-rust3187.yml`.
Run: https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50511905256
Attempt: 1. All four jobs completed successfully.

| Platform | Profile | Passed | Failed | Ignored | Result groups |
| --- | --- | ---: | ---: | ---: | ---: |
| Linux, ubuntu-24.04 | Debug | 1788 | 0 | 28 | 49 |
| Linux, ubuntu-24.04 | Release | 1788 | 0 | 28 | 49 |
| Windows, windows-2022 | Debug | 1972 | 0 | 32 | 49 |
| Windows, windows-2022 | Release | 1972 | 0 | 32 | 49 |

`rust-ci-recount.json` records each individual result summary and source line,
the checked run and job identities, and SHA-256 hashes of the raw logs and
retained metadata. The full Linux and Windows logs retain the bytes obtained
from the GitHub job-log endpoint, including the UTF-8 BOM and Windows CRLF.
`format.log` and `numeric-review.log` retain the other two successful jobs.

The recount selects exactly one workspace Debug section and exactly one
workspace Release section in each matrix job. The 10 additional Linux
summaries and 15 additional Windows summaries are recorded as excluded, and
are not added to workspace totals. Separate focused workflow runs
`50511905265` and `50511905253` are excluded as well. Debug and Release are
reported independently; they are not combined into a count of unique tests.

Reproduce from these retained files:

```sh
python -B /workspace/scratch/a6f351180446/h-ci/h_recount_ci.py /workspace/scratch/a6f351180446/h-ci
```

This recount applies to the source commit above. Later workflow-only commits
require a separate source-equivalence record; their SHA is not substituted
for this run's actual head commit. No application sources were edited and no
additional CI run was triggered by this verification.
