# M4-a 보고 (W1 승인 명령)

커밋: `83cd390` feat: M4-a edit · later · 주간 카운터 · 알림 모듈 스텁 · 제출 used 읽기

## 확인한 것
- `wisp edit` · `wisp later`, `pending`의 "나중에" 표시, `stats.py`, `notice.py`, `proposal.revise` · `read_submission`, `pending.snooze`.
- 분할 문서 4절 W1 행 5개의 시험.
- 추가 항목: `pending --show`가 `RecursionError`를 잡는다. 본문의 방향 제어 문자(U+202A ~ U+202E, U+2066 ~ U+2069)를 `text 오류`로 거부한다.
- 테스트: **실행함.** `py -3 -m unittest discover -s tests` = 244개 통과 · 실패 0 · 건너뜀 0. 실행 시점의 작업 폴더에는 다른 워커의 미커밋 파일이 있었다.
- 린터: **없음** (`ruff` · `pyflakes` 미설치). 타입 검사: **없음** (`mypy` 미설치).

## 설계 · 구현 선택
- `edit`는 큐 파일 안의 `id`가 명령의 id와 다르면 거부한다. 다르면 `pending.write`가 다른 큐 파일을 덮어쓴다.
- `pending.replace_json`을 빼냈다. `stats.json`도 같은 원자적 교체를 쓴다.
- `stats.read`는 파일을 **읽지 못하면 `OSError`를 올린다.** 없는 파일 · 깨진 파일은 0이다.
- 12주 정리의 기준은 `bump`의 `now`다. 시계가 뒤로 가면 그보다 뒤의 주는 지워진다.

## 확인하지 못한 것
- 실제 메모장 · 실제 `%EDITOR%` (U8). 시험은 가짜 편집기 · 가짜 시계를 쓴다.
- Windows에서 `EDITOR=code --wait`처럼 `.cmd` 파일을 이름만 쓰면 `subprocess.run`이 찾지 못할 것으로 본다. 이때 "편집기를 열지 못했다"가 나온다. 실행해 보지 않았다.

## 바꾼 파일
- 신규: `wisp/commands/edit.py`, `wisp/commands/later.py`, `wisp/core/stats.py`, `wisp/core/notice.py`, `tests/test_edit_later.py`, `tests/test_stats_notice.py`
- 수정: `wisp/commands/{approve,reject,pending}.py`, `wisp/core/{proposal,pending}.py`, `tests/test_evolve.py` (빈 `proposals` 행 제거)

## 막힌 점
- 없다. 지시서의 워커 번호가 `W{N}`이어서 총괄에게 물었고 "W1"을 받았다.

## 범위 밖 발견 (고치지 않았다)
1. `wisp/commands/report.py` (W2): `stats.read`가 `OSError`면 종료 코드 1이다. PLAN "`stats.json`" 행은 경고 1줄 · 종료 코드 불변이다. 개선안: 경고를 내고 0으로 계산한다.
2. `wisp/core/datastore.py` `show` (W2): `stats.read`의 `OSError`를 항목 단위로 잡지 않는다. 개선안: 그 줄만 "읽지 못했다"로 바꾼다.
3. `summary`의 방향 제어 문자는 거부하지 않는다 (지시는 본문만). 확인 화면은 `?`로 바꾸지만 `evolve --submit`의 `저장:` 줄은 원문을 출력한다. 개선안: `build`의 summary 검사에도 같은 집합을 쓴다.
4. `edit --text`에 지금 본문과 같은 값을 주면 승인되고 `edit` +1이다 (PLAN은 편집기의 무변경만 정한다). 개선안: 같으면 "바뀐 내용이 없다"로 끝낸다.
5. `approve`가 `CommittedNotSynced`로 끝나면 커밋은 됐지만 카운터를 올리지 않는다 ("성공 직후" 계약). 개선안: PLAN에서 정한다.
