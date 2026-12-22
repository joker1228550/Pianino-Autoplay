# T18 / §13.1 — Native direct-link acquisition candidate (2026-12-22)

Base: 89aebcbe347df73419354d9bc2ef1d23da992715; branch `verification/recognition-link-intake-20261222`. Separate from the manual Studio transport, compact music list, Neon and setup feedback changes.

Implemented: explicit companion commands for inspection and acquisition of publicly accessible direct HTTPS WAV, MP3, FLAC and OGG/Vorbis inputs. Reuses the existing public DNS, socket pinning, Schannel certificate validation and bounded HTTP parser. No redirects, credentials, cookies, silent model changes, or queue activation. 64 MiB candidate transfer limit, 120-second network deadline. Input query tokens and local filenames are not printed in receipts. A staging file is fully scanned by the established native decoder, read back byte-for-byte and published through the existing atomic no-replacement operation. The native queue can then consume that local file via its existing plan/add workflow. An interrupted process may leave an isolated incomplete staging directory; no automatic resume is claimed.

Commands:
- `pianino-profile --recognition-link-inspect <HTTPS URL>`
- `pianino-profile --recognition-link-download <HTTPS URL> <new absolute local filename>`
- `pianino-profile --recognition-link-download-cancellable <HTTPS URL> <new absolute local filename>` (private stdin protocol: S authorizes, subsequent byte/EOF requests cancellation).

YouTube watch/short/music/share identity is validated; playlists and ambiguous IDs are refused. **YouTube extraction is not implemented**. Direct network acquisition is Windows-only; live provider access and native GUI integration remain OPEN. Only transfer material the user is authorized to obtain. URLs passed to a CLI may be visible in the local process command line.

Checks: candidate tests cover direct formats, invalid addresses, single video identity, HTTP refusals, exact WAV publication, cancellation, output conflict, and cooperative pipe. The dedicated CI workflow must complete before the code can be described as tested. A public release, model or current default is not changed. No formal T18 acceptance is claimed.

## Verification of the candidate

- First run 50948833235: module paths failed; fixed in 2ccd21f6.
- Run 50949007344 at 2ccd21f6: Windows 16 companion + 18 network tests passed (2 ignored); Ubuntu 14 companion + 16 network tests passed. Clippy passed on both. Ubuntu rustfmt failed on two new files; this revision applies its exact formatting diff.
- Final rerun, live-provider testing and full GUI integration remain unverified at this checkpoint.

## Follow-up: Windows recognition panel and private request transport

Exact previous run [50949538284](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50949538284) at 114f412c2595a90a81be681a53d668385ab47978 completed SUCCESS on Windows and Ubuntu. New block keeps local file handling and engine defaults, extends the existing source field and Verify action to a direct HTTPS URL, and adds a native save picker. The URL (including query) is sent via a bounded private stdin frame, not child arguments. The original file receipt is bound to the subsequent range/engine/options plan. Add and inference require their original explicit actions. Cancel after atomic publication keeps the file without launching a plan. YouTube single-video recognition remains a clear refusal to acquire, not a working downloader. New compressed-format and receipt tests added; current candidate still requires verification. No release, model promotion or change to Dot's Studio fixes.

Live proof candidate: actual Schannel fetch of the pinned public synthetic MP3/FLAC/OGG fixtures, private pipe, queue plan/add on both engine types, and actual Win32 controls (CI picker destination only). The test requires exact encoded bytes and no automatic inference. Added canonical queue destination guard. This is a software intake proof; actual MIDI inference and physical playback remain separate.

Run 50951127161: Linux functional tests and Clippy passed, formatter failed; Windows caught Media Foundation 0x80070035 opening a canonical verbatim disk path for a real compressed fixture. This follow-up applies the captured formatter diff and permits a non-verbatim spelling only when Windows resolves it to the exact same canonical path. This is an unverified correction until the next CI result.

Run 50951602273 on 7c51a395: Windows focused tests and Clippy SUCCESS, actual HTTPS/native UI SUCCESS, Ubuntu functional tests and Clippy SUCCESS; only one rustfmt line in Media Foundation remained. Signed models 50951602271 and current bundle 50951602257 SUCCESS. Applied the exact remaining formatter output; no semantic change in this correction.
