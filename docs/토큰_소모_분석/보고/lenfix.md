# lenfix — 세션 길이 알림 (Claude · Codex)

대화 기록 파일이 1.5MB를 넘으면 다음 사용자 입력 때 1줄을 알린다. 이후 1MB 더 자랄 때마다 다시 알린다. 같은 구간에서는 1번만 알린다.

## 구현 요약
- `clew/core/session_length.py` (신규): `zone(size)`, `message(size)`는 값만 돌려준다. `main(raw, out)`만 입출력을 한다. 파일 크기는 `os.stat`으로만 본다.
- 구간 번호는 `tempfile.gettempdir()/clew-len-<sha256 12자>`에 쓴다. 키는 `session_id`이고, 없거나 문자열이 아니면 기록 파일 이름이다.
- 임계 상수 `WARN_BYTES`, `STEP_BYTES`는 모듈 상단 한 곳에만 있다.
- `hook.py`: `EXTRA_KINDS`에 `session_length`를 더했다. `PER_AGENT_KINDS`로 `_extra_name`을 일반화했다. 이 훅은 Claude · Codex만 받는다 (Antigravity는 거부).
- `adapters.py`: `session-length-claude`, `session-length-codex`를 `UserPromptSubmit` 이벤트로 더했다. 출력은 일반 stdout 1줄이다.

## 확인한 것
- 구간 경계 (`WARN-1`=0, `WARN`=1, `WARN+STEP`=2), 같은 구간 재호출 무출력, 1MB 더 넘으면 재출력.
- 나쁜 입력 16종 (빈 글, 깨진 JSON, BOM, `null`, 잘못된 타입, 없는 파일, 폴더, NUL 문자 경로 등)은 출력 없이 끝난다. 잘못된 `session_id` 타입은 파일 이름으로 대신한다.
- 100MB 희소 파일에서도 죽지 않고 알린다 (내용을 읽지 않는다). 상태 파일 쓰기 실패 시에도 죽지 않고 알린다.
- 서브프로세스(`clew-hook.py claude session_length`): 첫 호출 1줄, 같은 구간 무출력, 꺼진 에이전트 무출력, 빈 stdin · 깨진 바이트 무출력, 종료 코드 0, stderr 비어 있음. Antigravity는 무출력.
- 설치 · 제거: `--with` / `--without`가 에이전트마다 따로 켜고 끈다 (임시 HOME).
- 통과한 시험: `tests.test_session_length`, `test_extras`, `test_token_gate`, `test_hook`, `test_notice_hook`, `test_codex_hook_shell`, `test_extra_files`, `test_doctor_cost`, `test_legacy` (모두 OK).

## 확인하지 못한 것
- Claude · Codex 실제 세션에서 `UserPromptSubmit` stdout이 모델 문맥에 들어가는지는 **미검증**이다. 기존 `notice`가 같은 방식을 쓴다. Codex는 `adapters.STATUS`가 이미 "미검증"이다.
- 입력 JSON에 `transcript_path`가 실제로 오는지는 에이전트 문서 기준이다. 실제 입력은 보지 못했다.
- 전체 시험 묶음은 돌리지 않았다.
- 임계값(1.5MB / 1MB)은 지시서의 근거만 따랐다. 실측으로 맞추지 않았다.

## 바꾼 파일
- `clew/core/session_length.py` (신규)
- `clew/core/hook.py`
- `clew/core/adapters.py`
- `tests/test_session_length.py` (신규)
- `tests/test_extras.py` (어댑터 표 단언에 `UserPromptSubmit` 1개 추가)
- `docs/토큰_소모_분석/보고/lenfix.md` (이 파일)

## 막힌 점
- 없음. 참고: `UserPromptSubmit`에는 이제 `turn_start`(신호 수집 · 알림)와 `session_length`가 둘 다 걸린다. 같은 이벤트에서 훅 2개가 따로 돈다.
- 참고: 상태 파일은 임시 폴더에 남는다. 정리는 운영체제의 임시 폴더 정리에 맡겼다.

## 검증 도구
- 린터: 실행하지 못함 (`ruff` 없음)
- 타입 검사: 실행하지 못함 (`mypy` 없음)
- 테스트: 실행함 (위 목록, 전체 묶음 제외)
