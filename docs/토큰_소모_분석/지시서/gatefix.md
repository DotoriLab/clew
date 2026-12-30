# 지시서 — gatefix: token-gate 결함 8건 수정 + 회귀 시험

## Target
`clew/core/token_gate.py`(도구 호출 직전 훅: Fable 모델 거부 · 30초 이상 sleep 거부)에 교차 검토에서 나온 결함 8건이 있다. 전부 고친다. 검토 보고서 전문: `docs/토큰_소모_분석/보고/neon.md` (먼저 읽는다). 총괄이 아래 7건을 직접 재현했다.

## Change (보고서 번호 기준)
1. **worker-start 모델 우회**: `--spec`이 400자를 넘어도, `--model`이 두 번 나와도(`worker-start --model sonnet && worker-start --model fable`) Fable을 거부한다. 거리 제한을 없애고, 각 `worker-start` 호출마다 그 호출의 `--model` 값을 모두 검사한다.
2. **matcher 불일치**: `clew/core/adapters.py`의 Claude matcher에 `Task`, Codex matcher에 `spawn_agent`를 더한다 (`token_gate.py`의 `_SPAWN_TOOLS`와 맞춘다). 시험 1개로 둘이 어긋나면 실패하게 한다. Antigravity · Codex의 실제 거부 응답 형식은 검증할 수 없다. 그대로 두고 보고에 "미검증"으로 쓴다.
3. **따옴표 · 주석 · heredoc 오탐**: 따옴표 안의 글, `#` 주석, heredoc 본문의 `sleep` · `worker-start --model fable`은 건드리지 않는다. 예: `git commit -m "fix (sleep 60)"`, `echo "a; sleep 60"`, `rg "(sleep 60|sleep 120)"`, `cat << 'EOF'\nsleep 60\nEOF`는 통과해야 한다.
4. **sleep 우회**: 다음을 거부한다: `bash -lc "sleep 60"` · `sh -c 'sleep 60'` · `pwsh -Command "Start-Sleep 45"`(따옴표 안 명령을 다시 검사), `timeout 120 sleep 60`, `time/env/nohup sleep 60`, `FOO=1 sleep 60`, `/bin/sleep 60`, `{ sleep 60; }`, 백틱 치환, `! sleep 60`, GNU 다중 인자 `sleep 20 20`, `sleep .5m`, `sleep +60`, `sleep -- 60`, `sleep infinity`, `sleep 1e2`, PowerShell `sleep -Seconds 60`(별칭), `-Seconds:60`, `-Sec 60`, `-m 40000`, `-Milliseconds:40000`, `timeout /t 60`. 한 명령 안의 sleep 합계가 30초 이상이어도 거부한다 (`sleep 20 && sleep 20`). 불가능한 것은 설계 한계로 두고 `shortcut:` 주석에 쓴다: `sleep $N`, `python -c "time.sleep(60)"`, `[Threading.Thread]::Sleep`.
5. **모델 이름 오탐**: `affable-1` 같은 이름이 걸리지 않게 경계로 판정한다 (`(^|[-_./:])fable($|[-_./:])`, 대소문자 무시). `--model`은 `--MODEL`, `--model=`, 따옴표, `anthropic:claude-fable-5-2`(콜론)도 읽는다. `WORKER-START` 대소문자도 허용한다.
6. **큰 숫자 예외**: `Start-Sleep -Milliseconds 1<0 312개>` 에서 `OverflowError`가 난다. `decide`까지 예외 방어로 감싸서, 어떤 입력에도 훅이 예외로 죽지 않게 한다 (죽으면 도구 호출을 막지 않고 통과).
7. **BOM**: `clew/core/hook.py`의 stdin 디코딩이 UTF-8 BOM(`﻿`)을 못 읽는다. `utf-8-sig`로 읽는다.
8. **거부 안내 문구**: Claude 전용 이름(`run_in_background`, `Monitor`)을 Antigravity · Codex에 보이지 않는다. 에이전트별 문구로 나눈다. `adapters.py` 28줄 주석도 현재 상태로 고친다.

## Constraints
- 정책 상수(`DENY_MODELS`, `SLEEP_DENY_SECONDS`)와 입출력 형식은 바꾸지 않는다. 설정 파일화는 이번 범위 밖이다.
- 모듈은 `token_gate.py` 하나로 유지한다. 비대해지면 같은 폴더에 파일 1개를 나눠도 된다 (단일 책임). 계산 함수는 출력 · 파일 · 네트워크를 쓰지 않는다.
- 가장 작은 코드로 한다. 셸 문법을 완벽히 해석하지 않는다. 경량 토크나이저로 "명령 위치" 토큰만 검사한다. 한계는 `shortcut:` 주석 한 줄로 남긴다.
- 샌드박스 권한을 스스로 올리지 않는다. push · 태그 · 릴리스 · 커밋 · 비밀값 기록을 하지 않는다.
- **`clew init`을 실제 환경에서 실행하지 않는다.** 사용자 홈 설정 파일을 쓰지 않는다. 시험은 기존 `ExtrasHome` 패턴(임시 홈)만 쓴다.
- 보고는 한국어로 쓴다.

## Ownership
쓰기 가능: `clew/core/token_gate.py`, `clew/core/adapters.py`, `clew/core/hook.py`, `tests/test_token_gate.py`, `tests/test_extras.py`, 보고서 `docs/토큰_소모_분석/보고/gatefix.md`.
쓰기 금지 (다른 세션의 미커밋 작업): `clew/commands/init.py`, `clew/commands/cost.py`, `clew/core/cost.py`, `clew/core/profile_repo.py`, `clew/__main__.py`, `clew/commands/mcp.py`, `clew/core/mcp.py`, `tests/test_doctor_cost.py`, `tests/test_mcp.py`, `tests/test_main_agent.py`.
이 파일들은 읽기만 한다. 고쳐야 할 것이 보이면 보고서의 "막힌 점"에 쓴다.

## Acceptance
- 위 1~8의 모든 입력 예가 기대대로 나오는 시험이 `tests/test_token_gate.py`에 있다 (거부해야 할 것 / 통과해야 할 것 모두). 보고서 `neon.md`의 1-2, 1-3, 2-1, 2-2 표의 입력을 그대로 시험 데이터로 쓴다.
- 기존 시험이 모두 통과한다.
- 실행: 프로젝트 루트에서 `python -m unittest tests.test_token_gate tests.test_extras -v` 그리고 훅과 관련된 모듈(`tests/test_hook*.py` 등 `hook.py`를 쓰는 시험)을 찾아 같이 돌린다. 전체 시험 묶음은 오래 걸려 돌리지 않는다. 안 돌린 것은 보고서에 쓴다.
- 오탐 시험: 정상 명령 18건(neon 표 1-3의 "거부"로 표시된 것)이 모두 통과한다.
- 훅은 어떤 입력에도(빈 문자열, 깨진 JSON, 거대한 숫자) 예외로 죽지 않는다.

## Report format
`docs/토큰_소모_분석/보고/gatefix.md` 맨 끝에 4칸: **확인한 것 / 확인하지 못한 것 / 바꾼 파일 / 막힌 점**. 이어서 린터 · 타입 검사 · 테스트 각각 "실행함 / 없음 / 실행하지 못함". `worker_done` 답은 5줄 이내.

## Model / effort
claude-sonnet-5-5, medium. 이유: 이미 설계된 로직을 시험과 함께 고치는 구현 작업이다.

## Refs
- `clew/core/token_gate.py`, `tests/test_token_gate.py`, `docs/토큰_소모_분석/clew_토큰절약_설계.md`
