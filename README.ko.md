<p align="center">
  <a href="https://dotorilab.github.io/clew/"><img src="assets/clew-emblem.svg" width="96" alt="clew"></a>
</p>

<h1 align="center">clew · 실타래</h1>

<p align="center">Claude Code, Codex, Antigravity의 지시 파일과 훅을 한곳에서 관리하고 작업에 맞춰 스킬을 켭니다.</p>

<p align="center">
  <a href="https://dotorilab.github.io/clew/"><img src="https://img.shields.io/badge/DotoriLab-clew-12305c?labelColor=e8b54a" alt="공식 사이트"></a>
  <a href="https://github.com/DotoriLab/clew/releases/tag/v1.3.3"><img src="https://img.shields.io/badge/release-v1.3.3-e8b54a?labelColor=12305c" alt="v1.3.3"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-12305c" alt="MIT"></a>
</p>

<p align="center">
  <strong><a href="https://dotorilab.github.io/clew/">공식 사이트</a></strong> ·
  <a href="README.md">English</a> · <a href="README.ko.md">한국어</a> ·
  <a href="https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew.exe">Windows용 clew.exe</a>
</p>

## 한눈에 보기

로컬 프로필 하나에서 공통 규칙을 편집합니다. `clew sync`는 각 지시 파일의 `<!-- BEGIN CLEW -->`와 `<!-- END CLEW -->` 사이만 갱신합니다. 개인 메모는 이 구간 밖에 두세요.

| 에이전트 | 전역 지시 파일 | 기본 훅 |
| --- | --- | --- |
| Claude Code | `~/.claude/CLAUDE.md` | `UserPromptSubmit` · `Stop` |
| Codex | `~/.codex/AGENTS.md` | `UserPromptSubmit` · `Stop` |
| Antigravity | `~/.gemini/config/GEMINI.md` | `PreInvocation` · `Stop` |

Windows용 `clew.exe` v1.3.3에서 훅, 스킬, MCP 서버, 모드를 평면 조작 화면과 실타래 보기로 점검합니다.

| 다크 테마 (v1.3.3) | 라이트 테마 (v1.3.3) |
| --- | --- |
| ![clew v1.3.3 다크 테마](assets/clew-ui-v133-dark.png) | ![clew v1.3.3 라이트 테마](assets/clew-ui-v133-light.png) |

[공식 사이트 관측 무대](https://dotorilab.github.io/clew/#p1)에서 실타래(Loom) 보기까지 확인할 수 있습니다.

## 주요 기능

| 하려는 일 | 명령 | 동작 |
| --- | --- | --- |
| 스킬 모드 | `clew mode core +design` | 공용 풀에서 기본 스킬과 디자인 스킬을 켭니다. |
| 온디맨드 스킬 | `clew mode core` | 꺼 둔 분야의 스킬을 필요할 때 읽도록 지시 파일에 안내합니다. |
| 규칙 검토 | `clew pending` · `clew rules audit` | 대기 제안과 승인한 규칙의 반영 여부를 확인합니다. |
| 역할 배정 | `clew init --main-agent codex` | Orca에서 Codex를 중심으로 다섯 역할을 배정합니다. |
| 토큰 비용 | `clew cost --detail` | 지시 파일과 스킬 설명의 토큰 수를 추정합니다. |
| 고속 셸 | `clew-sh` · `run_batch` | Windows에서 독립 명령을 병렬로 실행합니다. |
| 프로젝트 규칙 | `clew project list` | 팀 저장소 밖에 둔 프로젝트 규칙을 조회합니다. |
| 검증 기록 | `clew proof check` | 현재 소스를 마지막으로 시험에 통과한 소스와 대조합니다. |
| 프로필 이동 | `clew profile export` | 개인 경로와 비밀값을 제외한 프로필을 내보냅니다. |

## 빠른 시작

Windows, macOS 또는 Linux에서 Python 3.11 이상, Git, uv와 지원 에이전트 한 개 이상을 준비하세요. CLI는 Python 표준 라이브러리만 사용합니다.

```sh
uv tool install git+https://github.com/DotoriLab/clew@v1.3.3
clew init
```

pipx를 쓴다면 첫 줄을 `pipx install git+https://github.com/DotoriLab/clew@v1.3.3`으로 바꾸세요.

1. `clew init`이 보여 주는 변경 목록을 검토하고 승인하세요. 로컬 신호 수집 동의는 별도로 묻습니다.
2. 새 터미널에서 `clew doctor`로 훅을 점검하세요. Codex는 훅 신뢰를 승인해야 훅을 실행합니다. Codex 훅은 실환경 검증이 끝나지 않았습니다.
3. `clew status`로 상태를 확인하고 `clew packs`로 설치할 스킬을 찾으세요.

### 실행 파일 내려받기

[Windows](https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew.exe) · [macOS ARM64](https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew-macos-arm64) · [Linux x64](https://github.com/DotoriLab/clew/releases/download/v1.3.3/clew-linux-x64)

각 파일의 SHA-256 체크섬은 [v1.3.3 릴리스](https://github.com/DotoriLab/clew/releases/tag/v1.3.3)에서 확인하세요.

### 저장소에서 설치하기

훅이 저장소의 코드를 실행합니다. 설치 후에도 유지할 폴더를 선택하세요.

```sh
git clone https://github.com/DotoriLab/clew clew
cd clew
```

| 환경 | 저장소 루트에서 실행할 명령 |
| --- | --- |
| Windows PowerShell · CLI | `.\install.cmd` |
| Windows PowerShell · CLI + GUI (WebView2) | `.\install.cmd --with-gui` |
| macOS · Linux | `sh install.sh` |

에이전트가 대신 설치할 때는 PowerShell에서 `cmd /c ".\install.cmd < NUL"`로 변경 예정 목록을 먼저 확인하세요. 이때 입력이 없어 설치가 취소됩니다. 사용자 승인 후 같은 옵션으로 설치하세요.

## 모드와 온디맨드 스킬

예를 들어 한국어 문체를 다듬는 `tone` 팩을 설치한 뒤 문서 작업에만 켤 수 있습니다.

```sh
clew packs install tone
clew mode collect
clew mode core +docs
clew mode
```

1. `collect`는 이미 설치된 clew 팩을 `~/.clew/skills/`에 복사합니다. 모드에 배정된 계정 동기화 스킬도 모으려면 `clew mode collect --include-synced`를 쓰세요.
2. `core +docs`는 풀에 있는 기본·문서 스킬을 켭니다. 모드 변경은 각 에이전트의 관리 대상 스킬과 지시 파일을 갱신합니다. 없는 팩은 따로 설치하세요.
3. `clew mode -docs`로 문서 모드를 끕니다. 공용 풀에 남은 문서 스킬은 에이전트가 필요할 때 `~/.clew/skills/<name>/SKILL.md`에서 읽습니다. 접근이 막히면 `clew mode +docs`로 다시 켜세요.

기본 모드는 `core`, `design`, `docs`, `review`, `research`, `security`, `backend`, `mobile`, `infra`, `hw`입니다. `clew mode all`은 풀 전체를 켜고 온디맨드 안내를 뺍니다.

[모드 조합 미리보기](https://dotorilab.github.io/clew/#features) · [모드별 스킬](clew/core/modes.json) · [팩 목록](packs/manifest.json)

## 규칙 검토와 동기화

1. 에이전트에서 `/evolve`를 실행하세요. 최근 14일간의 로컬 신호로 제안을 만들려면 `clew evolve --auto`를 쓰세요.
2. `clew pending`에서 제안을 고르세요. `clew approve <ID>`로 내용을 확인하고 승인하거나 `clew reject <ID>`로 거절하세요.
3. 승인한 규칙은 `~/.clew/profile`의 로컬 Git에 기록하고 동기화합니다. 마지막 변경을 취소하려면 `clew rollback`의 미리보기를 확인하세요.

외부 스킬은 `clew packs install <owner/repo>`로 설치합니다. 팩 목록 밖의 저장소는 출처, 커밋과 스킬 본문을 직접 확인해야 합니다. `clew packs check`로 업데이트를 확인하세요.

## Windows 고속 셸과 MCP

`clew-sh`는 명령 한 개를 실행하는 `run`, 명령을 묶어 처리하는 `run_batch`, 셸 상태를 이어 쓰는 `session`을 제공합니다. 지원하는 POSIX 명령은 서버 프로세스 안에서 처리합니다.

1. [MCP 안내](docs/core/mcp_카탈로그_안내.md)에 따라 서버를 빌드하세요. [카탈로그 예시](docs/core/clew-sh.mcp.json)를 로컬로 복사해 실행 파일 경로를 지정하세요.
2. `clew mcp print clew-sh.local.mcp.json`으로 확인한 뒤 `clew mcp apply clew-sh.local.mcp.json --agent codex`로 등록하세요. Claude Code는 `--agent claude`를 사용합니다.
3. 저장소에서 설치한 경우 `clew init --with clew-sh`로 지시 파일에 사용 규칙을 추가하세요. 이 명령은 서버 등록과 별개입니다.

## 로컬 데이터와 제거

동의하면 턴 신호를 로컬에 60일간 보관합니다. 시각, 에이전트, 이벤트 종류, 프로젝트 폴더의 솔트 해시와 에이전트별 상태 정보를 기록합니다. 대화 원문, 경로, 세션 ID는 신호에 저장하지 않습니다.

| 작업 | 명령 |
| --- | --- |
| 수집 상태와 저장 항목 확인 | `clew privacy show` |
| 수집 중지 또는 재개 | `clew privacy pause` · `clew privacy resume` |
| 수집 동의 또는 거부 | `clew privacy consent` · `clew privacy consent --no` |
| 수집 데이터 삭제 | `clew privacy wipe` |

- **업데이트** · 저장소에서 설치했다면 `clew update`로 변경을 미리 보고 승인하세요. 버전을 고정해 설치했다면 새 태그로 도구를 다시 설치한 뒤 `clew sync`를 실행하세요.
- **제거** · 수집 데이터를 지우려면 먼저 `clew privacy wipe`를 실행하세요. `clew uninstall`로 훅과 관리 구간을 정리한 뒤 해당하는 경우 `uv tool uninstall clew` 또는 `pipx uninstall clew`를 실행하세요. 프로필과 백업은 남습니다.

## 문서와 라이선스

[공식 사이트](https://dotorilab.github.io/clew/) · [문서](docs/) · [릴리스](https://github.com/DotoriLab/clew/releases)

[MIT](LICENSE). 외부 팩과 포함된 자료에는 각 원본의 라이선스와 고지 사항이 적용됩니다.

**[DotoriLab](https://github.com/DotoriLab)** · [Beot](https://dotorilab.github.io/Beot/) · [clew](https://dotorilab.github.io/clew/) · [Sky_Farm](https://dotorilab.github.io/Sky_Farm/) · [JetDeck](https://dotorilab.github.io/JetDeck/) · [Kinema](https://dotorilab.github.io/Kinema/)
