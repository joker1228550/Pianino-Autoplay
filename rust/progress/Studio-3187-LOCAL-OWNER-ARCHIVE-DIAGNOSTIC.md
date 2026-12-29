# Candidate-only local owner lossless archive (research only)

The ordinary local-owner study and ordinary release result remain unchanged. A candidate can fail
ordinary SMF FIFO when changing program assignments makes two same-pitch intervals nest. This
does not authorize altering, deleting or retiming any note. The exact ordinary baseline must
have preserved FIFO identity and must be byte-identical to an independent ordinary run.

For a separate research build with `frontend-research`, set
`PIANINO_DETTATO_SCOPE_LOCAL_OWNER_LOSSLESS=1` for the existing
`--dettato-native-instrument-scope MODELS INPUT.wav NEW.mid` command, with other incompatible
probes disabled. NEW.mid is still ordinary baseline only. The archive candidate is in the local
diagnostic receipt (schema `context-features/local-partition-owner-lossless-v1`).
Archive mode refuses if the candidate does not require a pitched FIFO repair or if the baseline
is ambiguous. The existing lossless archive writer checks all source intervals using native
readback after assigning multiple distinct port/channel routes to one GM program. Drums retain
port 0/channel 9; invalid or excessive routing refuses.

Use `dettato_local_owner_readback.py --archive --audio INPUT.wav --ordinary PREVIOUS.mid
--baseline NEW.mid --log LOCAL.log --candidate NEW-ARCHIVE.mid [--truth LOCAL-TRUTH.json]`
locally. Omit --candidate for a refusal. The independent reader requires the new explicit schema,
exact baseline bytes, complete source ownership and event multiset, minimal FIFO route counts,
unique routes, fixed conductor/duration and exact velocity/drum identities. It never uploads
files, changes quality gates, promotes a model or claims playback support on physical devices.
Hardware ignoring MIDI port metadata can misinterpret routes; physical compatibility remains unverified.
