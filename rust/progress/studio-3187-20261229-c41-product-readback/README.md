# C41 product integrity: independent native artifact readback

**PASS** for both thirteen-case arms of
[run 52606175495, attempt 1](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52606175495).
All four GitHub jobs succeeded. The two artifact ZIPs were downloaded and
independently read locally using the original reader from clean exact C41
and C38 worktrees. Both trees remained clean and unchanged through readback.

Candidate: `4408668a1547bb922926293d49c708da1eee1ec2`,
tree `6d5aa3b7bcc57bd196a47c23e36a27ba07f47007`.
Baseline: `a73d11e1d5b218ca411c7cdf3dc7c730f8e00ad5`,
tree `b6f9e13ac8add1837ba501bc71b80262ac9e8f79`.

| Observed outcome | C38 baseline | C41 candidate |
| --- | --- | --- |
| Validated selected scenarios | 13/13 | 13/13 |
| Expected original failures | 11 | 0 |
| Ordinary test failures, exit 101 | 10 | 0 |
| Expected native callback abort | 1 | 0 |
| Successful test processes | 2 controls | 13 |
| Independent local reader | PASS, 13 cases | PASS, 13 cases |

The new focus regression reached `PN_STUDIO_SCRUB_FOCUS_BOUNDARY` on C38 and
failed at `crates\neon\src\win\playback\tests.rs:182:5` with
`studio scrub retained mouse capture after focus loss`: observed capture
`721000`, expected `0`. This is the intended product failure, not setup,
compilation, timeout or an unrelated panic. C41 completed with
`PN_STUDIO_SCRUB_FOCUS_RELEASED capture=0 stale_up=ignored next_seek=1`.

The capture-transfer negative control passed on both versions and reported
`PN_STUDIO_SCRUB_TRANSFER_PRESERVED normal=1 borrowed_callback=1 stale_up=ignored`.
The ten earlier product regressions and the existing editor control also
matched their exact required outcomes in this run.

## Retained identities and observations

| Artifact | ID | ZIP SHA-256 |
| --- | --- | --- |
| Baseline | `18180424114` | `2fe22bb9f6b9d5226f71314df03d34655b8b2f4efa133cbcb68d54851866e12b` |
| Candidate | `18179977793` | `48039266db1d62115ad0ae7e5f20d591b1744218491ef152ce958b44fcb4923d` |

Both downloaded ZIP byte counts and SHA-256 values match GitHub's artifact
metadata. The reader independently checked executable hashes, all raw test
logs, exact test selection and markers, source inventories, driver hashes,
and the eight-file test-only C38 adapter.

The baseline executable SHA-256 is
`1e752304c5cb9fddffc400ac68b5783db1d7b3332e6d624374f3005f74fb5b12`;
the candidate executable SHA-256 is
`a705db560bb7408f816cf6ee2bdebe9d0e64f67ed61bf6924327019892437cc3`.

`summary.json` binds all retained evidence files. `evidence/` preserves the
GitHub run/job/artifact identities, decoded job logs, unedited producer
results and test/build logs, download identities, and the two independent
reader stdout/stderr pairs. ZIP archives and executables remain available
locally under `/tmp/pianino-c41-product-downloads/` and through the recorded
GitHub artifact IDs; binaries are not copied into this evidence-only commit.

Both local invocations used the exact candidate's
`rust/baseline/tools/product_integrity_proof.py --mode readback`, the exact
C38 checkout supplied with `--baseline`, and
`--commit 4408668a1547bb922926293d49c708da1eee1ec2`. The reader inputs contained
1293 candidate source files and 1287 original baseline files; the retained
C38 executable is bound to the required 1291 files after its test-only graft.

These are actual Windows CI product regressions plus independent artifact
verification. They do not accept T34, physical Windows/audio/input, prolonged
operation, complete product acceptance or release approval. Historical C40
results and root/remote source state were not changed.
