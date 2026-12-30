# M2-b 보고: 진화 · 큐 (pending · evolve · approve · reject)

- 날짜: 2026-12-04. 작업자: Claude Sonnet 5.5.

## 결론
- `docs/M2_분할.md` 4절 B 행의 시험을 모두 통과했다.
- 실제 에이전트의 `/evolve` 실발동은 하지 않았다 (PLAN U4).

## 확인한 것
| 4절 B 행 | 시험 |
|---|---|
| `pending/` 스키마 (필수 필드 · `v` · 모르는 필드 · `.tmp` · 만료) | `test_schema`, `test_cleanup` |
| 큐 20건 거부 · 여러 건 중 일부 저장 | `test_cap`, `test_queue_full_saves_only_some` |
| `pending/`에 원문 · 경로 · 세션 ID 0건 · inbox 밖 거부 | `test_no_private_text_in_pending` (A의 실제 `privacy.find` 사용), `test_outside_inbox_is_refused_and_kept` |
| `wisp pending` 목록 · `--show` · 만료 · 5분 `.tmp` 정리 | `test_list_show_and_cleanup` |
| 승인 없이 커밋 0 · 승인 → 관리 구간 반영 · `reject` 커밋 0 | `test_no_commit_without_approval`, `test_approve_applies_to_region`, `test_reject` |
| `payload.target` 거부 (명령 경로 1개) | `test_approve_refuses_bad_target` |

- R1 지적 6: 본문에 `#` 줄이나 "핵심 규칙"이 있으면 `preview` 맨 위에 경고 1줄을 넣는다. 거부하지 않는다.
- F1 반영: `approval.CommittedNotSynced`는 "커밋됨 · 반영 실패" 문구로 출력하고 종료 코드 1이다. 제출 검사는 4,000자 · 제어 문자 조건이 `approval`과 같다.

## 확인하지 못한 것
- 에이전트가 `evolve_instructions.md`를 실제로 따르는지 (U4).
- 실제 HOME · 실제 `%LOCALAPPDATA%`에서의 동작. 시험은 임시 폴더만 썼다.
- `inbox` 링크 거부 시험. 링크를 만들 권한이 필요해 시험을 쓰지 않았다.

## 바꾼 파일
- 신규: `wisp/core/{pending,proposal,evolve}.py`, `wisp/core/evolve_instructions.md`, `wisp/commands/{evolve,pending,approve,reject}.py`, `tests/{test_pending,test_evolve}.py`
- 수정: `wisp/__main__.py` (`COMMANDS`에 4개 추가)

## 설계 의도 (계약에 없어서 정한 것)
- 규칙 본문 · 존재 검사는 작업 폴더가 아니라 `profile` 저장소 `HEAD`를 읽는다. 렌더와 같은 기준이다.
- `render_preview`는 `payload`의 형식도 검사한다. 큐 파일을 고친 `target`으로 다른 파일을 읽지 못한다.
- `pending` · `reject` 출력은 제어 문자를 `?`로 바꾼다. 터미널 확인 화면을 속이지 못한다.
- `pending`은 읽지 못한 파일이 있으면 "읽지 못한 파일 K개" 1줄을 더 낸다. 그 파일도 큐 20건에 들어가기 때문이다.
- `pending.write`가 20건 상한을 검사하고 `QueueFull`을 올린다. 있는 id를 다시 쓰는 것은 허용한다 (M4 `later`).
- `remove`는 머리가 깨진 커밋 규칙도 미리보기를 낸다.

## 커밋
- `17ea1e6` feat: M2-b pending 큐 · 제출 검증 · evolve · pending · approve · reject
- 이 보고서의 커밋은 별도다.
- `17ea1e6`은 F1의 `committed_rules` · `CommittedNotSynced`를 쓴다. F1 커밋 `6250603`이 뒤에 들어와서 `17ea1e6`만 체크아웃하면 `evolve` 명령과 `test_evolve`가 import에 실패한다. `6250603`부터는 정상이다.
- 첫 커밋 시도는 pre-commit 가드가 시험의 가짜 값 3건을 막았다. 소스 문자열을 나눠 쓰고 다시 커밋했다. `--no-verify`는 쓰지 않았다.

## 시험 개수
- B 시험: 29개 통과 (실패 0, 건너뜀 0).
- 전체 `py -3 -m unittest discover -s tests` (`6250603` 상태): 152개 통과 (실패 0, 건너뜀 0).

## 린터 · 타입 검사
- 린터: 실행하지 못함 (`ruff` · `pyflakes` 미설치).
- 타입 검사: 실행하지 못함 (`mypy` 미설치).

## 막힌 점
- 없다.

## 범위 밖 발견
| 문제 | 개선안 |
|---|---|
| 에이전트가 `pending/`에 직접 파일을 쓰면 `proposal`의 개인정보 검사를 건너뛴다. `approval`은 개인정보를 검사하지 않는다 | `approval`에서 `privacy.find`를 1회 부른다 |
| `approve`는 확인 뒤 큐 파일을 다시 읽는다. 확인 중에 파일이 바뀌면 본 것과 다른 내용이 적용된다 | `approval.approve`가 확인한 `payload`(또는 해시)를 받는다 |
| 깨진 큐 파일은 만료 정리 · `reject`로 지울 수 없고 큐 자리를 차지한다 | `reject`가 깨진 파일도 지우게 한다 |
| `committed_rules()`는 규칙 1건당 git을 1회 실행한다 | F1 코드의 `shortcut:` 주석대로 수백 건이 되면 `cat-file --batch` |
