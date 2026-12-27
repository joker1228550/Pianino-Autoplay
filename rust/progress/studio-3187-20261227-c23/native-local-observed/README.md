# C23: actual E07 and catalog completion

Published source: `daad5b5519fcecd2eadcc30958911ca19b3bba42`; tree
`4538c2a7a3618cbed253386dc7a46687d936b642`.

The [native-local job](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52092959835/job/161076947563),
[E07 Linux readback](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52092959835/job/161080391997),
and [catalog Linux readback](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52092959835/job/161080391427)
all completed successfully at that exact source.

Independent local Linux replay used a clean checkout of the published commit.
E07 and catalog input readbacks matched the retained Windows result bytes.
The separate catalog material and download readers also passed unchanged.

- **E07:** four isolated processes exited normally. The receipt contains 145
  observations and 12 actual client PNGs. TXT and `.autoplay` exports preserved
  exact source bytes, including the UTF-16 BOM and CRLF; the embedded HTML
  export preserved the original page. Preview and refusal checks preserved
  source, library and existing destination. Sound returned to the retained
  workspace stream, event 2, with `source.archive.next` focus and no autoplay.
- **Catalog material:** 119 native checks, seven rendered windows and ten
  exact identity observations passed. The ordinary export dialog recovered
  the original sequence both before and after standalone project reopen;
  private preview, dirty-open and stale-open ownership checks remained active.
- **Catalog download:** 184 native checks, seven rendered windows and two clean
  exits passed. Held/released attempts, cancel/retry, restart recovery, exact
  original attachment and receipt retry without refetch were verified.
- **Passive prefetch:** all 11 observations, three local fixture pages and three
  actual client rasters matched the retained input binding.

The catalog run exercised the C23 retired-provider correction. Both export
visits retained `ElementNotAvailableException` (`-2147220991`) on the first
`reviewed` and `published` snapshots, then succeeded on the immediately next
fresh snapshot. The four original transient failures remain in the raw
transcripts. No Invoke was retried. Each visit also preserved its intentional
unacknowledged Save refusal (`ElementNotEnabledException`, `-2147220992`).

`protocol-original.tar.gz` contains the unchanged selected native receipts,
raw transcripts, fixture inputs, exported bytes and client rasters. The
upstream ZIP identity, exact source and binary pins, refusal records and
independent reader results are recorded in `summary.json`.
`retained-files.json` hashes every compact file and archived member. Executable
payloads remain in the original artifact; this compact evidence omits them.

This completion does not change the separate C23 C8 failure (210/211) or the
focused piano-roll failure before any external zoom state. Those original
failures remain under `../native-observed`. No physical input/sound, live
provider network, external pitch-zoom completion or full project acceptance
is claimed here.
