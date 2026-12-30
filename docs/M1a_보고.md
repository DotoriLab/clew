# M1-a 보고: 구조 · sync · rollback · 승인 적용 함수 (Task task_ea6a25d53d66)

## 시험
- 명령: `py -3 -m unittest tests.test_core` (Python 3.12.10)
- 결과: 21개 통과 · 실패 0 · 건너뜀 0.
- 모두 임시 HOME에서 실행했다. 실제 `~/.claude` · `~/.codex` · `~/.gemini` · 레지스트리 · PATH를 쓰지 않았다.
- 린터 · 타입 검사: 실행하지 못함 (ruff · mypy · pyflakes 미설치). 설정 파일도 없다.

## 완료 기준과 증명한 시험
| 기준 | 시험 (`tests/test_core.py`) |
|---|---|
| `sync`가 관리 구간 밖 바이트를 바꾸지 않음 (CRLF · BOM · 개행 없는 끝) | `RegionTest.test_outside_bytes_unchanged_and_removal_restores`, `test_replace_keeps_head_and_tail`, `SyncTest.test_sync_preserves_outside_bytes_and_creates_missing` |
| 깨진 마커면 쓰지 않음 | `test_broken_markers_and_unsafe_input_are_refused`, `SyncTest.test_broken_marker_writes_nothing` |
| `rollback`이 승인 1건을 되돌림 | `ApprovalTest.test_rollback_reverts_one_approval_at_a_time` |
| 핵심 규칙 target 거부 + 바이트 불변 | `test_core_rule_target_is_refused_and_bytes_unchanged` |
| `..` · 절대 경로 · 드라이브 · 설정 JSON 거부 | `test_bad_targets` |
| 정션 거부 | `test_junction_is_refused` |
| 마커 문자열 · `kind` 불일치 · 대상 존재 검사 | `test_bad_proposals`, `test_existing_append_target` |
| 커밋 실패면 되돌리고 sync 없음 | `test_commit_failure_restores_profile_and_skips_sync` |
| `count_rules()` · `profile/rules/` 레이아웃 | `ProfileTest.test_layout_count_rules_and_repeat_init` |
| profile 저장소에만 로컬 `user.name`/`user.email` | `test_identity_is_local_to_profile_repo_only` |
| 렌더 순서 · `agents:` · 같은 바이트 · 크기 | `test_render_order_and_agent_scope`, `test_rendered_size_under_antigravity_budget` |

## 인터페이스 (계약에 더한 것)
- `paths.pending_dir()`.
- `approval.approve(proposal_id) -> list[Path]`, `ApprovalError(ValueError)`.
- `rollback.rollback() -> (승인 제목, list[Path])`, `NothingToRollback(ValueError)`.
- `profile_repo.run_git(*args)`, `GitError(RuntimeError)`.
- `region.has_marker(text)`, `rules.parse_rule()`, `rules.count_rules()`, `render.render(agent, language)`.

## 동작 선택 (총괄 확인 요망)
- 마커는 한 줄 전체일 때만 인식한다. 글 속의 언급은 마커가 아니다.
- UTF-8이 아닌 대상 파일(UTF-16 · CP949)은 쓰지 않고 오류를 낸다.
- `sync` · `remove_all`은 모두 계산한 뒤 쓴다. 파일 1개라도 마커가 깨지면 아무 파일도 쓰지 않는다. 그래서 `uninstall`도 관리 구간을 하나도 지우지 않고 오류를 낸다.
- `init_profile`은 기존 `profile.json`을 덮어쓰지 않는다. 나중에 설치한 에이전트는 `agents`에 자동으로 들어가지 않는다.
- profile 저장소에 `core.autocrlf=false` · `commit.gpgsign=false`도 로컬로 쓴다. `user.email`은 `wisp@localhost`다.
- `append` 규칙은 항상 `agents: all`이다. `replace`는 머리를 유지한다.
- 7절 표는 기존 방식대로 최신 행(v0.11)만 두었다. v0.10 행은 변경 이력 문서에 이미 있다.

## 자산 이전 (`docs/자산_이전표.md`의 M1 몫)
옮긴 것 (원문 복사가 아니라 개인 값 · 날짜 · 모델명을 빼고 줄여 다시 썼다):
- 전역 규칙 공통 절, 협업 규칙의 core 행 → `wisp/core/fragments/00 ~ 30`.
- Claude · Codex · Antigravity 전용 규칙 → `wisp/adapters/<에이전트>/`.
- `.gitattributes`: 원본의 `*.sh` 줄 + wisp용 줄.
- 렌더 크기: Claude · Codex · Antigravity 각각 약 6.5 ~ 7.1KB (예산 18,000바이트 시험 통과).

옮기지 않은 것:
- Orca 행 (볼트 진입점 · 역할표 양식 · "시작과 종료" · 세션 간 메시지): J5로 M1 `sync`에 대상이 없다.
- 개인 줄 행 (profile 마법사), 문서 5종(`통합_작업방식.md` 등) · 스킬 · 에이전트 정의: "규칙 조각 · 렌더"가 아니라고 판단했다.

원본이 불명확한 점:
- 이전표는 원본을 "12-04 12:17판 `CLAUDE.md`"로 적었다. 지금 파일이 그 판인지 확인하지 못했다.
- `claude-config`의 Codex · Antigravity `AGENTS.md`는 12-04 신규 규칙보다 앞선 판이다. 전용 항목만 가져왔다.
- 이전표의 "옮김" 행(직접 확인 · 지시서 · 리뷰어 등)도 크기 때문에 줄였다. 절 단위 대조는 하지 않았다.

## 확인하지 못한 것
- Python 3.11 (이 PC에는 3.12만 있다).
- 심볼릭 링크 거부 시험 (생성 권한 필요. 정션만 시험했다).
- 전역 `core.hooksPath`가 있는 PC에서 profile 커밋.
- 렌더한 규칙을 실제 에이전트가 읽는지.
- worker c의 `init` · `uninstall`과의 통합 (전체 시험은 총괄 몫).
- 네온 교차 검토.

## 범위 밖 발견 · 남은 위험 (고치지 않았다)
| 발견 | 개선안 |
|---|---|
| 원칙 6은 설정 쓰기에 미리보기 · 승인 · 백업을 요구한다. `wisp sync`에는 없다 (지시에 없음) | 총괄이 정한다. 추천: 에이전트 파일을 처음 바꿀 때 백업 1개 |
| `sync`가 만든 파일은 `uninstall` 뒤 빈 파일로 남는다 | 빈 파일을 남기는 현행을 유지한다 (사용자 파일 삭제 위험이 없다) |
| 대상이 하드링크이면 원자적 교체가 링크를 끊는다 (`claude-config` 설치 PC) | 이전 안내(M6)에 1줄을 쓴다 |
| `approve` 동시 실행 잠금이 없다 (설계대로) | M2에서 git `index.lock` 오류 안내를 넣는다 |
| `wisp/core/install.py`의 PATH 백업은 `uninstall` 때 덮어써진다 (worker c 파일) | 백업 이름에 시각을 붙인다 |

## 바꾼 파일
`.gitattributes`, `wisp/__init__.py`, `wisp/__main__.py`, `wisp/commands/{__init__,sync,rollback}.py`, `wisp/core/{__init__,paths,region,rules,render,sync,profile_repo,approval,rollback}.py`, `wisp/core/fragments/*.md`, `wisp/adapters/*/*.md`, `tests/test_core.py`, `PLAN.md`, `docs/PLAN_변경이력.md`, `docs/M1a_보고.md`.

## 커밋
- `7b7d39e` feat: M1-a 패키지 골격과 core/paths
- `c156ce3` feat: M1-a sync · rollback · 승인 적용 함수와 규칙 조각
- 마지막 커밋(조각 보완 · PLAN v0.11 · 이 보고서): `git log` 참조.

## 막힌 점
없다. `edit-guard`가 heredoc 파일 쓰기 1건을 막았다 (줄바꿈 확인용 임시 스크립트). 다시 시도하지 않았다.
