# Legacy HUD: all ten fields, explicit review and actual owned rendering

Date: 2026-12-20. This is a software implementation slice of the current settings migration work. Native Windows execution and independent artifact readback passed on `7b939feec57de2375fcf53621c532b9efb36623f`. Full historical settings/profile migration and physical game acceptance remain open.

## Exact source and field contract

The adapter follows `Tower Unite Instrument Autoplayer/GUI/PianoManualOverlay31710.Model.cs`, SHA-256 `de6a8165c6fe9e1cb986f661bac5e3063aaec306e37a0cb83e2651066875a893`, and the complete original `Core/PianoKeyboardLayout.cs`, SHA-256 `a7f7541f6e2b103d0850a54df6e7b4252236253b96a9be7c47c6efcd2bc904c5`. Both identities are in `rust/reference/sources.sha256`.

| Original field | Import and applied product behavior |
| --- | --- |
| `Version` | Exact version 2, or the original versionless migration. Other versions are refused. |
| `Enabled` | AutoShow at the next actual manual/Assist session boundary. Loading, importing or saving never starts playback or creates a pin. Pause/resume retains the same session; a user hide lasts until its end. |
| `AllKeys` | Complete C2–C7 manual range (61 notes / 36 white keys), or the original stable whole-score range with at least ten white keys. Ordinary listening still includes notes outside the manual range. |
| `CenterX` | Original relative horizontal centre, constrained to `[0,1]`, used by actual popup placement. |
| `Top` | Original relative top, constrained to `[0,1]`, used by actual popup placement. |
| `Width` | Original reference width fraction, `[.25,.9]`, with the original range width factor and viewport fit. |
| `Height` | Original reference height fraction, `[.18,.75]`, applied separately from width throughout the rendered HUD. |
| `Scale` | Original reference scale, `[.7,1.4]`, including proportional viewport fitting and ties-to-even rounding. |
| `Opacity` | `[.25,.95]`, converted to the actual layered-window alpha; no unrelated audio field is changed. |
| `LookAheadMs` | `[2000,8000]`, converted to frames and used by the real note renderer; it does not change the playback clock. |

The parser accepts bounded UTF-8 with an optional UTF-8 BOM and rejects duplicate, missing, unknown, malformed and nonfinite fields. Original finite out-of-range values are clamped. Versionless factory values `.45/.085/.45/.36/.9` receive the same migration as the original; custom values remain custom. A missing or damaged file is an explicit import error. The original application's silent default-on-error loading is deliberately not presented as a successful user import.

## Review, persistence and interaction

`Управление → Настроить HUD → Прежний HUD…` opens the real file chooser. Import creates an editable preview. The expanded editor includes `Ширина`, `Высота`, `Вперёд`, `Автопоказ` and `Все 61 клавиша` alongside the existing placement, scale, opacity, movement, Save and Cancel actions. Numeric controls, toggles and tools share their pointer and UIA geometry. Keyboard focus remains visible, including the expanded second row. Each UIA action is tied to the current review generation and exact source identity; a provider retained before a different import is retired.

Saving verifies both the exact original source bytes and the initial HUD section. The production atomic settings writer merges the independent current audio section. Cancel, a stale source, a competing HUD edit, a missing source or a writer collision cannot publish the new HUD or overwrite the previous output route/volume/buffer policy. A failed import also blocks Save until the user imports a valid source or cancels. Successful import is self-contained: restart does not need the old source file.

Unextended settings retain their exact `PNDESK1`/`PNDESK2` encodings. `PNDESK3` adds a strict 58-byte payload (two flags and seven finite bounded IEEE-754 values) and an explicit existing buffer policy, followed by the existing endpoint identity. The old fallback HUD fields remain valid for decoding; the extended payload is authoritative when present.

Placement uses the actual owned Studio viewport. It handles a negative screen origin, viewport changes, minimum margins and the original scale/fit arithmetic. The popup remains an owned, nonactivating, click-through window. The imported manual range never changes input assignments. This work does not bind an arbitrary external game window or certify physical game focus/input.

## Original CLR oracle and bounded native gate

`legacy_hud_fixture.py` retains the unchanged full original sources. Compilation uses the contiguous original Model prefix `[0:13599]`, followed only by the namespace closing brace, and the entire original keyboard source. The prefix SHA-256 is `b3c7e47e7c59f0549cb85fe37b9b57dc3d366647b3805594a99b2b4c02a9a695`; the syntactically closed compilation unit is `c256e0938ad78e2af8e698b48e5e8e07ee49b660db2e0642618366296b76f324`. No settings, range or placement algorithm is replaced by a handwritten oracle.

The fixture calls original `Load`, `ValidatedCopy`, `ForPitches`, `Place` and `IsReadable`: nine settings cases, 54 placements across three viewports and two ranges, six pitch ranges and two invalid-pitch refusals. The exact ignored Rust test `hud::oracle_tests::original_clr_schema_range_and_geometry_vectors_agree` consumes these actual CLR outputs and compares the production Rust parser, range selection and placement. A missing native fixture fails this test. It is not a local proof or an optional native skip. The six valid pitch ranges are compared directly. The two invalid-pitch refusals are observations of the original CLR only; the Rust range helper clamps out-of-range endpoints and no invalid-pitch equivalence is claimed. The two actual Rust refusal checks concern invalid and missing settings. The marker names these separately as `settings_refused=2 original_pitch_refused=2`.

The existing calibration workflow builds the real Studio and test PE once. Python synchronously waits for each test process, including the GUI-subsystem test PE. The new driver then exercises 24 states with 38 real UIA actions across two isolated Studio processes. Its separately retained public C4/E4 MIDI is the actual opened Assist score; the prepared asset bundle's original MIDI identity is retained separately. There is no claim that these are the same input.

The sequence covers source-bound provider retirement, narrow/full keyboard geometry, real width/height/lookahead/AutoShow changes, Cancel, stale-source and writer refusals, Save, restart with the old source deleted, editor restoration, automatic show at Play, visibility through Pause, explicit hide through Resume, a fresh next session, missing/unsupported source and final preserved settings. Six owner frames and three actual submitted HUD DIB frames are retained. The latter are explicitly described as premultiplied pixels before global window opacity, not as a desktop composition capture.

`legacy_hud_receipt.py` independently binds the exact CLR files, source inventory, native executables/assets, raw UIA transcript, every state, persisted/source bytes, original placement vectors, actual popup bounds and retained raster bytes. Eleven mutations must be refused, including fabricated game acceptance, cancellation changing audio, ignored range/geometry, unwanted restart activation, lost pause/hide semantics, missing CLR comparison, foreign popup pixels and missing source pins. The source closure is included in the existing desktop/Portable binding inventory.

## Local verification and remaining evidence

- `cargo test --offline -p pianino-neon --bin pianino-neon hud:: -- --test-threads=1`: **19 passed, 0 failed**, with exactly one original-CLR oracle intentionally ignored until its actual native fixture exists. These tests include strict parsing, geometry, old encodings, source/HUD CAS, audio merge, writer refusal, stable ranges and session semantics.
- `cargo clippy --offline --target x86_64-pc-windows-gnu -p pianino-neon --bin pianino-neon --tests -- -D warnings`: **PASS**, 36.96 seconds. This includes compilation of the extended geometry test and the original CLR comparison. Existing dependency warnings are retained in the raw log.
- Owned Rust paths formatted; Python AST and workflow/source inventory checks pass. The existing Windows waiter now selects 35 exact tests, including the ten additional portable/Windows HUD tests. The Unix symlink test stays local; the original CLR test is run separately with its mandatory native input.
- Independent integration gate: `cargo fmt --all --check` **PASS** (5.575 seconds) and `cargo clippy --workspace --all-targets --frozen --target x86_64-pc-windows-gnu -- -D warnings` **PASS** (9.057 seconds). Exact commands, raw logs and their hashes are in `studio-3187-20261220-legacy-hud/common-gate.json`. This is cross-target compilation, not native Windows execution; existing dependency warnings remain in the retained log.

Small local logs are in `studio-3187-20261220-legacy-hud/`. These local results are followed by the actual native result below. No full acceptance flag is changed by this report.

## Confirmed native result and independent readback

[Calibration/HUD run 50659092024](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50659092024), job `156317633544`, completed **SUCCESS** on exact source `7b939feec57de2375fcf53621c532b9efb36623f`. The production Studio and native test executable built successfully. All 35 named Windows tests passed; independent replay checked their 70 raw logs, both executable hashes and 58 source bindings. The existing audio-profile and legacy-preview scenarios also passed in this run.

The new HUD step executed the pinned original CLR classes and the production Rust comparison, followed by **24 states, 38 UIA actions / 75 raw commands, nine frames, 738 source bindings and two clean exits**. It passed all eleven required negative controls. The complete artifact was downloaded separately: `pianino-calibration-route-50659092024-1`, artifact `17378979782`, **39,239,184 bytes**, SHA-256 `aa6931f3799c4f85591e81d67908b9cf3032a17eca2f9dca747f72572702227b`. Its bytes match the GitHub artifact metadata.

The independently rerun reader uses a frozen checkout of the exact Git blobs, not the ongoing worktree. [Readback](studio-3187-20261220-legacy-hud/native-7b/independent-readback.json), [raw native receipt](studio-3187-20261220-legacy-hud/native-7b/hud/check.json), [original CLR provenance](studio-3187-20261220-legacy-hud/native-7b/hud/clr-fixture.json), [actual Rust comparison output](studio-3187-20261220-legacy-hud/native-7b/hud/oracle.stdout.log), [35-test readback](studio-3187-20261220-legacy-hud/native-7b/calibration-readback.json), jobs and artifact metadata are retained in `native-7b/`. The unmodified fixture, settings/source bytes, raw transcript, compressed submitted HUD pixels and PNG files are retained with them.

All nine exact PNGs were opened and reviewed individually; [visual review](studio-3187-20261220-legacy-hud/native-7b/visual-review.json) records each hash and observation. The six owner frames preserve visible controls, focus, transport and error text without critical action/status clipping or overlap. The narrow, full-range and next-session HUD frames show the actual changed geometry and stable keys. At 880×520 the 61-note fit naturally produces small labels; this does not certify physical monitor/DPI readability. The intentionally dimmed upper part of the editing popup keeps the owner's controls readable. Its retained DIB pixels are before global opacity and are not presented as a desktop composite.

Only the reproducible extracted `bin/` duplicate is removed after verification, with file hashes and reclaimed size recorded in `cleanup.json`. The original downloaded artifact, frozen source and small proof remain. No physical sound, physical game input, external game-window behavior, Narrator/IME, monitor change or complete migration acceptance is inferred from this controlled owned-window result.

## Main implementation paths

- `rust/crates/neon/src/desktop_settings/legacy_hud.rs`, its tests, and `desktop_settings.rs`: exact adapter, CAS and backward-compatible storage.
- `rust/crates/neon/src/hud.rs`, `hud/oracle_tests.rs`, `canvas/overlay.rs`, `canvas/overlay/ink.rs`: applied geometry, range, lookahead, independent rendering scales and session intent.
- `rust/crates/neon/src/win/desktop_settings.rs`, `win/document.rs`, `canvas/hud_controls.rs`, `canvas/shortcuts.rs`, accessibility scene/actions: explicit review and usable controls.
- `rust/baseline/tools/legacy_hud_{fixture,window,receipt}.py`, `.github/workflows/pianino-calibration-focused.yml`, `.github/scripts/calibration_route_check.py`, `desktop_settings_receipt.py`: original/native proof and source binding.
