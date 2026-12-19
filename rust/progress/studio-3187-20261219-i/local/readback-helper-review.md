# Block I: targeted readback-helper audit

Reviewed and corrected the four workspace helpers. No Pianino repository source,
workflow, pin, receipt, visual review or retained native artifact was changed by
this audit. The native run and all human visual reviews remain separate gates.

## Corrections

1. **Run → jobs → artifact → setup pins.** The shared checker now requires the
   exact repository, branch, source SHA, workflow path and attempt 1. Native has
   exactly `verify`; setup has exactly `windows` and `readback`, all completed and
   successful. Every job must carry the same `run_id`, `head_sha` and
   `run_attempt`. Raw API job metadata is required; a shortened job summary that
   drops source or attempt is rejected. Artifact metadata must identify that run,
   source, repository and branch, with the exact workflow artifact name and
   attempt suffix. Finalization still checks the actual archive size/SHA against
   this metadata. Preparation, setup readback and finalization bind B's complete
   pin to the verified native run, retaining exact H sequence 10 as A and I
   sequence 11 as B.

2. **Retained source → checkout → Git.** Before the committed setup receipt
   reader runs, every member of its exact source closure is loaded by its
   retained descriptor and compared byte for byte with both the checkout and
   `git show <setup_commit>:<path>`. The report records the independently computed
   Git-source length/SHA manifest. This includes the Rust setup files, workflows,
   pin document and PowerShell helpers as well as Python. Matching retained and
   working files no longer suffice if the claimed Git object differs.

3. **Actual visual reviews and PNGs.** Both reviewers must use
   `pianino.studio3187.block-i-visual-review.v1`, the exact `source_commit`,
   `reviewer` (`root` or `independent`), and `scope` (`application` or `setup`).
   `passed` must be true, `blocking_findings` must be an empty list, and each
   capture must contain its unchanged relative `file`, exact `bytes` and
   `sha256`, `reviewed: true`, and a nonempty string `notes`. Application requires
   the full six `window/catalog-transfer/...` captures; setup requires all eight
   `proof/...` captures. Both reviews must match the readback descriptors and
   actual plain PNG files, including PNG dimensions. Finalization validates
   before copying and again against the retained copies, including the review
   document hashes. Counts and zero blocking findings are derived from these
   checks, not from global visual booleans alone. Preparation also applies this
   visual gate before writing any pins.

## Targeted checks

Command:

```text
python -B i-local/readback_helper_checks.py
```

Result: **33 tests passed**, including AST parsing of all four helpers. Controls
cover successful native/setup identities, wrong workflow/source/attempt,
truncated jobs, foreign artifacts, wrong pins, full root/independent image sets,
changed PNGs or review hashes, missing/failed/duplicate reviews, blocking findings,
bad dimensions and symlinks. Source controls use a tiny separate temporary Git
repository, preserve CRLF, and reject the case where retained bytes, checkout and
manifest agree with each other but disagree with the committed Git object.
Preparation controls write only synthetic temporary pins and verify refusal
leaves them unchanged. Temporary fixtures are removed after the checks.

The test fixtures are synthetic helper controls. Their review notes do not claim
human visual inspection or native acceptance. No PE was run, no CI was dispatched
or repeated, no application test suite or full corpus was executed. The actual
Block I readbacks require the completed native/setup artifacts and four real
human review documents; this audit does not supply those documents.

## Retention boundary preserved

The finalizer still copies every file from the initial failed transfer proof,
including zero-length stderr and the actual JSONL/project/fixture files. It keeps
the successful transfer directory, raw API metadata/logs and the selected setup
proof unchanged. EXEs, bank, full ZIPs and duplicate retained source trees remain
in their identified Actions artifacts. The final scope still excludes physical
Windows/game/audio acceptance, the user playlist, the full corpus, publisher
trust and public-release acceptance.
