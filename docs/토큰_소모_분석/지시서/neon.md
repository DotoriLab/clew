# 지시서 — neon: token-gate 구현 교차 검토 (검토 전용)

## Target
clew에 새로 넣은 `token-gate`(도구 호출 직전 훅)를 검토한다. 하는 일: ① Fable 모델 에이전트 · 워커 생성 거부 ② 30초 이상 sleep 거부. Claude · Codex · Antigravity 3곳에 붙는다. 버그, 우회, 오탐(정상 명령 차단), 에이전트별 입출력 형식 오류를 찾는다. 파일은 고치지 않는다.

## Change
없음. 보고서 파일 1개만 쓴다: `E:\작업물_모음\03_프로젝트\홈\orca\projects\wisp\docs\토큰_소모_분석\보고\neon.md`

## Constraints
- 읽기 전용이다. 위 보고서 파일 외에는 아무것도 만들거나 고치지 않는다.
- 샌드박스 권한을 스스로 올리지 않는다.
- push · 태그 · 릴리스 · 비밀값 기록 · 화면 캡처를 하지 않는다. `clew init`을 실제 환경에 실행하지 않는다.
- 훅 스크립트를 시험하려면 임시 입력을 파이프로 넣는 것만 허용한다: `python -c` 또는 `python -m clew.core.token_gate`가 아니라, 아래 읽을 파일의 `main(agent, raw, out)`을 `io.StringIO`로 호출하는 방식. 사용자 홈 설정 파일을 쓰지 않는다.
- 보고서는 한국어로 쓴다. 코드 · 파일명은 원문 그대로 둔다.
- 다른 세션의 미커밋 변경(`init.py`, `cost.py`, `profile_repo.py`, `mcp.py`, `__main__.py`)은 검토 범위가 아니다.

## Ownership
쓰기: `docs/토큰_소모_분석/보고/neon.md` 1개.

## 읽을 파일 (이 범위만)
- `clew/core/token_gate.py` — 판정 로직 전체 (정규식 `_SLEEP`, `_WORKER_MODEL`, `parse`, `decide`, `deny_output`, `main`)
- `clew/core/adapters.py` — `EXTRA_NAMES`, `EXTRA_HOOKS`의 `token-gate-*` 3개
- `clew/core/hook.py` — `EXTRA_KINDS`, `_extra_name`, `_run_extra`, `main()` 분기
- `tests/test_token_gate.py`, `tests/test_extras.py`(`AdapterTableTest`)
- `docs/토큰_소모_분석/clew_토큰절약_설계.md` — 설계 의도와 에이전트별 표

## 해야 할 검토
1. **sleep 정규식**: 거부해야 하는데 통과하는 것(우회)과, 통과해야 하는데 거부되는 것(오탐)을 각각 10개 이상 시도한다. 예: `sleep 5`, `sleep 30`, `sleep 1m`, `sleep 0.5`, `echo sleep 60`, `grep "sleep 60" f`, `git commit -m "sleep 60"`, `bash -lc "sleep 60"`, `timeout 5 sleep 60`, `Start-Sleep 45`, `Start-Sleep -Milliseconds 40000`, 파이프 · 세미콜론 · 줄바꿈 뒤의 sleep, `sleep 1h`, `sleep $N`. 결과는 표로 쓴다(입력 / 기대 / 실제).
2. **모델 판정**: Fable을 `--model claude-fable-5-2`, `--model=fable`, `--model "fable"`, 대소문자 변형 등으로 부르는 `orca ... worker-start` 명령과 Agent/Task/spawn_agent 도구 입력을 시도한다. 거부해야 하는데 통과하는 것, 이름에 fable이 들어간 다른 문자열(예: 파일명 `fable.txt`)이 오탐되는지 확인한다.
3. **에이전트별 형식**: 근거 문서와 코드를 읽고, Claude/Codex(`hookSpecificOutput`)와 Antigravity(`decision: deny`)의 거부 출력이 각 에이전트 사양에 맞는지 판단한다. 코드로 확인할 수 없는 것은 "확인하지 못함"으로 쓴다. 추측하지 않는다.
4. **실패 안전**: 입력이 비었거나 JSON이 아니거나, 필드가 빠졌을 때 훅이 예외로 죽거나 도구 호출을 막지 않는지. 정상 명령을 막는 경로가 있는지.
5. **설치 경로**: `adapters.py` · `hook.py` 연결에서 에이전트 하나만 켜기/끄기, 에이전트가 설치되지 않은 경우 건너뛰기가 설계대로인지.
6. **시험 빈틈**: `tests/test_token_gate.py`가 놓친 경계 사례 3개 이상을 제안한다.

## Acceptance
- 1번과 2번에 실제로 실행한 입력 → 출력 표가 있다.
- 각 발견에 심각도(높음 / 중간 / 낮음), 근거(파일:줄), 고치는 방법 1줄이 있다.
- 발견이 없으면 "발견 없음"이라고 쓰고, 무엇을 시도했는지 쓴다.

## Report format
보고서 맨 끝에 4칸을 쓴다: **확인한 것 / 확인하지 못한 것 / 바꾼 파일 / 막힌 점**. `worker_done`의 답에는 발견 개수와 가장 높은 심각도 1건을 포함한 5줄 이내 요약을 쓴다.

## Model / effort
`gemini-4-neon-high` (Antigravity). 이유: 코드 구현을 구현자와 다른 모델이 교차 검토하는 공동 총괄 규칙이다.

## Refs
- 설계 문서의 에이전트별 훅 입출력 표.
