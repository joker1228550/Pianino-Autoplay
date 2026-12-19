# Block I focused CI evidence

Source: `8eeefa43727607adec65411cc19b424454f18f70`, branch `implementation/neon-studio-20261207`.

Both automatically triggered workflows completed successfully on attempt 1:

| Workflow | Run | Job | Conclusion |
| --- | --- | --- | --- |
| Settings and text focused Windows diagnosis | 50519203599 | 155880513176 | success |
| Versions focused Windows diagnosis | 50519203712 | 155880520442 | success |

`focused-ci-summary.json` binds full API run/job/artifact metadata and unmodified decoded job logs by SHA-256 and byte count. `summarize_focused.py` regenerates the summary using these retained files without network access or CI execution.

The Settings/Text log contains the exact SAFEARRAY ownership test (1 passed, 0 failed, 0 ignored), `M1_SETTINGS_SEARCH_DIAGNOSTIC`, and `M1_ACCESSIBILITY_TEXT_DIAGNOSTIC`. The Versions log contains `M1_VERSIONS_DIAGNOSTIC` with all three expected provider callback observations. Initial run responses are retained separately from completed responses.

These are focused diagnostic results: `native_acceptance=false` and `main_window_bound=false`. This directory does not claim Portable acceptance, a full workspace test total, physical audio/input/game validation, or independent decoding of the workflow artifact contents. Artifact IDs and archive digests are retained from the GitHub API; complete archives remain in the identified Actions artifacts.

No workflow was dispatched or rerun, and monitoring did not edit repository source files.

Recheck:

```bash
python -B /workspace/scratch/a6f351180446/i-focused/summarize_focused.py
```
