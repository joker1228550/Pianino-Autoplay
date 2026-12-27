# D02.A003: retained proof of explicit replacement

The producer `rust/baseline/tools/document_replace_window.py` drives one actual
Windows process through its owned UI Automation providers. The application
starts at Home with the existing local nine-note exercise in an isolated PNlib.
The documented CI destination picker supplies an absolute path; the native
Windows file dialog is outside this proof.

## Scenario and ownership

Before launching the application, the producer exclusively creates
`replace-target.pianino` with a declared, fixed nonmusical byte fixture. The
record explicitly calls it `producer-local-fixture-before-launch`; it is never
reported as an earlier application export. A separate `initial-target.fixture`
retains those input bytes.

The actual UIA route opens Export, selects Project / Working and the destination,
then explicitly selects **Замена существующего**. Preview must leave the old
file unchanged and create no staging directory. **Заменить существующий…** opens
a separate confirmation. The real enabled Confirm provider is retained, Cancel
revokes the preview, and invoking that retained provider must return
`UIA_E_ELEMENTNOTAVAILABLE` after the revision changes within the same visit.

A fresh Preview and review lead to a separate **Да, заменить этот файл** command.
The producer observes the visible `Заменено:` receipt before closing the panel.
The original source, all three PNlib inputs, the index, the active Book source
identity, dirty flag and project revision remain unchanged.

After launch, the producer only reads the destination and recovery files. It
does not create, rewrite, move or delete application outputs, even to manufacture
a retained copy. The actual backup stays at:

```text
.pianino-export-<application-pid>-<timestamp>-<counter>/previous.pianino
```

Artifact upload must include hidden files and directories. With
`actions/upload-artifact`, set `include-hidden-files: true`. The reader refuses a
missing backup, another process's backup, linked paths, extra publication stages,
an unexpected prepared file, or a target sidecar.

## Independent Linux readback

`document_replace_receipt.py` reads the retained source closure, exact PE input,
UIA JSONL bytes, ordered action/readback boundaries, two 880 × 520 owned-window
PNGs, and the real destination/backup files. It decodes the project envelope and
requires the exact original MIDI archive and basename, with no invented edits.
The backup must contain the distinct old fixture bytes. Preview and cancelled
confirmation observations must still identify the old bytes; every observation
after Confirm must identify the published project and its backup.

Full target, old size, format and version are checked in the actual UIA HelpText
of the preview and separate confirmation. The first visible preview line names
the existing target. Confirm occupies a different activation slot from the
initial Replace command, and confirmation initially focuses Cancel.

Example commands, using the same prepared focused inputs as the D02 new-file
proof and an output directory beside `bin`:

```powershell
python -B rust/baseline/tools/document_replace_window.py `
  $exe $bank $output $commit $inputs
```

```bash
python3 -B rust/baseline/tools/document_replace_receipt.py "$output" "$commit" --output "$receipt"
python3 -B -m unittest discover -s rust/baseline/tools -p test_document_replace_receipt.py
```

The Python controls contain artificial UIA replies and pixels. They validate the
reader and the actual producer route against hostile mutations; passing them
does not establish that the Windows scenario ran. Actual acceptance additionally
requires the retained Windows output and independent readback for the same
commit and executable.

The C19 retained application route completed. Its CI reader invocation failed
because the script did not yet accept the workflow's `--output` argument. The
exact C19 reader, rerun without that argument against the retained package,
accepted the actual one-process replacement and its 128-byte previous-file
backup. The original workflow failure remains recorded. C20 adds the missing
optional argument, deterministic UTF-8/LF output and actual CLI controls; its
Windows-to-Linux byte equality still requires the new workflow run.

## Explicit limits

This route verifies one Project / Working replacement of a regular local file.
It does not test other formats, hardlink or reparse refusal, device output,
physical input, arbitrary filesystem providers, or the whole specification.
Those claims are not inferred from the existing unit/native owner cases.

Cancel after the observed publication receipt proves that closing the panel
preserves the committed result. It does **not** exercise cancellation racing with
`ReplaceFileW`. Both `late_cancel_race_verified` and
`concurrent_writer_verified` remain false. The underlying publisher's final
recheck followed by `ReplaceFileW` is not a filesystem compare-and-swap; this
proof makes no isolation guarantee against an uncooperative external writer.
