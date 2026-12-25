# Isolated manual candidate assembly

`Start_Test.cmd` was exercised by the Windows CMD job in run `51831583073`,
attempt 1, on proof commit `87f133aa8e2cd15492198c1bd9a7d2ce6323034c`.
The exact CRLF file SHA-256 is
`d65531ca57cdb97fa8de8e8db41dcbcfae403dd8f3a771f80b9953750bca0ebf`.
That job used an owned console fixture to check path quoting, the child
environment, propagated exit status and incomplete-kit refusals. It did not
execute Pianino or establish physical input/audio/game acceptance.

`assemble_candidate.py` produces a separate manual-test ZIP after the actual
Portable and native results have been read back. It uses the unchanged
`Release3187Package/rust_contract.py`, including its fifteen-file schema,
PE/member hashes, font provenance and original unsigned candidate flags.
Run it from this complete repository checkout; it is not a standalone installer.

The staging directory initially contains the final Markdown guide, its generated
self-contained HTML, `README_KIT_LAYOUT_C3.md`, the exact launcher and
`Candidate_Binding_C3.json`. All five documents are required before assembly;
the HTML must carry the same candidate identity and all twelve initially
`not_run` observation fields. Optional Markdown/HTML/JSON evidence documents
may accompany them. Four directories start empty: `App`, `Profile`, `Imported`,
`Evidence`.
The binding must be `ready_for_manual_test`, with exact source commit/tree,
original Portable filename/size/SHA/EXE SHA, actual M0 and both native manual
run/attempt/readback identities, and the separately verified complete source ZIP.
The native gates cover the owned target lifecycle and the normal Panel admission
with its actual consent dialog. Each pins its tested product base; the complete
`rust/crates` Git subtree must equal the selected candidate. Their test executables
remain separate from the Portable executable.
User smoke remains `not_run`; physical and full acceptance flags remain false.
The guide must contain the actual commit and original Portable SHA.

Once those inputs are ready, generate the self-contained HTML guide with
`python -B manual-kit/build_manual_guide.py --stage PATH_TO_FRESH_STAGING`.
The builder uses the local Pandoc installation and embeds the supplied CSS.
The page has twelve optional user-observation fields, all initially marked
`not_run`, local browser persistence keyed to the exact commit and Portable SHA,
and an explicit JSON export. It makes no network requests. User-entered results
never change a CI result, the source binding or full-TZ acceptance. The Markdown
guide remains available alongside the HTML. Pending bindings are refused.

```text
python -B manual-kit/assemble_candidate.py --stage PATH_TO_FRESH_STAGING \
  --portable PATH_TO_ORIGINAL_PORTABLE --source PATH_TO_COMPLETE_SOURCE_ZIP \
  --output PATH_TO_NEW_MANUAL_KIT_ZIP
```

The tool admits every input before populating `App`; it copies only the
fifteen original Portable members and writes their separate exact manifest.
It embeds the source archive's verified identity in the binding, without
adding source code or documentation inside `App`. It preserves the empty
profile/import/evidence directories in the outer ZIP. Every archived file
is read back and compared with its staged bytes, and ZIP CRC is checked
before the new output receives its final filename. The JSON on standard
output records this assembly result and keeps the original acceptance flags.

An unbound actual staging directory was checked: it was refused before
archive access or any App/file mutation. Final successful assembly is a
separate recorded operation, not inferred from this refusal. Existing output
or nonempty App/Profile/Imported/Evidence directories are refused. A failed
assembly is retained for inspection; the script never repairs or erases it.
No application is executed, no input is sent, and no network or registry
operation is performed by this local packaging tool.
