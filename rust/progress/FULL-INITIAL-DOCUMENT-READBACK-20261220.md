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
