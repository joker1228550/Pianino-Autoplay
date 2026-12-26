# Owner first-use navigation repair — pending native proof

Base: 2272882a19cd947d4a9f987503802e4453d89300. The first-use run 51576281844 failed on a real UIA ElementNotAvailableException after opening the song. M0 run 51576773206 then failed in the catalog VP queue because its pointer still used the former playlist position. No green result is inferred from these failures.

- Native visible and UIA names distinguish Majestic / MP3 from local Assist (ПК). No change to arming, source protection, or input policy.
- The first-use probe retries only the exact transient read-only UIA HRESULT, at most three snapshots. It never retries Invoke or tolerates another error, and still requires the full visible-action, hit-test, saved-binding and physical-guard checks.
- Four existing fixed 880x520 pointer probes now use the actual center (512,175) of the new playlist control. The previous native recognition probe already computes the new position. All original destination metrics and data assertions remain mandatory.
- T33/T43 remain open. No final EXE or owner acceptance; hosted native tests are required before manual handoff.
