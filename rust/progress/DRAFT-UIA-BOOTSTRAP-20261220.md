# Draft transfer: separate the UIA client bootstrap from user actions

The C focused run
[50675559810](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50675559810),
job `156369183461`, failed before the first UIA command. Its retained native
record shows the owned Studio window already `Ready`, an empty command list,
and the separate PowerShell UIA client still alive at its exact 12,000-ms
bootstrap deadline. The client reported no stderr and had not returned Ready.
This proves a bootstrap timeout; it does not establish why startup took longer.

Artifact `17385554650` is 9,390,476 bytes, SHA-256
`e97e2b66937c0c094f9ce522c6d20d89c7740f62d17e7588014a2ae76ad5eb68`.
The original failed check and empty stderr were read from those exact bytes.
Other independent routes in the same run continued; their success does not
rewrite the failed draft-transfer route.

The draft producer now uses the existing explicit 45-second bootstrap allowance
already supported by Client and other focused native proofs. This interval
includes starting PowerShell and loading/compiling its managed UIA probe. It
does not change Studio startup, document-load waits, 12-second UIA request
deadlines, user-action ordering or command counts. No user action is retried.

The independent reader now requires the actual bootstrap record: exact phase
and deadline, an integer elapsed time within that deadline, a real positive
process ID, a live client and the exact Ready boolean. Missing, extra, late,
old-deadline, noninteger, exited and false-Ready records are refused. Fourteen
negative bootstrap controls exercise these boundaries independently of a
native process; they do not claim execution of Windows.

A new exact-source focused run remains necessary. Existing archive bytes,
manual marker checks, process ownership, UIA transcript and primary/backup
readback criteria remain unchanged.
