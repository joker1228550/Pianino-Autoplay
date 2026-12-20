# Update font observation: bounded LOGFONTW string

The C prepared-return run
[50675559814](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50675559814),
job `156369183180`, failed in the native observer before the prepared-panel
snapshot was completed. `update_settings_window.py::Panel.read` decoded all
32 WCHARs of `lfFaceName` before splitting at its NUL. Python refused an invalid
UTF-16 surrogate at byte 22–23 of that array. The original run remains failed.
Artifact `17386097017` contains 62,558,224 bytes, SHA-256
`5fe5a0ab8590ca12103613a8666184168c5b40c5bbf3dc8e93ebffb586066127`.

[Microsoft's LOGFONTW contract](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-logfontw)
defines `lfFaceName` as a NUL-terminated string within 32 WCHARs, including its
terminator. Bytes after the first aligned terminator are outside that string.
The previous observer unnecessarily interpreted that suffix as UTF-16. The
failed run did not retain the raw LOGFONTW field, so this report does not infer
its exact unused bytes or treat the failure as a measured product font defect.

The corrected observer requires the complete 92-byte LOGFONTW and a terminator
within its 64-byte face array. It locates the terminator on WCHAR boundaries
before strictly decoding the name. Invalid UTF-16 before the terminator still
fails; replacement characters, ignored decoding errors and arbitrary trimming
are not used. Existing native geometry, font-height and text measurements are
unchanged. The real HFONT is still copied through GetObjectW and recreated for
measurement, with checked handles and normal cleanup.

Ten bounded parser cases cover Cyrillic, a supplementary Unicode pair, the
31-code-unit boundary, an empty API name, an invalid unused suffix, wrong
structure length/type, a missing terminator and an invalid name prefix. They
are part of the existing independent update reader self-test and are also run
before the targeted prepared-return workflow. Empty names remain subject to
the existing panel contract, which requires a nonempty observed face.

A fresh exact-source Windows prepared-return run and separate Linux readback
are required. The actual application Portable A/B pins, update behavior and
consent are unchanged; parser self-tests are not native acceptance.
