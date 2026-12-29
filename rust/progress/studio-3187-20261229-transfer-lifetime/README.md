# Transfer: retained native window lifetime

The Transfer preview could be destroyed by a synchronous child-control callback
while its `Panel` was borrowed by a command or the completion timer. Its original
`WM_NCDESTROY` took another mutable borrow and dropped the panel immediately.
Layout also owned a newly allocated font only in a local variable: destruction
inside `WM_SETFONT` could release the old font inside the callback and leave the
new font unowned when the panel disappeared.

## Change and boundaries

Transfer now uses the existing modeless `settings_lifetime::Lifetime`. A close
request records intent; native destruction records retirement. The outer Studio
pump takes the exact retained `(HWND, owner, serial)` only after layout and all
panel borrows have unwound. `AppOwner` already calls `transfer::close_all` on
normal and failed shutdown; that function now requests close and performs the
same safe drain. Worker cancellation and font deletion occur outside the panel
borrow. A finished worker is taken under a short borrow and joined after it is
released; its detached result is accepted only by the same open generation.

The layout guard keeps the old and new font alive through synchronous native
callbacks. The same live generation adopts the new font, including when a close
has been requested but not yet drained. After forced destruction, layout releases
the unadopted allocation and outer drain later releases the old retained font.
Opening another preview before retirement is reaped is refused.
Cancel records the same close intent as `WM_CLOSE` before taking a panel borrow,
so a Cancel delivered inside a synchronous update callback is retained too.
Update and construction stop after a synchronous callback retires the captured
identity, so later native calls do not reuse the destroyed child HWNDs.

The owner remains enabled. Transfer does not call `modal_owner::claim` or change
owner modality. The complete `Panel::apply` body is byte-identical to the public
C36 baseline: editor/source revision checks, owner-enabled check and the single
accepted catalog transaction are preserved.

## Identical native corpus before and after

Baseline: `592ae95f4bebbfe1adc0f839d6c4d30acbabe2f3`.

`rust/crates/neon/src/win/catalog/transfer/lifetime_tests.rs` contains three
isolated Windows cases. They create the production window class, controls and
layout from detached synthetic input. They subclass a real child control and
invoke the production message procedure through `SendMessageW`.

| Entry | Required original failure | Candidate observations |
| --- | --- | --- |
| `WM_COMMAND → select → update` | Actual Transfer `RefCell` abort across the native callback boundary | Font and pending Work retained in the callback; cancellation and font release at outer reap; refused early reopen; retained nested Cancel; successful later reopen and `close_all` cleanup |
| `WM_TIMER → completed Work → update` | Actual Transfer `RefCell` abort across the native callback boundary | The finished worker's real result reaches the panel; font stays alive in the callback and is released at reap |
| `layout → WM_SETFONT` | Exact native GDI assertion that the old font was released inside the callback | Both fonts alive in callback; unadopted new font released after return; old font released at reap; deferred `WM_CLOSE` retains its assigned font until destruction; cleanup after forced owner destruction |

Both builds receive byte-identical tests. The original gets only a data-only
`open_panel(owner, ci, source, work)` extraction, a test-module declaration and a
test-only no-op `drain`. Its `proc`, `Panel::tick`, layout, dialog routing,
`close_all` and Drop behavior remain unchanged. The original is not patched with
the fix. The wrapper lets the same synthetic detached data enter the real native
construction path without network access, a musical score, a device, or a live
catalog transaction.

The runner rejects a build error, zero selected tests, an unrelated abort,
missing native boundary, wrong GDI assertion, missing cleanup marker and any
candidate panic. A passing baseline report means the specific defect was
reproduced; it does not mean the old product passed the candidate assertions.

## Commands and retained evidence

On actual Windows with pinned Rust 1.88.0, invoke the candidate's runner for both
separate clean checkouts. Each output directory must be new:

```powershell
python -B rust/baseline/tools/transfer_lifetime_proof.py --mode baseline --root original --output "$env:RUNNER_TEMP/transfer-lifetime/baseline"
python -B rust/baseline/tools/transfer_lifetime_proof.py --mode candidate --root . --output "$env:RUNNER_TEMP/transfer-lifetime/candidate"
```

The runner retains all per-case stdout/stderr, the compiled executable, exact
native corpus and adapted/original panel source, SHA-256 source inventory,
compiler version and a `result.json`. Every selected case runs with `--exact`,
`--ignored`, `--nocapture` and one test thread in its own process. These tests are
intentionally ignored by the ordinary Rust suite because the original aborts a
process. The explicit runner is the required native gate.

Portable reader/adapter validation:

```sh
cd rust/baseline/tools
python3 -B -m unittest test_transfer_lifetime_proof -v
```

Local validation:

- Four reader/adapter tests pass, including negative controls for absent or
  unrelated evidence.
- Exact baseline with the adapter and identical native corpus passes Windows
  MSVC `cargo check --frozen -p pianino-neon --bin pianino-neon --tests`.
- Candidate passes Windows MSVC Clippy for the same targets with `-D warnings`.
- Rust formatting and `git diff --check` pass.
- A byte audit against the actual baseline confirms unchanged original
  callbacks/layout/shutdown and unchanged candidate `Panel::apply`.

Both builds use native corpus SHA-256
`c55443ccf164813fd3de3907c8f366fd107f0b61345aa6aacd053bedc68a0a4e`.
Cross compilation cannot demonstrate native callback behavior. Native Windows
before/after execution remains pending at this commit's preparation.

This focused evidence does not establish strict T34 acceptance, long-run handle
stability, physical input or audio acceptance, catalog publication acceptance,
or completion of the full Pianino specification. No external musical material
is fetched or generated by this corpus.
