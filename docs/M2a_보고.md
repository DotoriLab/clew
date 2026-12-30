# M2-A 보고: 신호 (훅 · 거르기 · 신호 파일 · salt)

2026-12-04. 계약: `docs/M2_분할.md` 3절 "A가 제공한다". 계약은 바꾸지 않았다.

## 확인한 것
4절의 A 행 6개를 임시 HOME · 임시 `LOCALAPPDATA`에서 시험했다. 모두 통과했다.

| 완료 기준 | 시험 |
|---|---|
| 훅 입력 샘플 → 해당 `signals.<agent>.jsonl`에 1줄, 파일이 섞이지 않음 | `test_hook.HookTest.test_each_agent_writes_only_its_file` (Codex는 문서 키 샘플) |
| 원문 · `cwd` · 세션 ID 0건 (100건) | `test_no_raw_text_in_100_samples` (`privacy.find` + 원문 문자열 검색) |
| `state.json` · `pending/` 바이트 같음 | `test_state_and_pending_untouched` |
| 시간 상한 초과 → 0줄 | `test_over_budget_writes_nothing`, `test_stdin_without_eof_is_abandoned`, `ScriptTest.test_stdin_never_closed` |
| 결함 주입 → exit 0 · 출력 0 | `ScriptTest` (깨진 stdin · 쓰기 예외 · 잘못된 인자 · `salt` 없음. subprocess) |
| 60일 삭제 · 집계 · `quick_retry` | `test_signal.StoreTest` |

### 훅 1회 실행 시간 (20회, 이 PC, Python 3.12.10, 20회 모두 신호 1줄 · 출력 0 · exit 0)
| 측정 | 중앙값 | 최댓값 |
|---|---|---|
| 프로세스 전체, `py -3 -X utf8 wisp-hook.py` | 101ms | 171ms |
| 프로세스 전체, Python 절대 경로 | 76ms | 148ms |
| `hook.main()`만 (같은 프로세스에서 반복, 상한 100ms 대상) | 1.06ms | 2.27ms |

- `main()`만 잰 값은 stdin이 `BytesIO`다. 에이전트가 주는 실제 파이프의 EOF 지연은 포함하지 않는다.
- 프로세스 전체 값은 부하 · 캐시에 따라 변한다. PLAN의 `py -3 -c pass` 166 ~ 359ms보다 낮게 나왔다.

## 확인하지 못한 것
- 실제 에이전트의 훅 발동 · 실제 stdin 키와 값 (U3). `permission_mode` 허용 값과 Antigravity 필드 값도 같다.
- 에이전트가 훅의 빈 stdout을 정상으로 받는지 (U3).
- Codex 입력 키 (문서 기준 샘플만 썼다).
- 여러 훅이 동시에 append할 때의 유실. Windows의 `"ab"`는 프로세스 사이에서 원자적이지 않을 수 있다 (PLAN "유실 허용". 측정하지 않았다).

## 바꾼 파일
- `wisp-hook.py` (신규)
- `wisp/core/paths.py` (함수 5개 추가, `import os`)
- `wisp/core/{hook,signal,signal_store,privacy,state}.py` (신규)
- `tests/{test_hook,test_signal}.py` (신규)
- `docs/M2a_보고.md`

계약 밖에서 더한 것: `signal_store.encode(record)` (훅의 개인정보 검사와 `append`가 같은 줄을 본다), `signal.TS_FORMAT`.

계약이 정하지 않아 정한 것:
- `ensure_salt`: 형식이 틀린 salt · 깨진 `state.json`은 "salt 없음"이다. 새로 쓴다. 읽기 `OSError`는 올리고 쓰지 않는다.
- `prune`: `ts`를 읽을 수 없는 깨진 줄은 남긴다. 잠긴 파일은 건너뛴다 (명령을 막지 않는다).
- `aggregate`: 기간은 `now - days`부터다 (날짜 경계가 아니라 시각 기준).

## 커밋
- `a006817` feat: M2-a 로컬 경로 함수 (signals · state · inbox)
- `26a0ef7` feat: M2-a 신호 훅 · 거르기 · 신호 파일 · 개인정보 검사 · salt
- 이 보고서의 커밋은 `git log`에서 `docs: M2-a 보고`를 본다.

## 시험 개수
- A 시험 (`tests.test_signal` · `tests.test_hook`): 27개 통과 · 실패 0 · 건너뜀 0.
- 전체 `discover -s tests`: 90개 중 통과 87 · 실패 1 · 오류 2 · 건너뜀 0.
  - 실패 · 오류: `commands/rollback.py`의 `ImportError`, `test_core`의 `test_render_order_and_agent_scope` · `test_layout_count_rules_and_repeat_init`.
  - 측정할 때 F1이 해당 파일을 커밋 전 상태로 고치고 있었다. A의 파일은 관련이 없다. 총괄이 F1 · B · C 종료 뒤 다시 실행한다.

## 린터 · 타입 검사
- 린터: 실행하지 못함 (ruff 없음).
- 타입 검사: 실행하지 못함 (mypy · pyright 없음).

## 막힌 점
없음.

## 범위 밖 발견
- F1의 `wisp/core/atomic.py` (측정 때 미커밋)의 `write_atomic`과 `state._write_salt` · `signal_store._prune_file`의 "임시 파일 → 교체"가 겹친다. 개선안: F1 커밋 뒤 두 곳을 `write_atomic(…, backup=False)`로 바꾼다. 단, `atomic.py`의 임시 이름에 PID가 없어 동시 실행끼리 겹친다. 먼저 PID를 넣는다.
- M4가 `consent` · `pause`를 넣으면 깨진 `state.json`을 `ensure_salt`가 덮어쓸 때 `pause`를 잃는다. 개선안: M4에서 깨진 파일을 백업하거나 오류로 알린다 (`state.py`에 `shortcut:` 주석).
- `signals.*.jsonl`의 깨진 줄은 지워지지 않고 남는다. 개선안: PLAN에서 정하면 `prune`이 같이 지운다.
