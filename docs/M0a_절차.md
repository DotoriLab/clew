출처: `PLAN.md` v0.8 (커밋 `7686fde`)에서 이동 (결재 C-7, 2026-12-04)

### M0a 절차
**파일 (허용 목록)**: `m0/a/probe.py`, `m0/a/m0a_hooks.py`(설치 · 원복 스크립트), `m0/a/out/probe.<agent>.jsonl`, `m0/a/out/probe.err.log`, `m0/a/out/report.md`, `docs/M0a_결과.md`. 실행용 probe 복사본과 기록은 ASCII 경로 `%LOCALAPPDATA%\wisp\probe\`에 둔다 (사용자명에 비ASCII 글자가 있으면 `%SystemDrive%\wisp-m0a\`). 끝나면 `m0/a/out/`으로 복사하고 probe 폴더를 지운다.

**probe**: 키 이름 · 크기 · 입력 전달 경로 · `PreToolUse` 발동 · 실행 시간만 기록한다. 값은 저장하지 않는다. 항상 exit 0, 예외는 `probe.err.log`에 클래스명 1줄만 남긴다. 호출 형태는 `<probe> <agent> <event>`이다 (페이로드에 이벤트 이름이 없어도 어느 훅인지 안다). 시각과 부모 프로세스 exe 이름도 기록한다.
- 입력 전달 경로 = stdin / argv / env. env는 이름이 에이전트 접두(`CLAUDE_` · `CODEX_` · `GEMINI_`)인 환경 변수의 **이름만** 기록한다.
- 실행 시간(ms) = `GetProcessTimes`(ctypes) 기준 시작 시각 ~ probe 종료 직전. 시작 시각은 부모가 `py.exe` · `cmd.exe`면 부모 생성 시각, 아니면 probe 자기 생성 시각이다. 100ms 기준은 PLAN이 정한 가정값이며 따뜻한 실행(같은 세션의 2번째 이후 호출)에 적용한다.
- Antigravity `PreToolUse`(`<event>`로 구분)에는 `{"decision":"ask"}`만 출력한다. `"allow"`는 모든 도구를 자동 허용하므로 쓰지 않는다 (출력 없을 때 동작은 실측 항목).

**등록 대상과 명령** (정확한 문자열은 M0a 세션이 확정한다)

| 에이전트 | 훅 파일 | 명령 형태 |
|---|---|---|
| Claude | `~/.claude/settings.json`의 `hooks` | `"<python 절대경로>" -X utf8 "<probe>" claude <event>` |
| Orca Claude 채팅 | 프로필 `settings.json` (`CLAUDE_CONFIG_DIR`가 가리키는 폴더. 위치 탐색은 M2 시작 때 정한다. 5절 R10) | 같은 형태 (미실행) |
| Codex | `~/.codex/hooks.json` (+ 신뢰 기록 `~/.codex/config.toml`) | 같은 형태, `codex <event>` |
| Antigravity | `~/.gemini/config/hooks.json` (`settings.json`은 건드리지 않음) | `cmd /c` 아래 같은 형태, `antigravity <event>` |

- 경로는 큰따옴표로 감싼다. JSON 문자열 안의 `\`는 `\\`로 쓴다.
- Antigravity 훅은 이름이 붙은 구조라 훅 이름 `wisp-m0a`로 추가한다.
- 턴 시작 · 턴 끝 · `PreToolUse`에 해당하는 이벤트 키는 앱이 지금 쓰는 설정 파일의 키에서 고른다. 공식 문서 · 설정 스키마 대조는 M0a에서 하지 못했다 (미확인, `docs/M0a_결과.md` 9행). 고른 키 이름과 출처를 결과 표 "등록 키" 칸에 적는다. 지원하지 않으면 "키 없음".

**실행 순서**
1. 설정 파일을 `<원래이름>.wisp-m0a.<시각>`으로 백업한다 (Orca 훅이 같은 파일에 있으므로 실측 중 Orca 훅을 재등록하지 않는다).
2. 훅은 Claude · Codex 배열 맨 끝에 추가(append)한다. 앞에 넣으면 뒤 인덱스가 밀려 기존 훅의 신뢰가 풀린다 (근거: Codex 신뢰 키가 인덱스 형식이다, `docs/M0a_결과.md`. 앞에 넣는 시험은 하지 않았다). Antigravity는 훅 이름 `wisp-m0a`로 추가한다.
3. 결과 표 6행(Claude CLI / Orca Claude 채팅 / Codex CLI / Codex 앱 / Antigravity CLI / Antigravity IDE)을 **행마다 새 세션에서 순서대로** 실행한다. 시각과 순서로 행을 가른다 (부모 exe는 Claude = 항상 `bash.exe`, Antigravity = 항상 `cmd.exe`라 행을 가르지 못한다). 실측 중 다른 에이전트의 새 세션을 열지 않는다.
4. Codex는 사용자가 신뢰 승인 단계를 거쳐야 훅이 돈다. 승인 전 무발동은 거짓 음성이다. 설치기(M1)는 `trusted_hash`를 쓰지 않는다.
5. 시나리오: 앱마다 새 세션 → 도구 호출 1개(예: 파일 1개 읽기)를 유도하는 프롬프트 1개 (고유 문자열 포함) → 세션 종료. `py -3` 변형은 앱 1개에서 시간만 잰다 (절대 경로는 실측 전용, 본 설치는 D2).
6. 설정 파일 1개 단위로 "설치 → 행 실행(스크립트가 Enter 입력을 기다림) → 원복"을 한다. 파일당 10분 이내. 넘기면 행 실행을 멈추고 원복을 먼저 한다. 원복 뒤 `diff` 0건을 확인한다. 설치 전 없던 파일은 삭제한다.
7. 결과 표 칸: 등록 키(출처), 키 이름, 크기, 입력 전달 경로, `PreToolUse` 발동, 훅 발동, 실행 시간(ms), 신뢰 승인 여부(Codex만).
8. 훅이 안 된 앱의 대체 방법은 세션 파일 위치가 확인되면 `wisp` 명령 실행 때 1회 스캔(상주 감시는 원칙 4와 충돌한다), 아니면 `/wisp-log`로 고른다. M0a는 선택만 기록하고 구현은 M2가 한다.
