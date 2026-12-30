## Fast Shell (clew-sh MCP)
- Prefer `clew-sh` MCP (`run`/`run_batch`/`session`) for shell/search/logs/web; batch 2+ independent cmds with `run_batch`. Prefer built-in `rg`/`fd`/`outline`/`slice`/`awk`/`jq`/`fetch` (no repeated `python -c`); fallback to default shell on parse/flag error (never read secret files).
