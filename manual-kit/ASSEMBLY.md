# C4 manual candidate assembly

This directory prepares the isolated Windows manual-test handoff after the
candidate has actually passed the native gates. It does not build or run Pianino,
publish a release, download music, or promote a full-specification acceptance.

## Required inputs

Use a fresh staging directory containing:

- `Start_Test.cmd`, copied exactly from this directory;
- `Pianino_Manual_Test_C4_RU.md`, with the actual commit and Portable SHA;
- `Candidate_Binding_C4.json`, schema `pianino.manual-test-kit.binding.v2`;
- the actual M0 Portable readback and retained normal-Assist readback JSONs;
- `README_KIT_LAYOUT_C4.md`;
- empty `App`, `Profile`, `Imported`, and `Evidence` directories.

The binding stays unbound until native results exist. A ready binding names the
product commit/tree, exact original Portable size/SHA/EXE hash, complete source
archive, and the actual `verified_m0` / `native_assist` run and attempt. Each
verification records `result_file`, `result_sha256`, `product_commit`,
`exe_sha256`, and `passed`. Normal Assist additionally requires
`normal_studio_entry=true` and `retained_portable=true` in both the binding and
the detached result. The assembler reads those JSON files and checks their
bytes and product identity; a positive flag without the underlying report is
insufficient.

The `verified_m0` run and attempt must match `producer.run_id` and
`producer.run_attempt` in the retained Assist readback. Both reports must also
match the binding's product commit and Portable executable; the Assist report
must match its source tree. A mismatch is refused before assembly.

The Assist readback's `producer` identifies M0, not the Assist consumer run.
It does not carry its own GitHub run identity. Independently read the actual
GitHub API metadata for the Assist run, attempt, proof commit, jobs and artifact
before recording `native_assist.run_id` and `native_assist.run_attempt` in the
binding. Retain that API evidence separately; the assembler does not perform
network verification or infer missing run metadata.

The M0 report is the existing `pianino.portable-zip.native.v1` result from the
unmodified Portable reader. The Assist report comes from the new ordinary
Studio entry, setup, saved review and return workload on the retained Portable.
C3's separate controlled-target/manual-admission results remain historical C3
evidence and are not relabelled as new C4 executions. Resource-screen reports
retain their actual success or failure and do not establish a historical cause.

All user smoke and physical acceptance values start untested. The required
`acceptance` values are `manual_smoke="not_run"` and false for
`physical_keyboard_verified`, `physical_game_verified`,
`physical_audio_verified`, `t18_accepted`, `t34_accepted`, `t43_accepted`, and
`full_tz_accepted`.

## Source archive

Produce the archive using the exact product commit, including all Git blobs and
the prefix `Pianino_Studio_3.18.7_C4_Source/`. The assembler invokes
`verify_source_archive.py`: it compares the full inventory and each member's
bytes against Git, in addition to the commit comment, external digest and CRC.
A missing file or a substituted file with a valid CRC is refused.

## Assembly

```text
python -B manual-kit/build_manual_guide.py --stage FRESH_STAGING
python -B manual-kit/assemble_candidate.py --stage FRESH_STAGING \
  --portable ORIGINAL_PORTABLE.zip --source COMPLETE_SOURCE.zip \
  --output NEW_MANUAL_KIT.zip
```

The HTML remains self-contained, with fifteen initially untested observation
fields. Local persistence and JSON export remain user observations, separate
from native results. No remote URL or script is added to the document.

The original fifteen-file Portable contract is used unchanged. The assembler
checks every input before populating `App`, copies each original application
byte without modification, writes a separate app manifest, then reads every
outer ZIP file back against the staged bytes. Existing output, redirected
files, and nonempty profile/import/evidence folders are refused.

The launcher's command logic matches the C3 CMD proof from run `51831583073`.
Only the help message's Markdown filename changed from C3 to C4. The assembler
checks both its exact C4 hash and the reverse filename substitution against
the native-proven C3 hash. It does not claim a new native launcher run.

Local refusal checks:

```text
python -B manual-kit/test_delivery_guards.py -v
```

An unbuilt candidate must not be distributed as a ready manual-test kit.
