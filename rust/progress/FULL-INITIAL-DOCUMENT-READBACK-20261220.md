# First Full profile: empty document and open library

The first native Full run `50672104075` reached all four actual Studio trials,
created the one-song initial library, preserved an existing library, completed
the A-to-B update without seeding, and retained the racing destination. Its
independent reader then refused `silent actual first profile UI[0] differs`.
This failed run remains failed; it is not a complete acceptance result.

The reader incorrectly expected `home=0` after opening **Моя музыка**. Native
metric 315 reads `app.book.is_home()` in `win.rs`: it describes the empty
document, not which panel is displayed. `win/music.rs::open` sets `app.music`
without starting a composition. The existing independent Setup reader already
requires `home=1` in both observations. All four captured native pairs show
`home=1`, zero notes/frame/audio, and `library_open` changing from 0 to 1.
The captured initial-library PNG independently shows the one synthetic row.

The Full reader now requires that same unchanged empty document state while
checking the open library separately. It still refuses automatic document
loading, sound/playback, a closed library, a foreign process, wrong bounds,
wrong counts, selection or binding errors. Three focused reader tests cover
empty and seeded profiles plus twelve invalid open-library variants. Three
native readback mutations were added for loaded-document, autoplay and
not-open false claims. No product executable or saved evidence was modified.

Original raw evidence: artifact `17383784903`, 244365098 bytes, SHA-256
`b3021842cbfc9cfd1f0c3e9a343690f850f9ab3a88d1f0a72906273888501cd9`.
The corrected reader must pass a new source-bound Windows and Linux run before
the Full software gate can be closed. This public one-song fixture does not
accept the private 65/90 library or physical audio/input.

## Startup observation race in the next attempt

Run `50672908591` failed earlier, with native UIA
`ElementNotEnabledException` while entering the new installation root.
The Setup constructor first creates all controls and then starts an
asynchronous state refresh. The generic window locator promises only that
the owned HWND and its controls exist, not that initial refresh has finished.
Ordinary unconfigured Setup does not start that refresh; the internal signed
test helper does, which explains why the next window can still be busy.

The Full producer now waits for an actual nonempty status, disabled Cancel
and enabled source/root/profile/plan controls before its first UIA edit.
The existing 20-second process-bound wait remains. Empty status is checked
because the newly created controls can briefly be enabled before refresh
starts. No error suppression, retrying a rejected mutation, extra sleep or
product behavior change is introduced. A reader test covers creation,
refresh, partial enablement and readiness. This failed artifact is retained:
`17385271230`, 148226825 bytes, SHA-256
`a511e69cc583e82838979e0008fedd201f1134f36e936c4e5c92b38b49506add`.

## Platform-dependent snapshot ordering

Run `50673448898` passed startup and all four actual trials, then reached the
strict inventory reader and failed `ordered unique actual profile paths[0]`.
The producer used Python's native Path ordering, which folds case on Windows;
the cross-platform receipt requires exact case-sensitive POSIX relative names.
The first run's retained existing-before/after inventories independently show
`legacy-timing-settings.v1` before `Music/`, while the contract requires the
uppercase directories first. The same producer also retains application
inventories, so the fix applies once at the common snapshot path iterator.

Explicit ordering by `relative_to(root).as_posix()` keeps names and bytes
unchanged. The strict reader is unchanged. A regression uses actual
PureWindowsPath and PurePosixPath ordering on either host, first reproduces
the Windows mismatch, and then requires one canonical result. The native
run's artifact is `17385675121`, 244366224 bytes, SHA-256
`8c1575f0d56127c4de9851c0ee071825f386b4c688cc42049bb50987924d5c5a`.
