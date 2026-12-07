# Permanent feed readback: published 3.17.10

Run this gate **after** the accepted staged signed bytes have been copied to
the permanent feed. It is separate from the pre-publication upgrade/rollback
gate. It performs anonymous reads and downloads into owned temporary storage;
it never starts an application or updater entry point, installs, rolls back,
writes a user profile, or publishes anything.

## Baseline and permanent address

This gate uses the 3.17.9 **Update ZIP**, independently of the Full archive used
by the installation/rollback gate:

- Drive file: `1Cs7GpdNCJK33idCXxx-RmPWSmtD-e05v`.
- Archive bytes: 24,413,817.
- Archive SHA-256:
  `17071ad2823286bd9f25f421128bbdfdafeae68a46e7249b47eb78544fcce243`.
- Application SHA-256:
  `e9a3b7295301e9585d70a5dbd2f9fbd4012f570624e78c23b938261777ad4d64`.
- Updater SHA-256, independently read from the exact published Full archive:
  `0e96707d723509140550084af7e41c2c31046be223ecdf58632b331a7f846854`.

The permanent feed retains file ID `10koSxg68qmzfcyArJFM3Q4iw6K9b8unb` and its
original public `uc?export=download&id=...` URL. The exact baseline executable
loads its embedded original official channel and public key. Candidate
signatures are verified by that published client's original `UpdateTrust` and
both feed and package are fetched by its original `UpdateClient` without
injected handlers or credentials.

## Eight unchanged native conditions

1. The native Windows probe loads the exact published baseline executable.
2. Its official channel and public key are unchanged.
3. The anonymous permanent feed has the exact frozen signed bytes.
4. The old production transport accepts the published 3.17.10 signature.
5. The old client identifies 3.17.10 as newer than itself.
6. Its production downloader receives the exact signed package bytes.
7. All 24 candidate members, their manifest, application and trust channel
   match the frozen release.
8. The baseline runtime and local verified public feed remain unchanged.

The Python wrapper independently rechecks package membership, every member's
digest, input/workflow closure and compiler identity. Only the newly constructed
`SafeExport/readback.json` is uploaded; raw native logs and downloaded files
remain in the runner. The summary contains fixed public identities and boolean
observations. `publication_performed: false` describes this gate; publication
has already been performed separately by the release coordinator.

## Freeze exact final inputs

`readback-inputs31710.json` is an explicit PENDING template. It must fail
`--verify-only` until replaced with inputs frozen from the final native
candidate and actual signed release files.

`freeze_readback_inputs31710.py` accepts:

- the exact final Update ZIP;
- package identity with schema `pianino-release-package31710-v1` and exact
  `source_tree_sha256`, `native_candidate_report_sha256`, `application_sha256`,
  `package_sha256`, `package_bytes`, and `runtime_files_sha256`;
- the exact signed feed bytes destined for the permanent channel;
- a real signing receipt with schema `pianino-staged-signature31710-v1`, the
  original verified receipt fields, and the same package identity;
- the unchanged public `update-channel.json` trust anchor.

The freezer verifies RSA-SHA256 with the public key, checks all 24 package
members and feed/package binding, and then records the file digests and seven
helper/workflow digests. It needs no private key, credentials or network. A
receipt is not substituted or fabricated to satisfy it. The CLI writes a fresh
output file; preserve the pending template until freezing succeeds, then replace
the template with the reviewed frozen bytes used by CI.

```text
python Release31710/freeze_readback_inputs31710.py --package <final-update.zip> --package-identity <package-identity.json> --signed-feed <exact-signed-feed.json> --signing-receipt <actual-signing-receipt.json> --channel <original-update-channel.json> --output <fresh-readback-inputs31710.json>
python Release31710/run_permanent_readback31710.py --inputs Release31710/readback-inputs31710.json --verify-only
```

A successful structural verification can happen before publication; the native
readback must run after publication. The workflow is prepared for
`validation/pianino-3.17.10-readback` or `workflow_dispatch`, on Windows 2022,
with read-only repository permission and no secrets. Its mirrored copy inside
`Release31710` must be byte-identical to the actual workflow before pins are
frozen. No application source changes are required.
