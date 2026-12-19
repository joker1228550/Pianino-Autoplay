# Block I — independent final setup artifact audit

**PASS for provenance, preserved bytes, profile, durable decisions and ordinary-kit identity.** Setup source `c551cdf3f3de03a93b92c749f3e41b4af1053a17`, run **50530102528 / attempt 1**. Windows **155914464587** and Linux **155914970585** succeeded with all **15 + 6** recorded steps. Both OS summaries exactly match the saved readback.

## Provenance and source

Proof ZIP: **118,384,723 bytes**, SHA-256 `9e56668cac6ceb746a0dadf1705991506b3a453052c7c51c28ee41178018020a`, **361 members**. Ordinary kit ZIP: **244,708 bytes**, SHA-256 `1e2328319e4495ea9f2ccee1de2ad296b76201e147127b9a66868252adef1f63`, **4 members**. Both API bindings agree with upload logs; Linux downloaded the same proof digest. Every member was CRC-read and compared byte-for-byte with extraction and inventory.

All **48 retained setup sources** and **155 trusted Python pins** match exact Git and current source bytes. The receipt is unchanged: **194,936 bytes**, SHA-256 `572a59fa52b652f892e0775843d3dda5ea832d3d9b205af9de8f2e9c5cc2cbb0`.

## Exact H10 → I11 → H transition

Both input Portables were independently read and checked: **8 members / 7 checksums each**. A is H `bcb7f61c`, sequence **10**, native **50512419467**; B is final I `9a5e6316`, sequence **11**, native **50527306003**. B matches the final native Portable byte-for-byte. Two RSA-3072 signatures authenticate the exact PNUP4 package fields under an ephemeral internal-test key; this is not publisher trust.

All **7 files in all 8 profile snapshots** are byte-identical: music index, one synthetic score, shortcuts, playback preference, legacy timing preference and two opaque files. The exact preferences remain `PNPLAY1\0\x01` and `PNTIME1\0\x01`. Fixture score/index/shortcut checksums and opaque JSON/text bytes also agree.

Independent replay of **20 durable snapshots** gives `Initialize A → Offer B → Activate B → Rollback B`; final active **A**, no pending/previous selection, high-water **11**. Cancelled rollback preserves every durable byte. B activates only after exact PID/nonce/source-bound Ready. The interrupted launch remains unaccepted until explicit recovery and manual retry; its separate root ends at A/high-water 10. Final pending intents are absent, and immutable records remain unchanged.

Retained launchers, **24 retained payload members** across both roots, and all package/key/manifest/signature sidecars match their inputs. Actual evidence contains **6 launches, 11 helper commands, 3 Ready frames, 5 normal clean app exits**, plus the separately bounded owned interruption (manager 1, helper/child 0). Eleven observations preserve shortcuts and remain idle.

## Ordinary kit and limits

The kit has **4 files / 3 checksums**. Its EXE exactly matches the ordinary native helper, SHA-256 `b1ce5cbb04bf9c479131e4731885507d482414424bc20a462352e6c23fef4d5a`, and differs from the internal proof helper. README matches Git. Metadata keeps channel, publisher verification, public release, included payload and runtime trust override false. Ordinary UI refuses the unconfigured authority, disables Apply and creates no install root. Cancelled confirmation and edited-plan invalidation also create no root.

The retained UIA transcript contains **49 pinned replies: 48 success and one expected disabled-Apply refusal**, six keyboard routes and client exit 0. All **8 PNG pins and dimensions** agree; visual review is assigned separately. The **32 passed helper tests plus one ignored** were read from existing logs, not rerun or added to workspace totals.

No tests, PE, repacking, full reader entry point, workflow, rerun or repository mutation was performed. Receipts and historical evidence were preserved byte-for-byte; only these two reports were written outside the repository. No physical Windows 10/game/audio/user-playlist, real monitor DPI/OS high-contrast change, public signature or formal release acceptance is claimed. Rollback does not make an old build decode newer formats.
