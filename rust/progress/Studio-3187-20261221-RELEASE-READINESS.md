# Release readiness and mixed software endurance — 21 December 2026

Source baseline `c668c1045c629c998ea3335878c1dcc6409df62d`. The exact matrix at this point is 43 rows, T31 removed by owner, 42 active: 41 partial, T24 open, 0 fully accepted. T43 has 46 scenarios: 41 partial, 5 open, 0 accepted. All 18 final checklist items are unchecked. Earlier engineering estimate ~93% is not a measured acceptance percentage. Do not raise it based on new test counts.

New read-only release inventory validates exact ordered T01–T43 and T43.01–46, status allowlist, owner removal, 18 release conditions and the source hashes of both committed documents. Negative controls reject removed/missing/duplicate rows and premature parent acceptance. Even a completely checked document is not publication authority.

New mixed-soak harness uses only the exact previously verified Portable from [50808800063](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808800063), synthetic ten-note MIDI, local clocked CI output and private profile. Repeated actual F2/F3/F4 and HUD draft/Cancel, no user files or real game/input. Sample Windows process CPU time, private bytes, working set, handles, GDI and USER objects at each fully stopped state; record every observation, warmup/disjoint medians and source/inventory integrity. Short 60-second proof is for the harness only, not a full T24/§16.2 result; explicit longer duration supports future automated fixture testing up to eight hours, not physical playback. Initial CI OPEN. No user manual task before software work is complete.

T30 evidence correction: the M0 run 50808800063 included and passed explicit built-in bank choice with apply/cancel/reopen and independent readback (see named workflow step, original source/fixture only). Existing matrix text saying no program route existed was stale. The full T30 physical sound/load/final-candidate acceptance remains partial; no route promotion.

Priority remains Dettato recorded quality / numerical parity and actual CPU optimization, final candidate package/rollback and physical acceptance. Ordinary stays UNCONFIGURED. No release.

Initial inventory [50819213477](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50819213477): Linux passed, Windows four negative-control tests passed but exact checkout bytes differed from Git for the specification due to checkout line-ending conversion. Set core.autocrlf=false before checkout, preserving the strict byte identity rather than relaxing it. Prior Windows mixed-soak job remains independent. Repeat CI required.
