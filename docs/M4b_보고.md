# M4-b 보고 (W2: 개인정보 · 보고)

커밋: `aff5777` feat: M4-b 경로 함수 3개 / `1a36e70` feat: M4-b 개인정보 · 보고

## 확인한 것
- `py -3 -m unittest tests.test_privacy_cmd tests.test_hook` (커밋 뒤, W3의 `cost.py`가 작업 폴더에 있는 상태): 38개 통과, 실패 0, 건너뜀 0.
- `tests.test_privacy_cmd tests.test_hook tests.test_signal tests.test_approval_fix tests.test_core tests.test_pending` (커밋 전): 98개 통과.
- 전체 `discover` (커밋 전, W1 · W3 작업 중): 244개 실행, 오류 1, 실패 0, 건너뜀 0. 오류는 W1의 미커밋 `test_stats_notice.StatsTest.test_format_and_read` (`KeyError: '2026-W49'`)다.
- 분할 문서 4절의 W2 행: 멈춤 · `state.json` · `wipe` · `show` · `status_line` · `report`.
- 추가 항목: `approval`의 방향 제어 문자 거부, `remove` 대상 검사를 profile `HEAD`에서 함.
- 저장소의 `.py` · `.md`에 방향 제어 문자 원본 바이트가 없다 (`grep`).
- 시험은 임시 HOME · LOCALAPPDATA에서만 했다. `CLAUDE_CONFIG_DIR` · `CODEX_HOME`은 시험에서 지웠다.

검사 도구: 린터 = 없음 (`ruff` · `pyflakes` 미설치) / 타입 검사 = 없음 (`mypy` 미설치) / 테스트 = 실행함.

## 확인하지 못한 것
- `lifecycle.py`(W4)가 아직 없다. 시험은 가짜를 쓴다. W4 커밋 전에는 `wisp privacy`의 모든 하위 명령이 `ImportError`다.
- 커밋 `1a36e70`은 W1의 `notice` · `stats` · `pending.is_snoozed`와 W3의 `cost`를 import한다. 이 커밋 시점에는 그 파일들이 미커밋이었다. W1 · W3 커밋 뒤 전체 시험을 다시 해야 한다.
- 실제 데이터의 `pause` · `wipe` (U9)는 하지 않았다.

## 바꾼 파일
- 신규: `wisp/core/status.py`, `wisp/core/datastore.py`, `wisp/commands/privacy.py`, `wisp/commands/report.py`, `tests/test_privacy_cmd.py`
- 수정: `wisp/core/{paths,state,hook,signal_store,atomic,approval}.py`, `wisp/commands/init.py` (안내 1줄), `tests/test_hook.py` (멈춤 시험 2개)

## 계약 · PLAN과 다르게 한 것 (총괄 확인)
- `privacy consent`는 `confirm()`을 쓰지 않는다. PLAN의 출력은 `동의할까? [y/N]`이고 `confirm()`의 문구는 `진행할까?`다. PLAN을 따랐다. 입력이 없으면(EOF) `아니오`를 기록한다.
- `consent` 안내에 "동의 기록은 수집을 켜거나 끄지 않는다" 1줄을 더했다 (J13 결정 전의 동작).
- `wipe`는 `local_dir` 자체가 링크 · 정션이어도 그 안(신호 · 알림 시각 · 카운터 · 사용 기록)을 지우지 않는다.
- `show`의 "대기 제안 n건"의 n은 `notice.active_count`(미룬 건 제외)이고 k는 미룬 건이다.
- `show`의 `저장 위치` 줄은 경로를 담으므로 `privacy.find` 시험에서 뺐다.
- `tests/test_privacy_cmd.py`는 `cost` · `lifecycle`이 없을 때만 import 동안 가짜를 끼운다. W4 커밋 뒤에는 이 블록을 지워도 된다.

## 막힌 점
- 없음.

## 범위 밖 발견 (고치지 않았다)
- `state._write`와 `pending.replace_json`이 같은 일을 한다. `state._write`는 `PermissionError` 재시도가 없어, 다른 프로세스가 `state.json`을 읽는 순간에 `privacy pause`가 실패할 수 있다 (종료 코드 1). 개선: `state`가 재시도를 쓰는 공통 함수를 부른다.
- 시각 형식 정규식 · 상수가 `state._STAMP` · `datastore._STAMP` · `signal.TS_FORMAT` · `pending.TIME_FORMAT`에 나뉘어 있다. 개선: 시각 형식 모듈 1개로 모은다.
- `wipe` 대상에 `stats.json.<pid>.tmp` · `rule_use.json.<pid>.tmp`가 없다 (PLAN 대상 정의대로). 개선: PLAN 대상에 더한다.
- Edit 도구는 `‮` 표기를 보이지 않는 실제 문자로 바꿔 쓴다. 방향 제어 문자 정규식은 `chr()`로 썼다. W1의 `proposal.py`에서도 같은 문제가 날 수 있다 (지금은 원본 바이트 없음).
