<p align="center">
  <a href="https://dotorilab.github.io/clew/"><img src="assets/clew-emblem.svg" width="96" alt="clew"></a>
</p>

<h1 align="center">clew · 실타래</h1>

<p align="center">Manage instructions and hooks for Claude Code, Codex and Antigravity in one place, and switch skills as your work changes.</p>

<p align="center">
  <a href="https://dotorilab.github.io/clew/"><img src="https://img.shields.io/badge/DotoriLab-clew-12305c?labelColor=e8b54a" alt="Official website"></a>
  <a href="https://github.com/DotoriLab/clew/releases/tag/v1.3.3"><img src="https://img.shields.io/badge/release-v1.3.3-e8b54a?labelColor=12305c" alt="v1.3.3"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-12305c" alt="MIT"></a>
</p>

<p align="center">
  <strong><a href="https://dotorilab.github.io/clew/">Official website</a></strong> ·
  <a href="README.md">English</a> · <a href="README.ko.md">한국어</a> ·
  <a href="https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew.exe">clew.exe for Windows</a>
</p>

## At a glance

Keep common rules in one local profile. `clew sync` updates only the block between `<!-- BEGIN CLEW -->` and `<!-- END CLEW -->` in each instruction file. Keep personal notes outside that block.

| Agent | Global instructions | Default hooks |
| --- | --- | --- |
| Claude Code | `~/.claude/CLAUDE.md` | `UserPromptSubmit` · `Stop` |
| Codex | `~/.codex/AGENTS.md` | `UserPromptSubmit` · `Stop` |
| Antigravity | `~/.gemini/config/GEMINI.md` | `PreInvocation` · `Stop` |

Inspect hooks, skills, MCP servers and modes in `clew.exe` v1.3.3 for Windows using the flat control panel and Loom view.

| Dark theme (v1.3.3) | Light theme (v1.3.3) |
| --- | --- |
| ![clew v1.3.3 dark mode](assets/clew-ui-v133-dark.png) | ![clew v1.3.3 light mode](assets/clew-ui-v133-light.png) |

Explore the Loom view in the [gallery](https://dotorilab.github.io/clew/#p1).

## Features

| Task | Command | What happens |
| --- | --- | --- |
| Skill modes | `clew mode core +design` | Enable core and design skills from the shared pool. |
| On-demand skills | `clew mode core` | Point agents to skills in inactive domains when they need them. |
| Rule review | `clew pending` · `clew rules audit` | Inspect pending proposals and check where approved rules took effect. |
| Agent roles | `clew init --main-agent codex` | Set Codex as the lead and generate an Orca table for five roles. |
| Token estimates | `clew cost --detail` | Estimate the token cost of instructions and skill descriptions. |
| Fast shell | `clew-sh` · `run_batch` | Run independent commands in parallel on Windows. |
| Project rules | `clew project list` | See project rules stored outside the team repository. |
| Test evidence | `clew proof check` | Compare current source hashes with the last recorded passing run. |
| Profile transfer | `clew profile export` | Export a profile snapshot without private paths or secrets. |

## Quick start

Start with Python 3.11 or later, Git, uv and at least one supported agent on Windows, macOS or Linux. The CLI uses only the Python standard library at runtime.

```sh
uv tool install git+https://github.com/DotoriLab/clew@v1.3.3
clew init
```

For pipx, replace the first line with `pipx install git+https://github.com/DotoriLab/clew@v1.3.3`.

1. Review the changes proposed by `clew init` before approving them. Local signal collection requires separate consent.
2. Open a new terminal and run `clew doctor`. Codex requires hook trust approval. Its hooks remain unverified in a live environment.
3. Run `clew status` to check your setup and `clew packs` to browse available skills.

### Download a binary

[Windows](https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew.exe) · [macOS ARM64](https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew-macos-arm64) · [Linux x64](https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew-linux-x64)

Find the SHA-256 checksum for each file on the [v1.3.3 release page](https://github.com/DotoriLab/clew/releases/tag/v1.3.3).

### Install from a checkout

Hooks run code from the checkout. Choose a directory you will keep in place.

```sh
git clone https://github.com/DotoriLab/clew clew
cd clew
```

| Environment | Run from the repository root |
| --- | --- |
| Windows PowerShell · CLI | `.\install.cmd` |
| Windows PowerShell · CLI + GUI (WebView2) | `.\install.cmd --with-gui` |
| macOS · Linux | `sh install.sh` |

For an agent-assisted install in PowerShell, preview the changes with `cmd /c ".\install.cmd < NUL"`. The installer cancels when it receives no input. Install with the same options after the user approves the changes.

## Modes and on-demand skills

For example, install the `tone` pack for Korean prose and activate it when working on documents.

```sh
clew packs install tone
clew mode collect
clew mode core +docs
clew mode
```

1. `collect` copies installed clew packs into `~/.clew/skills/`. To include eligible account-synced skills, use `clew mode collect --include-synced`.
2. `core +docs` activates core and document skills present in the pool. Switching modes updates managed skills and instructions for each agent. Install missing packs separately.
3. Run `clew mode -docs` to turn off document mode. Agents can still read the pooled skills at `~/.clew/skills/<name>/SKILL.md` on demand. If the path is inaccessible, use `clew mode +docs`.

Built-in modes include `core`, `design`, `docs`, `review`, `research`, `security`, `backend`, `mobile`, `infra`, `hw`. Run `clew mode all` to enable the whole pool and omit the on-demand guide.

[Preview mode combinations](https://dotorilab.github.io/clew/#features) · [Skills by mode](clew/core/modes.json) · [Pack catalog](packs/manifest.json)

## Review and sync rules

1. Run `/evolve` in your agent. To generate proposals from the last 14 days of local signals, run `clew evolve --auto`.
2. Choose a proposal from `clew pending`. Review and accept it with `clew approve <ID>` or decline it with `clew reject <ID>`.
3. Approved rules are committed to local Git in `~/.clew/profile` and synced. To undo the last change, review the preview from `clew rollback`.

Install external skills with `clew packs install <owner/repo>`. For repositories outside the catalog, review the source, commit and skill text in person. Check for updates with `clew packs check`.

## Windows fast shell and MCP

`clew-sh` provides `run` for a single command, `run_batch` for batches and `session` for a persistent shell. Supported POSIX commands run inside the server process.

1. Follow the [MCP guide](docs/core/mcp_카탈로그_안내.md) in Korean to build the server. Set its executable path in a local copy of the [sample catalog](docs/core/clew-sh.mcp.json).
2. Preview with `clew mcp print clew-sh.local.mcp.json`, then register with `clew mcp apply clew-sh.local.mcp.json --agent codex`. Use `--agent claude` for Claude Code.
3. For a source install, run `clew init --with clew-sh` to add usage rules to agent instructions. Server registration is a separate step.

## Local data and removal

With consent, clew retains local turn signals for 60 days. They contain timestamps, agent names, event types, a salted project hash and agent-specific status fields. Signals exclude conversation text, paths and session IDs.

| Task | Command |
| --- | --- |
| Inspect consent and stored data | `clew privacy show` |
| Pause or resume collection | `clew privacy pause` · `clew privacy resume` |
| Grant or decline consent | `clew privacy consent` · `clew privacy consent --no` |
| Erase collected data | `clew privacy wipe` |

- **Updates** · For a checkout, preview and approve changes with `clew update`. For a pinned tool install, reinstall with the new tag and run `clew sync`.
- **Removal** · To erase signals, run `clew privacy wipe` first. Run `clew uninstall` to remove hooks and managed blocks before using `uv tool uninstall clew` or `pipx uninstall clew`, as applicable. Profiles and backups remain.

## Documentation and license

[Website](https://dotorilab.github.io/clew/) · [Documentation](docs/) · [Releases](https://github.com/DotoriLab/clew/releases)

[MIT](LICENSE). Third-party packs and bundled materials retain their original licenses and notices.

**[DotoriLab](https://github.com/DotoriLab)** · [Beot](https://dotorilab.github.io/Beot/) · [clew](https://dotorilab.github.io/clew/) · [Sky_Farm](https://dotorilab.github.io/Sky_Farm/) · [JetDeck](https://dotorilab.github.io/JetDeck/) · [Kinema](https://dotorilab.github.io/Kinema/)
