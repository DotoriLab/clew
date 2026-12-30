# token-gate 결함 8건 수정 보고 (gatefix)

수정 방식: `token_gate.py`에 경량 셸 토크나이저(`_commands`)를 넣었다. 따옴표 · `#` 주석 · heredoc 본문은 버리고, 명령 위치 단어만 검사한다. `bash -c` · `pwsh -Command` 안의 글은 다시 검사한다. 모델 판정은 경계 정규식이다. `decide`까지 `main`의 예외 방어로 감쌌다.

## 설계 한계 (`shortcut:` 주석)
`sleep $N`, `python -c "time.sleep(60)"`, `[Threading.Thread]::Sleep`, 변수·확장 풀이, 감싸는 명령의 옵션 값(`sudo -u x`, `timeout -s KILL`), `orca`로 시작하지 않는 이름(`npx orca`)의 `worker-start`.

## 확인한 것
- 1~8번 항목의 입력 예가 시험에서 기대대로 나온다 (거부 40건 · 통과 28건 sleep, 워커 거부 14건 · 통과 10건).
- neon 표 1-2, 1-3, 2-1, 2-2 입력을 시험 데이터로 썼다. 오탐 18건 모두 통과한다.
- 거대한 숫자(`1`+`0`×312 · ×4301, `9`×399)에서 예외 없이 거부한다. 빈 문자열 · 깨진 JSON도 예외 없이 통과한다.
- UTF-8 BOM 입력을 하위 프로세스 시험으로 확인했다 (`utf-8-sig`).
- adapters matcher와 `_SPAWN_TOOLS`의 불일치를 시험이 잡는다.

## 확인하지 못한 것
- Codex · Antigravity의 실제 `PreToolUse` 입력 스키마와 거부 응답 형식 (**미검증**). 그대로 두었다.
- Antigravity의 `invoke_subagent` · `swarm` 도구, 배경 실행 필드 (7번 일부). 스키마 근거가 없어 건드리지 않았다.
- 전체 시험 묶음 (오래 걸려 돌리지 않았다).
- `clew init`을 실제 환경에서 돌리지 않았다 (`ExtrasHome` 임시 홈만 썼다).

## 바꾼 파일
- `clew/core/token_gate.py` (토크나이저 · 래퍼 · 합산 · 경계 정규식 · 에이전트별 문구 · 예외 방어)
- `clew/core/adapters.py` (matcher에 `Task` · `spawn_agent`, 28줄 주석)
- `clew/core/hook.py` (`utf-8-sig`)
- `tests/test_token_gate.py` (`Bypasses` 클래스, BOM 시험)
- `docs/토큰_소모_분석/보고/gatefix.md`

## 막힌 점
없음. 정책 · 입출력 형식은 바꾸지 않았다. `Call`에 `agent` 필드(기본값 `claude`)를 더했다. 문구를 에이전트별로 나누기 위해서다.

## 검증 결과
- 린터: 실행하지 못함 (ruff 미설치)
- 타입 검사: 실행하지 못함 (mypy 미설치)
- 테스트: 실행함 — `python -m unittest tests.test_token_gate tests.test_extras` 47건 통과, `tests.test_hook tests.test_codex_hook_shell tests.test_notice_hook` 40건 통과
