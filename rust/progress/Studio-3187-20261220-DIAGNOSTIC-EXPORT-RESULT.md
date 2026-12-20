# Native diagnostic export: Windows and independent readback passed

The corrected UIA proof `bf18c34293dc543d18aec8058d885a1445c3e6be` passed
[50672141855](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50672141855)
in both the native Windows job and the separate Linux reader. Product code
remains the diagnostic block from application revision `9540bc11`; the two
follow-up commits correct the independent UIA observation contract.

The first attempt had omitted numeric native control IDs. The next attempt
correctly observed those controls but tried ValuePattern on a native
multiline Document which exposes TextPattern. The client now reads the whole
bounded document text and its read-only attribute through TextPattern. It
does not substitute window text or a copied producer report for UIA evidence.
The original two failed runs remain failed and their evidence is retained.

Downloaded artifact `17384797147`: 30073893 bytes, SHA-256
`e9af76b083e3e746834b317010b6a678c7aa7facd69f16504070b37979c55b99`.
Its exact two-commit Git history and frozen source tree were reconstructed
locally and verified against GitHub object identities before readback.
The separate local read succeeded: 14 CLI cases, eight native observations,
three independently inspected ZIP exports and three recorded recognition
attempts. All 26 reader refusal controls passed.

Both native 760×560 screenshots were visually reviewed: the profile/source
selection, explicit review/export actions, bounded read-only report and
completion text are legible without overlapping controls. The result remains
local: the displayed completion explicitly records that nothing was sent.

This gate uses synthetic recorded queue states. It does not run recognition
inference, inspect a user's private collection, capture physical sound or
grant production acceptance. Selected raw check, transcript, images, source
identity and readback are retained in
`studio-3187-20261220-diagnostic-export/`.
