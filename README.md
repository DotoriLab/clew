English | [한국어](README.ko.md) | [Website](https://dotorilab.github.io/clew/) | [Download clew-ui.exe](https://github.com/DotoriLab/clew/releases/latest/download/clew-ui.exe)

<p align="center">
  <img src="assets/clew-mascot.jpg" alt="clew (실타래)" width="148" />
</p>

<h1 align="center">clew (실타래)</h1>

<p align="center">
  A pure-Rust evolving harness that manages instruction files, hooks, skills, and security guards for Claude Code, Codex, and Antigravity from one place,<br/>
  and keeps only human-approved rules in local git.
</p>

<p align="center">
  <a href="https://github.com/DotoriLab/clew/actions/workflows/ci.yml"><img src="https://github.com/DotoriLab/clew/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/DotoriLab/clew/actions/workflows/pages.yml"><img src="https://github.com/DotoriLab/clew/actions/workflows/pages.yml/badge.svg" alt="Pages" /></a>
  <a href="https://github.com/DotoriLab/clew/releases/latest"><img src="https://img.shields.io/github/v/release/DotoriLab/clew?color=e8b54a" alt="Release" /></a>
</p>

<p align="center">
  <a href="https://dotorilab.github.io/clew/"><b>Official Site (Cyanotype Atlas)</b></a> ·
  <a href="https://github.com/DotoriLab/clew/releases/latest"><b>Release Bundles &amp; clew-ui</b></a> ·
  <a href="#quick-start"><b>Quick start</b></a>
</p>

| Supported OS | Supported agents | Runtime dependencies | Workspace scale | License |
|:---:|:---:|:---:|:---:|:---:|
| Windows · macOS · Linux | Claude Code · Codex · Antigravity | 0 (pure Rust native binaries · Python not required) | 16 crates · 4 binaries · 31 CLI commands · 9 hook handlers | [MIT](LICENSE) |

## Native Flat Control Center GUI (`clew-ui`)

`clew-ui` brings scattered hooks, MCP servers, skills, plugins, modes, and evolution proposals into one crisp native desktop utility. Built with pure Rust + system WebView (`clew-ui.exe` on Windows, `clew-ui-macos-arm64`, `clew-ui-linux-x64`), it calls the shared L2 domain crates directly, enforces two-step `Preview → Apply` mutations with Tier 2 OS authentication for security-lowering actions, and masks tokens and secrets as `***` before anything reaches the screen.

<p align="center">
  <img src="assets/clew-ui-v133-light.png" alt="clew-ui flat desktop control center in warm paper light theme showing instant search, 10-mode token strip, inline toggles, per-agent token breakdown, and inline evolution approval" width="100%" />
</p>

| Dark theme (`Paper` ↔ `Night`) | Pure SVG Twisted-Yarn Loom tab |
|:---:|:---:|
| <img src="assets/clew-ui-v133-dark.png" alt="clew-ui dark theme view" width="100%" /> | <img src="assets/clew-ui-v133-loom.png" alt="clew-ui pure SVG twisted-yarn layered loom diagram" width="100%" /> |

- **One-screen 10-second utility**: instant `Ctrl+K` search, 10-mode matrix with live token estimates, inline reversible toggles with `Preview → Apply` diff confirmation, per-agent token breakdown bars, and 14-day local-signal evolution inbox right on the main screen.
- **Zero drift with CLI**: `clew-ui` and `clew` CLI share the exact same domain crates (`clew-observe`, `clew-install`, `clew-rules`, `clew-consent`, `clew-security`).
- **Included in slot bundles**: `clew-ui` is installed automatically into `~/.clew/bin/` by slot release bundles (`install.cmd` / `install.sh`), or can be downloaded standalone as [`clew-ui.exe`](https://github.com/DotoriLab/clew/releases/latest/download/clew-ui.exe) (`clew.exe` is reserved for the CLI).

## Architecture at a glance

<p align="center">
  <img src="assets/clew-architecture.svg" alt="clew architecture connecting the shared core to 3 agents and feature modules" width="100%" />
</p>

### Pure-Rust Cargo workspace layers (`L0 → L3`)

`clew` is organized as a single Cargo workspace (`Cargo.toml` 20 `members` entries resolving to **21 packages**: **`crates/` 16 + `apps/` 2 + `tools/` 2 + `xtask` 1**). Crate dependency directions and per-binary link closures are mechanically enforced by `cargo xtask layers` (`layers.json`), with `#![forbid(unsafe_code)]` across 18 packages (`unsafe` isolated strictly to `clew-platform`, 1 `FreeConsole` call in `clew-ui`, and Windows FFI in `clew-sh`).

| Layer | Packages | Responsibilities |
|:---:|---|---|
| **L0** | `clew-contracts` (1) | Single-source security policies (`safety.json`, `secrets.json`), 10 file/state schemas, layer/closure contract (`layers.json`), `modes.json`, `extras.json`, and `Approval` serde types (zero I/O) |
| **L1** | `clew-platform`, `clew-security`, `clew-kernel`, `clew-consent` (4) | OS non-blocking file locks, atomic swap, isolated child processes & Windows OS auth / confirm dialogs (`clew-platform`); pure I/O-free structured command & secret evaluation engine (`clew-security`); paths, atomic writes, clock, state, `runtime.json` & `profile/` git (`clew-kernel`); Tier 0–2 approval gating & `approvals.jsonl` audit trail (`clew-consent`) |
| **L2** | `clew-agents`, `clew-signals`, `clew-probe`, `clew-vault`, `clew-queue`, `clew-rules`, `clew-packs`, `clew-mcp`, `clew-evolve`, `clew-install`, `clew-observe` (11) | Domain logic for 3 agent adapters & Orca multi-profile sync, signal collection, symbol/pack probing, direct-scan vault search, proposal queue, managed-region sync & modes, skill packs, MCP delegation, rule evolution, slot/local installation, and cost/doctor/weekly observability |
| **L3** | `apps/clew`, `apps/clew-hook`, `tools/clew-ui`, `tools/clew-sh` (4) | `clew` (**31 native CLI commands**, zero network crates), `clew-hook` (**9 hook handlers** in one single-process dispatcher, zero network crates), `clew-ui` (native WebView desktop control center), and `clew-sh` (Windows in-process POSIX shell MCP server) |
| **Dev** | `xtask` (1, non-shipped) | Workspace verification and release tooling (`layers`, `gen-policy-ts`, `bench-hook`, `conformance`, `pre-commit`, `verify`, `install`, `dist`) |

### Core features

| Feature | Key command | Why it helps |
|---|---|---|
| Flat Control Center GUI | `clew-ui` (`clew-ui.exe`) | Native desktop binary sharing L2 crates for instant search, mode switching, `Preview → Apply` toggles, token breakdown, and evolution approval |
| Single-engine safety & secret guard | `clew-hook` · `clew-sh` · `clew mode safety` | Evaluates every shell tool call and hook event against one unified policy (`clew-security`); `PreToolUse` `safety` runs in `deny` mode by default |
| Tiered human consent & audit trail | `clew-consent` (`~/.clew/audit/approvals.jsonl`) | Tier 1 uses confirmation dialogs; Tier 2 (security-lowering actions, rule approvals, external MCP/packs, `uninstall`) requires Windows OS authentication (random code dialog on macOS/Linux) and rejects `--yes` / piped input |
| Shared skill pool & modes | `clew mode core` · `clew mode +ui` | Keeps only `core` loaded while injecting a compact on-demand routing table for inactive domains (`lens` presets unified into `mode`) |
| Command-free rule evolution | `clew evolve` · GUI Evolution Inbox | Analyzes 14-day local signals into rule proposals; only human-approved rules land in local git (`clew rollback` anytime) |
| Non-invasive sync (+ Orca profiles) | `clew sync` | Rewrites only between `<!-- BEGIN CLEW -->` and `<!-- END CLEW -->` across Claude Code, Codex, Antigravity, and Orca multi-profiles |
| Slot installation & instant rollback | `clew update --bundle <path>` · `clew update --rollback` | Versioned slots (`~/.clew/app/<ver>/`) with SHA-256 `manifest.json`, fixed `~/.clew/bin/` entrypoints, and one-command rollback |
| Fast shell MCP (`clew-sh`) | `run` · `run_batch` · `session` | Runs `rg`, `fd`, `jq`, `outline`, and `fetch` (loopback blocked by default) in-process on Windows with write-fencing and zero orphan-pipe hangs |
| Token & actual usage visibility | `clew cost --detail` · `clew cost --actual` | Counts symlinked skills and `SessionStart` outputs, and splits actual session `usage` into controllable vs. uncontrollable tokens |
| Skill packs & external bundles | `clew packs install/check/upgrade` | Manages 36 manifest packs (27 bundled in slot `packs/` + 9 SHA-pinned external GitHub packs) plus arbitrary SHA-pinned `<owner/repo>` installs |
| Pure-Rust second brain | `clew vault search <query>` | Direct pure-Rust (`aho-corasick`) full-text scan over Obsidian `wiki`, `project`, and `archive` notes with sentence-level snippets (no SQLite cache) |
| MCP hub & project rules | `clew mcp print/apply/remove` · `clew project` | Scans MCP configs for secrets before delegating to official `claude` / `codex` CLIs, and stores per-project rules outside the team repo |

## Quick start

### Option 1: Slot release bundle (recommended, zero Python or Rust toolchain required)

Download the release bundle (`clew-<os>-<arch>.zip` or `.tar.gz` + `.sha256`) and installer script from the [latest GitHub Release](https://github.com/DotoriLab/clew/releases/latest), or run the installer directly:

```powershell
# Windows (PowerShell or cmd — verifies SHA-256, installs slot under ~/.clew/app/<ver>/, and runs clew init)
.\install.cmd

# Or install from an already-downloaded local bundle directory or archive:
.\install.cmd --bundle .\clew-windows-x86_64.zip
```

```sh
# macOS / Linux (verifies SHA-256, installs slot under ~/.clew/app/<ver>/, and runs clew init)
sh install.sh

# Or install from a local bundle:
sh install.sh --bundle ./clew-linux-x86_64.tar.gz
```

### Option 2: Build from a local git checkout (developers)

Requires Rust 1.88+ (`cargo`) and `git`:

```powershell
# Windows
git clone https://github.com/DotoriLab/clew clew
cd clew
cargo build --workspace --locked --release
cargo --locked xtask install
~/.clew/bin/clew.exe init
```

```sh
# macOS / Linux (excludes Windows-only clew-sh)
git clone https://github.com/DotoriLab/clew clew
cd clew
cargo build --workspace --exclude clew-sh --locked --release
cargo --locked xtask install
~/.clew/bin/clew init
```

In a new terminal, check health, fixed per-turn token cost, and pending proposals (default CLI output is Korean; set `CLEW_LANG=en` for English):

```powershell
> clew doctor
> clew cost --detail
> clew status
```

Each problem or warning in `clew doctor` prints the exact command that fixes it, and in `slot` mode `clew doctor` verifies every `~/.clew/bin/` binary hash against the active slot's `manifest.json`.

## Features in detail

### 1. Non-invasive instruction file sync, tiered consent, and rule evolution

<p align="center">
  <img src="assets/clew-workflow.svg" alt="clew evolution loop: local signals → /evolve proposal → human approval → local git commit → sync · rollback · cost" width="100%" />
</p>

1. Run `/evolve` in your agent (or `clew evolve`). Proposals are queued in `~/.clew/pending/`.
2. List them with `clew pending` and preview one with `clew pending --show <ID>`.
3. Apply or manage proposals through **31 native CLI commands** (`init`, `doctor`, `uninstall`, `sync`, `rollback`, `evolve`, `pending`, `approve`, `reject`, `edit`, `later`, `privacy`, `report`, `cost`, `update`, `packs`, `mode`, `skill`, `status`, `mcp`, `vault`, `project`, `profile`, `lens`, `relay`, `rules`, `proof`, `shield`, `probe`, `weekly`, `title`):

| Command | Tier | What it does |
|---|:---:|---|
| `clew approve <ID>` | Tier 2 | Verify via OS auth, commit to `~/.clew/profile`, record audit hash, and sync |
| `clew edit <ID>` | Tier 2 | Edit proposal text, then approve and commit |
| `clew reject <ID>` | Tier 2 | Reject and remove from queue |
| `clew later <ID> --days 3` | Tier 0 | Snooze proposal notifications (1 to 30 days) |
| `clew rollback` | Tier 2 | Revert the latest rule approval commit and re-sync |

- **Approval tiers (`clew-consent`)**:
  - **Tier 0**: Read-only queries and security upgrades (e.g., raising safety mode to `deny`, enabling extra guards).
  - **Tier 1**: Initial install, syncing already-approved rules, manifest pack install/removal, mode switches, `doctor --fix`, `privacy wipe`, and `update` (native confirmation window; `--yes` accepted only on first install or isolated temporary test `HOME`).
  - **Tier 2**: Security-lowering or trust-expanding operations (`approve`, `edit`, `reject`, `rollback`, `evolve --rewrite`, `evolve --deep`/`--review`, `init --without`, `init --allow-write`, lowering `mode safety`, unapproved manual `profile/` rule commits, external `mcp`, non-manifest `packs`, `profile import`, `project`, `uninstall`, `cargo xtask install --dev`). Requires **Windows OS authentication** (random verification code window on macOS/Linux), refuses `--yes` and piped input, and logs to `~/.clew/audit/approvals.jsonl`.

### 2. Main agent, Orca multi-profile sync, and role table

```powershell
clew init --main-agent claude
clew init --main-agent antigravity --role "화면 검증=Codex"
```

- `--main-agent <claude|antigravity|codex>` implies `--orca` and configures a 5-role assignment table (`orca.roles`) centered on your primary agent.
- `clew init` and `clew sync` automatically keep discovered Orca Claude profiles synchronized alongside `~/.claude`.

| Role (stored name) | Assigned to (`--main-agent claude`, 3 agents installed) |
|---|---|
| Lead (`총괄`) | Claude |
| Design and research (`설계 · 조사`) | Claude → Antigravity |
| Implementation (`구현`) | Claude → Codex |
| Review and integration check (`리뷰 · 통합 검증`) | Antigravity or Codex (not the implementer) |
| Screen check (`화면 검증`) | Antigravity |

### 3. Token visibility, 9 hook handlers, and safety mode

```powershell
clew cost                 # managed-region & full-file bytes and approximate tokens per agent
clew cost --detail        # per-item breakdown including symlinked skills & SessionStart outputs
clew cost --actual        # controllable vs. uncontrollable tokens from recent session usage
clew mode safety          # inspect or set PreToolUse safety mode (deny | warn | off)
```

`clew-hook` runs **9 native handlers** inside a single dispatcher process per event, pointing to fixed entrypoint `~/.clew/bin/clew-hook(.exe)` so hook registration strings never change across upgrades:

- **3 default handlers**: `signal` (turn start/end local metrics), `notice` (turn-start pending proposal 1-liner), and `safety` (`PreToolUse` destructive-command & secret-read guard, `closed` error policy, default `deny` mode).
- **6 optional hook handlers + file/MCP extras** toggled via `clew init --with <name,…>` / `--without <name,…>` (turning off requires Tier 2):

| Extra name | Handler / target | What it does | Default |
|---|---|---|---|
| `codex-rules` | `~/.codex/rules/clew.rules` | Adds 4 confirm-only rules to Codex ([limits, Korean](docs/core/Codex_규칙_한계.md)) | on |
| `reply-guard` | `reply_guard` (`Stop`, Claude) | Prompts Claude to rewrite a mostly-English final reply in Korean | off |
| `compact-handoff` | `compact_handoff` (`SessionStart:compact`, Claude) | Feeds `HANDOFF.compact.md` or `HANDOFF.md` after compaction | off |
| `token-gate-claude` / `codex` / `antigravity` | `token_gate` (`PreToolUse`) | Blocks `sleep >= 30s` polling loops and disallowed worker model calls (`antigravity` unverified) | off |
| `session-length-claude` / `codex` | `session_length` (`UserPromptSubmit`) | Warns once transcript size exceeds 1.5 MB (session state in `%LOCALAPPDATA%\clew\run\`) | off |
| `verify-gate` | `verify_gate` (`Stop`, Claude) | Syntax-checks edited `.py` files (uses system Python `-I -X utf8 -B` if present; skipped gracefully if Python is absent) | off |
| `project-rules` | `project_rules` (`SessionStart`, Claude) | Injects per-project isolated `clew project` rules | off |
| `clew-sh` | Windows MCP server | Registers `clew-sh.exe` (`run` · `run_batch` · `session`) with git-root write fence and default loopback block | off |
| `agents` | Subagent definitions | Installs rendered subagent definition files across agents | off |

### 4. Skill packs (36 manifest packs + arbitrary SHA-pinned GitHub repos)

```powershell
clew packs
clew packs install <name>
clew packs install <owner/repo> --commit <40-hex-sha> [--path <subpath>]
clew packs check
clew packs upgrade
clew packs remove <name>
```

- `packs/manifest.json` includes **36 packs** (**27 bundled local packs** shipped inside `~/.clew/app/<ver>/packs/` in slot installs, plus **9 SHA-pinned external GitHub packs**):
  - **Verify, Security & STEM**: `loupe` · `assay` · `stem` · `anvil` · `ship` · `wire` · `sec-audit` · `qa-guard`
  - **Architecture, Design & Docs**: `blueprint` · `spec` · `clash` · `frontend-design` · `nothing-design` · `anatomy` · `stageshow` · `folio` · `hwpx-docs` · `egm` · `ponytail`
  - **Engineering Stacks & Ops**: `senior-workflow` · `stack-craft` · `backend-db` · `mobile-app` · `infra-ops` · `ai-ml` · `maestro` · `handoff` · `refresh`
  - **Second Brain & Prose**: `recall` · `harvest` · `obsidian-skills` · `graphify` · `comb` · `tone` · `humanizer` · `improve`
- Non-manifest GitHub repositories require an explicit 40-character `--commit` SHA and Tier 2 approval. User-modified pack folders are backed up intact to `~/.clew/backup/packs/`.
- Optional manual plugins (Korean docs): [agent-guard](packs/agent-guard/README.md), [agent-band](packs/agent-band/README.md), [clew-band](packs/claude-plugins/clew-band/README.md).

### 5. Pure-Rust second brain, MCP hub, and per-project rules

- **Second brain (`clew vault search <query> [--limit N]` · `clew vault reindex`)**: Scans `wiki`, `project`, and `archive` directories directly in pure Rust (`aho-corasick`) with context-preserving sentence snippets — no SQLite derived index file is created or required. Pair with `harvest` (session → vault), `recall` (vault → session), and `tobi/qmd` ([MCP catalog guide](docs/core/mcp_카탈로그_안내.md)).
- **MCP hub (`clew mcp print/apply/remove`)**: Blocks plaintext tokens, private keys, and secret assignments via `clew-security`, then delegates registration/removal to official `claude` / `codex` CLIs under Tier 2 approval and audit logging.
- **Per-project rules (`clew project add/list/remove`)**: Stores project-specific rules in user-local `projects/<proj-hash-12>/rules/` under Tier 2 audit logging without touching the team repository.

## Install, Upgrade, and Rollback

### Requirements

- **OS**: Windows, macOS, or Linux (primary live verification on Windows 11)
- **Runtime**: **No Python required** for `clew`, `clew-hook`, `clew-ui`, or `clew-sh` (`git` is used for `~/.clew/profile/` rule history and remote pack fetching; system Python is optional and used only if you enable `.py` syntax/symbol checks in `verify-gate` / `shield` / `probe pack` or run Python-based pack scripts such as `assay` / `stem`)
- **Agents**: At least one of Claude Code (`~/.claude`), Codex (`~/.codex`), or Antigravity (`~/.gemini/config`)

### Slot directory layout (`install_mode: "slot"`)

```text
~/.clew/
  bin/                  Fixed entrypoints on PATH & agent configs (clew, clew-hook, clew-sh.exe, clew-ui)
  app/
    current.txt         Active slot version (1-line plain file; atomic commit point)
    <ver>/              Immutable slot: bin/ copies + bundled packs/ + SHA-256 manifest.json
    <prev-ver>/         1 previous slot retained for instant rollback
  profile/              Human-approved rules (local git repository)
  skills/               Shared skill pool
  backup/               Up to 10 owner-only ACL config snapshots
  audit/approvals.jsonl Tiered approval & commit audit log
  runtime.json          Install metadata (no dev_repo_root in public slot installs)
```

- If `install.cmd` or `install.sh` detects a colliding legacy `clew.exe` GUI binary or an older Python package-manager installation (`pipx` / `uv`) on your machine, it prints a warning so you can remove it manually (it never auto-deletes user files).
- If a Windows upgrade was interrupted mid-rename and `clew.exe` is missing while `.new` staged files remain, re-running `install.cmd` finishes the pending `.new` recovery automatically.

### Upgrade and rollback

```powershell
# Slot install: verify SHA-256 & manifest.json, stage new slot, swap clew-hook first, commit current.txt
clew update --bundle .\clew-windows-x86_64.zip

# Slot install: atomically revert to the preserved previous slot
clew update --rollback

# Local developer checkout (install_mode: "local"): preview & fast-forward git, then re-run xtask install
clew update
cargo --locked xtask install

# Cleanly remove all agent hooks, managed blocks, and PATH entries (Tier 2 approval)
clew uninstall
```

- `~/.clew/profile`, collected local signals, and `~/.clew/backup/` are preserved across `clew uninstall`; run `clew privacy wipe` beforehand if you also want collected local signals and counters removed.

## Collected data and privacy controls

Signals are stored locally **only after explicit consent**, retained for 60 days, and never leave your machine (`clew` and `clew-hook` compile zero network crates). Conversation text, file paths, and session IDs are never stored.

| To | Run |
|---|---|
| Pause / resume collection | `clew privacy pause` / `clew privacy resume` |
| Consent / refuse | `clew privacy consent` / `clew privacy consent --no` |
| Inspect stored locations & state | `clew privacy show` |
| Wipe signals, pending queue & counters | `clew privacy wipe` |
| Inspect or change `PreToolUse` safety mode | `clew mode safety [deny\|warn\|off]` |

| Item | Platform locations |
|---|---|
| Local signals & hook logs | Windows `%LOCALAPPDATA%\clew\`, macOS `~/Library/Application Support/clew/`, Linux `~/.local/share/clew/` |
| CLI output language | Korean by default; set `CLEW_LANG=en` or `"language": "en"` in `profile.json` for English |

## Known limitations

- Same-account boundary: `clew` blocks agent mistakes and single-turn misbehavior (`PreToolUse` `safety` guard, `clew-sh` write fence, Tier 2 OS auth), while direct edits to agent config files by a process running under the same OS user account cannot be prevented by user-space software and are instead surfaced by `clew doctor` / `clew weekly`.
- Cross-platform builds and black-box conformance suites run on Windows, macOS, and Linux in CI; primary live desktop verification (`E3`) was performed on Windows 11 (`clew-sh` is Windows-only).
- macOS and Linux Tier 2 prompts use a random verification code window rather than Windows OS credential authentication.
- Codex requires trusting hook entries once via `/hooks` before executing them. Only Claude displays turn-start proposal notices inline; other agents show pending counts via `clew pending` or `clew status`.

## License

[MIT](LICENSE). Third-party code and text inside a pack follow the `LICENSE` / `NOTICE` in that pack's folder. External packs follow their own repository's license.
