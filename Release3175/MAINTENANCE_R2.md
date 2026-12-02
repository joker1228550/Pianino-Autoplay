# Pianino Studio 3.17.5.0 maintenance R2

This isolated validation branch preserves the stable update channel and published release.

## Candidate changes

- Retain the incremental download-queue update, preserve viewport anchors after removal, and avoid persisting unchanged queue state.
- Expose the existing **Подготовить к игре** action beside playback controls. Retain the existing preview, confirmation, and source-MIDI preservation behavior.
- During a fresh installation of the exact pinned Windows CPU PyTorch 2.5.1 wheel, omit 18 explicitly named link-time archives. Keep DLLs, PYDs, Python modules, headers, licenses, and all four Dettato models.

The extraction policy is gated by the package identity, complete archive SHA-256, byte count, and installation target. Existing installations are not cleaned or invalidated. Archive-path, duplicate, symlink, cancellation, and expansion checks remain active for omitted entries.

## Evidence and validation

The candidate source-tree SHA-256 is `811c8fda7a7b5e09026ed998f668c02d6782636540beca6d1e8e088e8cce47ea`; `Overlay/manifest.json` binds every source file to the exact baseline.

Local Linux/Mono validation passed 422 checks. Production extraction of the pinned Windows wheel retained 10,761 files with identical content, reducing expanded package bytes from 1,152,409,050 to 349,181,672. These local checks do not prove native Windows startup or UI behavior.

The Windows workflow builds the candidate twice, checks deterministic outputs, runs native UI regressions, and performs a separate fresh compact Dettato installation followed by a four-stage model inference on generated synthetic audio. UI text-scale checks are not equivalent to changing Windows monitor DPI.

Read the artifacts of the Actions run for the tested commit to determine the native result. Private user recordings and diagnostic attachments are not included in this branch. No release publication or stable feed update is performed.
