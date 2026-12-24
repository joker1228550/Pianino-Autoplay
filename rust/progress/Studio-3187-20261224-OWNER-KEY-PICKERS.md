# Direct shortcut choices (development candidate)

P09 voice, seating/interaction, start/pause/stop now open explicit native menus in the real client rather than silently cycling. The voice menu and validator share one exact physical-key allowlist. Each menu is filtered through the existing transactional profile setters; cancel preserves the draft and no menu selects a target, arms or emits any key. Changes remain unsaved until the user saves the profile.

Legacy hosted --ci pointer probes use their prior deterministic cycling paths to avoid blocking a synchronous probe in a native popup; these are not evidence of actual popup interaction. Added a cross-platform profile choice test checking voice exclusions, occupied keys, transactional consistency, disabled transport and unchanged other assignments. Native popup interaction still requires a dedicated Windows witness; T43 remains open.
