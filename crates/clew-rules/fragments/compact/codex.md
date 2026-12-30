## Codex
- Instruction file: `AGENTS.md`. Edit via `apply_patch` (never `sed -i`/script replace). Ask approval for dangerous cmds (recursive delete, `git reset --hard`, `git clean`, force push); never reshape cmds to bypass rules. Worker defaults: `--ask-for-approval on-request` + `--sandbox workspace-write`. Effort = `model_reasoning_effort`.
