# M2-C: 설치 · 어댑터 + 설치기 검토 지적 수정 보고

- 날짜: 2026-12-04. 작업자: Claude Sonnet 5.5 (high 지시. 실제 노력 수준은 확인하지 못했다).
- 커밋: `2766135` `feat: M2-c …`. 이 보고서는 다음 커밋이다.
- 시험은 모두 임시 HOME · 임시 `LOCALAPPDATA` · 가짜 PATH에서 했다. U1 ~ U5는 하지 않았다.

## 1. 만든 것
- `wisp/core/adapters.py`: `HOOKS` · `STATUS` · `hook_command` · `skill_source` · `skill_target`. 스킬 복사 · 제거, `py -3` probe, `repo_root`도 여기에 둔다.
- `wisp/adapters/<claude|codex|antigravity>/evolve/`: `SKILL.md`, Codex는 `agents/openai.yaml`.
- `install.install`: 검사 전부 → profile · `merge_agents` · `runtime.json` · shim · sync · `salt` · 훅 6개 · 스킬.
- `init`: 미리보기에 훅 파일 · 스킬 폴더 · `state.json` · "agents에 추가".
- `doctor`: 에이전트별 훅 상태 1줄, Codex 폴백 안내, `claude_dirs`마다 1줄.
- `profile_repo.merge_agents`: `profile.json`에 더하고 커밋한다.

## 2. 설치기 지적 (research/35)

| 번호 | 바꾼 것 | 시험 |
|---|---|---|
| 1 | 경로 경계가 있는 파일 이름 `wisp-hook.py`만 wisp 것으로 본다. 단어 경계 `wisp-hook`만으로는 `grep -v wisp-hook log`가 지워진다 | `test_user_hooks_that_only_mention_the_token_survive` |
| 2 | shim · `install.cmd`에 `-P`. probe 호출에도 `-P` (현재 폴더의 `struct.py`가 실행된다) | `HijackTest` 2개. `-P`를 뺀 shim에서 실패하는 것도 확인 |
| 3 | `py -3`이 probe를 통과할 때만 쓴다. 아니면 `sys.executable`. shim과 훅 command가 같은 함수를 쓴다 | `test_py_works_needs_launcher_and_probe`, `test_hook_command_prefers_py_only_when_it_passes_probe` |
| 6 | 설정 파일 · 스킬 폴더 · 지시 파일을 따로 처리. 오류 0건일 때만 PATH · shim · 백업 삭제. `RemoveError.changed` 반영 | `test_one_bad_file_does_not_stop_the_others` |
| 9 | `settings_edit`가 `atomic.write_atomic`을 쓴다. 첫 백업 보존, 제거 성공 뒤 삭제 | `test_first_backup_is_kept`, `test_init_then_uninstall` |
| 10 · 16 | `runtime.json`의 `path_added`가 있을 때만 PATH를 뺀다. 빈 값이면 `Path` 값 삭제. `path_backup.txt` 제거 | `test_path_entry_added_by_user_stays`, `RegistryTest` |
| 11 · 15 | shim 인코딩 · 지시 파일 · 설정 JSON · 쓰기 가능을 먼저 검사한다 | `InitPrecheckTest` 3개 |
| 12 | wisp가 만든 `{}` 설정 파일과 빈 지시 파일을 지운다. 사용자의 원본이 그 모양이면 남긴다 | `test_files_made_by_wisp_are_deleted_and_user_empty_files_stay`, `test_created_instruction_file_is_deleted_after_retry`, `test_missing_file` |
| 13 | `guard.scan`에 걸리는 command는 `(비밀값 가림)` | `test_secret_in_user_hook_is_masked` |
| 17 | D11 정규식에 `-a never` · `--ask-for-approval never` · JSON 모양. 경로 `wisp/adapters` | `test_pattern_catches_every_form` |

## 3. 지시 · 계약과 다르게 정한 것 (총괄 확인 필요)
1. 지적 1의 판정은 `wisp-hook.py`다. PLAN "설정 JSON 편집 규칙"은 "고정 토큰 `wisp-hook`"이라고 쓴다. 문구를 고치는 것을 권한다.
2. `plan_sync`를 부르지 않았다. 첫 설치에는 `profile.json`이 없고, 새로 더할 에이전트도 들어 있지 않다. 같은 계산(`render` + `apply_region`)을 전체 대상에 했다.
3. `hook_command`의 Python은 `sys.executable`이다. 설치 때 `runtime.json`에 쓰는 값과 같다.
4. `settings_edit.install_hook`을 `plan_install(path, agent, rows)`로 바꿨다. 이벤트를 하나씩 넣으면 재설치 때 옛 command가 남는다.
5. `install.install`의 반환은 `(바뀐 파일, 경고)`다.
6. 스킬 제거는 wisp가 넣은 파일만 지운다. 사용자가 더한 파일이 있으면 폴더를 남긴다.
7. 백업 삭제는 지시 파일의 `.wisp-bak`에도 한다. 빈 지시 파일 삭제는 오류 0건일 때만 한다 (`test_core_fix`의 부분 실패 시험과 맞춘다).
8. 설정 JSON 1개가 깨져 있으면 `init`은 아무것도 쓰지 않는다.
9. `install.cmd`는 분할 문서에서 "아무도 고치지 않는다"지만 지시서 지적 2를 따라 고쳤다.

## 4. 확인한 것
- 시험: `py -3 -m unittest tests.test_install tests.test_settings_edit tests.test_adapters` → 55 통과 · 0 실패 · 0 건너뜀 (32 · 13 · 10).
- 전체: `py -3 -m unittest discover -s tests` → 188 통과 · 0 실패 · 0 건너뜀. 중간 실행 1회에서 `test_core_fix`의 1개가 실패했고, 위 3절 7항으로 고쳤다.
- 통합 시험 `IntegrationTest` (A · B · F2 커밋 `cf86e00` 포함): `init` → 설치된 훅 command를 `cmd`로 실행 → 신호 1줄 (원문 · 경로 없음) → `evolve --prepare/--submit` → `approve` → `CLAUDE.md` 반영 → `uninstall` 뒤 에이전트 폴더의 파일 0개, `profile/` 규칙 남음.
- 완료 기준 C 5행: `HookTableTest`, `SkillTest`, `ReinitTest`, `OrcaProfileTest`, `DoctorStatusTest`.
- 읽기 확인: 실제 `~/.wisp` · `%LOCALAPPDATA%\wisp` 없음, 실제 설정 파일 4개에 `wisp-hook` 0줄, 사용자 PATH에 `.wisp` 0건.
- 린터: 없음. 타입 검사: 없음 (`ruff` · `mypy` · `pyflakes` 미설치. 설치하지 않았다).

## 5. 확인하지 못한 것
- 실제 설치 · 훅 발동 · 스킬 로드 (U1 ~ U5).
- Claude Code · Codex가 Windows에서 훅 command를 어느 셸로 실행하는지. 시험은 `cmd`다. `"<python 전체 경로>"`로 시작하는 형식은 PowerShell에서 실패한다 (J11 결정에 넣는다).
- 실제 레지스트리 쓰기 · `Path` 값 삭제 (가짜 `winreg`로만 시험).
- 기본 `py -3`이 3.10 또는 32비트인 PC (probe 결과를 가짜로 바꿔 시험).
- Python 3.11 실행, 심볼릭 링크 대상.

## 6. 바꾼 파일
- `wisp/core/`: `adapters.py`(신규), `install.py`, `settings_edit.py`, `doctor.py`, `profile_repo.py`
- `wisp/commands/`: `init.py`, `doctor.py`, `uninstall.py`
- `wisp/adapters/<claude|codex|antigravity>/evolve/` (신규 4개)
- `install.cmd`, `tests/test_install.py`, `tests/test_settings_edit.py`, `tests/test_adapters.py`(신규), 이 보고서

## 7. 막힌 점
- 없음.

## 8. 범위 밖 발견 (고치지 않았다)

| 문제 | 개선안 1줄 |
|---|---|
| `merge_agents`는 사용자가 `agents`에서 뺀 에이전트도 설정 폴더가 있으면 다시 더한다. PLAN의 괄호 설명("뺀 값을 되살리지 않도록")과 어긋난다 | `profile.json`에 뺀 목록을 두거나 PLAN 문구를 고친다 (사용자 결정) |
| 지적 13의 `guard.scan`은 "개인 경로"도 걸린다. 사용자 폴더 경로를 쓰는 훅(Orca 등)은 통째로 가려진다 | 비밀값 3종(토큰 · 개인키 · 비밀 대입)만 가릴지 결정한다 |
| `print_other_hooks`의 "겹쳐 등록하지 않는다"는 M2에서 wisp가 훅을 등록하므로 오해를 준다 | "같은 기능이면 직접 하나를 끈다"로 바꾼다 |
| `install.py`가 339줄이고 runtime · shim/PATH · 설치 순서를 함께 가진다 | `core/shim.py`(shim · PATH)로 나눈다 (시험의 mock 대상도 옮긴다) |
| 저장소 경로에 `%` · `$`가 있으면 훅 command가 셸에서 바뀐다 | `init` 검사에서 거부한다 |
| `install`은 검사 뒤의 쓰기 오류(디스크 · 권한 변화)를 되돌리지 않는다 | 지금처럼 다시 `init`한다 (재실행은 같은 결과). 안내 문구를 더한다 |
| `.gitattributes`에 `yaml` 규칙이 없어 `openai.yaml`이 CRLF로 checkout될 수 있다 | `*.yaml text eol=lf`를 더한다 |
| 시험의 HOME 격리가 파일마다 따로다. `init`을 부르는 새 시험이 `CLAUDE_CONFIG_DIR`를 지우지 않으면 실제 Orca 프로필에 훅을 쓴다 | 공통 시험 기반 클래스 1개로 모은다 (M4 · M5 워커에게 알린다) |
| PLAN v0.13의 팩 제거(`wisp uninstall`이 `.wisp-pack.json` 폴더 삭제)는 아직 없다 | M5에서 `_remove_hooks_and_skills`에 더한다 |

## 9. 검토 제안
`/security-review` (high). 이유: 사용자 설정을 쓰고 파일을 삭제하는 코드를 바꾸었다.
