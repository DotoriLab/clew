# reviewfix: gatefix · lenfix 검토 지적 6건 수정

## 지적별 결과

| # | 고친 내용 | 추가한 시험 | 확인 |
|---|---|---|---|
| 1 | `_denied_model`이 `[...]` · `@버전` · 쉼표 뒤 접미사를 떼고 비교한다. Agent의 `model`과 `worker-start --model` 둘 다 이 함수를 지난다 | `test_token_gate.test_model_suffix_does_not_bypass` | `fable[1m]` → `fable` 거부. `fablex` · `unfable[1m]`은 통과 |
| 2 | `_commands`가 (단어, 배경 여부)를 돌려준다. 홑 `&`로 끝나는 목록 · 그룹은 sleep 합산에서 뺀다 (`&&` · `&>` · `>&`는 배경 아님). `_strip_prefix`가 `timeout` 제한을 돌려주고 `min(제한, sleep)`으로 센다. 배경 명령의 `worker-start --model`은 계속 검사한다 | `test_background_and_timeout_sleep` | `sleep 60 &` → 0, `(sleep 60 && notify) &` → 0, `timeout 5 sleep 100` → 5. 기존 거부 사례 전부 통과 |
| 3 | `adapters.UNVERIFIED_EXTRAS = ("token-gate-antigravity",)` 추가. `doctor.hook_status` 줄에 ` (미검증)`을 붙인다. 판정용 state 값("없음" 등)은 바꾸지 않는다 | `test_extras.test_unverified_extra_is_marked_in_doctor_line`, `test_unverified_extra_and_cost_note_are_declared` | doctor 줄에 `token-gate-antigravity 설치됨 (미검증)` 표시. 꺼짐에는 표시 없음 |
| 4 | `session_length._check`를 `_extract`(입력) · `_remember`(상태 쓰기) · 판정으로 나눴다. 임시 파일이 쌓이는 한계는 `shortcut:` 주석 1줄 | 기존 `Notice` · `BadInput` 시험이 동작 동일을 확인 (새 시험 없음: 동작 불변) | 통과 |
| 5 | `EXTRA_STDIN_SECONDS = 5.0`. `hook.EXTRA_AGENTS = {kind: 에이전트}` 1표를 두고 `main`이 그 표를 본다. `PER_AGENT_KINDS`는 표에서 계산한다 | `test_extras.test_hook_agent_table_matches_adapters` (표가 `adapters.EXTRA_HOOKS`와 어긋나면 실패) | 통과 |
| 6 | `adapters.EXTRA_COST_NOTES["token-gate-claude"] = "모든 셸 호출 직전에 훅 1회 실행 (파이썬 프로세스 1개)"` 추가 | 같은 시험 (문구 존재) | 문구는 정의만 했다. 미리보기에 아직 안 나온다 (아래) |

## 한계 · 남은 일
- **6번 미완 연결**: 미리보기를 만드는 `clew/commands/init.py`의 `_extra_target`(111행)은 범위 밖(다른 세션의 미커밋 파일)이라 고치지 않았다. 그 함수에서 `adapters.EXTRA_COST_NOTES.get(name)`을 붙이면 된다.
- 2번: `||` · if/else · case의 서로 다른 분기 sleep은 합산한다 (코드에 `shortcut:` 주석). `sleep $N` 등 정적 분석 한계는 그대로다.
- 3번: 지시서 범위 목록에 없는 `clew/core/doctor.py`를 2줄 고쳤다 (표시를 보이게 하는 데 필요). 승인 시 되돌릴 수 있다.
- 4번: 임시 상태 파일 정리 코드는 만들지 않았다.

## 바꾼 파일
`clew/core/token_gate.py`, `clew/core/session_length.py`, `clew/core/hook.py`, `clew/core/adapters.py`, `clew/core/doctor.py`, `tests/test_token_gate.py`, `tests/test_extras.py`

## 검증
- 지정 8개 묶음 `python -m unittest tests.test_token_gate tests.test_session_length tests.test_extras tests.test_hook tests.test_notice_hook tests.test_codex_hook_shell tests.test_extra_files tests.test_legacy`: 140개 통과 (실행함)
- 전체 `python -m unittest`: 10분을 넘겨 백그라운드로 돌렸다. 결과는 worker_done 시점에 미확인이면 "미확인"으로 쓴다
- 린터(ruff): 실행하지 못함 (미설치)
- 타입 검사(mypy): 실행하지 못함 (미설치)
- 테스트: 실행함
