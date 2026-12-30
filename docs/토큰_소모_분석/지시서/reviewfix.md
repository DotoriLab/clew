# 지시서: gatefix · lenfix 코드 검토 지적 6건 수정 (reviewfix)

범위 파일: `clew/core/token_gate.py`, `clew/core/session_length.py`, `clew/core/hook.py`, `clew/core/adapters.py`, `clew/commands/` 중 설치 미리보기 출력(필요한 경우만), `tests/test_token_gate.py`, `tests/test_session_length.py`, `tests/test_extras.py`. 그 밖의 파일은 고치지 않는다 (다른 세션의 미커밋 작업: `init.py`, `cost.py`, `profile_repo.py`, `mcp.py`, `__main__.py`, `tests/test_doctor_cost.py` 등. 미리보기 출력이 거기에 있으면 고치지 말고 보고서에 위치만 쓴다).

먼저 `docs/토큰_소모_분석/보고/gatefix.md`와 `lenfix.md`를 읽는다.

## 수정 6건 (각각 시험을 먼저 추가한다)

1. **[중요] 거부 모델 우회** (`token_gate.py` `_denied_model`): `fable[1m]`, `Fable[1m]`, `claude-fable-5[1m]` 같은 `[...]` 접미사가 붙으면 통과한다. 접미사(`[...]`, `@버전`, 쉼표 뒤)를 먼저 떼고 비교한다. 단 `fablex`, `unfable` 같은 다른 이름은 계속 통과해야 한다 (기존 시험 유지). Agent 호출의 `model`과 `worker-start --model` 둘 다 같은 함수를 지나는지 확인한다.
2. **[중요] sleep 오탐** (`_scan`): 
   - `&`로 배경에 보내는 명령(`sleep 60 &`, `(sleep 60 && notify) &`)은 합산에서 뺀다.
   - `timeout N sleep M`은 `min(N, M)`으로 센다.
   - 서로 다른 분기(`||`, `if/else`, `case`)의 sleep을 더하는 것은 한계로 문서화한다: 코드 주석 `shortcut: <한계>, <올릴 때>` 1줄. 분기를 구분하는 것이 짧게 안 되면 하지 않는다.
   - 기존 거부 사례(연속 `sleep 20; sleep 20`, 래퍼, 셸 `-lc`, 별칭, heredoc 안의 문구는 무시)는 모두 그대로 통과해야 한다.
3. **[사소] Antigravity 훅 미검증 표시** (`adapters.py`): `token-gate-antigravity`의 PreToolUse 이벤트 이름 · 입력 모양 · 거부 JSON은 실제 Antigravity에서 검증되지 않았다. 기존 `STATUS` 표(미검증 표시 방식)를 따라 "미검증"으로 표시한다. 삭제하지 않는다. `doctor` · 목록 출력에 그 표시가 보이는지 확인한다.
4. **[사소] session_length 분리** (`session_length.py` `_check`): 입력 추출 · 상태 읽기/쓰기 · 판정을 함수로 나눈다. 판정은 순수 함수로 (`zone`은 이미 순수). 임시 상태 파일이 쌓이는 한계는 `shortcut:` 주석 1줄로 적는다 (정리 코드는 만들지 않는다). 동작은 그대로여야 한다.
5. **[사소] hook.py**: `EXTRA_STDIN_SECONDS =5.0` → `EXTRA_STDIN_SECONDS = 5.0`. `main`의 kind · 에이전트 허용 조건이 `adapters.EXTRA_HOOKS`와 따로 관리되는 부분을 한 표로 합친다 (예: `EXTRA_AGENTS = {kind: 허용 에이전트}` 1개를 두고 `main`이 그 표를 본다). `adapters`의 표와 어긋나면 실패하는 시험 1개를 추가한다.
6. **[사소] 셸 훅 비용 안내**: `token-gate-claude`는 셸 호출마다 파이썬 프로세스를 띄운다. 켤 때 보이는 설치 미리보기(또는 훅 설명 문자열)에 "모든 셸 호출 직전에 훅 1회 실행" 1줄을 더한다. 미리보기를 만드는 코드가 범위 밖 파일에 있으면 `adapters.py`의 설명 문자열까지만 고치고 위치를 보고한다.

## 확인할 것
- `python -m unittest tests.test_token_gate tests.test_session_length tests.test_extras tests.test_hook tests.test_notice_hook tests.test_codex_hook_shell tests.test_extra_files tests.test_legacy` 전부 통과.
- 직접 입력: `_denied_model('fable[1m]')` → 거부, `_scan('sleep 60 &')` → 합산 0, `_scan('timeout 5 sleep 100')` → 5.
- 린터 · 타입 검사는 있으면 실행하고, 없으면 "실행하지 못함"으로 쓴다. 전체 묶음(`python -m unittest`)은 120초 넘게 걸린다. 백그라운드로 돌려 결과를 본다.

## 하지 않는 것
push · 커밋 · 태그 · 화면 캡처 없음. 지시서 범위 밖 파일 수정 없음. 사용자 설정(`~/.claude` 등) 수정 없음.

## 보고
`docs/토큰_소모_분석/보고/reviewfix.md`에 지적 6건 각각 (고친 내용, 추가한 시험, 확인 결과), 한계, 바꾼 파일, 검증 도구 3종 (실행함 / 없음 / 실행하지 못함)을 쓴다. 끝나면 한국어로 worker_done을 보낸다.
