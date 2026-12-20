# Full: native installation and initial-library acceptance

The exact proof revision `fd253ea6ee05b981eee6edcab62a38467f6202a3` passed
[50673831544](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50673831544)
in native Windows and the separate Linux reader. A third read of the downloaded
archive on the development host also passed, including all 13 refusal controls.
The product executables are the successful original Portable builds A `61af43a3`
and B `9540bc11`; this proof does not recompile or replace their payloads.

The retained run contains 98 exact source bindings, 64 actual UIA commands,
four actual Studio trials and five clean Setup exits. It confirms the following:

- An explicitly confirmed first installation creates the one-song initial
  library and opens it without loading or playing the composition.
- An existing profile keeps its library and settings without merging the seed.
- Updating A to B does not seed either profile again.
- Cancelling confirmation does not create an installation.
- A library created after review is preserved; installation stops before Studio
  starts and asks the user to review the changed plan.
- The ordinary unconfigured channel cannot authorize installation. Internal
  CI trust remains visibly identified as test-only.

The exact Full fixture is 29,977,257 bytes, SHA-256
`b368c4f33183c22cef22323f6c8819fa7c99bf5e21465972da3aecf2aeeafa88`.
Its deterministic repeat is byte-identical. The included B Portable remains
the original 29,276,326-byte archive, SHA-256
`7f99640cdb4c022aa8156ef90d0fd2a40d6a6d736062b8140a75dc9b7ade8e3e`.
The exact Windows companion verifies the initial archive and index; no Linux
substitute is used to bypass that semantic check.

Downloaded artifact `17385252463` contains 244,366,565 bytes, SHA-256
`ce3dd945adc6cd02f445aa3bb3a59c5a78af71eb8c01535eaaccc62dd4d680aa`.
Before local readback, the four-commit proof history and complete frozen source
tree were reconstructed and checked against their exact Git object identities.
Selected raw proof, transcript, provenance, source identities and all five PNGs
are retained in `studio-3187-20261220-full-native/`.

All five final PNGs were visually reviewed: ordinary refusal, new-profile plan,
existing-profile preservation, changed-plan refusal and the opened initial
library. Native controls remain within their client areas without overlap at
the captured 96-DPI dimensions. The long paths and disabled actions retain their
intentional truncation or disabled appearance.

The three earlier failures remain documented in
`FULL-INITIAL-DOCUMENT-READBACK-20261220.md`: the empty-document observation
contract, the asynchronous initial-refresh observation race and Windows path
sorting. The corrections changed the proof and its independent observation
contract; they did not change the successful product payloads or rewrite old
failed runs as passes. Twelve local proof regressions passed before this run.

This is a public synthetic one-song fixture. It does not accept the user's
private 65-active/90-trash Full bundle, missing selected legacy settings,
physical sound/input, Windows 10/11 hardware or a production publisher/feed.
The fixture archive is not presented as the user's production Full installer.
