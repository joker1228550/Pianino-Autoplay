# Native upgrade and rollback acceptance: 3.17.9 → 3.17.10

This is a separate acceptance harness. It does not modify application source,
sign a feed, publish a release, or write the stable channel. Its candidate pins
are intentionally **PENDING** until the final Windows candidate and its staged,
signed public package/feed have been approved and frozen.

## Exact predecessor

The baseline is the public `Pianino_Studio_3.17.9_Full.zip`:

- Drive file: `1ePmzgzHLwSlwBxyL75PC2UTSTQy6o359`.
- Archive: 27,584,373 bytes; SHA-256
  `dceb65734a8d7f8a08b0187fb91c2752b5a00b9b6aef3b6bfebfdce4e353ed83`.
- Application SHA-256:
  `e9a3b7295301e9585d70a5dbd2f9fbd4012f570624e78c23b938261777ad4d64`.
- Updater SHA-256:
  `0e96707d723509140550084af7e41c2c31046be223ecdf58632b331a7f846854`.
- Official channel SHA-256:
  `0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9`.

The contract extracts only its 24 production files, existing empty
`portable.mode`, and 128 original playlist files. The archive is checked as a
whole before extraction. No existing user profile is copied. The 3.16.3 corpus
pin remains available to `baseline_files(full_path, historical_full_path)` for
an optional byte-for-byte provenance comparison; CI does not download it.

## Real Windows observations

The original 3.17.9 client verifies and downloads the exact staged signed feed
and package using its own APIs. Its real entry point starts its real updater;
the actual 3.17.10 application must acknowledge the exact health token and open
its visible main window. The controller cannot fabricate that acknowledgement.
The installed target's own updater must then restore the verified local backup,
and the restored 3.17.9 application must reopen and close normally.

All 47 original native acceptance conditions remain, with the baseline and
marker corrected for the public Full archive. Six additional checks produce
53 ordered native checks:

1. A persisted old default `Start=F2, Stop=F3` becomes
   `Start=F2, Pause=F3, Stop=F4`, with migration marker `1`.
2. The owned existing HUD JSON is unchanged after the real update and shutdown.
3. A second normal candidate application launch and shutdown succeeds with a
   separate owned legacy custom hotkey snapshot.
4. That snapshot keeps `Start=F6, Stop=F3`; the conflicting default pause is
   assigned `F4`, and the saved three keys are distinct.
5. HUD JSON remains unchanged after that relaunch.
6. Rollback preserves the entire newer hotkey snapshot and HUD JSON.

The synthetic HUD document has non-default valid settings and is labelled as
an existing profile-file fixture, not as a feature of 3.17.9. Its original,
post-update, post-relaunch and post-rollback bytes must agree. Selected tempo,
execution profiles, synthetic invalid credentials, model/workspace sentinels,
ready/interrupted recognition jobs, original MIDI and completed/interrupted
audio-analysis records retain the original independent checks. No real model
inference or gameplay/audio acceptance is claimed by this harness.

The second hotkey scenario is explicitly synthetic: after the first candidate
process has exited, the controller retains its saved default snapshot and
creates an old-version custom snapshot under the same owned temporary profile.
This allows the actual candidate GUI restore/save path to be checked without
changing any real installation. The exporter checks both scenario snapshots.

After rollback, the older application is expected to protect the newer
`settings.json`. Its existing save warning is observed and acknowledged; the
snapshot is not downgraded and `PauseHotkey` is not deleted. The shipped empty
portable marker remains empty, and previously absent Piano AppData roots must
remain absent.

## Supplying final candidate pins

Replace every `PENDING_...` and zero length in `upgrade-inputs31710.json` with
values derived from the exact final Windows validation evidence and the exact
public staged artifacts. Use SHA-256 of the native report/build identity files
and the native candidate's source tree digest, not a Git tree SHA-1 or a
different build. The package must contain exactly the 24 production members,
target version `3.17.10.0`, and the unchanged official trust channel.

The staged feed must be distinct from the stable channel. Its signed payload
must name the exact candidate package URL, size and digest. A public anonymous
Drive `uc` URL must not set the authenticated Drive API media-selector fields.
The original published client's signature verification is mandatory.

The `harness_files_sha256` mapping binds the seven executable helper/workflow
files. After any reviewed helper edit, recompute those seven SHA-256 values.
The workflow copy inside `Release31710` must be byte-identical to
`.github/workflows/pianino-private-upgrade31710.yml`; CI checks this before
starting. No signing key or credentials belong in this directory or workflow.

Run the local structural gate only after the final pins are supplied:

```text
python Release31710/run_upgrade31710.py --inputs Release31710/upgrade-inputs31710.json --verify-only
```

The delivered pending template is deliberately rejected by this command.
There is no bypass or success flag for pending inputs. Structural success does
not claim signature acceptance, Windows execution, or an upgrade pass.

## Export boundary

The Windows 2022 workflow has read-only repository permission and no secrets.
Native fixtures, downloaded bytes, screenshots, settings, process identities,
raw logs and exceptions remain in the runner's private temporary directory.
`export_upgrade31710.py` independently verifies those files and creates a new
allowlisted summary. The only uploaded path is `SafeExport/acceptance.json`.
Its fields are fixed public pins, counts, booleans and bounded diagnostic
categories. Arbitrary private strings, paths and fixture hashes are not copied
to the artifact. Passing acceptance still does not publish the stable feed.

The workflow is prepared for `validation/pianino-3.17.10-upgrade`, or explicit
`workflow_dispatch`. Push and publication are separate actions owned by the
release coordinator.

Run this upgrade/rollback acceptance before advancing the stable feed. The
restored baseline performs its normal startup; the stable channel should still
advertise 3.17.9 while its restored main window is being observed. After stable
publication, use the separate permanent readback gate, which never installs or
starts the application.
