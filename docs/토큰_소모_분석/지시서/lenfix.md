# 지시서 — lenfix: 세션 길이 알림 (Claude · Codex)

## Target
긴 대화는 매 턴마다 전체 문맥을 다시 읽어 토큰을 가장 많이 쓴다 (`docs/토큰_소모_분석/보고/총괄_검토.md` 5.1절). 대화 기록 파일이 임계 크기를 넘으면, 다음 사용자 입력 때 모델에게 1줄을 보여 준다: "HANDOFF.md를 쓰고 새 세션을 열거나 /compact로 줄인다". 사용자가 승인한 범위는 **Claude와 Codex만**이다. Antigravity는 하지 않는다 (훅 출력 형식 미확인).

## Change
- 새 모듈 `clew/core/session_length.py`: 입력 JSON(훅 stdin)에서 `transcript_path`와 `session_id`(없으면 transcript 파일 이름)를 읽고, 파일 크기(`os.stat`, 파일 내용은 읽지 않는다)로 판정한다. 계산 함수(크기 → 알림 글 또는 None)와 출력 함수를 나눈다.
- 임계 상수 2개: `WARN_BYTES = 1_500_000`(첫 알림), `STEP_BYTES = 1_000_000`(이후 이만큼 더 자랄 때마다 다시). 근거: carbon 보고의 위험 세션이 500KB ~ 1.8MB 구간이다. Claude 기록은 도구 결과를 담아 Antigravity보다 크므로 높게 잡았다. 값은 상수 한 곳에만 둔다 (설정 파일은 만들지 않는다).
- 한 임계 구간에 알림은 1번만 낸다. 매 턴 반복하지 않는다. 마지막 알림 구간 번호를 세션별로 작은 파일 1개에 쓴다 (`tempfile.gettempdir()` 아래 `clew-len-<session_id 해시 12자>`; `state.json` · 홈 설정은 쓰지 않는다). 파일을 못 읽거나 못 써도 예외로 죽지 않고 조용히 끝난다.
- 알림 글(한국어, 1줄, STE): `세션 기록이 <N>MB다. 매 턴 전체를 다시 읽어 토큰이 크게 든다. 지금 작업 단위를 끝내고 HANDOFF.md를 쓴 뒤 새 세션을 연다. 총괄 세션이면 /compact로 줄인다.` 에이전트 전용 이름(`Monitor` 등)은 쓰지 않는다.
- 설치: `clew/core/adapters.py`의 `EXTRA_NAMES` · `EXTRA_HOOKS`에 `session-length-claude`, `session-length-codex`를 더한다 (`token-gate-*`와 같은 방식). 이벤트는 각 에이전트의 사용자 입력 직전 이벤트(Claude `UserPromptSubmit`, Codex도 같은 이름이면 같게). 이벤트 이름은 `adapters.py`의 기존 항목과 `clew/core/signal.py`의 `turn_start` 매핑을 읽고 맞춘다. 출력은 일반 stdout 1줄이다 (기존 `notice`가 쓰는 방식과 같다). 확신이 없으면 보고서에 "미검증"으로 쓴다.
- `clew/core/hook.py`: `EXTRA_KINDS`와 `main()` 분기에 `session_length`를 더한다. `token_gate` 구현(`_extra_name` 포함)을 따라간다. 훅은 어떤 입력에도 예외로 죽지 않아야 한다.
- 시험 `tests/test_session_length.py` (임시 폴더 사용, 홈 설정 미접근, `ExtrasHome` 패턴): 임계 아래는 출력 없음 / 첫 임계 초과는 1줄 / 같은 구간 재호출은 출력 없음 / 임계를 1MB 더 넘으면 다시 1줄 / `transcript_path` 없음 · 존재하지 않는 파일 · 깨진 JSON · BOM · 잘못된 타입은 출력 없음 · 설치 · 제거 시험 (2개 에이전트) · 서브프로세스로 훅 실행 1건.

## Constraints
- Antigravity에는 설치하지 않는다. 실제 `clew init`을 실행하지 않는다. 홈 설정 파일을 쓰지 않는다.
- 쓰기 가능: `clew/core/session_length.py`(신규), `clew/core/hook.py`, `clew/core/adapters.py`, `tests/test_session_length.py`(신규), `tests/test_extras.py`(어댑터 표 단언만 갱신), 보고서 `docs/토큰_소모_분석/보고/lenfix.md`.
- 쓰기 금지: `clew/core/token_gate.py`와 `tests/test_token_gate.py` (끝난 작업, 읽기만), 그리고 다른 세션의 미커밋 파일(`clew/commands/*`, `clew/__main__.py`, `clew/core/cost.py`, `clew/core/profile_repo.py`, `clew/core/mcp.py` 등). 고칠 것이 보이면 보고서의 "막힌 점"에 쓴다.
- 가장 작은 변경. 새 설정 · 옵션 · 추상화를 만들지 않는다. push · 태그 · 커밋 · 비밀값 기록을 하지 않는다. 보고는 한국어.

## Acceptance
- `python -m unittest tests.test_session_length tests.test_extras tests.test_token_gate -v` 통과. `hook.py`를 쓰는 기존 시험(`tests/test_hook*.py` 등)도 찾아 돌려 통과시킨다. 전체 묶음은 돌리지 않아도 된다 (안 돌렸다고 보고서에 쓴다).
- 훅은 stdin이 비어도, 100MB 파일 크기여도, 깨진 JSON이어도 예외로 죽지 않는다.

## Report format
`docs/토큰_소모_분석/보고/lenfix.md` 맨 끝에 4칸: **확인한 것 / 확인하지 못한 것 / 바꾼 파일 / 막힌 점**. 이어서 린터 · 타입 검사 · 테스트 각각 "실행함 / 없음 / 실행하지 못함". `worker_done` 답은 5줄 이내.

## Model / effort
claude-sonnet-5-5, medium. 이유: 기존 `token-gate` 훅 구조를 따라가는 구현이다.

## Refs
`clew/core/token_gate.py`(구조 참고), `clew/core/hook.py`, `clew/core/adapters.py`, `clew/core/notice.py`, `docs/토큰_소모_분석/보고/gatefix.md`
