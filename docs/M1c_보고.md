# M1-c 보고: pre-commit 개인정보 가드

## 확인한 것
- 가드를 설치했다: `git config --local core.hooksPath tools/hooks`. 전역 설정은 바꾸지 않았다.
- 임시 저장소의 실제 커밋에서 가짜 샘플이 막힌다. 설치 뒤에 시험을 다시 돌렸다. 이 저장소에는 시험 커밋을 만들지 않았다.
- 이 저장소에서 `git hook run pre-commit`이 종료 코드 0이다. 설치 뒤의 커밋이 훅을 거쳐 통과했다.
- 다른 워커의 미커밋 · 미추적 파일을 미리 검사했다. 오탐은 0건이다 (검사 시점 기준).

## 확인하지 못한 것
- Linux · macOS에서의 실행. 훅은 `py -3`을 쓴다 (Windows 개발 저장소 전용).
- 다른 워커가 검사 뒤에 쓰는 파일의 오탐.

## 정한 것
- `user@example.com`은 통과시킨다. 문서용 예약 도메인(RFC 2606)은 실제 사람을 가리키지 않는다.
- `noreply@…`, `git@…`, `users.noreply.github.com`, `.local` · `.test` · `.invalid` 도메인도 통과시킨다.
- `<user>`, `<이름>`, `%USERNAME%`, `$USER`, `Users\me` 같은 자리표시 경로는 통과시킨다.
- 흔한 낱말 계정명(`user`, `admin`, `root` 등)과 2자 이하는 사용자명 검사에서 뺀다. 개인 경로 검사는 그대로다.
- 출력은 `파일:줄: 종류`만이다. 값은 출력하지 않는다.

## 바꾼 파일
- `wisp/core/guard.py`: 패턴과 `scan(text, users)` 순수 함수
- `tools/pre_commit.py`: staged 검사와 `--all`
- `tools/hooks/pre-commit`, `tools/.gitattributes` (훅의 LF 고정)
- `tests/test_guard.py`
- `m0/a/out/report.md`: 사용자명 낱말 1개를 `<user>`로 바꿨다
- `.git/config`: `core.hooksPath` 1키

## 커밋
- `8add98a` feat: M1-c pre-commit 개인정보 가드
- `fa5f8bf` fix: M1-c pre-commit 훅에 실행 권한 기록
- 이 보고서의 커밋은 별도다.

## 시험
- 명령: `py -3 -m unittest tests.test_guard`
- 결과: 11개 통과, 실패 0, 건너뜀 0

| M1 완료 기준 항목 | 시험 |
|---|---|
| 이메일 · 토큰 · 사용자명 · 개인 경로를 막는다 | `ScanTest.test_blocks_samples`, `HookTest.test_blocks_korean_file_name`, `test_blocks_os_user_from_environment` |
| 정상 문서 오탐 0 | `ScanTest.test_passes_normal_text` |
| staged blob 기준 · 추가된 줄만 | `test_checks_staged_blob_not_work_tree`, `test_only_added_lines` |
| 이진 · 삭제만 · 한글 파일 이름 | `test_binary_and_clean_text_pass`, `test_only_added_lines`, `test_blocks_korean_file_name` |

## 린터 · 타입 검사
- 린터: 없음 (`ruff`, `flake8` 미설치)
- 타입 검사: 없음 (`mypy`, `pyright` 미설치)

## `--all` 결과 (추적 파일, 치환 뒤)
| 파일 | 건수 | 줄 · 종류 |
|---|---|---|
| `research/12_plan_v03_반영보고.md` | 1 | 5행 사용자명 |
| `research/14_plan_v04_반영보고.md` | 1 | 9행 사용자명 |

- 둘 다 실제 발견이다 (grep 명령 문장 안의 사용자명). 고치지 않았다. 개선안: 그 낱말을 `<user>`로 바꾼다.
- 미추적 파일 `research/26_하네스_변동점검.md` 184행: 개인 경로 · 사용자명. **이 파일은 지금 상태로 커밋하면 막힌다.** 개선안: `C:\Users\<user>\…`로 바꾼다.

## 막힌 점
- 없다.

## 후속 (task_9559126d9578)
- 금지 파일 이름 검사를 넣었다 (`guard.is_forbidden_path`). 목록 출처는 `docs/자산_이전표.md`의 "pre-commit 검사 대상" 행이다.
- 추가 · 수정 · 이름 바꾸기는 막고 삭제는 통과시킨다. 비밀 파일은 열지 않았다.
- `settings.json`은 흔한 이름이라 목록에서 뺐다.
- `research/12` · `14` · `26`의 사용자명을 `<user>`로 바꿨다. `26`은 미추적이라 커밋하지 않았다.
- 시험: `py -3 -m unittest tests.test_guard` 14개 통과, 실패 0, 건너뜀 0. 추가 시험: `ForbiddenPathTest` 2개, `HookTest.test_blocks_forbidden_file_but_allows_its_removal`.
- `--all` 재실행: 발견 0건. 위의 `--all` 표는 치환 전 값이다.

## 한계와 범위 밖 발견
- 파일 이름 속 개인정보 · 커밋 메시지 · 커밋 작성자 이메일은 검사하지 않는다. 개선안: 필요하면 `commit-msg` 훅을 추가하고, 이 저장소의 작성자 이메일을 noreply 주소로 둘지 정한다.
- 이진 파일 내용은 검사하지 않는다 (BOM이 있는 UTF-16은 검사한다). BOM 없는 UTF-16은 지나간다.
- CP949 파일의 한글 사용자명은 찾지 못한다. ASCII 패턴은 동작한다.
- `git commit --no-verify`는 훅을 건너뛴다. 개선안: M6의 전체 스캔(`--all`)으로 다시 확인한다.
- 새로 clone 하면 설치 명령을 다시 실행해야 한다.
