# M5-a 보고 (W3: 진단 · 비용 · 갱신)

## 확인한 것
- 테스트: **실행함.** `py -3 -m unittest discover -s tests` = 279개 통과, 실패 0, 건너뜀 0. 이 실행에는 그때 커밋 전이던 W4 파일도 들어 있었다.
- 그 뒤 `commands/cost.py`를 1줄 고쳤다 (`RecursionError` 처리). 이후에는 `test_doctor_cost` · `test_update` · `test_install` 68개만 다시 실행해 통과했다.
- 내 새 시험: `tests/test_doctor_cost.py` 22개, `tests/test_update.py` 13개.
- 린터: **없음** (`ruff` · `pyflakes` 미설치). 타입 검사: **없음** (`mypy` 미설치).
- `doctor`: 점검 표의 행마다 시험이 있다. 문제 → 종료 코드 1, 경고만 → 0. 60일 지난 신호는 경고 1줄이다. 점검 예외는 문제 1줄이 된다.
- `cost`: 환산식, `(sync 전)`, 18,000 · 24,000 경계.
- `update`: 임시 bare 업스트림, `socket.socket` 차단 상태. ff · 미리보기 · `profile/` 바이트와 `git log` 같음 · 거부 (로컬 변경 · 로컬 커밋 · 업스트림 없음 · detached · 저장소 아님 · fetch 실패) · 최신 0 · 취소 · sync 실패.
- `git_at`: `GIT_*` 제거, `GIT_TERMINAL_PROMPT=0`, 실패 · 시간 초과 · 실행 불가 → `GitError`.
- 시험 격리: `HOME` · `USERPROFILE` · `LOCALAPPDATA`는 임시 폴더, `CLAUDE_CONFIG_DIR` · `CODEX_HOME`은 지운다.

## 확인하지 못한 것
- 실제 저장소에서의 `wisp update` (실제 업스트림 fetch). PLAN U6이다.
- `update`의 `sync` 하위 프로세스는 가짜로 호출만 확인했다. 갱신한 코드로 실제 실행하지 않았다.
- `doctor`의 정리 후보 점검은 가짜 `lifecycle`로만 시험했다. W4의 실제 `candidates()`와의 연결은 통합 시험에서 확인해야 한다.
- 토큰 환산식은 근사다. 측정과 대조하지 않았다.

## 바꾼 파일
- `wisp/__main__.py`: 명령 7개 등록 (`2141cb4`)
- `wisp/core/profile_repo.py`: `git_at` (`d69bb8e`)
- `wisp/core/cost.py` · `wisp/commands/cost.py` · `wisp/core/update.py` · `wisp/commands/update.py` · `wisp/core/region.py`(`region_body`) · `tests/test_update.py` (`1984627`)
- `tests/test_install.py`: `test_healthy`에 준비 2줄과 import. 총괄이 조건부 승인했다 (`adb1bb5`)
- `wisp/core/doctor.py` · `wisp/commands/doctor.py` · `wisp/commands/cost.py` · `tests/test_doctor_cost.py` (`9c880d9`)

## 설계 메모 (계약 · PLAN에 없던 판단)
- `doctor.diagnose() -> (문제, 경고)`를 더했다. 경고 점검이 예외로 끝나면 문제로 세야 해서다. `check()` · `warnings()`는 계약 그대로다.
- `doctor` 출력의 `문제 없음 (Python · runtime.json · git)`을 `문제 없음`으로 줄였다. 점검 항목이 늘었다.
- `update.apply`는 `@{u}`가 아니라 미리보기에서 보인 커밋을 합친다. `HEAD`가 그 사이 바뀌었으면 거부한다.
- `sync`가 실패해도 스킬 안내와 되돌리기 줄은 출력한다.
- `doctor._cleanup`은 `lifecycle`을 `importlib`로 늦게 부른다. W4 커밋 전에 `init` · `doctor`가 죽지 않게 한 것이다 (`shortcut:` 주석).

## 막힌 점
- 없음. 워커 번호가 비어 있던 것과 `test_healthy` 충돌은 총괄에게 물어 풀었다.

## 범위 밖 발견 (고치지 않았다)
1. W4 커밋 뒤 `doctor._cleanup`의 늦은 import를 파일 위의 `from wisp.core import lifecycle`로 바꾼다.
2. 설치 직후(규칙 0건)에도 `정리 판정 보류` 경고가 나온다. PLAN 문구 그대로 만들었다. 개선안: 승인 규칙이 0건이면 보이지 않는다.
3. `git_at`의 오류 문장은 `args[0]`을 쓴다. `-c`로 시작하는 호출(팩 clone)은 `git -c 실패`로 보인다. 개선안: 첫 하위 명령 이름을 쓴다.
4. `wisp/core/doctor.py`는 환경 점검, 훅 상태, 점검 표를 함께 담아 길어졌다. 개선안: 점검 표를 `doctor_checks.py`로 나눈다 (소유 표에 없는 새 파일이라 만들지 않았다).
