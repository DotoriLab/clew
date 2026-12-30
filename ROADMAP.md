# ROADMAP (규모: L)

현재 위치: M0a 1부 끝 (GUI 3행 · Codex 신뢰 승인 남음), M0b 취소(결정 2026-12-04). M1 ~ M6 · U1 · 보안 점검 · 공개 완료 (`ab0e5f5`, `b82cea0`). 2026-12-09 `wisp` → `clew (실뭉치)` 리브랜딩 및 `v1.1` 완료(공개본 `https://github.com/DotoriLab/clew` `b75cc1c`), 이어 Phase 2 · Phase 3(`544b285`~`7b7bda2`), 스킬 · 컴팩트(`1f75c4f`~`30d689f`), `v1.2`(`4e52306` / 공개본 `a82d94c`), `v1.3.0` ~ `v1.3.3`(`67698da`~`bd76ea8`, 공용 스킬 풀 · `clew mode` · 온디맨드 배정표 · `clew-ui` 플랫 제어판 · `evolve --deep`/`--review`), `v1.3` 후속 Phase 1 ~ 4(`aff2d3c`~`abb7bf7`, `clew skill` 슬라이서 · `FileTransaction` · `clew probe` · `safety_policy` · `tools/verify.py` T0~T2 · `transcript_scan` · `clew weekly` · `clew title`) 완료. **2026-12-23 VER2 재설계(`PLAN.md` 2.3판, Rust 종착 16크레이트 단계 이관 V0 ~ V8) 승인 및 V0 명세 합의(`4ede23d`), 2026-12-24 ~ 12-29 V0 ~ V7 순수 Rust 이관 완료 및 V8 슬롯 설치 · 정본 전환 진행 중**.

정본: 진행 상태만. VER2 정본 설계는 `PLAN.md`(단계별 명세 `research/56_VER2/spec/V0_spec.md` ~ `V8_spec.md`), 옛 v1 설계 보관본은 `docs/archive/PLAN_v1.md`(범위 원본 `research/07_통합_범위.md`).

## 단계 표
| 단계 | 내용 | 상태 | 완료 기준 (사전 등록: 명령 · 조건 · 합격선 · 미달 처리) |
|---|---|---|---|
| 1 | 수집 · 비교 | 완료 | `research/00_종합.md` |
| 2 | 설계 (PLAN.md) | 끝남 (2026-12-04, PLAN v0.4 승인) | PLAN.md + EGM 검토 반영 + 사용자 승인 |
| M0a | 훅 실측 (6행 표) | 진행 (1부 끝, GUI 3행 · Codex 남음) | 설치된 앱 행 모두 기록(행마다 새 세션), 원복 후 `diff` 0건(`config.toml` 포함), 고유 문자열 grep 0건. 미달: 앱별 대체 1개 지정 |
| M0b | 렌더 시험 4후보 | **취소 (결정 2026-12-04)** | 측정 기록 `docs/M0b_결과.md`, 원본 `m0/b/out/` 보존. 렌더 방식 결재는 하지 않는다 |
| (M2 착수 전) | 훅 stdout 표시 · 토큰 5분 실측 | 끝 (2026-12-05, `docs/M2pre_결과.md`). M3 시작 가능 | Claude `UserPromptSubmit` · Antigravity `PreInvocation` 출력이 화면에 보이는가, 모델 토큰을 쓰는가. 안 보이면 폴백(PLAN 4절) |
| M1 | 기반 (구조 · sync · 설치기 · 롤백 · 제거 · pre-commit 가드) | 완료 (보고 `docs/M1a_보고.md` · `M1b_보고.md` · `M1c_보고.md`) | 가드 설치 + 시험 샘플 차단, 설치기 위험 5건 격리 시험 통과, sync 구간 밖 불변, rollback 동작, uninstall 뒤 wisp 키만 제거 |
| M2 | 신호 · 진화 제안 · `pending/` | 구현 끝 (임시 HOME 시험까지. 설계 PLAN v0.12. 실제 설치 · 실발동은 사용자 승인 항목 U1 ~ U5) | 신호 파일 분리 (에이전트별 상태마다 시험), 개인정보 0건(100건 샘플), 훅(이벤트당 프로세스 1개)이 공유 상태 파일을 쓰지 않음, 훅 시간 상한 · 결함 주입 시험, `pending/` 스키마 시험, `wisp pending`, 승인 없이 커밋 0건, approve/reject 동작 (`payload.target` 거부 4종) |
| M3 | 알림 · 상태 표시 (터미널 한 줄) | **끝 (2026-12-05, `docs/M3_결과.md`. 커밋 `15af709` `80c965f` `c26b31d` `2bc69a7`. 실제 화면 표시는 U1에서 확인)** | `wisp status` 한 줄 형식, 외부 호출 0건, 알림 빈도 제한 시험(훅 알림) 또는 폴백 1줄, `wisp doctor` 전역 출력, 상주 프로세스 0개, 신호 · 알림 훅 이벤트당 1개 |
| M4 | 명령줄 승인 · 개인정보 조절판 · 주간 보고 | 구현 끝 (임시 HOME 시험까지, `docs/M4_결과.md`. 분할 `docs/M45_분할.md` 워커 1 · 2. 실제 사용은 U8 · U9) | `approve/reject/edit/later` + 미리보기, `privacy pause/wipe`(5곳 비움 · `salt` 새 값 · `consent` · `pause` 유지) · `consent/show`, `wisp report` 교정 수 집계 |
| M5 | 명령 · 규칙 수명 · 팩 | 구현 끝 (임시 HOME 시험까지, `docs/M5_결과.md`. 분할 `docs/M45_분할.md` 워커 3 · 4. 실제 원격은 U6 · U7, `/evolve` 실발동은 U10) | doctor 고칠 명령, update 미리보기, cost, 75% 경고, manifest(commit SHA 고정) 설치 |
| U1 | 실제 설치 → 사용 → 제거 시험 (S0 ~ S3 · U3 ~ U9) | **끝 (2026-12-06, `docs/U1_결과.md`).** 미확인: IDE · 앱(백신이 `orca computer` 차단), S4(열린 채팅 변경) | 가정 G1 ~ G10 표 · 발견 목록 기록 |
| M6 | 정리 · 이전 · 검증 | **구현 · 검토 · 커밋 완료 (`7f8aa3d`, push 안 함), 실환경 확인 남음** (2026-12-07, PLAN v0.14.0, 결과 `docs/M6_결과.md`) | pre-commit 회귀 시험 통과, 정규식 스캔 0건, PR #7 · #8 결정 |
| 4 | 검증 (개인정보 스캔 포함) | scan · 어긋남 검토 끝 (2026-12-07). 개발 저장소는 "0건" 미달 (개인 경로 · 옛 커밋 사용자명). 공개본에서 다시 scan | 프로젝트 전체 스캔 0건 |
| 5 | 공개 | **완료 (2026-12-08)**: https://github.com/Dawnilove/wisp PUBLIC, `main` 최신 커밋 `b82cea0` ("fix: harden pack removal, secret-guard and doctor; add agent install guide", 두 번째 push, 파일 30개 변경, 로컬 · 원격 `main` 일치. 첫 공개 `58cbb0e`, 전체 파일 179개, 로그인 없는 clone 성공). 원본 저장소(`ab0e5f5`)는 원격 없음. 다음 일(모두 미확인): 다른 PC 설치, 에이전트 GUI 동작, 원격 외부 팩 내려받기, 린터 · 타입 검사 | push · 지인 초대 · claude-config 삭제는 각각 사용자 결재 |
| 리브랜딩 | `wisp` → `clew (실뭉치)` · 마스코트 · `legacy` 가드 | **완료 (2026-12-09)** (`5727566` · `0ce13c5`, 공개본 `https://github.com/DotoriLab/clew` `b75cc1c`) | 패키지 · 명령 · 마커 일괄 전환, `assets/clew-mascot.jpg` 반영, 옛 `wisp` 설치 감지 · 이주 안내 · `sync` 가드 통과 |
| v1.1 | Step 0 · 1a(로컬 팩 5종) · 1b(`cost --detail` · `mcp print` · `init --main-agent`/`--role`) · 1E · `token-gate`/`session-length` 선택 훅 | **완료 (2026-12-09)** (`06ceaf5` · `ad94ec6` · `7e0cabf` · `96aa364` · `0ce13c5`). 실PC `clew init --with token-gate-*` 적용은 별도 결재 대기 | 매니페스트 17종 반영, `cost --detail` · `mcp print`(비밀값 3종 차단) · `init --main-agent` 구현, 선택 훅 5종 추가 및 `pre_commit --all` 통과 |
| Phase 2 · 3 | `clew vault search`/`reindex`, `verify-gate` 선택 훅, `clew mcp apply`, `CLEW_LANG=en`, macOS · Linux 크로스플랫폼(`install.sh`), `clew project` 격리 규칙 | **구현 · 보안 강화 · 커밋 완료 (`544b285`~`7b7bda2`, 공개본 반영 대기)** | 단위 시험 · Claude 독립 검토 통과, 6개 문서(`결정_기록` · `PLAN` v1.1 · `README` 한/영 · `HANDOFF` · `ROADMAP`) 일치 및 `pre_commit --all` 종료 코드 0 |
| 스킬 · 컴팩트 | `blueprint`/`wire`/`graphify` 편입 · 스킬 7종 개명 · 자동 인계/컴팩트 지침 및 30분 쿨다운 | **완료 (`1f75c4f`~`30d689f`, 공개본 반영 대기)** | 팩·어댑터 반영 및 원본 커밋 완료 |
| v1.2 (`clew-sh` · `clew-ui` · 사이트 · 3대 OS CI) | 고속 셸 MCP(`tools/clew-sh`), Rust 3D 털실 행성계 GUI(`clew.exe`), 공식 사이트(청사진 도감 · GitHub Pages), `anatomy` 팩 교체, 3대 OS CI(`ci.yml`) · 릴리스 자동화(`release.yml`) | **완료 (2026-12-13, 원본 `4e52306` · 공개본 `a82d94c`)** | `v1.2.0` 릴리스 · `https://dotorilab.github.io/clew/` HTTP 200 · Windows/macOS/Ubuntu CI 5/5 올그린 |
| v1.3.0 (완료) | ① `clew-ui` 3대 OS 빌드 + 턴당 토큰 비용·대기 제안 HUD 시각화 ② `clew update --with-gui` ③ `clew doctor --fix` / `--watch` / `--snapshot` ④ `clew profile export/import` ⑤ `clew lens` ⑥ `clew relay <agent>` ⑦ `clew rules audit` ⑧ `clew proof` / `clew shield` | **구현 · 로컬 검증 완료 (2026-12-13)** | 3대 OS Rust+Python CI · `test_v13_features.py` · `test_v13_blueprint.py` · `cargo test` 27/27 · `clippy` 0 · `v1.3.0` 3대 OS 릴리스 |
| v1.3.1 ~ v1.3.3 | 공용 스킬 풀(`~/.clew/skills/`) · `clew mode` 세분 모드 · `modes.json` 단일 정본 · 온디맨드 스킬 배정표 · `clew-ui` 1px 플랫 데스크톱 제어판(순수 SVG 계층 도면) · `pack_store.py` 분리 · 영문 압축 렌더러 · `evolve --deep`/`--review` | **완료 (2026-12-13 ~ 12-19, `2c437cd` ~ `bd76ea8`)** | `test_modes.py` · `test_packs.py` · `cargo test` 30/30 · `clippy` 0 · `pre_commit.py` 통과 |
| v1.3 후속 (Phase 1 ~ 4) | `clew skill` 섹션 슬라이서 · `FileTransaction` 롤백 · `clew probe` · 단일 프로세스 `safety_policy` · `tools/verify.py` 3단 러너(T0~T2) · 오프라인 `transcript_scan` · `clew weekly` · `clew title` · `safety_gate_mode` | **완료 (`aff2d3c` ~ `abb7bf7`)** | T0~T2 `tools/verify.py` 및 `test_phase1_atoms.py` ~ `test_phase4_automation.py` 통과 |
| VER2 설계 | `PLAN.md` 2.3판(Rust 종착 16크레이트 단계 이관 V0 ~ V8 · 관문 A/B) · EGM 검토 2회 + Carbon 대조(C4 · C5) · `V0_spec.md` 합의 · 보안 커버리지 표(V0-23) · 결정 기록 이관(V0-25) | **완료 (2026-12-23, `4ede23d`)** | 사용자 계획(2.3판) 승인 및 V0 spec 합의 |
| VER2 V0 (긴급 봉합) | 브랜치 `v2/V0-seal`: 우회 회귀 14종 차단/경고(V0-02 · 04 ~ 08 · 19 ~ 22), 무인 경로 SEC-03 ①~⑦ 봉합(V0-17 · 18 · 26 · 27), 훅 명령 격리 · 예외 기록 `hook_errors`(V0-10 · 12), 실행 경로 보호 `NoDefaultCurrentDirectoryInExePath`(V0-05 · 13 · 28), GUI SHA-256 대조(V0-11), `verify.py` T2 `clew-sh` 편입(V0-14), `docs/함정_기록.md`(V0-16) | **구현 · 교차 리뷰 5회 · 로컬 커밋 완료 (2026-12-25)** | `tools/verify.py` T0~T2 통과 · 예상 실패 표시(`expectedFailure` / `should_panic`) 0개 · 무인 경로 ①~⑦ 거부 시험 · 교차 리뷰 치명/중대 미해결 0건 (`PLAN.md` 6장 V0 · `V0_spec.md` 5장) |
| VER2 V1 ~ V8 | V1 정책 정본·말뭉치 → V2 계약·흑상자 러너 → V3 `clew-hook` Rust 이관 `[관문 A]` → V4a/b/c 조회·기능 이관 → V5 설치·승인 등급제·OS 인증 `[관문 B]` → V6 나머지 명령 이관 → V7 `clew-ui` 도메인 통합·Python 제거 → V8 슬롯 설치·공개본 합류 | **V1 ~ V7 완료 (`ceb1df5`) · V8 진행 중** | 단계별 `verify` 녹색 + 흑상자 사례 100%(V2~) + 교차 리뷰 + 관문 A/B 사용자 결재 (`PLAN.md` 6 ~ 8장) |

(위 M0a ~ M6은 프로젝트 3단계 구현을 세분한 것. 완료 기준 전문은 PLAN.md 4절.)

## 2단계 작업
| # | 작업 | 상태 | 비고 |
|---|---|---|---|
| 1 | PLAN.md 초안 | 완료 | v0.12까지 갱신 (이력은 `docs/PLAN_변경이력.md`) |
| 2 | ROADMAP.md | 완료 | |
| 3 | 07 범위 14 · 15 · 20번 갱신 | 완료 | 2026-12-04 변경 표시 |
| 4 | 결정 기록 2줄 추가 | 완료 | |
| 5 | EGM 검토 1회 (`/egm:egm-review PLAN.md`) | 완료 | 불통과 → v0.3 반영 (`research/12_plan_v03_반영보고.md`) |
| 5b | 네온 v0.3 검토 + EGM 9단계 재감사 | 완료 | 재감사 통과 → v0.4 반영 (`research/14_plan_v04_반영보고.md`) |
| 6 | 사용자 승인 → 상태 '확정' | 완료 | 2026-12-04 v0.4 승인 |
| 7 | 폴더 이름 `orca-harness` → `wisp` (Orca 등록 포함) | 완료 | 2026-12-04 |
| 7b | 기존 자산 이전 목록 (PLAN v0.5. 지금 위치: `docs/자산_이전표.md`) | 완료 | 2026-12-04. 무인 진행 정본 · 네온 검토 반영 (research/16~20) |
| 8 | CLAUDE.md · README.md 작성 | README 완료 (2026-12-07, 한국어 + 영어), CLAUDE.md 대기 | |

## 주차장 (지금 안 하는 아이디어)
- 2026-12-03 지인끼리 규칙 카드 교환 — 총괄
- 2026-12-07 `graphify` 팩 재등록: 지금은 뺐다. 이유: 버전 고정 없는 패키지 설치, bash 판, Windows 동작 미확인 — S13README
- (완료 2026-12-09, Phase 3) v1.1: Mac 지원 (설치기 `install.sh` · 훅 경로 · 어댑터 경로 · `local_dir()`)
- 2026-12-05 `wisp later`도 잠금 대상에 넣을지 (지금은 잠그지 않는다. 큐 파일을 원자적으로 교체만 한다) — W5
- 2026-12-05 훅이 `state.json`을 2번 읽는다 (`collecting()` · `salt`). 1번으로 줄이면 훅 시간이 준다 — W5
- 2026-12-05 git 호출 30초 제한: PC 부하가 크면 시험이 시간 초과로 실패한다 — W5
- 2026-12-05 "profile 저장소가 없다" 문구 2곳 (큐 명령 `start()` · `rollback`). `~/.wisp`가 없을 때의 뜻과 맞게 고친다 — W5
- 2026-12-05 venv의 python으로 `wisp init`을 실행하면 훅 command가 venv 경로를 갖는다. `doctor`가 경로를 검사해 경고한다 — W5
- (완료 2026-12-05, 커밋 c3fc3ef) 2026-12-05 Orca가 `~/.claude/settings.json`의 훅을 Orca 프로필 `settings.json`으로 복사한다 → M2 설치기(`init` · 제거) 재검토. 설계는 네온과 같이, 별도 세션 (`docs/M2pre_결과.md` 발견 1) — 총괄
- 2026-12-05 훅 실행 시간 640 ~ 1,574ms (M0a 90 ~ 185ms) 원인 확인 (`docs/M2pre_결과.md` 발견 3) — 총괄
- [x] 2026-12-05 **완료** (결재 C: `--yes` 제거 + `isatty`, PLAN v0.13.9. `approve` · `reject` · `edit`): `approve --yes` · `reject --yes`는 에이전트가 사람 없이 자기 제안을 승인할 수 있다 (E5와 같은 유형). 규칙 승인에도 `isatty`를 요구할지 결정 — W1 보고
- 2026-12-05 `rollback`에도 `--yes`가 있다 (`--yes` 삭제 결재 범위 밖. 잠금 대상). 에이전트가 파이프로 승인할 수 있는지 사용자 결재가 필요하다 — M3 문서 작업
- 2026-12-05 `state.py`의 `_write()`는 `os.replace`를 1회만 한다. `pending.replace_json`의 재시도를 같이 쓴다 (`research/39` 4절) — W1 보고
- 2026-12-05 `edit`의 `CommittedNotSynced`는 카운터를 올리지 않는다. `approve`처럼 `count("edit")`를 호출한다 (`research/38` 4절 3) — W1 보고
- 2026-12-05 `~/.wisp`가 정션이면 잠그지 않는 명령(`init` · `evolve` · `pending` · `sync`)은 그대로 따라간다. 막을지 정하고, 막으면 공통 시작에서 `is_link`를 확인한다 — W1 보고
- 2026-12-05 `tests/test_privacy_cmd.py`의 `_STUBS`(없는 모듈 가짜)는 이제 쓰이지 않는다. 지우고 바로 import한다 — W1 보고
- (완료 2026-12-13) 2026-12-05 `state.collection()`은 `on`이 거짓이어도 `salt`를 검사한다. `if not on: return False, None`을 먼저 둔다 (`research/38` 4절 2) — W1 보고
- (완료 2026-12-05, 커밋 `d61e360`: ASCII 배치 + `run.py`, PLAN v0.13.10) 2026-12-05 **진단 완료: `research/45` (원인 = 배치 `oem` 949 인코딩 vs 콘솔 65001). 선택지 (b) ASCII 배치 + UTF-8 `run.py` 추천. 수정은 사용자 결재 대기. U1 실제 설치 전에 고치는 것이 좋다.** `tests/test_install.py`의 `HijackTest.test_shim` · `ShimTest.test_shim_runs_from_any_folder_and_is_removed` 2건은 한글 경로 폴더 + 코드 페이지가 다른 콘솔에서 실패한다 (`73ff7a6` · `aa89def`에서도 같다. 영문 경로는 통과). 원인 후보: `wisp/core/install.py:103-105` shortcut 한계. 결정 필요: 시험 환경을 고정할지 / shim이 한글 경로에서 `%USERPROFILE%` 치환을 쓸지 — W4
- 2026-12-05 `wisp uninstall`이 `state.json`이 없어도 `state.set_pause(True)`로 폴더 · 파일을 새로 만든다 (네온 N3, `research/43` 4절 (e)). 의도인지 정한다 — W4
- 2026-12-05 Orca 프로필 id 형식이 개인정보를 담는지 U1 전에 확인한다 (`research/43` 4절 (b)) — W4
- 2026-12-05 F5: 옛 이름 백업(`<파일>.wisp-bak`) 이전 · 삭제. U1 실제 설치 전이라 옛 이름 백업이 있는 PC는 없다. U1 전에 `Grep wisp-bak`으로 다시 확인 — `research/44`
- 2026-12-05 F6: 깨진 `state.json`에서 `set_pause`가 salt · consent를 지운다 — `research/44`
- 2026-12-05 F7: `init` · `uninstall` 동시 실행 시 `pause` 유실 (잠금 없음) — `research/44`
- 2026-12-05 F10: 출력의 전체 경로. 이슈에 붙일 때만 문제 — `research/44`
- 2026-12-05 F12: `doctor`가 프로필 `home`의 옛 · 새 이름 백업 존재를 경고하지 않는다 — `research/44`
- 2026-12-05 F13: `packs`에서 `claude_dirs` 스킬 폴더가 빠져 이전 판 설치 팩이 안 지워진다 (U1 전이라 해당 PC 없음) — `research/44`
- 2026-12-06 **창 승인 구현 — 구현됨 (사용자 실측 U 남음)** (결재: 채택, U1 뒤에 구현. 방법 4 확인 창, tkinter): 단계 W1 ~ W5 (창 함수 · `confirm_human` 인자 · 호출자 3곳 · 시험 · 문서). 수집 동의에도 창 허용 · `rollback --yes`도 같은 구현에 잠근다 (결재). 방법 1(훅 가로채기)은 `claude -p` 1줄로 우회돼 보류 후보다. 설계서 `D:\Temp\wisp-u1\창승인_설계.md` — U1
- 2026-12-07 로컬 팩 상태가 항상 "설치됨"으로 보인다 (`wisp/commands/packs.py:128,194`). 실제 설치 여부를 검사하게 고친다 — M6
- 2026-12-07 `harvest` · `design-clash`가 Codex · Antigravity에서 동작하는지 미확인 — M6
- 2026-12-07 `agent-band` 실설치 미확인 (`orca plugin install <폴더> --approve`, 설치 뒤 표시줄 동작) — M6
- (완료 2026-12-08, PLAN v0.14.7) 2026-12-06 `doctor`가 열어 보지 않은 Orca 프로필(훅 없음)을 `문제`로 센다. 해는 없다. 심각도를 `경고`로 낮추거나 "아직 열지 않은 프로필"로 구분한다 (`docs/U1_결과.md` 발견 7) — U1
- 2026-12-06 Orca 터미널에는 `CLAUDE_CONFIG_DIR`가 설정돼 있어 사람이 `approve` 등을 칠 때 먼저 비워야 한다. 안내 문구를 고치거나 창 승인으로 없앤다 (발견 8) — U1
- 2026-12-06 `hooks` 키 아래에서 재정렬된 빈 이벤트 배열은 `uninstall`이 남길 수 있다 (최상위 `wisp-hook` 키는 `5a44350`로 해결). 문제가 되면 설치 기록을 둔다 — U1 FIXGEMINI
- 2026-12-06 Codex · Antigravity 훅 알림 폴백: Codex는 훅 출력이 화면에 보이는지 미확인, Antigravity는 폴백이다. 알림 표시 방식을 정한다 — U1
- 2026-12-06 Antigravity IDE · Codex 앱 실사용 시험 (G2 · G3 GUI 단계). 백신이 `orca computer` 런타임을 차단해 미확인이다. 백신 예외를 허용하거나 사람이 두 앱에서 직접 1턴 보낸 뒤 신호 줄 수를 센다 — U1
- 2026-12-07 `reply-guard` · `compact-handoff`의 Codex · Antigravity판: 훅 출력 계약 · 컴팩트 이벤트 미확인이라 v1.0은 Claude만이다 (`설계_EHC.md` 2.7) — M6
- (완료 2026-12-07: 원본 순서 `HANDOFF.compact.md` 먼저) 검토_EHC L3: `compact-handoff`가 읽는 인계 파일의 우선순위 — M6
- 2026-12-07 검토_EHC L4: `reply-guard`가 `ko`만 지원하도록 좁힌 것(이전표 60행 "언어를 매개변수로"의 축소)은 결재 목록에 따로 없다. 일괄 확정에 포함된 것으로 보되 사용자 확인이 필요하다 — 검토_EHC L4
- (완료 2026-12-07: 사용자가 쓴 역할만 모두 렌더) 검토_AG L1: `orca.roles` 렌더 방식 — M6
- (완료 2026-12-07: 고정 문장) 검토_AG L2: 볼트 양식의 `/harvest` 문장 — M6
- 2026-12-07 검토_AG L3: `doctor`의 볼트 없음 행과 `_stale_regions` 실패 행의 겹침. 볼트 없음을 경고로 돌려주면 사라지는지 확인한다 — 검토_AG L3
- 2026-12-07 검토_AG L4: 가드 거부 문구는 정본 규칙 파일 밖(호스트 연결 코드)에 있어 두 벌이다. 문구 함수도 규칙 파일로 옮길지, "문구는 각자"로 둘지 정한다 — 검토_AG L4
- 2026-12-07 검토_AG L5: `orca` 검사가 엄격해 오타 1개가 `packs` · `cost` · `sync`를 멈춘다 (오류 문구의 키 경로는 들어갔다). 멈추는 범위를 줄일지 정한다 — 검토_AG L5
- (완료 2026-12-07: `init`에 `%APPDATA%\orca` 감지 안내를 넣지 않았다) 검토_AG L6 — M6
- 2026-12-07 검토_AG L7: `tests/test_install.py`의 `packs/` `rglob`이 `.orca/` · `.claude-plugin/types/` 생성물에 걸려 느려질 수 있다. git 무시 파일을 건너뛰게 고칠지 정한다 — 검토_AG L7
- 2026-12-07 검토_AG L8: `init --orca-vault`가 전체 설치를 다시 계획해 미리보기가 길다 ("orca 설정 변경" 줄은 들어갔다). 길이를 줄일지 정한다 — 검토_AG L8
- 2026-12-07 `install.py`가 길고 일이 여러 개다. 선택 기능 부분을 `wisp/core/extras.py`로 나눈다 (검토_R L6) — S5FIX
- 2026-12-07 `doctor`가 `profile.json`을 1번만 읽게 한다 (검토_R L9) — S5FIX
- 2026-12-07 `packs/agent-guard/src/edit-rules.ts`의 TS 타입 경고 4건. 정본을 고치고 `wisp-band` 복사본을 다시 복사한다 (`?? ''`) — S2G1
- 2026-12-07 secret-guard가 검색어 `id_rsa`를 파일 읽기로 오판한다 (README "한계"에만 썼다). `grep` · `rg`의 패턴 인자를 건너뛴다 — 검토_R L4
- 2026-12-07 `install._same_dir`는 `paths.same_file`에 합치지 않았다 (PATH 문자열 비교라 뜻이 다르다). 이름으로 차이를 드러낼지 정한다 — 검토_R L7
- 2026-12-07 `agent_def_names`가 이름만 얻으려고 원본 4개를 렌더한다. `agent_defs`에 이름 전용 함수를 둔다 — S3W1B
- 2026-12-07 `wisp-band` `plugin.json`에 `author`가 없어 `validate` 경고 1건. 넣을지 정한다 — S2G1
- 2026-12-07 인계 단추의 `sent` 상태 2분 제한은 시험이 없다 (`queued`만 시험) — S5FIX
- 2026-12-07 `uninstall` 중 폴더가 사용 중이면 빈 폴더가 남는다. 남은 폴더를 경고 1줄로 알린다 — S7SECFIX
- 2026-12-07 손으로 고친 기록이 다른 `AGENTS.md`를 가리키면 `uninstall`이 그 파일의 WISP 구간과 `.AGENTS.md.wisp-bak`을 지운다. 필요하면 백업 내용이 wisp 것인지 확인한다 — S7SECFIX
- 2026-12-08 S19 중간: 수정 팩을 백업으로 옮긴 직후 중단되고 다음 설치의 내려받기가 실패하면 활성 팩이 비어 있다 (메모는 백업에 남는다). 이동 단계 · 백업 위치를 기록해 재시도 때 되돌릴지 정한다 (`wisp/core/packs.py` `_replace_folder`) — S20HIGH4
- 2026-12-08 S19 중간: 설치된 팩의 표식 JSON이 깨지면 `uninstall`은 찾지만 `wisp packs remove <이름>`은 "지울 것이 없다"로 끝난다. 경로와 상태를 보이고 확인 뒤 통째 백업할지 정한다 (`packs.installed_folders`) — S20HIGH4
- (완료 2026-12-13) 2026-12-08 S19 중간: `wisp update` 확인 중 같은 SHA의 다른 브랜치로 바꾸면 그 브랜치가 미리 본 커밋으로 이동한다. 미리 본 브랜치 이름도 적용 직전에 확인한다 (`clew/core/update.py`) — S20HIGH4
- (완료 2026-12-13) 2026-12-08 S19 낮음: 사용자가 팩에 더한 빈 폴더는 "설치한 그대로"로 판정돼 백업 없이 지워진다. 기록에 없는 하위 폴더도 변경으로 본다 (`packs._is_pristine`) — S20HIGH4
- (삭제, v0.6) 도깨비불 명함 카드 PNG · Rust 네이티브 렌더러 · "말투 다시 배우기" — 캐릭터 제거 · M0b 취소 · 말투 수치 삭제 (결정 2026-12-04)
