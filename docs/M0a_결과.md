# M0a 훅 실측 결과 (2026-12-04, 워커 A)

기록 원본: `m0/a/out/probe.claude.jsonl`, `probe.antigravity.jsonl`. 값은 저장하지 않았다 (키 이름 · 크기만).
실행 시간(ms)은 따뜻한 실행(2번째 이후) 기준이며, 부모가 `cmd.exe`(Antigravity)일 때 부모 생성 시각부터 잰다.

## 6행 결과 표
| 행 | 등록 키 (출처) | 키 이름 | 크기(byte) | 입력 전달 경로 | PreToolUse 발동 | 훅 발동 | 실행 시간(ms) | 신뢰 승인 |
|---|---|---|---|---|---|---|---|---|
| Claude CLI (`claude -p`, 기본 설정 폴더) | `UserPromptSubmit` · `Stop` · `PreToolUse` (출처: 현재 `~/.claude/settings.json`이 쓰는 키. 공식 문서 대조 미확인) | UserPromptSubmit: cwd, hook_event_name, permission_mode, prompt, prompt_id, scratchpad_dir, session_id, transcript_path / PreToolUse: + effort, tool_input, tool_name, tool_use_id / Stop: + background_tasks, last_assistant_message, session_crons, stop_hook_active | 630 / 770 / 686 | stdin + env (이름만: `CLAUDE_CODE_*` 등 16개, `CLAUDE_PROJECT_DIR`) | 발동 | 3개 모두 발동 | 89 ~ 131 | 해당 없음 |
| Orca Claude 채팅 | 같음 | — | — | — | — | 설치됨 · 미실행 (사용자 GUI 필요) | — | — |
| Codex CLI (`codex exec`) | `UserPromptSubmit` · `Stop` · `PreToolUse` (출처: 현재 `~/.codex/hooks.json` 키) | — | — | — | — | **무발동** (신뢰 승인 전. 거짓 음성) | — | 미승인. 승인은 사용자 필요 |
| Codex 앱 | 같음 | — | — | — | — | 설치됨 · 미실행 | — | 미승인 |
| Antigravity CLI (`agy -p`) | `PreInvocation`(턴 시작) · `Stop`(턴 끝) · `PreToolUse` (출처: 현재 `~/.gemini/config/hooks.json` 키, 훅 이름 `wisp-m0a`) | 공통: artifactDirectoryPath, conversationId, cwd, hookEventName, lastUserInput, modelName, rootConversationId, transcriptPath, workspacePaths / PreInvocation: + initialNumSteps, invocationNum / PreToolUse: + stepIdx, toolCall / Stop: + continuationActive, error, executionNum, fullyIdle, terminationReason | 777~786 / 927~936 / 837~846 | stdin만 (env 접두 `GEMINI_` 0개, argv 외 없음) | 발동 | 3개 모두 발동 | 100 ~ 185 | 해당 없음 |
| Antigravity IDE | 같음 | — | — | — | — | 설치됨 · 미실행 | — | — |

## 확인된 사실
- Claude · Antigravity는 `python -X utf8` 절대 경로 훅이 약 90~185ms에 돈다. 100ms 가정값은 따뜻한 실행에서 경계에 있다. M2 훅은 기록만 하고 즉시 종료해야 한다.
- Antigravity `PreToolUse`에 `{"decision":"ask"}`를 출력해도 `agy -p`(비대화형)는 도구를 실행했다. 대화형 · IDE에서의 동작은 미확인.
- Antigravity 페이로드에 이벤트 이름이 있다 (`hookEventName`). Claude도 `hook_event_name`이 있다.
- **Orca 채팅은 `~/.claude`가 아니라 프로필 폴더(`CLAUDE_CONFIG_DIR`)의 별도 `settings.json`을 읽는다** (두 파일은 하드링크가 아니고 크기가 다르다). 그래서 Orca Claude 채팅 행은 프로필 쪽 파일로 따로 시험해야 한다. 이번에는 건드리지 않았다.
- Codex는 훅 신뢰 키가 `hooks.json:<이벤트>:<그룹>:<훅>` 형식으로 `config.toml`에 있다. append한 그룹은 새 인덱스라 신뢰 승인이 새로 필요하다.

## 훅이 안 된 앱의 대체 방법 (절차 8)
| 앱 | 훅 상태 | 대체 | 이유 |
|---|---|---|---|
| Codex CLI · 앱 | 신뢰 승인 전 무발동. 승인 후 동작은 미검증 | 미검증(폴백 기본). 폴백은 세션 파일 mtime 감시 (`~/.codex/sessions` 위치 확인 후 M2에서 확정) | 승인은 사용자가 해야 하고, 설치기는 `trusted_hash`를 쓰지 않는다 |
| Orca Claude 채팅 | 미실행 | 프로필 `settings.json`에서 재시험. 안 되면 `/wisp-log` | 읽는 설정 파일이 다르다 |
| Antigravity IDE | 미실행 | CLI와 같은 `hooks.json`이므로 발동 가능성 높음. 안 되면 세션 파일 mtime 감시 | 미검증 |

## 원복 검증 (diff 0건)
| 파일 | 설치 → 원복 | 결과 |
|---|---|---|
| `~/.codex/hooks.json` + `config.toml` | 07:58:26 → 07:59:02 (약 36초) | diff 0건 (두 파일) |
| `~/.gemini/config/hooks.json` | 07:59:07 → 07:59:43 (약 36초) | diff 0건 |
| `~/.claude/settings.json` | 07:59:58 → 08:00:29 (약 31초; 첫 시도 명령 실수로 1분 미만 설치 상태) | diff 0건 |

모두 10분 이내. 백업 파일 4개는 원 파일 옆에 남겼다 (`*.wisp-m0a.<시각>`).
