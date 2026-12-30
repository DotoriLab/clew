# M5-b 보고 (W4: 규칙 수명 · 외부 스킬 팩)

W4는 사용 한도로 멈췄다. 코드는 커밋됐고 보고서가 없었다. 이 보고서는 F4가 `git show 55378fe`와 `docs/M45_분할.md` 4절 W4 행으로 썼다.

커밋: `55378fe` feat: M5-b 규칙 수명 · 외부 스킬 팩 (9개 파일, +910 −8)

## 확인한 것
- 바꾼 파일: `wisp/core/lifecycle.py`(새, 102줄) · `wisp/core/packs.py`(새, 300줄) · `wisp/commands/packs.py`(새) · `packs/manifest.json`(새, 빈 목록) · `wisp/core/evolve.py`(입력 `cleanup` · 제출 `used` 기록) · `wisp/core/evolve_instructions.md`(`used` · 정리 제안 지시) · `wisp/core/install.py`(`uninstall`의 팩 제거) · `tests/test_lifecycle.py` · `tests/test_packs.py`.
- 커밋 시점 전체 시험: 310개 중 1개 실패 (`test_evolve.SubmitTest.test_write_failure`). F4가 코드를 고쳐 통과시켰다 (`docs/F4_보고.md` 1절).
- F4 뒤 전체 시험: 312개 통과 (F4 보고 참조).

## 시험 배정 행별 증명 (분할 문서 4절 W4)

시험 파일 이름의 `tests/`는 생략한다.

| 완료 기준 | 증명한 시험 |
|---|---|
| 미사용: 60일 · `used` · `/evolve` 3일 경계 (판정 보류 포함, 시간 주입) | `test_lifecycle.UnusedTest.test_three_evolve_days_boundary` · `test_used_date_boundary` · `test_rule_age_boundary` |
| 중복 0.9 경계 · 겹치지 않는 `agents:`는 제외 | `test_lifecycle.DuplicateTest.test_threshold_exact` · `test_below_threshold` · `test_normalized` · `test_disjoint_agents_excluded` |
| `rule_use.json`: 형식 · 60일 정리 · 없는 규칙 키 제거 · 깨진 파일 | `test_lifecycle.RecordTest.test_format_and_pruning` · `test_uncommitted_rule_is_not_recorded` · `test_broken_file_is_empty` |
| `evolve --prepare` 입력에 `cleanup` | `test_lifecycle.EvolveTest.test_prepare_has_cleanup` |
| `--submit`이 `used`를 기록 | `test_lifecycle.EvolveTest.test_submit_records_used_with_zero_proposals` · `test_record_failure_keeps_result` |
| 지시문에 `used` · 상충 문장 (문자열 시험) | `test_lifecycle.EvolveTest.test_instructions` |
| 팩 스키마 거부 (이름 · SHA · `path`의 `..` · 절대 경로 · `kind`) | `test_packs.ManifestTest.test_rejects` · `test_accepts` · `test_shipped_manifest_is_empty` |
| 로컬 출처 저장소에서 설치 · 재설치 교체 · `remove` | `test_packs.InstallTest.test_install_reinstall_remove` · `test_local_source` · `test_subfolder_path` · `test_orca_profile_is_a_target` · `CommandTest.test_list_install_remove` |
| 다른 SHA 거부 | `test_packs.InstallTest.test_other_sha_is_refused` |
| 크기 · 파일 수 초과 거부 | `test_packs.InstallTest.test_limits` · `test_needs_skill_md_and_inside_repo` |
| 비-wisp 폴더 건너뜀 | `test_packs.InstallTest.test_foreign_folder_is_kept` |
| `uninstall`이 표시 파일이 있는 폴더만 지움 | `test_packs.RemoveAllTest.test_uninstall_removes_only_marked` · `test_pack_error_does_not_stop_uninstall` · `test_remove_rejects_path_name` |
| `socket` 차단 상태 통과 | `test_packs.PackHome.setUp` (모든 팩 시험에서 `socket.socket`이 예외) |

추가로 있는 시험: `test_packs.InstallTest.test_temp_folder_is_removed` · `test_failed_swap_restores_old`.

## 확인하지 못한 것
- W4가 직접 실행한 시험 개수 · 린터 결과: 미확인 (보고 전에 멈췄다).
- 실제 팩 설치 (U7). `packs/manifest.json`은 빈 목록이다.
- `/evolve` 세션이 `used` · `cleanup` 지시를 따르는지 (U10).
- W4가 설계 중에 내린 판단 (PLAN에 없는 것): 미확인. 코드에서 읽히는 것만 F4 보고에 썼다.

## 막힌 점
- 사용 한도로 보고 전에 멈췄다.

## 범위 밖 발견
- `evolve.submit`은 제안 쓰기가 실패해도 `used`를 기록했다. PLAN에 규정이 없다. F4가 보수적으로 고쳤다 (쓰기 실패면 기록하지 않는다).
