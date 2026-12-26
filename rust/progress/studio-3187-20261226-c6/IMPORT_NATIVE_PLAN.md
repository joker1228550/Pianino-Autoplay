# I01 Import: separate native scenario and retained-byte reader

The I01 product route is exercised by `r2_import_window.py`; its independent
reader is `r2_import_receipt.py`. This is a separate scenario and output directory.
It does not replace or enlarge the existing C5 thirteen-PNG contract. The new
driver and reader have local refusal controls; they are not themselves evidence
that Windows execution has passed.

## Ordinary paths covered

The driver launches the exact product at empty Home, enters `navigation.import`,
and requires all eleven I01 actions. It opens and cancels the actual Windows
Open, Add Files, and Add Folder choosers. It visits the existing MIDI settings,
archive-transfer, and legacy-import pages and returns through their real
Cancel/Back/Escape paths. MIDI settings must expose enabled controls with no load
error, save, profile file, lock, or staging file after cancellation.

Open then selects the existing original nine-note exercise through the actual
native filename field and verifies successful installation returns Studio. A
second Open is cancelled; a third selects the existing deliberately corrupt
local fixture and verifies an actual loader failure without replacement. New
opens the existing text draft; cancelling returns the same Import hub and source.

A targeted interrupted-scrub case starts a real owned mouse-down on the Studio
seek slider. The UIA range must show a nonzero drag preview while the execution
frame remains zero. The driver enters Import through UIA, then releases at the
old timeline coordinate. The reader requires the hub, a hidden seek control, and
the unchanged execution frame. This covers the route ownership bug fixed by the
I01 visibility guard; a never-started drag cannot satisfy the reader.

The driver explicitly selects the existing synthetic measured profile, starts
and stops Assist, then enters Import with the stopped take retained. Replacing
operations must be disabled with reasons. A retained old Play provider and owned
F2/note input must be refused. MIDI settings and legacy import remain usable and
return to the same take. A separate empty process verifies ordinary Alt+F4 from
Import, with an actual exit code of zero.

## Evidence boundaries

All chooser and editor handles must belong to the launched process and the exact
main-window owner. Open/Add dialogs must be visible, enabled `#32770` windows
with the expected title and a disabled parent. The driver records actual button
class/PID/ancestry and filename Edit ancestry, including a bounded native
`GetParent` chain back to the dialog. It revalidates ownership immediately before
writing the filename, reads the text back, and accepts only its two owned local
fixture files. No global input or external file selection is used.

Current source retention checks both the raw source archive SHA-256 and the
existing document dirty/revision metrics. An unchanged archive hash cannot hide
an edit to notes, tracks, or mixer state. Execution position, source-note count,
selected profile, Assist settings, score, and take identity must also remain
unchanged. The bound files, library index, and durable Assist preferences are
compared before and after the visits.

The reader requires source-file bindings, exact binary/input hashes, the raw MTA
UIA transcript and command hashes, both clean process exits, six actual native
choosers, two usable MIDI settings visits, and four unscaled owned-window PNGs:

- `import-home-880x520.png`
- `import-loaded-1366x768.png`
- `import-assist-880x520.png`
- `import-legacy-assist-880x520.png`

The original fixture is provided by the existing `r2_personal_assist_inputs.py`.
No protected music is fetched or reconstructed. The measured profile is a local
synthetic fixture; physical keyboard, sound, game, network, model, sampled-piano,
and full-TZ acceptance remain false. The real common-file-dialog coverage is
distinct from the existing CI profile-picker fixture.

## Exact Windows commands

After the existing exact product/companion build and input-binding step, use an
independent output directory under the same proof root:

```powershell
$root = Join-Path $env:RUNNER_TEMP 'r2-personal-assist'
$bin = (Resolve-Path 'rust/target/release').Path
python -B rust/baseline/tools/r2_import_window.py "$bin/pianino-neon.exe" "$root/piano.bin" "$root/proof/import" $env:GITHUB_SHA "$root/proof/inputs.json"
if ($LASTEXITCODE -ne 0) { throw 'Native I01 Import scenario failed; inspect its retained observations' }
python -B rust/baseline/tools/r2_import_receipt.py "$root/proof/import" $env:GITHUB_SHA --output "$root/proof/import-readback.json"
if ($LASTEXITCODE -ne 0) { throw 'Independent I01 Import retained-byte readback failed' }
```

The scenario should have its own CI step, eligible after successful input binding
even if another scenario fails. The existing always-upload proof tree retains
its `import/` directory and reader output. Run
`python -B rust/baseline/tools/test_r2_import_receipt.py` for local refusal
controls. A new actual Windows run and retained-byte readback are required before
any native-pass claim.
