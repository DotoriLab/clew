## Orca
- Auto-compact (Claude Code Orca chat): after `/handoff compact`, find own ID via `orca agent list` and run `orca agent send orca_session_id:<자기 ID> "/compact"` at turn end.
- Collab: lead session ONLY when first prompt starts with `"[협업]"` (not standalone word or mid-chat); follow `maestro` skill. Reading `maestro` before delegating applies without the tag too.
