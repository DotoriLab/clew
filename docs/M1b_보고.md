# M1-b 보고: 설치기 · init · doctor 골격 · uninstall · 설정 JSON 편집

커밋: `ee73e46` feat: M1-b 설치기 · init · doctor 골격 · uninstall · 설정 JSON 편집

## 확인한 것
- 시험 명령: `py -3 -m unittest tests.test_install tests.test_settings_edit`
- 결과: 28개 통과 · 실패 0 · 건너뜀 0 (Windows 11, Python 3.12.10). `-W error::ResourceWarning`으로도 통과했다.
- 모든 설치 · 제거 시험은 임시 HOME에서 실행했다. 사용자 PATH 읽기 · 쓰기는 가짜 함수로 바꿨다.
- `install.cmd`는 작업 폴더에서 CRLF, 저장소에서 LF다 (`unix2dos`로 줄바꿈만 바꿨다).

## 확인하지 못한 것
- 실제 사용자 PATH 쓰기(레지스트리 · `WM_SETTINGCHANGE`)는 실행하지 않았다.
- 진짜 `install.cmd` 설치 전체는 실행하지 않았다. 진짜 Python으로는 `install.cmd --help`까지만 확인했다.
- Python 3.11, 진짜 32비트 Python, 진짜 `ExecutionPolicy Restricted` PC에서 실행하지 않았다.
- 더블클릭 실행(`pause`, 창 동작)을 확인하지 않았다.
- 실제 에이전트가 편집한 설정 파일을 읽는지 확인하지 않았다 (M1은 더미 엔트리다).

## 위험 5건
PLAN 2절 "설치기 위험 대응" 표에 5건이 있다. PLAN M1 행의 격리 목록은 4개다. 5건 전부를 아래처럼 시험했다.

| # | 위험 | 시험 |
|---|---|---|
| 1 | `py` 없음 · WindowsApps 가짜 alias | `test_without_py_skips_windowsapps_and_unfit_python`, `test_only_windowsapps_alias_fails` |
| 2 | PowerShell 실행 정책 | `test_file_is_ascii_crlf_without_powershell`, 위 시험의 `PSExecutionPolicyPreference=Restricted` (`install.cmd`는 PowerShell을 쓰지 않는다) |
| 3 | CP949 | `test_file_is_ascii_crlf_without_powershell`, `test_shim_runs_from_any_folder_and_is_removed` (한글 저장소 경로 · 한글 폴더) |
| 4 | 32비트 | `test_probe_rejects_32bit`, `test_32bit_python_is_reported` |
| 5 | Python 업그레이드로 단절 | `test_shim_without_py_launcher_uses_absolute_path`, `test_broken_runtime_prints_repair_command` |

## 완료 기준별 시험
| 기준 | 시험 |
|---|---|
| 끊긴 `runtime.json` → 복구 명령 | `test_broken_runtime_prints_repair_command` |
| `uninstall` 뒤 wisp 키만 빠짐 | `test_init_then_uninstall`, `test_add_then_remove_restores_bytes`, `test_append_at_end_and_keep_other_bytes` |
| 뒤에 다른 항목이 있으면 경고 | `test_item_after_wisp_warns_and_removes_only_wisp`, `test_uninstall_warns_when_item_follows_wisp` |
| CRLF · 빈 `hooks` | `test_add_then_remove_restores_bytes`, `test_crlf_bom_roundtrip_and_backup` |
| 파일 없음 · 깨진 JSON | `test_missing_file`, `test_broken_or_unexpected_file_is_untouched`, `test_uninstall_keeps_command_when_settings_broken` |
| shim 추가 · 원복, 임의 폴더 import | `test_shim_runs_from_any_folder_and_is_removed`, `test_add_remove_roundtrip` |
| `--yolo` · `approval_policy = "never"` 0건 | `test_no_yolo_defaults_in_shipped_files` |

## 내가 정한 것
- shim 위치: `~/.wisp/bin/wisp.cmd`. PLAN은 폴더를 정하지 않았다.
- PATH를 바꾸기 전 값은 `~/.wisp/path_backup.txt`에 둔다. 제거는 wisp 폴더 항목만 뺀다.
- 설정 파일 백업: `<파일>.wisp-bak`. 지우지 않는다.
- shim 끝은 `(goto)`를 쓴다. `wisp uninstall`이 실행 중인 shim을 지우면 `cmd`가 오류를 냈다 (재현 후 수정, 시험 `test_command_may_delete_its_own_shim`). **종료 코드는 0 또는 1이 된다.** 사용법 오류 2도 1이 된다.
- shim은 OEM 코드 페이지로 쓴다. `py`가 없으면 `sys.executable` 절대 경로를 쓴다.
- `uninstall`에 오류가 있으면 shim과 PATH를 남긴다. 사용자가 다시 실행할 수 있다.
- `init`은 훅을 등록하지 않는다. 같은 이벤트(`UserPromptSubmit` · `Stop` · `PreInvocation`)의 비-wisp 훅은 목록으로 안내만 한다. "같은 기능" 판정과 건너뛰기는 M2다.
- `install.cmd`의 주석과 문구는 영어 ASCII다. 한글은 CP949 콘솔에서 배치 파일을 깨뜨릴 수 있다.

## 알려진 한계
- 다른 프로그램이 설정 JSON을 다시 정렬하면, 제거 뒤 빈 배열이 남을 수 있다.
- 설치 전에 설정 파일이 없었고 `install_hook`이 만들면, 제거 뒤 `{}` 파일이 남는다.
- 콘솔만 UTF-8로 바꾼 PC에서는 shim의 한글 경로가 깨질 수 있다.

## 바꾼 파일
`install.cmd`, `wisp/core/{settings_edit,install,doctor}.py`, `wisp/commands/{init,doctor,uninstall}.py`, `tests/test_install.py`, `tests/test_settings_edit.py`, `docs/M1b_보고.md`

## 린터 · 타입 검사
- 린터: 없음 (`ruff` · `pyflakes` 미설치. 설치하지 않았다).
- 타입 검사: 없음 (`mypy` 미설치).

## 막힌 점
없음.

## 범위 밖 발견 (고치지 않았다)
| 발견 | 개선안 |
|---|---|
| `init_profile`은 기존 `profile.json`의 `agents`를 갱신하지 않는다. 설치 뒤에 추가한 에이전트는 `init`을 다시 해도 빠진다 | `init`이 새 에이전트를 `agents`에 합친다 (M2 시작 때 결정) |
| `sync`가 새로 만든 지시 파일은 `uninstall` 뒤 빈 파일로 남을 수 있다 (코드 읽기 추정, 시험하지 않음) | `remove_all`이 빈 결과 파일의 처리를 정한다 |
| `sync._write`와 `settings_edit._write`는 원자적 교체 코드가 겹친다 | 공통 함수 1개로 합친다 |
| Orca 프로필 `settings.json`은 `uninstall` 대상이 아니다 (PLAN R10) | M2에서 설치와 제거 대상을 같이 정한다 |
