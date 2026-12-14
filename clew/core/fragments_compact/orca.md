## Orca
- Auto-compact (even without `[협업]`): on session-length warning finish unit → `/handoff compact`; in Claude Code Orca chat check own ID via `orca agent list` and run `orca agent send orca_session_id:<자기 ID> "/compact"` at turn end (else `HANDOFF.md` + new session; no back-to-back compacts).
- Collab: lead session ONLY when first prompt starts with `"[협업]"` (not standalone word or mid-chat). Follow `maestro` skill for lead ops, worker dispatch, model check, and closeout.
