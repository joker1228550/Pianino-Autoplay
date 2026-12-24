# Integrated open-TZ batch — 2026-12-24

Source-only integration candidate: 49af6e7c762a9f0cb405a716adc7f4f95da0d745.
Base includes current durable-profile integration fixes; catalog T16 blobs copied from 7305ab7b228f9b96e9b07f13c225138987272615 (Windows/Linux + native window proof already passed).
This branch changes workflow triggers only for consolidation; do not merge the workflow-call wrappers to development or main. All original test bodies and strict gates remain; one colliding library-order artifact name is namespaced and the URMP replay input remains explicitly defaulted.

Four independent workflows:
- Native/core, library, migration and UI: 17 reusable suites.
- Recognition, audio, model channel and P09: 14 reusable suites.
- Installer, update recovery and strict resource ownership: 11 reusable suites; historical pinned update fixtures are not current publisher signatures.
- M0/reference: exact current native build, actual 100 lesson starts, continuous 21000-second hosted software soak and independent readback, unsigned Full/Update assembly from SHA-pinned tested Portable. Dependent jobs must wait for M0 to pass.

The 42 active T routes and 46 P09 cases still need their individual acceptance criteria. These 42 suites are not one-to-one with T routes; no status is promoted by creating this batch. The existing long Dettato maximum-duration run 51498571988 is not duplicated. Strict MusicNet/URMP and T34 gates remain binding; no acceptance on failure or skip. Physical Windows 10/11, actual input/audio/MIDI/virtual cable and approved game tests, continuous 8h physical acceptance and publisher-authorized signature remain outside hosted CI.
All group result jobs record individual outcomes and fail for any non-success. No production deployment, stable/main mutation, key change or release.
