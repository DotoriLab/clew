[English](README.md) | 한국어 | [공식 사이트](https://dotorilab.github.io/clew/) | [clew-ui.exe 내려받기](https://github.com/DotoriLab/clew/releases/latest/download/clew-ui.exe)

<p align="center">
  <img src="assets/clew-mascot.jpg" alt="clew (실타래)" width="148" />
</p>

<h1 align="center">clew (실타래)</h1>

<p align="center">
  Claude Code · Codex · Antigravity의 지시 파일 · 훅 · 스킬 · 보안 가드를 한곳에서 관리하고,<br/>
  사람이 승인한 규칙만 로컬 git에 남기는 순수 Rust 진화형 하네스.
</p>

<p align="center">
  <a href="https://github.com/DotoriLab/clew/actions/workflows/ci.yml"><img src="https://github.com/DotoriLab/clew/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/DotoriLab/clew/actions/workflows/pages.yml"><img src="https://github.com/DotoriLab/clew/actions/workflows/pages.yml/badge.svg" alt="Pages" /></a>
  <a href="https://github.com/DotoriLab/clew/releases/latest"><img src="https://img.shields.io/github/v/release/DotoriLab/clew?color=e8b54a" alt="Release" /></a>
</p>

<p align="center">
  <a href="https://dotorilab.github.io/clew/"><b>공식 사이트 (청사진 도감)</b></a> ·
  <a href="https://github.com/DotoriLab/clew/releases/latest"><b>릴리스 묶음 · clew-ui 내려받기</b></a> ·
  <a href="#빠른-시작"><b>빠른 시작</b></a>
</p>

| 지원 OS | 지원 에이전트 | 런타임 의존성 | 워크스페이스 규모 | 라이선스 |
|:---:|:---:|:---:|:---:|:---:|
| Windows · macOS · Linux | Claude Code · Codex · Antigravity | 0개 (순수 Rust 네이티브 바이너리 · Python 불필요) | 16 크레이트 · 4 바이너리 · 31 CLI 명령 · 9 훅 핸들러 | [MIT](LICENSE) |

## 네이티브 플랫 제어판 GUI (`clew-ui`)

흩어진 에이전트 설정(훅, MCP, 스킬, 플러그인, 모드, 진화 제안)을 한 화면에서 바로 제어하는 네이티브 데스크톱 GUI입니다. 순수 Rust + 시스템 WebView 단일 실행 파일(`clew-ui.exe` · `clew-ui-macos-arm64` · `clew-ui-linux-x64`)로 CLI와 동일한 L2 도메인 크레이트를 직접 호출하며, 모든 상태 변경에 `Preview → Apply` 2단계 확인과 등급 2 OS 본인 인증을 거치고 화면에 띄우기 전에 비밀값과 토큰을 `***`로 가립니다.

<p align="center">
  <img src="assets/clew-ui-v133-light.png" alt="clew-ui 무카드 1px 플랫 데스크톱 제어판 (종이 테마): 상단 즉시 검색, 10개 모드 예상 토큰 스트립, 인라인 빠른 토글, 에이전트별 토큰 분해, 진화 관제소 즉시 결재" width="100%" />
</p>

| 밤 테마 (`종이` ↔ `밤` 전환) | 계층 도면 탭 (순수 SVG 꼬인 털실 L0–L3) |
|:---:|:---:|
| <img src="assets/clew-ui-v133-dark.png" alt="clew-ui 밤 테마 화면" width="100%" /> | <img src="assets/clew-ui-v133-loom.png" alt="clew-ui 순수 SVG 꼬인 털실 계층 도면" width="100%" /> |

- **원스크린 빠른 제어**: 상단 `Ctrl+K` 즉시 검색, 10개 모드별 예상 토큰 원클릭 전환, `Preview → Apply` 미리보기 기반 가역 토글, 에이전트별 토큰 분해 막대, 14일 로컬 신호 기반 진화 관제소 결재를 한 화면에서 끝냅니다.
- **CLI와 집계 100% 일치**: 자체 중복 스캐너·편집기 없이 `clew-observe` · `clew-install` · `clew-rules` · `clew-consent` · `clew-security` 도메인 크레이트를 CLI와 직접 공유합니다.
- **배포 및 자산 이름**: 슬롯 릴리스 묶음(`install.cmd` / `install.sh`) 설치 시 `~/.clew/bin/`에 함께 배치되며, 단독 GUI 자산은 [`clew-ui.exe`](https://github.com/DotoriLab/clew/releases/latest/download/clew-ui.exe)(`clew-ui-macos-arm64`, `clew-ui-linux-x64`)로 제공됩니다(`clew.exe`는 CLI 전용).

## 한눈에 보는 구조

<p align="center">
  <img src="assets/clew-architecture.svg" alt="clew 아키텍처: clew 코어가 에이전트 3개와 기능 모듈을 잇는다" width="100%" />
</p>

### 순수 Rust Cargo 워크스페이스 계층 (`L0 → L3`)

루트 `Cargo.toml`(`members` 20항목 → **총 21개 패키지**: **`crates/` 16개 + `apps/` 2개 + `tools/` 2개 + `xtask` 1개**) 단일 워크스페이스로 구성됩니다. 크레이트 의존 방향과 실행 파일별 링크 폐포는 `cargo xtask layers`(`layers.json`)가 기계적으로 강제하며, 18개 패키지에 `#![forbid(unsafe_code)]`가 적용됩니다(`unsafe`는 `clew-platform`, `clew-ui`의 `FreeConsole` 1건, Windows 전용 `clew-sh` FFI 3곳에만 격리).

| 계층 | 소속 패키지 | 담당 역할 |
|:---:|---|---|
| **L0 계약** | `clew-contracts` (1개) | 보안 정책(`safety.json`, `secrets.json`), 공유 파일·상태 스키마 10종, 계층·폐포 규칙(`layers.json`), `modes.json`, `extras.json`, `Approval` 등 serde 계약 정본 (I/O 없음) |
| **L1 기반** | `clew-platform`, `clew-security`, `clew-kernel`, `clew-consent` (4개) | OS 비블로킹 잠금·원자 교체·격리 프로세스·확인 창·Windows OS 인증(`clew-platform`), I/O 없는 단일 명령 매처·비밀값 판정 엔진(`clew-security`), 경로·원자 쓰기·시계·상태·`runtime.json`·`profile/` 로컬 git(`clew-kernel`), 승인 등급제 0~2 및 `approvals.jsonl` 감사 기록(`clew-consent`) |
| **L2 도메인** | `clew-agents`, `clew-signals`, `clew-probe`, `clew-vault`, `clew-queue`, `clew-rules`, `clew-packs`, `clew-mcp`, `clew-evolve`, `clew-install`, `clew-observe` (11개) | 3대 에이전트 어댑터·Orca 다중 프로필 동기화, 신호 기록, 심볼/팩 탐침, 순수 Rust 볼트 직접 훑기 검색, 대기열, 관리 구간 동기화·모드, 스킬 팩, MCP 위임, 규칙 진화, 슬롯·로컬 설치, 비용·진단·주간 관측 |
| **L3 실행 파일** | `apps/clew`, `apps/clew-hook`, `tools/clew-ui`, `tools/clew-sh` (4개) | `clew`(**31개 공개 명령** 네이티브 CLI, 네트워크 크레이트 0), `clew-hook`(**9개 핸들러** 단일 프로세스 디스패처 훅, 네트워크 크레이트 0), `clew-ui`(시스템 WebView 제어판 GUI), `clew-sh`(Windows 인프로세스 POSIX 셸 MCP 서버) |
| **개발 도구** | `xtask` (1개, 비배포) | 계층·폐포 검증(`layers`), TS 규칙 생성(`gen-policy-ts`), 훅 벤치(`bench-hook`), 흑상자 적합성(`conformance`), 개인정보 가드(`pre-commit`), 다층 검증(`verify`), 로컬 설치(`install`), 배포 묶음(`dist`) |

### 핵심 기능

| 기능 | 대표 명령 | 설명 |
|---|---|---|
| 네이티브 플랫 제어판 GUI | `clew-ui` (`clew-ui.exe`) | L2 도메인 크레이트를 직접 공유해 검색·모드 전환·`Preview → Apply` 토글·토큰 분해·진화 결재를 한 화면에서 처리한다 |
| 단일 정책·판정 보안 엔진 | `clew-hook` · `clew-sh` · `clew mode safety` | 모든 훅과 셸 도구가 동일한 `clew-security` 엔진을 쓰며, `PreToolUse` `safety` 가드가 기본 `deny` 모드로 파괴 명령과 비밀 파일 읽기를 차단한다 |
| 승인 등급제(0~2) · 감사 기록 | `clew-consent` (`~/.clew/audit/approvals.jsonl`) | 등급 1은 확인 창을 띄우고, 보호를 낮추거나 신뢰를 넓히는 등급 2는 Windows OS 본인 인증(macOS·Linux는 난수 코드 창)을 강제하며 `--yes`·파이프 입력을 거부한다 |
| 공용 스킬 풀 · 모드 통합 | `clew mode core` · `clew mode +ui` | 평소 `core`만 적재해 고정 토큰을 아끼고 비활성 도메인은 온디맨드 배정표로 참조한다(`lens` 프리셋을 `mode`로 통합) |
| 명령 없는 규칙 진화 | `clew evolve` · GUI `진화 관제소` | 14일 로컬 신호를 분석해 후보를 만들고, 사람이 승인한 규칙만 로컬 git(`~/.clew/profile`)에 커밋한다 (`clew rollback` 지원) |
| 비침습 동기화 (+ Orca 프로필) | `clew sync` | `CLAUDE.md` · `AGENTS.md` · `GEMINI.md` 및 Orca 다중 Claude 프로필의 `<!-- BEGIN CLEW -->` ~ `<!-- END CLEW -->` 구간만 정밀 갱신한다 |
| 슬롯 설치 · 즉시 되돌리기 | `clew update --bundle <경로>` · `clew update --rollback` | `~/.clew/app/<ver>/` 슬롯 + SHA-256 `manifest.json` + `~/.clew/bin/` 고정 진입점 구조로 이전 슬롯 1개를 보존하고 즉시 롤백한다 |
| 고속 셸 MCP (`clew-sh`) | `run` · `run_batch` · `session` | Windows에서 `rg`, `fd`, `jq`, `outline`, `fetch`(루프백 기본 차단)와 git 루트 쓰기 울타리를 프로세스 안에서 실행한다 |
| 토큰 · 실사용량 가시화 | `clew cost --detail` · `clew cost --actual` | 링크 스킬·`SessionStart` 출력을 모두 세고, 실제 세션 첫 `usage` 기준으로 통제 가능·불가 토큰을 분리해 보여 준다 |
| 스킬 팩 36종 · 외부 번들 | `clew packs install/check/upgrade` | 매니페스트 36종(슬롯 번들 로컬 27종 + 40자 SHA 고정 외부 9종) 및 임의 GitHub `<owner/repo> --commit <SHA>` 고정 설치를 지원한다 |
| 순수 Rust 세컨드 브레인 | `clew vault search <질의>` | 별도 SQLite 파생 캐시 없이 Obsidian 볼트(`wiki`·`project`·`archive`)를 순수 Rust(`aho-corasick`)로 직접 훑어 문장 스니펫을 출력한다 |
| MCP 허브 · 프로젝트 격리 규칙 | `clew mcp print/apply/remove` · `clew project` | 비밀값 3종을 먼저 차단한 뒤 공식 `claude`·`codex` CLI에 등급 2로 위임하고, 프로젝트별 규칙은 팀 저장소 밖에 격리한다 |

## 빠른 시작

### 방법 1: 슬롯 릴리스 묶음 설치 (권장, Python · Rust 빌드 도구 불필요)

[최신 GitHub Release](https://github.com/DotoriLab/clew/releases/latest)에서 OS별 슬롯 묶음(`clew-<os>-<arch>.zip` 또는 `.tar.gz` + `.sha256`)과 설치 스크립트를 내려받아 실행한다.

```powershell
# Windows (PowerShell 또는 cmd — SHA-256 해시 검증 → ~/.clew/app/<ver>/ 슬롯 배치 → clew init)
.\install.cmd

# 이미 내려받은 로컬 묶음(폴더 또는 압축 파일)으로 설치할 때:
.\install.cmd --bundle .\clew-windows-x86_64.zip
```

```sh
# macOS / Linux (SHA-256 해시 검증 → ~/.clew/app/<ver>/ 슬롯 배치 → clew init)
sh install.sh

# 로컬 묶음으로 설치할 때:
sh install.sh --bundle ./clew-linux-x86_64.tar.gz
```

### 방법 2: 개발 체크아웃 소스 빌드 (`cargo xtask install` + `clew init`)

Rust 1.88 이상(`cargo`)과 `git`이 설치된 개발 환경에서 직접 빌드해 설치한다.

```powershell
# Windows
git clone https://github.com/DotoriLab/clew clew
cd clew
cargo build --workspace --locked --release
cargo --locked xtask install
~/.clew/bin/clew.exe init
```

```sh
# macOS / Linux (Windows 전용 clew-sh 제외)
git clone https://github.com/DotoriLab/clew clew
cd clew
cargo build --workspace --exclude clew-sh --locked --release
cargo --locked xtask install
~/.clew/bin/clew init
```

새 터미널을 열어 상태, 턴당 고정 토큰 비용, 대기 제안을 확인한다(기본 출력은 한국어이며, `CLEW_LANG=en` 설정 시 영문으로 출력된다).

```powershell
> clew doctor
> clew cost --detail
> clew status
```

`clew doctor`는 문제 · 경고마다 고치는 명령을 함께 출력하며, `slot` 설치 모드에서는 `~/.clew/bin/` 실행 파일 해시를 `current.txt`가 가리키는 활성 슬롯의 `manifest.json`과 대조해 무결성을 검증한다.

## 기능별 안내

### 1. 비침습 동기화 · 승인 등급제 · 규칙 진화 (31개 CLI 명령)

<p align="center">
  <img src="assets/clew-workflow.svg" alt="clew 진화 루프: 로컬 신호 → /evolve 제안 → 사람 승인 → 로컬 git 커밋 → sync · rollback · cost" width="100%" />
</p>

1. 에이전트 세션에서 `/evolve`(또는 터미널에서 `clew evolve`)를 실행하면 제안이 `~/.clew/pending/`에 쌓인다.
2. `clew pending`으로 목록을 보고, `clew pending --show <ID>`로 변경 내용을 미리 본다.
3. **31개 네이티브 공개 명령**(`init`, `doctor`, `uninstall`, `sync`, `rollback`, `evolve`, `pending`, `approve`, `reject`, `edit`, `later`, `privacy`, `report`, `cost`, `update`, `packs`, `mode`, `skill`, `status`, `mcp`, `vault`, `project`, `profile`, `lens`, `relay`, `rules`, `proof`, `shield`, `probe`, `weekly`, `title`)으로 규칙과 환경을 제어한다.

| 명령 | 승인 등급 | 하는 일 |
|---|:---:|---|
| `clew approve <ID>` | 등급 2 | OS 본인 인증 뒤 `~/.clew/profile`에 커밋·감사 기록 후 관리 구간 동기화 |
| `clew edit <ID>` | 등급 2 | 본문을 수정한 뒤 등급 2 인증으로 승인·커밋 |
| `clew reject <ID>` | 등급 2 | 제안을 거절하고 대기열에서 삭제 |
| `clew later <ID> --days 3` | 등급 0 | 제안 알림을 미룬다 (1 ~ 30일) |
| `clew rollback` | 등급 2 | 최근 규칙 승인 커밋 1건을 되돌리고 다시 동기화 |

- **승인 등급제 (`clew-consent`)**:
  - **등급 0**: 읽기 전용 조회 및 보호 강화(`mode safety deny` 상향, 선택 가드 켜기 등).
  - **등급 1**: 최초 설치, 승인된 규칙의 `sync`, 매니페스트 팩 설치·제거, 모드 전환, `doctor --fix`, `privacy wipe`, `update` (네이티브 확인 창 사용, 옛 터미널 `y` 폐지. `--yes`는 최초 설치와 격리 임시 시험 `HOME`에서만 허용).
  - **등급 2**: 보호를 낮추거나 신뢰를 넓히는 변경(`approve`, `edit`, `reject`, `rollback`, `evolve --rewrite`, `evolve --deep`/`--review`, `init --without`, `init --allow-write`, `mode safety` 하향/`off`, 미승인 `profile/` 직접 커밋 반영, 외부 `mcp`, 매니페스트 밖 `packs`, `profile import`, `project`, `uninstall`, `cargo xtask install --dev`). **Windows는 OS 본인 인증**, macOS·Linux는 난수 코드 입력 창을 강제하며 `--yes`와 파이프 입력을 무조건 거부하고 `~/.clew/audit/approvals.jsonl`에 감사 기록을 남긴다.

### 2. 멀티 에이전트 메인 지정 · Orca 다중 프로필 자동 동기화

```powershell
clew init --main-agent claude
clew init --main-agent antigravity --role "화면 검증=Codex"
```

- `--main-agent <claude|antigravity|codex>`는 `--orca`를 포함하며 메인 에이전트 중심의 5개 역할 배정표(`orca.roles`)를 구성한다(`--role "역할=값"` 반복 지정 가능).
- `clew init`과 `clew sync`는 기본 `~/.claude`뿐 아니라 탐색된 모든 Orca Claude 프로필 설정을 함께 자동 동기화한다.

| 역할 | 배정 (`--main-agent claude`, 3대 에이전트 설치 기준) |
|---|---|
| 총괄 | Claude |
| 설계 · 조사 | Claude → Antigravity |
| 구현 | Claude → Codex |
| 리뷰 · 통합 검증 | Antigravity 또는 Codex (구현자 외) |
| 화면 검증 | Antigravity |

### 3. 토큰 가시화 · 9개 훅 핸들러 · 안전 가드 모드

```powershell
clew cost                 # 에이전트별 관리 구간 · 파일 전체 바이트와 근사 토큰
clew cost --detail        # 링크 스킬 · SessionStart 출력까지 포함한 항목별 내역
clew cost --actual        # 최근 세션 첫 usage 기준 통제 가능 · 통제 불가 토큰 분리
clew mode safety          # PreToolUse 안전 가드 모드 조회 · 변경 (deny | warn | off)
```

`clew-hook`은 버전이 바뀌어도 변하지 않는 고정 진입점 `~/.clew/bin/clew-hook(.exe)`에서 이벤트당 단일 디스패처 프로세스로 **9개 네이티브 핸들러**를 실행한다.

- **기본 핸들러 3종**: `signal`(턴 시작·끝 로컬 신호 기록), `notice`(턴 시작 대기 제안 1줄 알림), `safety`(`PreToolUse` 파괴 명령·비밀 읽기 가드, `closed` 오류 정책, 기본 `deny` 차단 모드).
- **선택 훅 핸들러 6종 및 파일·MCP 선택 기능** (`clew init --with <이름,…>` / `--without <이름,…>`, 해제는 등급 2):

| 선택 기능 이름 | 핸들러 / 대상 | 하는 일 | 기본 |
|---|---|---|---|
| `codex-rules` | `~/.codex/rules/clew.rules` | Codex에 확인만 더하는 규칙 4개 ([한계](docs/core/Codex_규칙_한계.md)) | 켬 |
| `reply-guard` | `reply_guard` (`Stop`, Claude) | Claude의 마지막 답이 영어 위주면 한국어로 다시 쓰게 한다 | 끔 |
| `compact-handoff` | `compact_handoff` (`SessionStart:compact`, Claude) | Claude 컴팩트 직후 `HANDOFF.compact.md` 또는 `HANDOFF.md`를 주입한다 | 끔 |
| `token-gate-claude` / `codex` / `antigravity` | `token_gate` (`PreToolUse`) | 30초 이상 `sleep` 폴링 루프 · 금지된 워커 모델 호출을 차단한다 (`antigravity` 미검증) | 끔 |
| `session-length-claude` / `codex` | `session_length` (`UserPromptSubmit`) | 대화 기록이 1.5 MB를 넘으면 컴팩트·새 세션을 안내한다 (상태: `%LOCALAPPDATA%\clew\run\`) | 끔 |
| `verify-gate` | `verify_gate` (`Stop`, Claude) | 수정한 `.py` 파일 구문을 점검한다 (PC에 Python이 있을 때만 `-I -X utf8 -B`로 격리 호출하며 없으면 1줄 안내 후 건너뜀) | 끔 |
| `project-rules` | `project_rules` (`SessionStart`, Claude) | 현재 프로젝트의 `clew project` 격리 규칙을 세션 시작 때 주입한다 | 끔 |
| `clew-sh` | Windows MCP 셸 | `clew-sh.exe`(`run` · `run_batch` · `session`)를 git 루트 쓰기 울타리·루프백 기본 차단 상태로 등록한다 | 끔 |
| `agents` | 하위 에이전트 정의 | 3대 에이전트용 하위 에이전트 정의 파일을 렌더링해 설치한다 | 끔 |

### 4. 스킬 팩 36종 · 임의 GitHub 팩 고정 설치

```powershell
clew packs                                                          # 목록과 설치 상태
clew packs install <이름>                                           # 매니페스트 등록 팩 설치
clew packs install <owner/repo> --commit <40자-SHA> [--path <경로>] # 매니페스트 밖 GitHub 팩 고정 설치
clew packs check
clew packs upgrade
clew packs remove <이름>
```

- `packs/manifest.json`에는 **총 36개 팩**(**슬롯 `packs/` 번들 로컬 27종** + **40자 커밋 SHA 고정 외부 9종**)이 등록되어 있다:
  - **검증 · 보안 · 공학**: `loupe` · `assay` · `stem` · `anvil` · `ship` · `wire` · `sec-audit` · `qa-guard`
  - **설계 · 시각 · 문서**: `blueprint` · `spec` · `clash` · `frontend-design` · `nothing-design` · `anatomy` · `stageshow` · `folio` · `hwpx-docs` · `egm` · `ponytail`
  - **스택 · 운영 · 협업**: `senior-workflow` · `stack-craft` · `backend-db` · `mobile-app` · `infra-ops` · `ai-ml` · `maestro` · `handoff` · `refresh`
  - **지식 볼트 · 문체**: `recall` · `harvest` · `obsidian-skills` · `graphify` · `comb` · `tone` · `humanizer` · `improve`
- 매니페스트 밖 GitHub 저장소는 40자 `--commit` SHA 지정과 등급 2 본인 인증이 필수이며, 사용자가 수정한 팩 폴더는 재설치·제거 시 `~/.clew/backup/packs/`에 통째 백업된다.
- 수동 설치 선택 플러그인: [agent-guard](packs/agent-guard/README.md), [agent-band](packs/agent-band/README.md), [clew-band](packs/claude-plugins/clew-band/README.md).

### 5. 순수 Rust 세컨드 브레인 · MCP 허브 · 프로젝트별 격리 규칙

- **세컨드 브레인 (`clew vault search <질의> [--limit N]` · `clew vault reindex`)**: SQLite 파생 캐시 파일 없이 `wiki` · `project` · `archive` 폴더를 순수 Rust(`aho-corasick`)로 직접 훑어 문맥이 보존된 문장 스니펫을 출력한다(`harvest` ↔ `recall`, 의미 검색은 [MCP 카탈로그 안내](docs/core/mcp_카탈로그_안내.md)의 `tobi/qmd` 참조).
- **MCP 허브 (`clew mcp print/apply/remove`)**: 평문 토큰 · 개인키 · 비밀 대입을 `clew-security`로 먼저 차단하고, 등급 2 승인 및 감사 기록 아래 공식 `claude` · `codex` CLI에 등록·제거를 위임한다.
- **프로젝트 격리 규칙 (`clew project add/list/remove`)**: 프로젝트별 규칙을 사용자 로컬 폴더(`projects/<proj-hash-12>/rules/`)에 등급 2 감사 기록과 함께 저장해 팀 Git 저장소를 오염시키지 않는다.

## 설치 · 업그레이드 · 되돌리기

### 요구 사항

- **운영체제**: Windows · macOS · Linux (주 실환경 검증은 Windows 11)
- **런타임 의존성**: **Python 불필요** (`clew`, `clew-hook`, `clew-ui`, `clew-sh` 모두 순수 Rust 네이티브 실행 파일. 로컬 규칙 저장소 `~/.clew/profile/` 이력 관리와 외부 팩 설치에 `git`을 사용하며, 시스템 Python은 `verify-gate` · `shield` · `probe pack`의 `.py` 검사나 `assay` · `stem` 등 팩 내부 스크립트를 쓸 때만 선택적으로 활용)
- **에이전트**: Claude Code(`~/.claude`), Codex(`~/.codex`), Antigravity(`~/.gemini/config`) 중 1개 이상

### 슬롯 설치 디렉터리 구조 (`install_mode: "slot"`)

```text
~/.clew/
  bin/                  고정 진입점 (PATH 및 에이전트 설정은 항상 이 경로만 가리킴)
  app/
    current.txt         현재 활성 슬롯 버전 1줄 (일반 파일 · 업그레이드 최종 확정점)
    <ver>/              버전 슬롯: bin/ 사본 + 번들 packs/ + SHA-256 manifest.json
    <이전-ver>/         즉시 되돌리기(--rollback)용 이전 슬롯 1개 보존
  profile/              사람이 승인한 규칙 정본 (로컬 git)
  skills/               공용 스킬 풀
  backup/               소유자 전용 ACL 설정 스냅샷 최대 10개
  audit/approvals.jsonl 등급제 승인 및 커밋 감사 기록
  runtime.json          설치 상태 (공개 슬롯 설치본에는 dev_repo_root 키를 두지 않음)
```

- `install.cmd` · `install.sh` 실행 시 이름이 겹치는 옛 단독 GUI(`clew.exe`)나 옛 Python 패키지 관리자(`pipx` · `uv`) 설치본이 감지되면 경고만 출력하며 임의로 자동 삭제하지 않는다.
- Windows에서 교체 도중 강제 종료되어 `clew.exe`가 비어 있고 `.new` 파일이 남은 경우 `install.cmd`를 다시 실행하면 남은 `.new` 이름 변경 복구를 마저 수행한다.

### 업그레이드 · 되돌리기 · 제거

```powershell
# 슬롯 설치본 업그레이드: 묶음 SHA-256 · manifest.json 검증 → 새 슬롯 스테이징 → clew-hook 우선 교체 → current.txt 확정
clew update --bundle .\clew-windows-x86_64.zip

# 슬롯 설치본 즉시 되돌리기: 보존된 직전 슬롯으로 원자 전환
clew update --rollback

# 로컬 체크아웃 설치본(install_mode: "local"): 커밋 미리보기 · fast-forward 뒤 xtask install 재실행
clew update
cargo --locked xtask install

# 모든 에이전트 훅 · 관리 구간 · PATH 등록 제거 (등급 2 본인 인증)
clew uninstall
```

- `clew uninstall` 뒤에도 `~/.clew/profile`, 수집 신호, `~/.clew/backup/`은 보존된다. 수집 신호와 카운터까지 지우려면 제거 전에 `clew privacy wipe`를 먼저 실행한다.

## 수집 데이터와 개인정보 제어

신호는 **명시적으로 동의한 경우에만** 로컬에 60일간 보관하며 외부로 전송하지 않는다(`clew`와 `clew-hook`에는 네트워크 크레이트가 0개다). 대화 원문, 파일 경로, 세션 ID는 절대 저장하지 않는다.

| 하려는 일 | 명령 |
|---|---|
| 수집 멈춤 · 다시 켜기 | `clew privacy pause` · `clew privacy resume` |
| 수집 동의 · 거부 | `clew privacy consent` · `clew privacy consent --no` |
| 저장 위치와 상태 보기 | `clew privacy show` |
| 신호 · 대기열 · 카운터 지우기 | `clew privacy wipe` |
| `PreToolUse` 안전 가드 모드 조회·변경 | `clew mode safety [deny\|warn\|off]` |

| 항목 | 플랫폼별 기본값 |
|---|---|
| 로컬 신호 · 훅 오류/경고 기록 | Windows `%LOCALAPPDATA%\clew\`, macOS `~/Library/Application Support/clew/`, Linux `~/.local/share/clew/` |
| CLI 출력 언어 | 기본 한국어. `CLEW_LANG=en` 환경변수 또는 `profile.json`의 `"language": "en"` 설정 시 영문 출력 |

## 알려진 한계

- 동일 OS 계정 권한의 한계: `clew`는 에이전트의 실수와 단발 오동작(`PreToolUse` `safety` 가드, `clew-sh` 쓰기 울타리, 등급 2 OS 본인 인증)을 차단하며, 같은 OS 사용자 권한으로 도는 프로세스가 에이전트 설정 파일을 직접 편집하는 경로는 막지 못하고 `clew doctor` · `clew weekly` 감사에서 탐지한다.
- 3대 OS 빌드와 흑상자 적합성 시험은 CI에서 매번 검증하나, 주 실환경 데스크톱 검증(`E3`)은 Windows 11에서 수행했다(`clew-sh`는 Windows 전용).
- macOS · Linux의 등급 2 확인은 Windows OS 자격 증명 인증 대신 난수 코드 입력 창을 사용한다.
- Codex는 `/hooks`에서 훅을 신뢰 승인한 뒤에 동작하며, 턴 시작 대기 제안 인라인 알림은 Claude에서만 표시된다(다른 에이전트는 `clew pending` · `clew status` 사용).

## 라이선스

[MIT](LICENSE). 팩 안의 제3자 코드 · 문서는 각 팩 폴더의 `LICENSE` · `NOTICE`를 따르며, 외부 팩은 원본 저장소의 라이선스를 따른다.
