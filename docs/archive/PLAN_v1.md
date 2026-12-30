> **보관 안내 (v1)**: 이 문서는 Python 기반 clew v1 설계 기록으로 `V8-01`(2026-12-29)에서 보관 처리되었습니다. 현행 순수 Rust VER2 정본 설계는 루트 `PLAN.md`를, 결정 정본은 `docs/결정_기록.md`를 참조하십시오.

# PLAN: clew (실뭉치, 에이전트 하네스)

- 후속 계획: 후속 계획은 루트 `PLAN.md`다 (옛 `PLAN_v2.md`, VER2 재설계. 2026-12-23 사용자 승인 · 2026-12-29 정본 교체). VER2의 결정은 `docs/결정_기록.md`의 "VER2" 절에 있다.
- 상태: **확정** (v0.4 사용자 승인 2026-12-04, v0.5 네온 교차 검토 반영, v0.6 사용자 결정 2026-12-04 반영, v0.7 EGM 검토 1차 반영, v0.8 EGM 검토 2차 반영 · 결재 C-1 ~ C-7, v0.10 네온 N2 검토 반영 · 총괄 채택 9건, v0.11 M1 확정값 J1 ~ J7, v0.12 M2 착수 설계, v0.13 M4 · M5 착수 설계, v0.13.3 사용자 결재 6건 반영, v0.13.4 결재 ① ② ⑤ 구현 반영, v0.14.0 M6 빠진 21행 사용자 결재 2026-12-07 반영, v0.14.1 공개본 제외 목록 결재 2026-12-07 반영, v0.14.2 공개본 구성 결재 2026-12-07 반영, v0.14.3 팩 구성 결재 2026-12-07 반영, v0.14.4 공개 전 검토 14건 수정 반영, v0.14.5 재검토 단순화 · 통째 백업 반영, v0.14.6 재검토 높음 4건 수정 반영, v0.14.7 저장소 점검 14건 · 설치 시험 1건 수정 반영, v0.14.8 보안 검토 5건 수정 반영)
- 크기: L
- 버전: v0.15.0 (2026-12-09): 이름을 wisp에서 clew(실뭉치)로 바꿨다 (결정 2026-12-09). v0.14.8 (2026-12-08). v0.14.8: 보안 검토(S28SECREV) 5건 수정 — README 에이전트 설치 PowerShell 명시 · 2단계 중단 조건 · `Grep` `glob` 한계, 팩 삭제 시 표식 후삭제로 중단 잔여물 재실행 정리, `secretPath` Windows 경로 별칭(`.` · 공백 · `:`) 정규화, `doctor`의 `profile.json` JSON 구문 오류(`checkout`)와 형식 · 값 오류(키 수정) 안내 분리. v0.14.7: 저장소 점검(S24AUDIT) 14건 · 실제 설치 시험 1건 수정 — `planned_agents`의 `removed_agents` 제외, 팩 삭제 전 `os.rename`, `init`/`packs` 실패 시 백업 경고 출력 유지, `secret-guard` `Grep` `path` 검사, `profile.json` 첫 쓰기 원자화 · 깨진 파일 `doctor` 복구 명령(`diff`/`checkout`), `doctor` 미동기화 Orca 프로필 안내 분리(종료 코드 제외) 및 제거 후 잔류만 문제, 중복 · 죽은 함수 정리. v0.14.6: 재검토(S19REVIEW3) 높음 4건 수정 — 다른 볼륨 팩 백업 위치, `profile.json` 중단 쓰기 복구, evolve · 규칙 · 에이전트 정의 사용자 수정본 사본(`~/.wisp/backup/files/`), `uninstall`의 shim · PATH 순서 (아래 J7 행 · packs 6번). v0.14.5: 독립 재검토(S17REREVIEW) 반영 — 팩 파일별 보존을 통째 백업(`~/.wisp/backup/packs/`) 단일 규칙으로 단순화 · 다운로드 전 중단 복구 · `lock.held` 잠금 · `--no-cone` sparse-checkout, 정션 evolve · 관리 구간 변경 전 목표 비교 및 `sync`/`uninstall` 미리보기 실제 경로 표시, shim 전체 내용 일치 · 링크 거부, `profile.json` 미커밋 변경 보호, `privacy wipe` `.lock` 제외, 한계 2줄 문서화. v0.14.4: 공개 전 검토 14건 수정 반영 (팩 파일 해시 · 사용자 파일 보존 · `.wisp-old` 복구 · `fetch --depth 1 --filter=blob:none` · 설치 0건 시 종료 1, `rollback` 진행 중 git 작업 보호, `update --no-overwrite-ignore`, `uninstall` 백업 정리 선행, shim 소유 표식 · `%LOCALAPPDATA%`/`%USERPROFILE%` 치환 · 선행 동명 명령 경고, `profile.json` 커밋 실패 원복, 정션 실제 경로 중복 제거 · 충돌 차단, 신호 append · 60일 정리 `signals.<agent>.lock` 공유 잠금, 승인 취소 전 신호 정리 제거). v0.14.3: 로컬 팩 `data-iso` · `humanizer-ko` 추가, `graphify` 제외, 루트 README 2개 작성. v0.14.2: 공개본 구성 확정 (4절 "프로젝트 단계")과 설계 · 코드 어긋남 반영 (문서만). v0.14.1: 공개본 제외 목록 (폴더 3개 · 파일 2개)과 공개 전 어긋남 검토 (4절 "프로젝트 단계" 줄. 근거 `결정_기록.md` 2026-12-07 행). v0.14.0: M6 빠진 21행 결재 반영 (J5 해제 = 프로필 키 `orca` · `extras`, 선택 훅 표, 원칙 5 예외 1문장, D4 · 비목표의 띠 · 앱 안 토스트, 76 · 77행 "옮기지 않음", 이전 단계 · packs 절 문구. 근거 `결정_기록.md` 2026-12-07 행). v0.13.14: M6 로컬 팩 3개 이전 · `LICENSE` MIT (설계 변경 없음). v0.13.13: 확인 창 시간 제한 300초 → 90초 (에이전트 도구 시간 제한 120초 안에 끝나야 한다). v0.13.12: 창 승인 구현 반영 (확인 = 터미널 `y` 또는 wisp 확인 창 · 동의에도 창 · `rollback --yes` 삭제). v0.13.11: U1 실측 결과 반영 (Codex 훅 셸 = PowerShell → `cmd /c` 감쌈 · `ask_consent` isatty 순서. `docs/U1_결과.md`). v0.13.10: M3 · shim 결과 반영 (알림 문구 줄임 · 재알림 24시간 · 끄는 방식 `paths.NOTICE_AGENTS` · 한국어만 · 폴백 1줄, shim = ASCII 배치 + `run.py`). v0.13.9: approve · reject · edit에서 --yes 삭제, 대화형 터미널에서만 확인 (사용자 결재 2026-12-05 C). v0.13.8: 프로필 실패 분류 문구를 구현과 맞춤. 문구만. v0.13.7: B′ 구현 반영 (프로필 실패 분류: 잠김 · 거부 = 오류, 깨진 JSON = 경고. 프로필에는 백업을 만들지 않는다). v0.13.6: Orca 프로필 훅 복사 대응 (B′: `init`은 `~/.claude`만, `uninstall`만 프로필 정리, `claude_dirs` 폐기, 백업 · 임시 파일 `.` 이름, `uninstall`의 `pause`). v0.13.5: 네온 교차 검토 반영과 E5 (C안: `consent --yes` 삭제 · `yes`는 대화형에서만), 동의 질문 EOF = 취소, `rollback`도 `profile/.git` 확인, 신호 정리는 잠금 뒤, `~/.wisp` 링크 거부, `file://` 팩 출처는 시험만, `preview` 32KB. v0.13.4: 결재 ① ② ⑤ 구현 반영 (문서만. 잠금 = `~/.wisp/wisp.lock` · 명령 5개(`later` 포함), 수집 꺼짐 문구, 구현 대기 표시 삭제). v0.13.3: 사용자 결재 6건 "전부 추천대로" (J11 훅 = 절대 경로 · 잠금 파일 = `approve` · `reject` · `edit` · J13 동의 `yes`일 때만 수집 · J14 로컬 팩 3개 = M6 · 규칙 조각 문장 · 옛 커밋 사용자명). 코드는 v0.13.4에서 구현됨. v0.13.2: 총괄 채택 6건 (`removed_agents`, doctor 훅 command는 비밀값만 가림, `커밋됨 · 반영 실패`도 승인 카운터 +1, 규칙 0건이면 `정리 판정 보류` 없음, `wipe`에 카운터 임시 파일, 훅 command 문구). v0.13.1: 문구만 (wisp 훅 식별자 = 진입 파일 이름 `wisp-hook.py`). v0.13: M4 · M5 착수 설계 (4절 "M4 산출물 표" · "M3 알림 모듈 스텁 계약" · "M5 산출물 표" · "M4 · M5 시험 규칙 (네트워크)" · "M4 · M5 사용자 승인 항목", 열린 질문 J13 · J14). 워커 분할 · 함수 계약은 `docs/M45_분할.md`. v0.12.1: 문구만 (핵심 규칙 검증 = 경로 기준, J7 초기 커밋에 `profile.json`). v0.12: M2 착수 설계 (J8 ~ J10, 4절 "M2 산출물 표" · "`/evolve` 호출 계약" · "M2 사용자 승인 항목"). 워커 분할 · 인터페이스는 `docs/M2_분할.md`. v0.11: M1 확정값 J1 ~ J7 · `commands/` 폴더 (4절 "M1 산출물 표", 2절 "`wisp` 명령 경로"). v0.10: 네온 N2 검토 반영 (M1 착수 전 5개 항목 · 판단 필요 9건 · V1 ~ V13). v0.9: 이동만 (C-7). 내용 변경 없음. v0.8: EGM 검토 2차 반영 (결재 C-1 ~ C-7 · M2 착수 전 항목). v0.7: EGM 1차 반영 (M1 착수 전 항목). v0.6: 캐릭터 제거 · 알림 a. 변경 내용과 이유는 7절. v0.5: 3절 "기존 자산 이전 목록" · "무인 진행 규칙 정본" 추가, 네온 교차 검토 반영. v0.4: 네온 v0.3 검토 + EGM 9단계 재감사 반영 (`research/13_neon_v03검토.md`, `egm_review/2026-12-04_PLAN/implementation_readiness_reaudit.md`)
- 범위 원본: `research/07_통합_범위.md` (v1.0 범위 1~24번). 근거: `research/00_종합.md`, `06_neon_추가개선.md`, `08_neon_설계검토.md`.
- 우선순위: `docs/결정_기록.md` > 이 문서 > 코드 · ROADMAP · HANDOFF.

## 1. 목표 · 원칙

**목표**: Claude Code · Codex · Antigravity 사용자가 쓰는 에이전트 설정(하네스)을 한 곳에서 관리한다. 사용할수록 사용자에게 맞게 진화하고, 진화 제안은 사용자가 에이전트에 프롬프트를 보낼 때 한 줄로 알린다. 승인은 `clew approve` · `clew reject`로 한다. 위험과 한계는 5절에 있다.

### 배경
- 지금은 개인 저장소 `claude-config`가 Claude 설정을 관리한다. wisp는 이를 3개 에이전트용 새 비공개 저장소로 옮겨 일반화한다 (이전 대상 = 3절 #23, 처리할 PR #7 · #8 = #24).
- Orca = 여러 에이전트 터미널을 한 화면에서 쓰는 IDE. clew는 `adapters/orca`로 연결한다.
- 총괄 = Claude(작업 지시 · 검증), 네온 = Antigravity(설계 · 구현 공동 · 검토). 역할표는 `ROLES.md`.
- 규칙 = 에이전트 지시문에 주입되는 1건(예: "답변은 존댓말로 쓴다"). 규칙 1건 = 파일 1개이고 이름은 규칙 ID다. 승인한 규칙만 `~/.clew/profile/`에 들어간다 (배포 저장소에는 `profile/`이 없다). 정의는 4절 "M1 산출물 표".
- 용어: EGM = `egm_review/`에 결과가 있는 다단계 문서 검토. 볼트 = 사용자의 개인 지식 정리 폴더 (Orca 관리 문서 포함). `harvest` = 볼트의 지식 정리 명령. `relay-*` = `relay-design` · `relay-build` · `relay-review` 에이전트 정의. `invocationNum` = Antigravity 훅 입력의 호출 번호 필드 (뜻 미확인: 알림 설계 4항). 3절 이전표(`docs/자산_이전표.md`)가 이 용어를 쓴다.

### 원칙
1. 진화는 "제안 후 승인"이다. 승인 없이 규칙을 바꾸지 않는다. 진화는 관리 구간 텍스트만 바꾼다. 설정 JSON(훅 · 권한)은 바꾸지 않는다.
2. 개인정보 최소. 저장되는 신호와 `pending/`에 원문 대화 · `cwd` · 세션 ID · 단어 발췌를 저장하지 않는다. 세션 안 `/evolve`는 대화 원문을 이미 가진다. 저장 금지가 원칙이다.
3. 토큰 0이 기본이다. LLM은 `/evolve` 제안에만 쓴다. 신호 처리는 로컬 계산이다.
4. 상주 프로세스를 두지 않는다. 훅은 짧게 끝난다 (시간 상한은 신호 경로 1항).
5. 권한 · 신뢰 설정(allow 목록, trustedWorkspaces, trusted_hash)은 설치기도 진화도 쓰지 않는다. 키 단위로 적용한다: 훅 키만 쓰고, 같은 파일의 권한 · 신뢰 키는 바이트가 같다 (시험). 예외: 확인(`prompt`)만 더하는 clew 소유 `.rules` 파일 1개(`~/.codex/rules/clew.rules`)는 허용한다. 내용은 고정이고 진화가 바꾸지 않는다. 허용(`allow`) 규칙과 사용자 규칙 파일은 쓰지 않는다 (시험. 결재 2026-12-07).
6. 에이전트 설정 · `profile/` 쓰기는 미리보기 → 승인 → 백업 → 원복 가능이다. 신호 append · `notified` 같은 내부 상태 쓰기는 대상이 아니다. 예외: Orca 프로필은 `uninstall` 때 백업을 만들지 않는다 (원본은 `~/.claude`이고 Orca가 다시 맞춘다. 백업은 `env` 값 사본이라 오류 뒤 남으면 해롭다).
7. 에이전트마다 정본 1개 + 생성물이다. 하드링크를 쓰지 않는다.
8. OS 종속은 설치기 · 경로 처리 한 층에 가둔다 (Mac은 v1.1).

### 비목표 (v1.0)
웹 대시보드 · 캐릭터 · 상주 창 · 트레이 · OS 알림(토스트) · 말투 학습을 만들지 않는다. 에이전트 앱 안의 상태 띠와 앱 안 토스트(선택 플러그인 `clew-band`)는 OS 알림이 아니라서 예외다 (결재 2026-12-07, `docs/결정_기록.md:73`). 짧은 표현 발췌를 하지 않는다. 하드링크 동기화를 하지 않는다. Mac은 v1.1이다. 외부 전송 · 텔레메트리가 없다 (LLM 호출은 `/evolve`의 에이전트 내장 세션만).

## 2. 확정된 설계 결정 (2026-12-04, 사용자 승인)

| # | 결정 | 내용 | 버린 대안 · 이유 (근거) |
|---|---|---|---|
| D1 | 저장 위치 | 승인 규칙은 `~/.clew/profile/` (로컬 git, 승인마다 커밋 1개)다. 그 밖의 파일 위치는 이 표 아래 "저장 파일 표"가 정본이다 | 신호도 profile git에 보관: "모두 지우기"로 안 지워짐 (원칙 2) |
| D2 | 설치기 | Python 표준 라이브러리. 최소 3.11 (설치기 · shim이 3.11의 `-P` 옵션을 쓴다), 64비트. 아래 "설치기 위험 대응" 5건 적용 | PowerShell 설치기: 실행 정책 · MOTW (08_neon [B]) |
| D3 | 상주 방식 | **상주 프로세스 없음.** 훅과 명령줄(`clew`)만 쓴다 | 상주 프로세스(`pythonw` + 로그인 자동 시작 + 트레이): 캐릭터 폐기로 불필요 (결정 기록 2026-12-04) |
| D4 | 알림 · 상태 표시 | 터미널 한 줄 (알림 a). 내용은 아래 "알림 a 설계". v0.14.0: 에이전트 앱 안의 띠와 앱 안 토스트(선택 플러그인 `clew-band`)도 새 상태 표시로 인정한다. clew 설치기가 만들지 않고 사용자가 수동 설치한다 (결재 2026-12-07, `docs/결정_기록.md:73`의 "PLAN D4 변경 결재 필요"에 대한 답) | 트레이 + 토스트(b, 나중에 `pending/` 큐 위에 붙임). 승인 카드 창(c). 캐릭터 (결정 기록 2026-12-04). 확인 창(2026-12-06)은 알림이 아니다: 명령이 확인 단계에서만 띄우고 명령과 같이 끝난다 (상주 없음, D3 유지). 알림 없는 무상태 훅: 사용자가 제안을 볼 수 없다. 명령 출력 끝 1줄만: 명령을 안 치면 볼 수 없다 (폴백으로 남긴다). 선택한 훅 알림의 비용: 훅 시간과 모델 토큰 (5절 R3 · R4) |
| D5 ~ D8 | (폐기) | 번호만 유지. 이유는 `docs/PLAN_변경이력.md` | |
| D9 | M0 분할 | M0a 훅 실측. M0b 렌더 시험은 취소 (결정 2026-12-04) | M0 단일: 훅과 렌더가 서로 독립 (08_neon [A]) |
| D10 | 07 변경 | 14 · 15 · 20번 문구를 렌더 · fps 결정에 맞춰 갱신 (적용 완료). 2026-12-04 v0.6에서 14 · 15 · 16 · 17 · 19번 삭제, 20번 fps 삭제. 07 번호별 처리는 3절 표가 정본이다. 07 원문에 같은 표시를 한다 | 07 원문 유지: 유휴 2fps와 초안 8fps 충돌 (08_neon [C] §5) |
| D11 | Codex 안전 기본값 | 배포판 기본값에 `--yolo` · `approval_policy = "never"`를 쓰지 않는다. 문서 문구로만 둔다 (2절 "배포판 기본값"). 적용 수단을 새로 만들지 않는다. M1 시험: grep 0건 | Codex YOLO 기본값 (사용자 결재 2026-12-04) |

### 저장 파일 표
| 파일 | 위치 | 쓰는 주체 | `clew privacy wipe` (M4) |
|---|---|---|---|
| 승인 규칙 | `~/.clew/profile/` (로컬 git) | `approve` · `rollback` | 지우지 않는다 |
| 승인 대기 제안 | `~/.clew/pending/<id>.json` | `/evolve` · `approve` · `reject` · `clew later` (알림 설계 5항 5호) | 지운다 |
| 제안 입력 (M2) | `~/.clew/pending/inbox/<무작위>.json` | `/evolve` 세션의 에이전트가 쓰고 `clew evolve --submit`이 읽은 뒤 지운다 (`pending/*.json` 검색에 걸리지 않는다) | 지운다 (`pending/` 안) |
| 런타임 경로 | `~/.clew/runtime.json` | 설치기 | 지우지 않는다 |
| 신호 | `%LOCALAPPDATA%\clew\signals\signals.<agent>.jsonl` | 훅 | 지운다 |
| 알림 상태 | `%LOCALAPPDATA%\clew\notified.<agent>.json` | 알림 모듈 | 지운다 |
| 주간 카운터 (M4) | `%LOCALAPPDATA%\clew\stats.json` (형식은 4절 "M4 산출물 표") | `approve` · `reject` · `edit` | 지운다 |
| 규칙 사용 기록 (M5) | `%LOCALAPPDATA%\clew\rule_use.json` (규칙 ID · 날짜뿐. 형식은 4절 "M5 산출물 표") | `clew evolve --submit` | 지운다 |
| 해시 솔트 `salt` (M2) · 동의 `consent` · 수집 멈춤 `pause` (M4) | `%LOCALAPPDATA%\clew\state.json` | 설치기(`init`이 `salt`를 처음 쓴다) · `clew privacy`. 훅은 읽기만 한다 | `salt`를 새 값으로 바꾼다 (J9. 과거 신호와 새 신호의 해시를 잇지 않는다. 순서는 "M4 산출물 표" `wipe` 행). `consent` · `pause`는 남긴다 |

### 진화 흐름
어댑터 슬래시 명령(`/evolve`) → core가 제안 생성(입력 정화) → `~/.clew/pending/` → `clew approve/reject`(M2) → core 함수 1개가 `profile/` 커밋. `approve` · `rollback`은 끝에 `clew sync`를 호출한다. 순서는 적용 → 커밋 성공 → 큐 삭제다. 사람 명령 5개(`approve` · `reject` · `edit` · `rollback` · `later`)만 `~/.clew/clew.lock`로 잠근다. 방식은 `msvcrt` OS 잠금이고 명령 전체를 잡는다. 이미 잠겨 있으면 기다리지 않고 바로 실패한다 (exit 1). `rollback`은 확인 화면에 보여 준 승인을 그대로 실행에 넘긴다. 프로세스가 죽으면 OS가 잠금을 푼다. 훅 경로 · `sync` · `evolve --submit` · `privacy wipe` · `pending`은 잠그지 않는다 (결재 ② 2026-12-04, `later`는 결재 F2 2026-12-05, 구현됨 `clew/core/lock.py`). `git commit`이 실패하면 `profile/` 변경을 되돌리고 `sync`를 호출하지 않는다. M3의 알림 모듈과 `clew pending`은 같은 큐를 읽는다. 나중에 b(트레이 + 토스트)도 같은 큐를 읽는다.

### 신호 경로
1. 훅은 항상 exit 0으로 끝낸다. 시간 상한(값 · 기준은 알림 설계 3항 7호)을 넘기거나 실패하면 신호를 버린다 (에이전트를 막지 않는다). 훅은 최상위에서 `BaseException`을 잡고 `argparse`를 쓰지 않는다 (인자 오류가 exit 2로 끝나지 않게 한다).
2. 수집은 동의가 `yes`이고 멈춤이 아니며 `salt`가 있을 때만 한다 (아니면 stdin을 읽지 않는다). 훅은 `signals.<agent>.jsonl`에 줄을 추가(append)한다. 줄의 필드는 아래 "신호 스키마표"뿐이다 (이벤트 종류 · 시각 · 프로젝트 해시 · 선택 메타데이터). 문장 · 경로는 쓰지 않는다. 공유 상태 파일은 쓰지 않는다. **예외 1건:** 알림 모듈은 에이전트별 `notified.<agent>.json`(마지막 알림 시각과 알린 제안 id, 원자적 교체)을 쓴다. 같은 에이전트의 세션이 동시에 쓰면 마지막 쓰기가 이기고 알림이 한 번 중복되거나 누락될 수 있다 (유실 허용).
3. `/evolve`와 `clew` 명령이 필요할 때 읽는다. 깨진 줄은 건너뛴다 (유실 허용. 쓰기는 append 모드 `write` 1회. 4절 "M2 산출물 표"). "반복 오류"는 읽는 쪽이 `error` 줄을 세어 만든다 (훅은 상태를 쓰지 않는다). 신호는 60일 뒤 삭제한다. 삭제는 `clew` 명령 · `/evolve` 실행 때 한다 (한계: 명령을 오래 안 쓰면 60일이 지난 신호가 남는다. 5절 R7).
4. 저장 전 2중 거르기: ① 훅에서 허용 필드만 뽑는다 ② 저장 직전 정규식으로 원문 · 경로 · 세션 ID를 검사한다. 프로젝트는 `state.json`의 무작위 솔트 + SHA-256 앞 8자(`proj`)로만 저장한다.

**신호 스키마표** (JSON 한 줄 = 1건. 읽는 쪽은 모르는 필드를 무시한다)

| 필드 | 타입 | 출처 |
|---|---|---|
| `v` | 정수 (1) | 훅 상수 |
| `ts` | 문자열 (UTC, 끝에 `Z`) | 훅 시계 |
| `agent` | `claude` \| `codex` \| `antigravity` | 훅 명령 인자 |
| `kind` | `turn_start` \| `turn_end` \| `error` | 아래 이벤트표 |
| `proj` | 문자열 8자 | 입력의 `cwd`를 솔트와 SHA-256으로 해시한 앞 8자. `cwd`는 저장하지 않는다 |
| `permission_mode` (선택) | 문자열 | Claude 입력의 같은 키 |
| `terminationReason` · `executionNum` (선택) | 문자열 · 정수 | Antigravity `Stop` 입력의 같은 키 |
| `error_class` (선택) | 문자열 (정규화한 범주. 원문 아님) | Antigravity `Stop`의 `error` |

선택 필드의 실제 값은 미확인이다 (M0a는 키 이름만 기록했다). 허용 값은 4절 "M2 산출물 표"가 정한다. 허용 밖 값은 저장하지 않는다 (필드만 뺀다). Codex `UserPromptSubmit` · `Stop` 입력에도 `cwd` · `permission_mode`가 있다 (공식 문서. 실발동은 미확인).

**훅 등록 이벤트 → 신호 종류 → 사용 키.** 훅은 턴 경계 이벤트(`UserPromptSubmit` · `Stop` · `PreInvocation`)에만 등록한다. `PreToolUse`는 도구 호출마다 발동하므로 등록하지 않는다. 그래서 소스가 없는 신호 종류(제안 · 가드 차단)는 뺀다. 키 이름은 `docs/M0a_결과.md` 6행 표다. 저장하는 값은 위 신호 스키마표뿐이다.

이 절의 금지는 **clew 설치기가 설정 JSON에 등록하는 훅**(`clew-hook.py` 프로세스)에 대한 것이다. 사용자가 직접 설치하는 플러그인 훅(`agent-guard`의 `agent.tool.before`, `clew-band`의 `tool.call`)은 clew가 등록하지 않으므로 이 금지와 충돌하지 않는다 (v0.14.0. 설치는 `packs/`의 README를 따른다).

**선택 훅 표 (v0.14.0)** — 신호 수집 훅과 별개다. 같은 `clew-hook.py`에 `kind`만 더한다 (식별 · 제거 코드 재사용). 아무것도 저장하지 않는다. 도구 호출마다 도는 훅이 아니다 (턴당 1회 · 컴팩트당 1회).

| 선택 기능 (`extras` 이름) | 에이전트 | 이벤트 → `<kind>` | 기본 |
|---|---|---|---|
| `reply-guard` | Claude만 | `Stop` → `reply_guard` (마지막 답이 한글이 아니면 1회 막음. `profile.json`의 `language`가 `ko`일 때만. v1.0은 `ko`만) | 끔 |
| `compact-handoff` | Claude만 | `SessionStart`(`matcher: compact`) → `compact_handoff` (컴팩트 뒤 인계 문서를 컨텍스트에 넣음) | 끔 |

켜고 끄는 방법은 `clew init --with <이름,…>` · `--without <이름,…>`이고 `profile.json`의 `extras`에 저장한다 (4절 "M1 산출물 표" 프로필 키). 같은 이벤트에 같은 기능의 비-clew 훅이 있으면 경고하고 건너뛴다 ("설정 JSON 편집 규칙"의 같은 이벤트 비-clew 훅 줄). 훅 `main`은 실행 때 `extras`를 읽어 꺼져 있으면 출력 없이 끝낸다. 켠 선택 훅은 M3 완료 기준 ⑦의 엔트리 총수에 더한다.

| 에이전트 | 등록 이벤트 | 신호 종류 | 사용 키 |
|---|---|---|---|
| Claude | `UserPromptSubmit` | `turn_start` | `hook_event_name`, `cwd` (→ `proj`), `permission_mode` |
| Claude | `Stop` | `turn_end` | 같음 |
| Antigravity | `PreInvocation` | `turn_start`. 도구 호출 사이에도 발동하므로 턴당 1회가 아니다 (M0a 기록: 한 프롬프트에 2회). 건수는 호출 수다 | `hookEventName`, `cwd` |
| Antigravity | `Stop` | `turn_end`. `error`가 비어 있지 않으면 `error`도 쓴다 | 같음 + `error` (비어 있는지 · 범주만 본다), `terminationReason`, `executionNum` |
| Codex | `UserPromptSubmit` · `Stop` (신뢰 승인 후. 미검증) | 같음 | 미확인 (M0a 무발동) |

**`/evolve` 입력 (3줄) · 제안 예시.** 입력은 아래 3가지뿐이다.

1. 신호 집계: `/evolve`가 `signals.<agent>.jsonl`을 읽어 `kind` · `proj` · 날짜별 건수로 센 값 (반복 오류 = 같은 `proj`의 `error`가 UTC 하루에 3회 이상). 선택 필드별 건수와 `quick_retry`도 센다. `quick_retry` = 같은 `agent` · `proj`에서 `turn_end` 뒤 30초 안의 첫 `turn_start`다. `turn_end` 없이 이어진 `turn_start`(Antigravity `PreInvocation`의 도구 사이 발동)는 세지 않는다. 세션 ID가 없으므로 같은 `proj`의 동시 세션은 섞인다 (보조 근거라 허용). 원문은 없다.
2. 현재 규칙: `profile/rules/*.md`의 ID와 본문 (중복 · 상충 제안을 막는다).
3. 세션 대화: 에이전트가 이미 가진 대화. clew는 이것을 읽지도 저장하지도 않는다. 저장되는 것은 정화한 제안(`pending/`)뿐이다.

구체적 개인화 규칙의 주력 근거는 세션 안 `/evolve`의 대화 회고이고, 신호는 보조 근거다.

예시 (문구는 `/evolve` 세션이 만든다): ⓐ 대화 근거 — 사용자가 한 세션에서 "커밋 전에 테스트를 먼저 돌려"를 2번 말했다 → `op: append`, `text` = "커밋 전에 테스트를 실행한다". ⓑ 신호 근거 — 한 `proj`에서 Antigravity `error`가 하루 3회 이상 반복됐다 → `op: append`, `text` = "같은 오류가 3번 반복되면 멈추고 사용자에게 보고한다".

### 알림 a 설계 (D4)
1. **목표.** 에이전트 세션에서 사용자가 프롬프트를 보내면 "승인할 규칙 제안 N건"을 한 줄로 볼 수 있다. 사용자는 `clew approve`로 승인한다. 표시 여부는 4절 "M2 착수 전 항목"에서 먼저 확인한다.
2. **어느 어댑터의 어느 이벤트가 한 줄을 보이는가** (M0a 실측: `docs/M0a_결과.md`).

   | 에이전트 | 쓸 이벤트 | M0a 근거 | 출력 방식 | 상태 |
   |---|---|---|---|---|
   | Claude (CLI, `-p` 시험) | `UserPromptSubmit`. 매 호출에서 빈도 조건(4항)을 평가 | 발동 확인 (비대화형 `-p`만). 실행 108 · 130ms | 훅 stdout. 화면 표시 · 모델 컨텍스트 포함 여부는 **미확인** (M2 착수 전 실측) | 사용 가능 |
   | Claude (Orca 채팅) | 같음 | 미실행. 프로필 `settings.json`을 읽는다. Orca가 세션 시작 때 `~/.claude`에서 복사한다. `uninstall`만 찾은 프로필에서 clew 엔트리를 지운다 (`research/42` 7절 B′) | 같음 | 미검증 |
   | Antigravity (CLI, `-p` 시험) | 없음 (`PreInvocation`은 신호 수집만) | 발동 확인 (비대화형 `-p`만). 실행 100 · 107 · 128 · 185ms. 출력은 화면 · 모델에 가지 않음 (`docs/M2pre_결과.md`) | `clew` 명령 폴백 | 폴백 |
   | Antigravity (IDE) | 같음 | 미실행. 같은 `hooks.json`이라 발동 가능성이 높다 (추정) | 같음 | 폴백 |
   | Codex (CLI) | 없음. 승인 후 `UserPromptSubmit` 가능 (미검증) | 신뢰 승인 전 **무발동** (`codex exec`) | `clew doctor` · `clew status` 폴백 | 폴백 |
   | Codex (앱) | 같음 | 설치됨 · 미실행 | 같음 | 폴백 |

   - 상태 칸: 사용 가능 = M0a에서 훅 발동을 확인했다 (표시 여부는 별개). 미검증 = 미실행이거나 추정이다. 폴백 = 훅 알림을 쓰지 않고 `clew` 명령 출력으로 알린다.
   - `SessionStart`는 M0a가 실측하지 않았다. 그래서 실측한 이벤트(`UserPromptSubmit` · `PreInvocation`)를 쓴다. M2 착수 전 항목에서 `SessionStart`를 선택 확인한다.
   - 설치기는 알림 훅을 **어댑터 훅 키에만** 쓴다. 권한 · 신뢰 키는 쓰지 않는다 (원칙 5). Codex 신뢰는 사용자가 한다.
3. **훅 동작** (신호 경로 1항을 따른다).
   1. **프로세스 1개.** 에이전트 이벤트마다 clew 신호 · 알림 훅 엔트리는 1개다. 같은 프로세스가 `signal`(M2) → `notice`(M3) 모듈을 차례로 부른다. 프로세스를 2개로 띄우면 Python 기동 비용(M0a 실측 약 90~185ms)이 2배가 된다. `notice`는 턴 시작 이벤트(`UserPromptSubmit` · `PreInvocation`)에서만 부른다.
   2. 훅은 항상 exit 0이다. `signal`이 상한을 거의 썼으면 `notice`는 건너뛴다. `signal`이 예외로 실패해도 `notice`는 돌고, 예외는 그 뒤에 올라가 `clew-hook.py`가 삼킨다.
   3. `notice`는 `~/.clew/pending/*.json`과 `notified.<agent>.json`만 연다. 큐 파일에서 `v` · `id` · `created` · `snoozed_until`만 쓴다 (수 KB, 상한 20건: 5절 R1). 규칙 본문 · 요약은 읽어도 출력하지 않는다.
   4. 건수에서 빼는 건: `created`가 30일 지난 건, 읽기 실패한 건 (M4: `snoozed_until`이 미래인 건). 훅은 `pending/`를 쓰지 않는다 (정리는 `/evolve` · `clew pending`이 한다. 5항 5호).
   5. 건수가 0이면 아무것도 출력하지 않는다.
   6. 출력은 한 줄이다. 규칙 본문 · 제목은 출력하지 않는다. 건수만 쓴다 (개인정보 최소 · 토큰 최소).
   7. **시간 상한 N ms.** 기준 시작점은 `main()` 진입 직후의 `perf_counter`다 (인터프리터 기동은 뺀다. M0a의 89~185ms는 프로세스 생성부터 잰 값이라 기준이 다르다). 초과하면 신호를 버리고 `notice`를 건너뛴다. **N = 100ms** (v0.12 확정. 기동을 뺀 값이라 M0a의 경계 문제가 없다. 신호 1줄은 몇 ms 일이다). 기동 시간 비교(R3, 2026-12-04 이 PC, `-c pass` 5회): `py -3` 166 ~ 359ms, 절대 경로 68 ~ 111ms. 훅 명령 형식은 `runtime.json`의 절대 경로다 (J11 결정, 8절).
4. **문구 · 빈도.**
   - 문구 형식 (한국어 기본, 사용자 언어는 프로필 값): `[clew] 규칙 제안 N건 대기. 확인: clew pending` (사용자 결재 2026-12-05: 문구를 줄인다). 재알림 24시간. 끄는 방식은 코드 표 `paths.NOTICE_AGENTS = ("claude",)`다. 언어는 한국어만이다. 폴백 1줄은 `pending` · `sync` · `doctor`에서 건수 > 0일 때 항상 출력한다 (`status`는 `status_line`에 건수가 있어 중복 출력하지 않는다)
   - **빈도 제한: 에이전트별 "마지막 알림 기록"으로 판정한다.** `invocationNum`은 쓰지 않는다 (Antigravity에만 있고 뜻이 미확인). 출력 조건 (둘 중 하나): ① 마지막 알림 때 없던 id의 활성 건이 있다 (`ids`가 없는 옛 형식 파일은 `created`가 마지막 알림 시각보다 늦은지로 본다). ② 마지막 알림 뒤 24시간이 지났고 건수가 1 이상이다. 마지막 알림 시각이 지금보다 미래이면 기록이 없는 것으로 본다. 승인 · 거절 · 나중에 · 만료로 건수가 줄어도 ①은 발동하지 않는다 (알림 피로 방지. 5절 R6).
   - 마지막 알림 시각과 알린 id(`ids`)는 `%LOCALAPPDATA%\clew\notified.<agent>.json`에 쓴다. **에이전트마다 파일 1개, 쓰는 주체는 알림 모듈뿐이다.** `clew approve|reject`는 이 파일을 지우지 않는다.
   - 쓰기는 원자적 교체다 (임시 파일 → `os.replace`). 같은 에이전트의 세션이 Orca에서 동시에 돌 수 있다. 동시 쓰기는 마지막 쓰기가 이기며 최악은 알림 1회 중복 또는 누락(24시간 안에 다시 알림)이다. 이 한계와 예외 문구는 신호 경로 2항에 있다. 세션 ID는 쓰지 않는다 (원칙 2). 파일이 깨지면 무시하고 한 번 더 알린다.
   - 훅 알림 대상(`paths.NOTICE_AGENTS`, 지금은 `claude`뿐)이 늘면 알림은 에이전트당 1번씩 나온다 (파일이 에이전트별이다). 의도한 동작이다.
5. **`pending/` 형식 조건** (b가 나중에 읽을 수 있게. b는 `pending/`를 읽기만 한다. M2가 지킨다).
   1. **파일.** 건마다 `~/.clew/pending/<id>.json` 1개. `id`는 시각(`YYYYMMDDTHHMMSSZ`) + `-` + 무작위 16진수 6자 (4절 "M1 산출물 표"의 규칙 ID. 정렬 가능, 세션 ID 아님). 훅 · b · 알림 모듈은 `*.json`만 본다 (하위 폴더 `inbox/`는 보지 않는다). 임시 파일 이름은 `<id>.json.<pid>.tmp`이며 `*.json`에 걸리지 않는다 (J8). 정리는 수정 시각이 5분 지난 `.tmp`만 지운다 (진행 중 쓰기를 지우지 않는다).
   2. **형식.** UTF-8, JSON, 최상위 `"v": 1`. 읽는 쪽은 모르는 필드를 무시한다 (필드 추가로 b가 깨지지 않는다).
   3. **필드.**

      | 필드 | 뜻 | 쓰는 주체 |
      |---|---|---|
      | `v` | 스키마 버전 (정수) | `/evolve` |
      | `id` | 건 이름 (파일 이름과 같다) | `/evolve` |
      | `created` | 생성 시각 (ISO 8601, UTC `Z`) | `/evolve` |
      | `agent` | 제안을 만든 에이전트 (출처일 뿐이다. 적용 범위는 규칙 파일의 `agents:`) | `/evolve` |
      | `kind` | 제안 종류. 값은 `payload.op`와 같다 (규칙 추가 · 수정 · 삭제 = `append` · `replace` · `remove`) | `/evolve` |
      | `summary` | 짧은 한 줄. 개인정보 검사 통과 후 저장 | `/evolve` |
      | `preview` | 변경 미리보기 텍스트. **JSON 안의 문자열**이다 (분리 파일을 두지 않는다. 고아 파일이 생기지 않는다). `payload`에서 core 함수 1개가 만든다. `/evolve` · `clew pending --show` · `approve` 확인이 같은 함수를 쓴다. 저장값은 외부 읽기(b)용 스냅샷이다. `--show` · `approve`는 저장값을 읽지 않고 항상 `payload`에서 다시 만든다. 승인은 `payload`만 적용한다. 크기 상한 32KB (UTF-8 바이트, v0.13.5). 넘으면 그 건을 저장하지 않는다 | `/evolve` |
      | `payload` | 승인할 때 `profile/`에 적용하는 본문: `{"target": "rules/<규칙 ID>.md", "op": "append\|replace\|remove", "text": "<규칙 본문>"}`. `op`의 대상은 규칙 ID다 (`append`의 새 규칙 ID = 이 건의 `id`). 개인정보 검사 통과 후 저장 | `/evolve` |
      | `snoozed_until` | M4가 추가한다 (M2는 쓰지 않는다). `clew later`가 정한 재알림 시각. 없으면 `null` | `clew later` |

   4. **원자적 쓰기.** 임시 파일에 쓰고 `os.replace`로 이름을 바꾼다. Windows에서 읽는 쪽이 잡고 있어 `PermissionError`가 나면 50ms 간격으로 최대 5회 다시 시도한다 (v0.12 확정). 끝내 실패하면 그 건은 저장하지 않고 "실패"로 출력한다 (다음 `/evolve`에서 다시 제안한다).
   5. **쓰기 주체 · 상한.** `/evolve`(생성. 생성 직전에 만료 건을 정리하고, 큐가 20건이면 새 제안을 만들지 않고 안내한다) · `clew approve|reject`(삭제) · `clew later`(`snoozed_until` 교체) · `clew pending`(만료 · `.tmp` · 24시간 지난 `inbox/*.json` 정리). **20건 경계 (v0.12):** 큐 건수 = 정리 뒤 `pending/*.json` 파일 수다. `v` 값 · `snoozed_until`과 무관하게 모두 센다 (미룬 건도 자리를 차지한다). 한 번에 여러 건을 내면 내는 순서대로 `20 - 건수`까지 저장하고 나머지는 "큐 가득"으로 거부한다. 훅 · b · 알림 모듈은 읽기 전용이다.
   6. **상위 버전.** `v`는 1만 쓴다. `v` > 1 처리는 스키마를 바꾸는 버전이 정한다 (M2는 최소 필드만 쓴다). `v != 1`인 건은 만료 정리에서도 건드리지 않는다.
   7. **만료.** `created` 기준 30일이 지나면 만료다. 훅은 건수에서만 뺀다. `/evolve` · `clew pending`이 지운다 (5절 R1과 같은 30일).
   8. 승인은 항상 core 함수 1개를 거친다 (진화 흐름). b가 큐 파일을 직접 지우지 않는다.
   9. **승인 검증.** `approve`의 `payload.target`은 정규식 `^rules/[0-9]{8}T[0-9]{6}Z-[0-9a-f]{6}\.md$`만 통과한다. `resolve()` 결과가 `profile/rules/` 하위가 아니면 거부한다. 심볼릭 링크 · 정션은 거부한다 (핵심 규칙 · 관리 구간 밖 · 설정 JSON을 지킨다). `kind`와 `payload.op`가 다르면 거부한다. `append`의 대상이 이미 있거나 `replace` · `remove`의 대상이 없으면 거부한다. 시험 4종: `..` · 절대 경로 · 드라이브 문자 · 설정 JSON 경로. 정션 시험 1개를 더한다.
   10. **시험.** 스키마 시험 1개: 필수 필드, `v` 값, 모르는 필드 무시, `.tmp` 무시, 만료 판정.
6. **새 요구 2개.** `clew pending` (목록 · `--show <id>` 미리보기): 07 #13의 승인 수단이다. 범위 추가가 아니다. M2. `clew status`: 한 줄 상태. 근거: 07 #14 · 15 · 16 · 19 삭제의 대체재다. M3.

### 설치기 위험 대응 (08_neon [B], D2)
| # | 위험 | 대응 |
|---|---|---|
| 1 | `py.exe` 없는 PC | 탐색 순서 `py -3` → `python`(WindowsApps 가짜 alias 제외, 실행 검증) → 일반 경로. 찾은 경로를 `~/.clew/runtime.json`에 저장 |
| 2 | PowerShell 실행 정책 · MOTW | `install.cmd` 얇은 래퍼 (cmd 배치. PowerShell을 쓰지 않아 실행 정책과 무관하다) |
| 3 | CP949 인코딩 | 모든 파일 I/O에 `encoding="utf-8"`. 훅 명령에 `-X utf8` |
| 4 | 32비트 Python | `clew doctor`가 `struct.calcsize("P")*8 == 64` 검사 |
| 5 | Python 업그레이드로 훅 단절 | 훅 command는 `runtime.json`의 절대 경로를 등록하고 `clew.cmd` shim은 `py -3`을 유지한다 (J11 결정, 구현됨). `pyw`는 쓰지 않는다. `clew doctor`가 깨진 런타임을 감지하고, `clew init` 재실행이 고친다 |

- **`clew` 명령 경로 (M1)**: 설치기가 `clew.cmd` shim(→ `py -3 -m clew`)을 사용자 PATH에 추가한다 (원칙 6: 미리보기 → 승인 → 백업 → 원복). shim은 ASCII 배치 `py -3 -P -X utf8 "%~dp0run.py" %*`와 UTF-8 `run.py`다. `run.py`는 저장소 경로를 `sys.path` 맨 앞에 넣고 `runpy.run_module("clew", run_name="__main__", alter_sys=True)`를 실행한다 (사용자 결재 2026-12-05 (b)). `py` 실행기가 없고 python 경로가 비 ASCII이면 `init`이 오류로 멈춘다. 추가하지 못하면 shim의 전체 경로(`~/.clew/bin/clew.cmd`)로 실행하라고 안내한다 (`py -3 -m clew`만으로는 저장소 밖에서 import가 안 된다).
- **배포판 기본값 (Codex 워커 YOLO 모드)**: Codex 워커를 YOLO 모드로 실행하는 값을 배포판 기본값으로 쓰지 않는다. 배포판 기본값은 더 안전하게 정한다 (사용자 결재 2026-12-04). 기본값: `--ask-for-approval on-request` + `--sandbox workspace-write` (또는 Codex CLI 기본 승인 모드). `--yolo` · `--dangerously-bypass-approvals-and-sandbox` · `approval_policy = "never"`는 쓰지 않는다 (1절 원칙 5 · 6). 위치: adapters/codex (기본 설정). 근거: 네온 교차 검토 `research/18` 3절. 위 위험 5건에는 넣지 않는다. 적용 수단은 문서 문구뿐이다. M1이 grep 시험 1개로 확인한다 (D11).

## 3. 범위 (동결)

`research/07_통합_범위.md`의 v1.0 범위 1~24번. 아래 번호 대조 표가 정본 배정이다.

### 번호 대조 표 (07 v1.0 범위 → 단계)
| 07 # | 내용 (요약) | 단계 |
|---|---|---|
| 1 | 구조 `core/` → `adapters/`(claude · codex · antigravity · orca) + `packs/`. 배포 저장소에는 `profile/`이 없다 (로컬만: `~/.clew/profile/`, 로컬 git은 별도). 경로 목록은 4절 "M1 산출물 표" | M1 |
| 2 | 동기화 `clew sync` (관리 구간 `<!-- BEGIN/END CLEW -->`만 다시 씀) | M1 |
| 3 | 진화 불가 핵심 규칙 (목록 정본은 M1이 `core/`에 둔다) | M1 |
| 4 | 규칙 수명 (크기 예산, 병합 제안, 60일 정리) | M5 |
| 5 | `~/.clew/profile/` 로컬 git + `clew rollback` | M1 |
| 6 | 명령 `init` · `doctor` · `update` · `cost` | M5 (`init` · `doctor` 골격은 M1) |
| 7 | 외부 스킬 `packs/manifest.json` | M5 |
| 8 | 커밋 전 개인정보 검사 (pre-commit) | M1 (가드 설치) + M6 (최종 스캔 · 회귀 검증) |
| 9 | 지원 OS: Windows 먼저 | M1 (설치기 · 경로 처리 분리로 구현) |
| 10 | 훅 실측 (M0 관문) | M0a |
| 11 | 공용 이벤트 형식 NDJSON v1, 에이전트별 파일 | M2 |
| 12 | 저장 전 2중 거르기, 8자 해시 | M2 |
| 13 | 진화 제안은 제안 후 승인 (`pending/` 큐 + `clew approve/reject`) | M2 |
| 14 | ~~픽셀별 투명 독립 창~~ | 삭제 (v0.6, 결정 2026-12-04) |
| 15 | ~~M0b 승자 + 연속 표정 블렌딩 + 립싱크~~ | 삭제 (v0.6) |
| 16 | ~~외형 조합 + 4단계 성장~~ (승인 규칙 수는 `clew status`가 숫자로만 보인다) | 삭제 (v0.6) |
| 17 | ~~말투 4수치 EMA + 조립형 대사 사전~~ | 삭제 (v0.6, 말투 수치 삭제) |
| 18 | 명령줄 승인 · 수정 · 거절 · 나중에 + 미리보기 | M2 (`approve/reject` · `clew pending --show`) + M4 (`edit` · `later`) |
| 19 | ~~방해 방지 (자동 숨김, 클릭 투과, 위치 기억, 트레이)~~ (방해 방지 대신 알림 빈도 제한을 쓴다. 알림 설계 4항) | 삭제 (v0.6) |
| 20 | 이벤트 선별 | M2 (선별). fps 삭제 |
| 21 | 개인정보 조절판 (`clew privacy` 명령군) | M4 |
| 22 | 주간 한 줄 보고 (`clew report` 명령. 알림 한 줄에 얹지 않는다) | M4 |
| 신규 | `clew status` · 알림 모듈. 근거: 07 #14 · 15 · 16 · 19 삭제의 대체재 | M3 |
| 23 | 옮기지 않는 것 | M6 |
| 24 | claude-config PR #7 · #8 처리 결정 | M6 |

24개 중 14 · 15 · 16 · 17 · 19번은 삭제했다. 20번은 이벤트 선별만 남는다. 나머지는 그대로 배정한다. 알림(M3)은 이벤트 선별과 별개다.

### 기존 자산 이전 목록
07 #1 · #7 · #23의 상세 배정이다. 기존 하네스(`claude-config`, 로컬 설정)의 자산마다 이전 판정과 clew 위치를 정한다. 위치를 3절에 둔 이유: 이 표는 "무엇이 범위 안인가"를 정하므로 범위 절의 번호 대조 표와 같은 곳에 있어야 한다. 절 번호는 바뀌지 않는다.

**읽는 법**
- 판정: `옮김` = 그대로 / `일반화해서 옮김` = 개인 값을 빼고 / `옮기지 않음`. "(형식만)" = 양식 · 필드 이름만 두고 내용은 두지 않는다 (개인 자료).
- 위치: `core` · `adapters/<에이전트>` · `packs` · `profile` · `없음` (07 #1 구조). `profile` = 로컬 `~/.clew/profile/` (배포 저장소에 없다).
- 근거: `01:23` = `research/01_*` 23줄, `00:8` = `research/00_종합.md` 8줄, `15:B1` = `research/15` B절 1번 등. 파일 번호만 쓴다.
- `C` = `collaboration.md` 파일 단위 근거 (`01:23` · `01:155` · `01:172` · `03:23`). `C*` = C만 있다. 절 판정은 `collaboration.md` 전문을 읽은 네온 교차 검토가 확인했다 (`research/18` 3절). `06_neon:111` = `research/06_neon_추가개선.md` 111줄. `18` = `research/18_neon_이전목록검토.md`.
- 비밀 · 식별자 파일은 열지 않았다. 이름만 쓴다.
- 이전 단계: 자산은 소비하는 단계가 옮긴다. 규칙 조각 · 렌더 = M1, 훅 문구 · 가드 = M2 ~ M3, packs = M5, 그 외 = M6. 단 로컬 팩 3개(`harvest` · `design-clash` · `agent-band`)의 이전은 M6다 (J14 결정). M5는 팩 설치 기능과 매니페스트를 만든다. 로컬 팩 3개의 이전은 끝났다: `harvest` · `design-clash`는 매니페스트에 local로 등록했고, `agent-band`는 Orca 플러그인이라 매니페스트 밖에 소스만 두고 수동 설치한다 (D1). v0.14.0: 이번 결재(2026-12-07)로 이전표에서 빠졌던 21행(묶음 A ~ I)과 66행을 모두 M6에 넣는다. 진행 순서는 3단계다 (① 묶음 B · D · F · I → ② E · C · H → ③ A · G). 단 76 · 77행(단축키 · 색 테마)은 "옮기지 않음"으로 바뀌었다 (Orca 앱이 만든다. `docs/결정_기록.md` 2026-12-07 행).
- "옮기지 않음" 행의 검증: 6가지(07 #23)는 M6 완료 기준이 확인한다. 비밀 · 식별자 이름은 M1 pre-commit 가드와 M6 최종 스캔이 확인한다.

표 본문(자산 행 전부)과 "07 #23과의 대조"는 `docs/자산_이전표.md`로 옮겼다 (C-7).

### 무인 진행 규칙 정본
무인 진행 정본과 컴팩트 전 인계 흐름 주의는 `docs/무인진행_규칙.md`로 옮겼다 (C-7). 정본은 `~/.claude/CLAUDE.md`와 `~/.agents/collaboration.md`다. 배포판 기본값: **끔**.

### v1.1 이후 (07에서 그대로)
Mac 지원: 설치기 · 훅 경로 · 어댑터 경로를 Mac용으로 추가한다. ("말투 다시 배우기"는 삭제했다. v0.6, 말투 수치 삭제.)

### 주차장 (07)
- 지인끼리 규칙 카드 교환 (총괄). (도깨비불 명함 카드 PNG는 삭제했다. v0.6.)

## 4. 단계 표

**의존성**: M1 → M2, M2 → M3 · M4, M3 → M4(알림 검증), M1(`doctor`) → M5. M2는 M1의 `runtime.json` · 설치기 · `profile/`가 필요하다. M3은 M2의 `pending/` 형식과 훅 프로세스가 필요하다. M3이 보류되는 동안 M4는 알림 모듈 스텁으로 시험한다 (인터페이스는 아래 "M3 알림 모듈 스텁 계약". M3이 같은 인터페이스를 채운다). M2 착수 전 항목(훅 출력 실측)이 막는 것은 M3(과 M6)이다. M2의 신호 수집은 이 실측과 독립이다 (결정 기록 2026-12-04 무인 진행 행: M3 · M6만 실측 승인까지 대기. 결정 기록이 우선이다).

**M0a 현재 상태**: 1부 끝. GUI 3행(Orca Claude 채팅 · Codex 앱 · Antigravity IDE)과 Codex 신뢰 승인이 남았다. 완료 체크리스트 (증거는 `docs/M0a_결과.md`):
- ① 설치된 앱 행 채움: 미완 (위 3행 + Codex CLI 승인 전 무발동). 결과 표
- ② 원복 `diff` 0건: 완료. "원복 검증" 표
- ③ 훅이 안 된 앱의 대체 1개: 기록함. "훅이 안 된 앱의 대체 방법" 표
- ④ 파일당 10분 안: 완료 (약 31 ~ 36초). "원복 검증" 표
- ⑤ 기록 파일 grep 0건: **미확인** (결과 문서에 실행 기록이 없다)
- 백업 4개(`*.wisp-m0a.<시각>`): 원복 `diff` 0건을 확인했으므로 사용자 승인을 받아 삭제한다 (자동 삭제 없음)

**프로젝트 단계**: 1 수집 · 2 설계(이 PLAN) · 3 구현(M0a ~ M6) · 4 검증 · 5 공개. 4단계 검증은 M6의 스캔과 별도로 프로젝트 전체에서 한다. 5단계 공개본 구성 (사용자 결재 2026-12-07):
- 남는 것: 코드(`clew/` · `clew-hook.py`), 시험(`tests/`), 팩(`packs/`), `docs/core/`, README(한국어 · 영어), `LICENSE`, 시험 · 설치가 읽는 파일(`install.cmd` · `tools/` 등).
- 빼는 것: 폴더 `research/` · `egm_review/` · `m0/`, 파일 `HANDOFF.md` · `PLAN.md` · `ROADMAP.md` · `ROLES.md`, `docs/`에서 `core/`를 뺀 전부.
- 공개 전 작업 (끝, 2026-12-07): 설계 문서 · 코드 어긋남 검토, README 작성, 외부 스킬 `packs/manifest.json` 등록. 등록하지 못한 `data-iso` · `humanizer-ko`는 로컬 팩으로 담고 `superpowers-lite` · `graphify`는 뺐다 (결재 2026-12-07).

세션 구조: 혼합형 (총괄 + 단계별 작업 세션). 크기 L(통합 작업방식 규칙)이므로 각 단계 끝에 `docs/Mn_결과.md`를 쓴다. 설계 · 구현은 항상 네온과 같이 한다 (`ROLES.md`).

| 단계 | 내용 | 07 # | 완료 기준 (확인 방법) |
|---|---|---|---|
| **M0a** | 훅 실측 | 10 | ① 6행 결과 표 중 설치된 앱의 행이 모두 채워짐 (칸과 방법은 `docs/M0a_절차.md`). 미설치 = "미설치", 설치됐으나 못 돌림 = "설치됨 · 미실행" (M2 어댑터에서 "미검증(폴백 기본)"). ② 원복 후 설정 파일 백업과 `diff` 0건 (`config.toml` 포함, 없던 파일은 삭제 = 판정 "파일 없음"). ③ 훅이 안 된 앱마다 대체 1개 (`wisp` 명령 실행 때 세션 파일 1회 스캔 또는 사용자가 직접 부르는 기록 명령 `/wisp-log`, 고르는 규칙은 `docs/M0a_절차.md` 절차 8). ④ 설정 파일당 설치 → 원복 10분 안 (`docs/M0a_절차.md` 절차 6). ⑤ 기록 파일에서 시나리오 고유 문자열 · 사용자명 · 경로 grep 0건 (실행 기록 없음: 위 체크리스트 ⑤) |
| **M0b** | **렌더 시험 — 취소 (결정 2026-12-04)** | 14 · 15 (삭제) | 측정 기록은 `docs/M0b_결과.md`, 원본은 `m0/b/out/`는 보존한다. 렌더 방식 결재는 하지 않는다 |
| (단계 아님) **M2 착수 전 항목** | 훅 출력 표시 · 토큰 5분 실측 | — | 아래 "M2 착수 전 항목". 이 실측이 막는 것은 M3 · M6이다. M2는 기다리지 않는다 (결정 기록 2026-12-04 무인 진행 행) |
| M1 | 기반: 저장소 구조 · 동기화 · 설치기 · 롤백 · 제거 · pre-commit 가드 | 1 2 3 5 8(가드 설치) 9 (+6의 `init` · `doctor` 골격) | pre-commit 개인정보 가드(개발 저장소 전용, 기존 도구 사용 가능)가 설치되고 시험 샘플(이메일, 토큰, 사용자명, 개인 경로)을 막음. `install.cmd`가 새 PC 가정의 위험 5건 시험을 통과 (격리: PATH에서 `py` 제외, 가짜 `WindowsApps\python.exe` 스텁, `ExecutionPolicy Restricted` 시뮬레이션, 32비트 판정 모킹). 끊긴 `runtime.json`에서 `clew doctor`가 복구 명령을 출력. `clew sync`가 관리 구간 밖 바이트를 바꾸지 않음. `clew rollback`이 승인 1건을 되돌림. `clew uninstall` 뒤 clew 키만 빠지고 나머지 바이트는 제거 직전과 같음 (백업 복원은 실패 시만). 핵심 규칙을 진화가 수정하려 하면 거부됨 (경로 기준). 권한 · 신뢰 키는 바이트 동일. 설정 JSON은 아래 "설정 JSON 편집 규칙"으로 고친다: M1은 설치기 골격과 더미 엔트리 시험까지이고, 시험 1개는 "clew 항목 뒤에 다른 항목이 있으면 경고하고 clew 항목만 제거"다. `~/.clew/profile/` 저장소에만 로컬 `user.name`/`user.email`을 고정하고, `clew doctor`는 `git --version`만 본다. "M1 산출물 표"의 경로 · `profile/rules/` 레이아웃 · 규칙 수 함수(승인 규칙 수)를 시험 1개로 확인한다. `clew.cmd` shim 추가 · 원복을 시험한다 (2절 "`clew` 명령 경로"). 저장소 · 어댑터 기본값에서 `--yolo` · `approval_policy = "never"` grep 0건 (D11). 규칙 조각 · 렌더 자산을 옮긴다 (3절 "이전 단계"). 모두 시험으로 증명 |
| M2 | 신호 수집 · 진화 제안 · `pending/` | 11 12 13 18(`approve/reject`) 20(선별) | 에이전트별 상태마다 시험 1개: **검증됨**(훅 발동을 확인한 에이전트)은 훅 입력 샘플로 `signals.<agent>.jsonl`에 신호 스키마표대로 1줄이 생기고 파일이 섞이지 않음. **미검증(폴백)**은 `clew doctor`가 "미검증"과 폴백 안내를 출력. **폴백 구현됨**은 `clew` 명령 실행 때 세션 파일 1회 스캔 또는 `/wisp-log`로 신호 1줄이 생김. 저장된 신호에 원문 · `cwd` · 세션 ID 0건 (정규식 시험, 샘플 100건). 훅은 턴 경계 이벤트(`UserPromptSubmit` · `Stop` · `PreInvocation`)에만 등록하고 신호 종류 3개(`turn_start` · `turn_end` · `error`)만 기록하며 **공유 상태 파일을 쓰지 않음** (시험. 알림 모듈의 `notified.<agent>.json`은 신호 경로 2항의 예외이며 M3이 시험한다). 신호 수집 훅은 에이전트 이벤트당 **프로세스 1개**다 (내부 모듈 `signal` · `notice` 분리. M2는 `signal`만 채운다). 훅은 항상 exit 0 (최상위 `BaseException` 포획, `argparse` 금지). 시험 2개: 시간 상한 N ms(알림 설계 3항 7호)를 넘기면 신호 0줄 · 출력 0건 · exit 0. 결함 주입(깨진 stdin · 예외 · 잘못된 인자)에서도 exit 0 · 신호 단계 출력 0건 (알림 1줄은 예외: 알림 설계 3항 2호). `/evolve`는 에이전트 내장 세션(API 키 불필요)으로 실행한다. 저장되는 신호와 `pending/`에 원문 · 경로 · 세션 ID 0건 (정규식 시험). 입력은 "`/evolve` 입력" 3가지뿐이고 호출 계약표가 있다. `/evolve`가 알림 설계 5항 형식으로 `pending/`에 쓴다 (스키마 시험 1개). `clew pending` 목록 · `--show <id>` 미리보기 · 만료(30일) 정리. `clew approve/reject`가 `pending/` 큐를 처리하고 승인 없이는 `profile/` 커밋 0건. 시험 1개: 승인 → 관리 구간 반영 (`approve`가 `sync`를 호출하고 순서는 적용 → 커밋 성공 → 큐 삭제). `payload.target` 거부 시험 4종(`..` · 절대 경로 · 드라이브 문자 · 설정 JSON 경로. 알림 설계 5항 9호)과 큐 20건에서 새 제안 거부 시험 1개 (5항 5호). 실제 훅 엔트리 설치는 M2다 (M1의 설치기 골격을 쓴다). `clew doctor`가 Orca 프로필마다 clew 엔트리 존재를 감지한다 (R10. 폴더 찾기 = `%APPDATA%\orca\claude-profiles\*\home\settings.json` + `CLAUDE_CONFIG_DIR`). `uninstall`은 찾은 Orca 프로필에서도 clew 엔트리를 지운다. `init`은 `~/.claude`만 쓴다. 프로필 완료 기준은 clew 엔트리 개수다 (바이트 비교 아님). 신호가 60일 뒤 삭제됨 (삭제는 `clew` 명령 · `/evolve` 실행 때 한다는 한계를 시험 설명에 적는다). 미설치 앱 어댑터는 "미검증(폴백 기본)". **v0.12:** M2의 구현 · 시험은 임시 HOME · 임시 `LOCALAPPDATA`까지다. 실제 설치와 실발동 확인은 아래 "M2 사용자 승인 항목"이다. M2에는 "폴백 구현됨" 상태의 에이전트가 없다 (세션 파일 스캔 · `/wisp-log`는 만들지 않는다. 세션 파일은 원문이다). 그래서 그 시험은 해당 없음이다 |
| **M3** | **알림 · 상태 표시 (터미널 한 줄)** | (신규 정의. 07 #14 #15 #16 #19 대체) | 전제: M2 착수 전 항목의 결과가 있다. 결과에 따라 에이전트마다 훅 알림 또는 폴백을 쓴다. ① **`clew status` 출력 형식**: 한 줄이다. `clew: 제안 N건 · 승인 규칙 M개 · 마지막 신호 <ISO 8601 UTC `Z` \| 없음>`. 제안 0건 · 신호 0건이면 `clew: 제안 0건 · 승인 규칙 M개 · 마지막 신호 없음`. 승인 규칙 수는 `profile/rules/*.md` 파일 수다 (M1 산출물 표의 규칙 수 함수를 M3이 읽는다). ② **외부 호출 0건**: `core/notice` · `core/status` 소스에서 네트워크 모듈(`socket` · `urllib` · `http` · `requests`) import 0건 (grep. `clew update` 등 다른 모듈은 범위 밖). 시험에서 `socket.socket`이 예외를 던지게 바꾼 뒤 `clew status` · 알림 모듈이 통과한다. ③ **훅 알림 (표시됨)**: 문구가 알림 설계 4항 형식이다. 빈도 제한 시험: 같은 `pending/` 상태에서 두 번째 호출은 출력 0건. 마지막 알림 이후 생성된 건이 있거나 24시간이 지나고 건수가 1 이상이면 출력 1건. 승인 · 거절 · 만료로 건수만 바뀌면 출력 0건. 훅 실행 시간이 M2 신호 수집 훅 단독 대비 증가한 값을 기록한다 (합격선은 M2가 정한 시간 상한). 모델 토큰 영향 측정값을 기록한다. ④ **폴백 (안 보임)**: 그 에이전트의 알림 모듈을 끄고(끄는 방법은 훅 엔트리 인자 `--no-notice` 또는 `runtime.json`의 `notice: on\|off` 중 하나다. 폴백 판정의 저장 위치와 함께 M3 시작 때 정한다) `clew pending\|status\|sync\|doctor` 출력 끝에 대기 건수 1줄이 나온다 (시험 1개). ⑤ **`clew doctor`는 전역이다**: 에이전트별 훅 상태(발동 · 미발동 · 미검증)와 대기 건수 1줄을 훅과 무관하게 항상 출력한다. 훅이 안 도는 에이전트(Codex)의 안내 문구가 있다. ⑥ **상주 프로세스 0개**: `Get-Process`는 `python.exe`를 구분하지 못하므로 쓰지 않는다. `Get-CimInstance Win32_Process`에서 `Name`이 `python.exe` · `py.exe`이고 `CommandLine`에 진입점 토큰이 있는 프로세스(검사 명령 자신의 PID는 뺀다)가 훅 · 명령 실행 중이 아닐 때 0개다. ⑦ **훅 프로세스 1개**: clew 신호 · 알림 훅은 이벤트당 1개(프로세스 1개)다. clew 소유 전체 엔트리(고정 토큰으로 식별) 총수는 어댑터 설치 표 + 켜진 선택 훅 표(2절 "선택 훅 표")와 같다 (설정 파일 검사). 알림 모듈 · 이전표(`docs/자산_이전표.md`)의 reminder 문구는 같은 프로세스의 `notice` 출력이다 (별도 엔트리 금지). ⑧ M3은 M2의 `pending/` 스키마를 바꾸지 않는다 (스키마 시험이 그대로 통과) |
| **M4** | **명령줄 승인 · 개인정보 조절판 · 주간 보고** | 18 21 22 | 정의 · 값은 아래 "M4 산출물 표"다 (v0.13). 구현 · 시험은 임시 HOME · 임시 `LOCALAPPDATA`까지다. 실제 사용은 "M4 · M5 사용자 승인 항목"이다. **승인 · 거절**: 승인 = 커밋 1개, 거절 = 커밋 0 + 큐에서 삭제. 알림 상태 파일은 건드리지 않는다 (시험: `notified.<agent>.json` 바이트 같음). **`clew edit <id>`**: 편집기(`%EDITOR%`, 없으면 `notepad`) 또는 `--text "<본문>"`으로 `payload.text`를 고친다. 변경 미리보기 → `approve`와 같은 확인 → 수정본 커밋 1개. 시험: 가짜 편집기(Python 스크립트)로 수정 · 무변경 · 즉시 반환 3가지, `--text`, 검사 거부(개인정보 · 마커), 취소면 큐 파일 바이트 같음. 실제 메모장은 열지 않는다 (U8). **`clew later <id> [--days N]`** (기본 1일): `snoozed_until`을 원자적으로 교체한다 (큐 유지). 검증: `snoozed_until`이 미래인 건은 `notice.active_count` · `status.status_line`의 건수에서 빠지고, 지나면 다시 들어온다 (시간 주입 시험 1개). **`clew privacy pause` · `resume`**: 신호 수집(`signal`)을 멈추고 다시 켠다. `resume`은 07 #21 "배우기 멈춤"의 해제 수단이다 (범위 추가 아님). 알림 모듈은 `pending/`를 읽으므로 계속 동작한다 (결정 N1). 수집이 꺼져 있으면 `status_line` 끝에 ` · 수집 꺼짐 (<이유>)`를 붙인다. 이유는 `동의 미기록` · `동의 아니오` · `멈춤`을 ` · `로 잇는다 (예: `수집 꺼짐 (동의 미기록 · 멈춤)`). 검증: 멈춤 중 훅 실행 뒤 `signals.<agent>.jsonl` 줄 증가 0, `notice_line` 출력은 그대로. **`clew privacy wipe`**: 신호 · `pending/` · `notified.<agent>.json` · `stats.json` · `rule_use.json` 5곳을 지운다 (2절 "저장 파일 표"). 검증: 5곳이 비었거나 없다. `profile/`은 지우지 않는다. `state.json`의 `salt` 값이 바뀌고 `consent` · `pause` 값은 그대로다 (J9). **`clew privacy consent \| show`**: 동의 기록 (동의가 `yes`일 때만 수집한다. J13 결정, 구현됨), 저장 데이터 요약 (원문 · `salt` 값은 보이지 않는다). **`clew report`**: 교정 수 = 거절 + 수정 건수. 원본은 `stats.json`의 주별 카운터다 (숫자뿐. 훅은 쓰지 않는다). 시험: approve 1 · reject 2 · edit 1 → `교정 3건 (거절 2 · 수정 1) · 승인 1건`. 토큰 항목은 M5 `cost.turn_costs()`의 관리 구간 합계다 |
| M5 | 명령 · 규칙 수명 · 외부 스킬 팩 | 4 6 7 | 정의 · 값은 아래 "M5 산출물 표"다 (v0.13). 네트워크 시험은 "M4 · M5 시험 규칙 (네트워크)"를 따른다. `clew doctor`가 문제마다 고칠 명령을 출력하고 (점검 표의 행마다 시험 1개) 60일이 지난 신호가 있으면 경고 1줄을 낸다 (R7). `clew update`가 미리보기를 보이고 `profile/`을 보존 (시험: 임시 bare 저장소가 업스트림. 전후 `profile/` 바이트 · `git log` 같음. 로컬 변경 · 로컬 커밋 · 업스트림 없음은 거부). `clew cost`가 매 턴 고정 토큰을 에이전트별로 출력 (관리 구간 바이트 기반 근사치, 외부 패키지 없음, 환산식 시험). 규칙 크기 = 에이전트별 관리 구간 바이트가 24,000바이트의 75%(18,000)를 넘으면 경고. 60일 미사용 · 중복 규칙이 `clew doctor` 정리 후보와 `/evolve` 입력 `cleanup`으로 나온다. 상충은 `/evolve` 지시문이 세션의 에이전트에게 판정을 맡긴다 (시간 주입 시험. 실발동은 U10). `packs/manifest.json`의 출처 · 라이선스 · commit SHA 고정으로 설치됨 (시험: 로컬 출처 저장소, 다른 SHA 거부, 비-clew 폴더 건너뜀, `remove` · `uninstall`은 표시 파일이 있는 폴더만 지움) |
| M6 | 정리 · 이전 · 검증 | 8(최종 스캔) 23 24 | M1 가드의 회귀 시험(시험 샘플을 모두 막음)과 전체 저장소 최종 스캔. 옮기지 않는 것 6가지(`ko-language-boost`, `plugins-backup/`, `scheduled-tasks/`, `.claude/`, `docs/index.html`, Orca 상태 막대 정령)가 저장소에 없음. 3절 이전 목록(`docs/자산_이전표.md`)의 `옮김` 행 위치에 파일이 있음 (v0.14.0: 빠진 21행 · 66행 포함. 76 · 77행은 "옮기지 않음"이라 위치가 없다). PR #7 · #8 처리 결정이 `docs/결정_기록.md`에 있음. 전체 정규식 스캔 0건. 5단계 공개와 claude-config 삭제는 각각 사용자 결재 |

### M0a 절차
절차 전문(파일 허용 목록 · probe · 등록 대상 · 실행 순서 1 ~ 8)은 `docs/M0a_절차.md`로 옮겼다 (C-7).

### (취소) M0b 후보 — 기록용
M0b는 취소했다 (결정 2026-12-04). 측정 기록은 `docs/M0b_결과.md`, 원본은 `m0/b/out/`, 코드는 `m0/b/`에 남는다 (Q8 a: 자산은 그대로 둔다). 되살리는 방법은 `research/25_PLAN_v0.6_변경안.md` 7절이다.

### M2 착수 전 항목 · M2 / M3 책임 분리
**M2 착수 전 항목.** 5분 실측이다. 전역 훅을 잠깐 바꾸므로 실행할 때 사용자 승인을 받는다 (M0a와 같이 백업 → 설치 → 원복 → `diff` 0건). 이 실측은 M3(과 M6)를 막는다. M2는 승인을 기다리지 않는다 (결정 기록 2026-12-04 무인 진행 행).

**실행 계약.** 모든 행은 대화형 세션이고 사람이 화면을 본다 (사용자 손이 필요하다. M0a는 `-p`만 시험했다). 도구는 M0a 도구이며 `SessionStart`를 쓰려면 `EVENTS`에 추가해야 한다. 화면 전용 채널 후보(예: JSON `systemMessage`, 사용자에게만 보이는 출력 필드)가 있으면 같이 본다 (`research/01:194`는 `injectSteps.systemMessage`를 주입 경로로 적었다. 후보이며 확인 전이다).

| 행 | 에이전트 · 이벤트 | 출력 형식 | 확인 | 통과 → 실패 |
|---|---|---|---|---|
| 1 | Claude `UserPromptSubmit` | 평문 stdout | 고유 한 줄이 사용자 화면에 보이는가 | 보임 → 훅 알림 사용. 안 보임 → 행 2 |
| 2 | Claude `UserPromptSubmit` | JSON `systemMessage` | 같다 | 보임 → 훅 알림 사용. 안 보임 → 폴백 (아래) |
| 3 | Antigravity `PreInvocation` | JSON `systemMessage` | 같다 | 보임 → 훅 알림 사용. 안 보임 → 행 4 |
| 4 | Antigravity `PreInvocation` | 평문 stdout | 같다 | 보임 → 훅 알림 사용. 안 보임 → 폴백 |
| 5 | 행 1 ~ 4 중 보인 형식 | 출력 길이 2종 | 모델 컨텍스트에 들어가 입력 토큰을 쓰는가 (비교 방법은 실측 세션이 정한다) | 안 씀 → 문구 그대로. 씀 → 문구를 더 줄이고 빈도를 낮춘다. 측정값을 M3 결과에 남긴다 |
| 6 | Claude `SessionStart` (선택) | 평문 stdout | 훅 발동 | 발동 → 알림 설계 2항 표에 추가. 안 되면 `UserPromptSubmit` · `PreInvocation` 유지 |

**결과 파일 `docs/M2pre_결과.md` 양식.** 행마다 1줄: 행 · 실행 시각 · 출력 형식 · 화면에 보임 (예 · 아니오 · 미확인) · 모델 컨텍스트에 들어감 (예 · 아니오 · 미확인) · 원복 `diff` 결과 · 비고. 끝에 에이전트별 결정 1줄 (훅 알림 · 폴백). 실행은 사용자 승인이 있을 때만 한다.

폴백: 에이전트 훅이 한 줄을 못 보일 때 `clew pending` · `clew status` · `clew sync` · `clew doctor` 출력 끝에 대기 건수 1줄을 붙인다. 모델 토큰 0, 에이전트 종류와 무관하다. 단점: 명령을 안 치는 사용자는 못 본다 (5절 R1).

**M2 / M3 책임 분리.**

| 일 | M2 | M3 |
|---|---|---|
| 신호 수집 훅 (이벤트 선별 · 기록) | 한다 | 한다 아님 |
| 훅 프로세스 설치 · 이벤트당 신호 · 알림 엔트리 1개 | 한다 | 알림 모듈을 같은 프로세스에 추가 |
| `pending/` 쓰기 (`/evolve`), 스키마 | 한다 | 스키마를 바꾸지 않는다 |
| `clew pending` 목록 · `approve/reject` | 한다 | 한다 아님 |
| 알림 모듈 · 문구 · 빈도(`notified`) | 한다 아님 | 한다 |
| `clew status` · `clew doctor` 한 줄 · 폴백 분기 | 한다 아님 | 한다 |

### M1 산출물 표
M1이 만드는 것의 정의다 (X1). 아래 값은 확정값이다 (v0.10).

| 항목 | 정의 |
|---|---|
| 저장소 경로 (배포) | `clew/` (Python 패키지 루트: `__main__.py` = `py -3 -m clew` 진입점 · `commands/` = 하위 명령의 입출력 · `core/` = OS 중립 로직 · 규칙 조각 · 가드 패턴 · `adapters/<claude\|codex\|antigravity\|orca>/`) · `packs/` (M5) · `install.cmd` · `.gitattributes`. `profile/`은 없다. 이 문서의 `core/` · `adapters/`는 `clew/core/` · `clew/adapters/`다 |
| 로컬 경로 | `~/.clew/profile/` (로컬 git) · `~/.clew/pending/` · `~/.clew/runtime.json`. 나머지는 2절 "저장 파일 표" |
| `profile/` 레이아웃 | `rules/<규칙 ID>.md` (규칙 1건 = 파일 1개, 이름 = ID, 내용 = 머리의 `agents:` 키 + 규칙 본문) · `profile.json` (프로필 키) |
| 규칙 ID | 승인한 제안의 `id`다. 정규식 `^[0-9]{8}T[0-9]{6}Z-[0-9a-f]{6}$` (파일 이름에 `:`를 쓸 수 없다) |
| 규칙 적용 범위 `agents:` | 기본 `all`, 또는 `claude` · `codex` · `antigravity` 목록. `pending.agent`는 출처일 뿐이다 |
| 규칙 수 함수 | `count_rules()` = `profile/rules/*.md` 파일 수. 승인 규칙 수의 정의다. `core/`의 핵심 규칙은 세지 않는다. `clew status`(M3)가 이 값을 읽는다 |
| 프로필 키 (`profile.json`) | `language` (기본 `"ko"`. 사용자 언어. 알림 문구 · 렌더가 읽는다) · `agents` (관리 구간을 렌더할 에이전트 목록) · `orca` (v0.14.0. 객체, 없으면 Orca 기능 전부 끔. 하위 키 `vault` = 볼트 폴더 절대 경로, `roles` = `{역할: 값}`. 모르는 하위 키 · 역할은 거부한다) · `extras` (v0.14.0. 선택 기능 목록: `reply-guard` · `compact-handoff` · `agents` · `codex-rules`. `codex-rules`는 기본 켬(`codex`가 `agents`에 있을 때. 끌 수 있다), 나머지 셋은 기본 끔. 켜고 끄기 = `clew init --with` · `--without`. `orca` 입력 = `clew init --orca` · `--orca-vault <경로>`. `roles`는 `profile.json`을 직접 고치고 `clew sync`를 실행한다) |
| 관리 구간 렌더 순서 | `core` 규칙 조각 → `adapters/<에이전트>` 조각 → (`orca` 키가 있을 때) `adapters/orca` 조각과 `orca.roles` 덮어쓰기 줄 → `profile/rules/*.md`를 ID 오름차순. 볼트 파일에는 볼트 양식(O3)만 넣는다 (core는 에이전트 전역 파일로 이미 받는다). `render`는 `profile` dict를 받고 호출처 3곳(`sync` · `install._check_instruction_files` · `cost`)이 같은 입력을 쓴다. `sync`는 `agents:`가 `all`이거나 그 에이전트를 담은 규칙만 넣는다. 같은 입력은 같은 바이트다 |
| 관리 구간 대상 파일 | Claude `~/.claude/CLAUDE.md` · Codex `~/.codex/AGENTS.md` · Antigravity `~/.gemini/config/GEMINI.md` · Orca 볼트 `<orca.vault>/AGENTS.md` (`profile.json`의 `orca.vault`가 있을 때만. 출처: `docs/자산_이전표.md`) |
| 관리 구간 마커 | `<!-- BEGIN CLEW -->` / `<!-- END CLEW -->`. 마커가 없으면 파일 끝에 삽입한다 |
| 핵심 규칙 (07 #3) | `core/`에 둔다: 비밀값 · push 확인 · 삭제 확인 · 권한 · 신뢰 설정. 진화는 고치지 못한다. 검증(경로 기준): 핵심 규칙 파일을 가리키는 `payload.target`이 거부되고 그 파일의 바이트가 같다 (시험) |
| 승인 적용 함수 | M1이 `core/`에 만든다 (`clew approve` 명령은 M2). 검증은 알림 설계 5항 9호, 순서 · 커밋 실패 처리는 2절 "진화 흐름" |
| `clew.cmd` shim (J1) | ASCII 배치 `py -3 -P -X utf8 "%~dp0run.py" %*` (`rem clew-shim` 표식) + UTF-8 `run.py` (`# clew-run` 표식, 저장소 경로를 `sys.path` 맨 앞에 넣고 `runpy.run_module("clew", run_name="__main__", alter_sys=True)`). `py`가 없고 python 경로가 비 ASCII이면 `%LOCALAPPDATA%` · `%USERPROFILE%` 치환을 시도하고, 그래도 비 ASCII이면 `init`이 오류로 멈춘다. 비-clew 기존 파일은 덮지 않으며 현재 · 이전 판의 생성 내용과 전체가 일치하고 링크 · 정션이 아닐 때만 덮고 지운다. PATH 앞쪽에 다른 `clew` 명령이 있으면 경고한다. 종료 코드는 성공 0 · 실패 1로 줄어든다 |
| 규칙 파일 문법 (J2) | 첫 줄 `agents: all` 또는 `agents: claude, codex`, 빈 줄, 본문. YAML을 쓰지 않는다 |
| 대상 파일 · 깨진 마커 (J3) | 대상 파일이 없으면 만든다. 마커가 1개뿐 · 2쌍 이상 · 순서 뒤집힘이면 쓰지 않고 오류 |
| 마커 문자열 (J4) | 승인 검증은 `payload.text` · 규칙 조각 안의 마커 문자열을 거부한다 |
| `sync` 대상 (J5) | M1은 3개 에이전트 파일만 썼다. **J5 보류는 v0.14.0에서 풀었다**: 볼트 경로 = `profile.json`의 `orca.vault`. 볼트 폴더가 없으면 볼트 계획만 빼고 경고 1줄이고 전역 파일 3개는 그대로 sync한다. 볼트에 쓴 경로는 `runtime.json`에 기록하고 제거 · 경로 변경은 이 기록을 본다. 볼트 파일이 에이전트 전역 파일과 같으면 거부한다 (결재 2026-12-07, `검토_AG` H1 · H2 · M3) |
| `init` 기본값 (J6) | 설정 폴더가 있는 에이전트만 `profile.json`의 `agents`에 넣는다. `runtime.json` = `{"python": "<경로>"}`. 설치 기록 키 `path_added` · `vault_files` · `made_dirs`를 더 쓴다 |
| 초기 커밋 · `rollback` · `uninstall` (J7) | `init`은 `profile.json`을 담은 초기 커밋을 만든다. `rollback`은 진행 중인 git 작업이 있으면 거부하고, 최근 승인 1건을 `git revert` 한 뒤 `sync` 한다 (실패 시 이번 호출에서 시작한 revert만 중단. `--yes` 삭제, 확인은 `approve`와 같다: 터미널의 `y` 또는 확인 창의 `승인`. 창 본문 = 되돌릴 승인의 제목). `uninstall`은 훅 키 · evolve 스킬 · Codex 규칙 · 에이전트 정의 · Orca 프로필의 clew 훅 · 관리 구간(볼트 포함) · 팩 · `.clew-bak` 백업 정리를 마친 뒤 shim · PATH 항목을 지우고 `profile/`과 `~/.clew/backup/`(팩 · 파일 사본)은 남긴다. 백업 삭제를 포함한 오류가 있으면 shim · PATH를 남긴다. v0.14.6: shim은 `run.py` → `clew.cmd` 순으로 지운 뒤 PATH를 뺀다. 어느 단계가 실패하면 지운 shim 파일을 되돌린다 (같은 `clew uninstall`로 다시 실행). evolve 스킬 · Codex 규칙 · 에이전트 정의는 덮거나 지우기 전에 내용이 clew가 지금 쓸 내용과 다르면 `~/.clew/backup/files/<시각>/<홈 기준 경로>`에 사본을 남기고 경로를 알린다 (`init`도 같다. 사본 실패 시 그 파일을 건드리지 않는다). `profile.json` 쓰기 뒤 커밋 전에 중단되면: 다음 프로필 변경이 HEAD 내용에 이번 변경을 적용한 결과와 작업 파일이 같으면 커밋하고, 다르면 사용자 내용을 건드리지 않고 `git -C` 복구 명령(보기 · 남기기 · 버리기)을 안내하며 중단한다. `uninstall`은 맨 먼저 수집을 멈춤(`pause`)으로 둔다. `init`은 풀지 않는다 |

### M2 산출물 표
M2가 만드는 것의 정의다 (v0.12 확정값). 워커 분할 · 함수 계약은 `docs/M2_분할.md`다.

| 항목 | 정의 |
|---|---|
| 모듈 | 훅: 저장소 루트 `clew-hook.py` (진입 스크립트) → `clew/core/hook.py` → `signal.py` (거르기) · `signal_store.py` (append · 읽기 · 60일 삭제 · 집계) · `privacy.py` (정규식 검사. `core/guard.py` 패턴 재사용) · `state.py` (`salt`). 진화: `core/pending.py` (큐) · `proposal.py` (입력 검증 · `preview`) · `evolve.py` (입력 준비). 명령: `commands/{evolve,pending,approve,reject}.py`. 설치: `core/adapters.py` (아래 어댑터 설치 표) · `core/install.py` · `commands/{init,doctor,uninstall}.py`. 스킬 원본: `clew/adapters/<에이전트>/evolve/` |
| 훅 command 형식 | `"<runtime.json의 python>" -X utf8 "<저장소 루트>\clew-hook.py" <agent> <kind>` (J11 결정, 2절 위험 5. 구현됨: probe 없이 항상 절대 경로다). Antigravity · Codex는 `cmd /c "…"`로 감싼다 (M1 `hook_entry`. Codex는 `950a562`, 실측 `docs/U1_결과.md` 발견 1). 진입 파일 이름 `clew-hook.py`가 clew 엔트리의 식별자다 ("설정 JSON 편집 규칙"). 진입 스크립트가 저장소 루트에 있으므로 `PYTHONPATH` 없이 `clew`를 import한다. 인자는 `sys.argv`로 직접 읽는다 (`argparse` 금지) |
| 어댑터 설치 표 (J10) | 아래 표. clew 엔트리 총수 = 에이전트별 행 수의 합 (3개 에이전트 기본 6개. 선택 훅을 모두 켜면 8개. Orca 프로필의 엔트리는 Orca가 복사한다 (clew는 `uninstall`에서만 지운다)). M3 ⑦이 이 표와 대조한다 |
| 훅 동작 | `main()` 진입 시각부터 N = 100ms. stdin은 데몬 스레드로 EOF까지 읽고 남은 시간만 기다린다. 1MB를 넘거나 JSON이 아니면 버린다. `salt`가 없으면 버린다 (`state.json`을 쓰지 않는다). 신호 1 ~ 2줄을 `signals.<agent>.jsonl`에 append 모드 `write` 1회로 쓴다 (줄 = `json.dumps(…, ensure_ascii=True, separators=(",", ":"))` + `\n`). 쓰기 직전 시간을 다시 보고 넘었으면 버린다. 수집이 꺼져 있으면(동의 · 멈춤) stdin을 읽지 않는다. 신호 단계의 stdout · stderr 출력은 0이고, Claude `turn_start`만 알림 1줄을 쓴다. 선택 훅(2절 "선택 훅 표")은 신호 단계 대신 돌고 자기 출력을 낸다. 끝은 `os._exit(0)` |
| 신호 필드 대응 | 아래 "훅 stdin → 신호" 표 |
| 선택 필드 허용 값 | `permission_mode`: `default` · `plan` · `acceptEdits` · `auto` · `dontAsk` · `bypassPermissions` (Claude 모드 이름. 실제 입력값 대조는 미확인). `terminationReason`: 정규식 `^[A-Za-z_]{1,32}$` (값 목록이 미확인이라 식별자 형식만 허용한다. 문장 · 경로가 들어갈 수 없다). `executionNum`: 0 ~ 1,000,000 정수. `error_class`: `timeout` · `rate_limit` · `permission` · `network` · `cancelled` · `other` (`error` 문자열의 낱말로 분류. 원문은 버린다) |
| `proj` | `sha256(salt + os.path.normcase(os.path.normpath(cwd)))` 16진수 앞 8자. `cwd`가 없으면 신호를 버린다 |
| `salt` | 16바이트 무작위 16진수 32자. `clew init`이 없을 때만 쓴다. `clew privacy wipe`(M4)가 새 값으로 바꾼다 (J9). 쓰기는 원자적 교체, 다른 키는 남긴다 |
| 60일 삭제 | `clew evolve` · `pending` · `later`, 그리고 `approve` · `reject` · `edit`의 확인 뒤에 `signals.*.jsonl`을 다시 쓴다 (임시 파일 → `os.replace`). append와 정리는 `%LOCALAPPDATA%\clew\signals.<agent>.lock` 잠금(`lock.held` 재사용)을 공유해 경합 유실을 막는다 |
| 큐 정리 | 만료 30일 (`v == 1`만) · 5분 지난 `.tmp` · 24시간 지난 `inbox/*.json`. `clew evolve` · `pending`이 한다 |
| `init` 재실행 (M1b 범위 밖 발견) | 새로 설정 폴더가 생긴 에이전트를 `profile.json`의 `agents`에 **더한다**. 빼지는 않는다 (사용자가 뺀 값을 되살리지 않도록 이미 있는 목록 순서를 지키고 끝에 붙인다). `profile.json`의 `removed_agents`(사용자가 뺀 목록)에 있는 에이전트는 더하지 않는다 (v0.13.2. 빼는 명령은 아직 없다). 미리보기에 "agents에 추가: …"를 보인다 |
| Orca 채팅 (R10) | `init`은 `~/.claude`만 쓴다. Orca가 세션 시작 때 프로필로 복사한다. `uninstall`은 `~/.claude`를 먼저 지운 뒤 `%APPDATA%\orca\claude-profiles\*\home\settings.json`(링크 · 같은 파일 제외)에서 clew 엔트리를 지운다. 프로필 `OSError`(잠김 · 쓰기 거부 · 하드링크)는 오류이고 shim을 남긴다. 깨진 JSON · UTF-8 아님은 경고다. 프로필에는 백업을 만들지 않는다 (사용자 결재 2026-12-05). 기록 파일은 두지 않는다. Orca 밖 `CLAUDE_CONFIG_DIR`는 `doctor`가 읽기만 한다. `settings.json` 밖 파일은 열지 않는다 |

**어댑터 설치 표 (J10)**

| 에이전트 | 설정 파일 | 이벤트 → `<kind>` 인자 | 스킬 설치 위치 | 상태 |
|---|---|---|---|---|
| Claude | `~/.claude/settings.json` (Orca 프로필은 Orca가 복사) | `UserPromptSubmit` → `turn_start`, `Stop` → `turn_end` | `~/.claude/skills/evolve/` (프로필 `skills`는 정션) | 검증됨 (CLI `-p`). Orca 채팅 미검증 (U5) |
| Codex | `~/.codex/hooks.json` | `UserPromptSubmit` → `turn_start`, `Stop` → `turn_end` | `~/.agents/skills/evolve/` | 미검증 (폴백 기본. 사용자가 `/hooks`로 신뢰해야 돈다) |
| Antigravity | `~/.gemini/config/hooks.json` (그룹 `clew-hook`) | `PreInvocation` → `turn_start`, `Stop` → `turn_end` (`error`가 있으면 `error` 줄도) | `~/.gemini/config/skills/evolve/` | 검증됨 (CLI `-p`). IDE 미검증 |

선택 항목 (`profile.json`의 `extras`. 위 표의 행 밖): 훅 `reply-guard` · `compact-handoff`는 `~/.claude/settings.json`에 더한다 (2절 "선택 훅 표"). 파일 `codex-rules`(`~/.codex/rules/clew.rules`, 기본 켬) · `agents`(`~/.claude/agents/` · `~/.codex/agents/` · `~/.gemini/config/agents/`의 에이전트 정의).

**훅 stdin → 신호** (`v` · `ts` · `agent` · `kind`는 훅이 정한다. 표에 없는 키는 읽지 않는다)

| 신호 필드 | Claude | Codex (문서 기준) | Antigravity |
|---|---|---|---|
| `proj` | `cwd` | `cwd` | `cwd` |
| `permission_mode` | `permission_mode` | `permission_mode` | 없음 |
| `terminationReason` · `executionNum` | 없음 | 없음 | `Stop`의 같은 키 |
| `error_class` (+ `kind: error` 줄) | 없음 | 없음 | `Stop`의 `error`가 비어 있지 않을 때 |

**명령 (M2)**

| 명령 | 인자 | 출력 | 종료 코드 |
|---|---|---|---|
| `clew evolve --prepare` | `--agent <claude\|codex\|antigravity>` | 에이전트용 지시문 + 입력 JSON (신호 집계 14일 · 현재 규칙 ID와 본문 · 정리 후보 `cleanup`) + 제출 파일 경로 `~/.clew/pending/inbox/<무작위>.json`. 큐가 20건이면 지시문 대신 "큐 가득" 1줄 | 0. 인자 오류 2 |
| `clew evolve --submit <파일>` | `--agent <…>`. 파일은 `pending/inbox/` 안만 받는다 | 건마다 `저장: <id> <summary>` 또는 `거부: <순번> <이유>` 1줄. 그 뒤 `사용 기록: 규칙 K개`, 끝에 `대기 N건` | 0. 파일 형식 오류 1 (`inbox/` 안 파일은 읽은 뒤 항상 지운다. 밖의 경로 · 링크는 지우지 않고 거부한다) |
| `clew pending` | 없음 | 건마다 `<id>  <kind>  <agent>  <created>  <summary>` 1줄 (미룬 건은 끝에 `  나중에 <시각>`), 읽지 못한 파일이 있으면 `읽지 못한 파일 N개가 큐 자리를 차지한다: <폴더>`, 끝에 `대기 N건` | 0 |
| `clew pending --show <id>` | 제안 id | 머리 (id · kind · agent · created · summary) + `payload`에서 다시 만든 미리보기 | 0. 없는 id 1 |
| `clew approve <id>` | 없음 (`--yes` 삭제, 인자 오류 2). 확인은 대화형 터미널(`sys.stdin.isatty()`)의 `y` 또는 clew 확인 창의 `승인`이다. 터미널이 아니면 확인 창을 띄운다 (시간 제한 90초, 기본 초점 `취소`, 본문 = 미리보기). 파이프 · EOF의 `y`는 받지 않는다. 창에서 취소 · 시간 초과면 `취소했다. 바꾼 것이 없다.` + 종료 코드 1. 창을 만들지 못하면 `대화형 터미널이 아니라 진행하지 않는다. …` + 취소 문구 + 종료 코드 1 | 미리보기 → `진행할까? [y/N]` → `반영: <파일>` 줄들 (바뀐 파일이 없으면 `커밋했다. 바뀐 에이전트 파일은 없다.`) | 0. 거부 · 취소 · git 오류 · `커밋됨 · 반영 실패` 1 (`index.lock`이면 profile의 다른 git 작업이 끝난 뒤 다시 하라는 안내) |
| 잠금 실패 (`approve` · `reject` · `edit` · `rollback` · `later`) | 없음 | stderr `다른 clew 명령(approve · reject · edit · rollback · later)이 진행 중이다. 그 명령이 끝난 뒤 다시 실행한다.` `~/.clew`가 없으면 `profile 저장소가 없다. clew init을 먼저 실행한다.` | 1. 기다리지 않는다 |
| `clew reject <id>` | 없음 (`--yes` 삭제. `approve`와 같은 확인 규칙) | `summary` → 확인 → `거절: <id>` (커밋 0) | 0. 없는 id · 취소 1 |

### `/evolve` 호출 계약 (M2)
제안은 사용자가 `/evolve`를 실행할 때만 생긴다 (5절 R12). 3종 모두 **스킬**(폴더 + `SKILL.md`, YAML front matter `name` · `description`)로 설치한다. Codex custom prompts(`~/.codex/prompts`)는 공식 문서가 "deprecated"로 표시해서 쓰지 않는다. 스킬 본문은 짧다: "`clew evolve --prepare --agent <에이전트>`를 실행하고 출력된 지시를 따른다". 지시문 정본은 `clew/core/evolve_instructions.md` 1개다 (에이전트마다 복사하지 않는다). `clew evolve`는 LLM을 호출하지 않는 보조 CLI다 (입력 준비 · 제안 저장 `pending/`만). 출처: 공식 문서 (code.claude.com/docs/en/skills, learn.chatgpt.com/docs/build-skills · custom-prompts, antigravity.google/docs/skills, 2026-12-04 확인). 실발동은 모두 **미확인 (M2 사용자 승인 항목)**이다.

| 에이전트 | 명령 파일 | 호출 | 제출 명령 | 실패 처리 |
|---|---|---|---|---|
| Claude | `~/.claude/skills/evolve/SKILL.md`. front matter에 `disable-model-invocation: true` (사용자만 호출) | `/evolve` | 에이전트가 지시대로 제출 파일을 UTF-8로 쓰고 `clew evolve --submit <파일> --agent claude`를 실행한다 | `clew`를 못 찾으면 `%USERPROFILE%\.clew\bin\clew.cmd`로 다시 실행한다. 그래도 실패하거나 종료 코드가 0이 아니면 출력과 "`clew doctor`를 실행한다"를 보이고 끝낸다. 거부 줄은 그대로 보인다. 다시 제출하지 않는다. 스킬이 안 보이면 폴백: 채팅에 "`clew evolve --prepare --agent claude`를 실행하고 지시를 따라"를 입력한다 |
| Codex | `~/.agents/skills/evolve/SKILL.md` + `agents/openai.yaml`의 `policy.allow_implicit_invocation: false` (사용자만 호출). 문서의 사용자 위치는 `$HOME/.agents/skills`다 | `$evolve` 또는 `/skills`에서 고른다 (`/evolve`가 아니다) | 같음 (`--agent codex`) | 같음. 스킬이 안 보이면 같은 폴백 (`--agent codex`) |
| Antigravity | `~/.gemini/config/skills/evolve/SKILL.md`. 자동 호출을 막는 필드가 문서에 없다. `description`에 "사용자가 `/evolve`를 입력했을 때만 쓴다"를 쓴다 | `/evolve` (App · CLI는 문서 확인. IDE는 미확인). 추가 뒤 `/skills reload` 또는 새 대화 | 같음 (`--agent antigravity`) | 같음. 스킬이 안 보이면 같은 폴백 (`--agent antigravity`) |

- 설치기는 같은 이름의 비-clew 스킬 폴더가 있으면 건너뛰고 안내한다. clew 소유 표시는 `SKILL.md` 본문의 `<!-- clew-skill -->` 1줄이다. `uninstall`은 이 표시가 있는 폴더만 지운다.
- 제출 파일 형식은 `docs/M2_분할.md`다. `clew`는 `kind` · `id` · `created` · `agent` · `target` · `preview`를 직접 만든다. 에이전트가 쓰는 것은 항목의 `op` · `rule` · `summary` · `text`와 최상위 `used`뿐이다 (`used`는 M5 확장: 4절 "M5 산출물 표").

### M2 사용자 승인 항목
M2 워커는 아래를 하지 않는다. 전역 설정을 바꾸거나 사용자 손이 필요하다 (결정 기록 2026-12-04 무인 진행 행: 전역 훅 변경 금지). 총괄이 통합 시험을 끝낸 뒤 사용자에게 결재를 받는다. 방법은 M0a와 같다: 백업 → 설치 → 확인 → (필요하면) 원복 → `diff`.

| # | 항목 | 바꾸는 곳 · 필요한 손 |
|---|---|---|
| U1 | 실제 `wisp init` (기본 훅 엔트리 6개 · 스킬 3개 · 기본 선택 파일 `codex-rules` · shim · PATH · `state.json`) | 3개 에이전트 설정 파일 · 스킬 폴더 · 사용자 PATH |
| U2 | Codex 훅 신뢰 승인 (`/hooks`) | 사용자 손. 설치기는 `trusted_hash`를 쓰지 않는다 (원칙 5) |
| U3 | 실발동: 에이전트마다 1턴 → `signals.<agent>.jsonl` 줄 생성 · 원문 0건 확인. 훅 실측 시간 (J11 근거). 위험: 훅 command가 따옴표로 시작한다. 실측 결과 (U1, 2026-12-06): Codex 0.174는 훅을 PowerShell `-NoProfile -Command`로 실행해 따옴표로 시작하는 command가 구문 오류(종료 1)였다. `cmd /c "…"`로 감싼 뒤 성공했다 (`950a562`). Claude · Antigravity CLI는 원래 형식으로 돌았다. 상세 `docs/U1_결과.md` | 에이전트 실행 |
| U4 | `/evolve` · `$evolve` 실발동 → `pending/` 1건 → `wisp approve` → 관리 구간 반영 | 에이전트 실행 · `profile/` 커밋 |
| U5 | Orca 복사 · `uninstall` 프로필 정리 · 발동 실측 (R10. `research/42` 5절 S1 ~ S4) | 프로필 `settings.json` |

### M4 산출물 표
M4가 만드는 것의 정의다 (v0.13 확정값). 워커 분할 · 함수 계약은 `docs/M45_분할.md`다. 결재 4건은 2026-12-04에 결정됐다: J11 = 훅은 절대 경로 · 잠금 파일 = 사람 명령만 잠금 (`approve` · `reject` · `edit` · `rollback` · `later` 5개. `rollback`은 결재 범위 확장, `later`는 결재 F2) · 규칙 조각의 빠진 문장 3곳(`research/34` 지적 17) = 지금처럼 뺀다 · 옛 커밋 사용자명 = 공개 저장소는 기록 없이 새로 시작하고 지금 저장소는 그대로 둔다. J11과 잠금은 구현됐다 (v0.13.4).

| 항목 | 정의 |
|---|---|
| 모듈 | 명령: `commands/{edit,later,privacy,report}.py`. core: `stats.py` (주간 카운터) · `notice.py` (M3 스텁, 대기 건수) · `status.py` (`clew status` 한 줄 계산. 명령은 M3) · `datastore.py` (`wipe` · `show` 계산). 기존 파일에 추가: `proposal.revise` · `proposal.read_submission`, `pending.snooze`, `state`의 `pause` · `consent`, `hook`의 멈춤 검사, `signal_store.span`, `paths`의 경로 함수 3개, `atomic.is_link` |
| 편집기 (`edit`) | 명령 = `%EDITOR%`를 `shlex.split(값, posix=False)`로 나눈 목록 (토큰마다 바깥 따옴표 1쌍 제거) + 임시 파일 경로. `EDITOR`가 없거나 비면 `["notepad"]`. 임시 파일 = `tempfile.mkstemp(prefix="clew-edit-", suffix=".md")` (UTF-8, BOM 없음). 끝나면 항상 지운다. 대기 = `subprocess.run` (프로세스가 끝날 때까지). 판정: 실행 실패(`OSError`) 또는 종료 코드 ≠ 0 → "편집기를 열지 못했다. `--text`를 쓴다". 수정 시각(`st_mtime_ns`)이 그대로이고 1초 안에 끝남 → "편집기가 바로 끝났다. 창을 닫을 때까지 기다리는 편집기를 `EDITOR`로 정하거나 `--text`를 쓴다". 수정 시각이 그대로이거나 내용이 원래와 같음 → "바뀐 내용이 없다". 셋 다 종료 코드 1 |
| 수정 적용 (`edit`) | 검사 = `proposal.revise` (제출 검사와 같다: 4,000자 · 제어 문자 · 개인정보 · 마커 · `preview` 32KB). 미리보기 = `render_preview(수정 payload)`. 확인 뒤 순서: 큐 파일을 수정본으로 교체 (`pending.write`) → `approval.approve(id, 수정 payload)` → `stats`의 `edit` +1. 취소하면 큐 파일을 바꾸지 않는다. 승인이 실패하면 수정본이 큐에 남는다 (사용자의 수정을 잃지 않는다). `remove` 제안은 고칠 본문이 없어 거부한다 |
| `later` | 기본 N = 1일. 범위 1 ~ 30 정수 (밖이면 인자 오류). `snoozed_until` = 지금 + N일 (`YYYY-MM-DDTHH:MM:SSZ`). 큐 파일을 원자적으로 교체한다 (`pending.write`. 같은 id 교체는 20건 검사에서 빠진다). 만료(30일)는 `created` 기준 그대로다 |
| 대기 건수 | `notice.active_count(now)` = `pending/*.json` 중 `v == 1` · `id`가 파일 이름과 같음 · `created`가 30일 안 · `snoozed_until`이 없거나 `null`이거나 형식이 틀리거나 지금 이하인 건 수. 알림 · `clew status`가 이 값을 쓴다. 큐 상한(20건)은 그대로 `count_queue`다 (미룬 건도 자리를 차지한다) |
| `clew pending` 표시 | 미룬 건(`snoozed_until`이 미래)은 줄 끝에 `  나중에 <snoozed_until>`을 붙인다 |
| `stats.json` | `{"v": 1, "weeks": {"2026-W49": {"approve": 0, "reject": 0, "edit": 0}}}`. 주 = UTC 날짜의 ISO 주 (`strftime("%G-W%V")`). 성공한 `approve` · `reject` · `edit` 직후 해당 값 +1 (`edit`는 `approve`를 세지 않는다). `approve`가 `커밋됨 · 반영 실패`로 끝나도 +1이다 (카운터는 커밋 수를 센다. 반영은 `sync`로 다시 한다). 최근 12주만 남긴다. 원자적 교체 (`stats.json.<pid>.tmp` → `os.replace`, `PermissionError`면 50ms 간격 5회). 동시 실행은 마지막 쓰기가 이긴다 (1건 유실 허용). 깨진 파일은 빈 값으로 본다. 읽기 · 쓰기 실패는 stderr 경고 1줄이고 명령의 종료 코드를 바꾸지 않는다 |
| `state.json` 키 | `salt` (M2) · `pause` (`true`이면 수집 멈춤. 없으면 `false`) · `consent` (`{"value": "yes" \| "no", "at": "<시각>"}`. 없으면 미기록). 쓰기는 다른 키를 남기는 원자적 교체다. **파일이 있는데 깨졌으면** 읽기는 멈춤(`read_pause()` = 참)으로 보고, 쓰기는 `{"pause": true}`에서 다시 시작한다 (읽지 못한 멈춤을 수집 켜짐으로 바꾸지 않는다. `doctor`가 `clew privacy resume`을 안내한다). M2-A 범위 밖 발견 2의 처리다 |
| 수집 멈춤 · 동의 | 훅은 `salt`를 읽기 전에 `state.collecting()`이 거짓이면 끝낸다 (출력 0 · exit 0). `collecting()` = 동의가 `yes`이고 `not read_pause()` (J13 결정). `init`이 동의를 따로 묻는다 (`--yes`는 동의로 보지 않는다). `yes`는 `sys.stdin.isatty()`가 참일 때의 `y` 또는 clew 확인 창의 `승인`일 때만 기록한다 (`init` · `privacy consent` 공통, 결재 E5 · 창 승인 2026-12-06). 창의 `취소` · 시간 초과는 기록하지 않는다. 질문에서 EOF면 아무것도 기록하지 않는다. 이미 설치한 사용자는 `clew privacy consent`를 실행할 때까지 수집하지 않는다. 구현됨: `init`은 설치 뒤 동의를 묻고, 미리보기의 안내 줄은 없앴다 (12-05). `privacy resume`은 실제 상태(`수집: 켜짐` 또는 `수집: 꺼짐 (<이유>)`)를 출력한다. `notice` · `pending/`는 영향이 없다 (결정 N1) |
| `wipe` | 대상 ① `signals/`의 `signals.*.jsonl`과 그 임시 파일 ② `pending/`의 `*.json` · `*.tmp` · `inbox/*.json` ③ `notified.<agent>.json` 3개 ④ `stats.json`과 그 임시 파일 `stats.json.<pid>.tmp` ⑤ `rule_use.json`과 그 임시 파일 `rule_use.json.<pid>.tmp`. 순서: `state.new_salt()` 먼저 → 파일 삭제. 이유: 새로 뜨는 훅이 곧바로 새 `salt`를 쓴다. 이미 실행 중인 훅 1개가 옛 `salt` 줄 1개를 남길 수 있다 (유실 허용과 같은 한계). 폴더 자체가 링크 · 정션이면 그 폴더 안을 지우지 않고 오류로 보고한다. 파일 1개가 실패해도 나머지를 계속한다. 지우지 않는 것: `profile/` · `runtime.json` · `consent` · `pause` |
| `show` 출력 | 순서대로: `수집: 켜짐 \| 꺼짐 (<이유>) · 동의: 예 \| 아니오 \| 미기록 (<시각>) · salt: 있음 \| 없음` / 에이전트마다 `신호 <agent>: <n>줄 (<첫 ts> ~ <끝 ts>)` 또는 `없음` / `대기 제안: <n>건 (미룬 건 <k>)` / 에이전트마다 `알림 시각 <agent>: <ts> \| 없음` / `주간 카운터 <주>: 승인 a · 거절 b · 수정 c` / `규칙 사용 기록: 규칙 <k>개 · /evolve <d>일` / `승인 규칙: <M>개 (wipe가 지우지 않는다)` / `저장 위치: <local_dir> · <pending_dir>`. 원문 · `salt` 값 · 규칙 본문은 보이지 않는다 |
| `report` | 현재 주 1줄: `clew 주간 보고 <주>: 교정 <거절+수정>건 (거절 a · 수정 b) · 승인 c건 · 매 턴 고정 약 <T>토큰`. `<T>` = `cost.turn_costs()`의 관리 구간 토큰 합계. profile이 없거나 계산이 실패하면 `· 매 턴 …` 부분만 뺀다. `--weeks N` (1 ~ 12)이면 이전 주를 1줄씩 더한다 (토큰은 현재 주 줄에만) |

**명령 (M4)**

| 명령 | 인자 | 출력 | 종료 코드 |
|---|---|---|---|
| `clew edit <id>` | `--text "<본문>"` (편집기 대신). `--yes` 삭제 (`approve`와 같은 확인 규칙) | 미리보기 → `진행할까? [y/N]` → `반영: <파일>` 줄들 → `수정 승인: <id>` | 0. 없는 id · 검사 거부 · 편집기 판정 실패 · 취소 · git 오류 1 (`CommittedNotSynced`는 `approve`와 같은 문구). 인자 오류 2 |
| `clew later <id>` | `--days N` (1 ~ 30, 기본 1) | `나중에: <id> (<snoozed_until>까지 알림 · status 건수에서 뺀다)` | 0. 없는 id · 읽을 수 없는 파일 · `v != 1` 1. 인자 오류 2 |
| `clew privacy pause` | 없음 | `수집 멈춤. 다시 켜기: clew privacy resume` | 0. 쓰기 실패 1 |
| `clew privacy resume` | 없음 | `수집: 켜짐` 또는 `수집: 꺼짐 (<이유>)` | 0. 쓰기 실패 1 |
| `clew privacy consent` | `--no` (묻지 않고 거부 기록). 묻지 않고 동의하는 인자는 없다 | 수집 안내 (신호 필드 · 저장 위치 · 60일 보존 · 저장하지 않는 것: 원문 · 경로 · 세션 ID) → `동의할까? [y/N]` → `동의: 예 (<시각>)` 또는 `동의: 아니오 (<시각>)`. `예`는 `sys.stdin.isatty()`가 참일 때의 `y` 또는 확인 창의 `승인`일 때만 기록한다 (본문 = 수집 안내 전체). 터미널이 아니면 확인 창을 띄운다. 창을 만들지 못하면 PowerShell · cmd에서 직접 실행하라고 안내한다. `isatty`를 `input()`보다 먼저 확인한다 (M3 `cd13527`). 비대화형이면 입력을 읽지 않는다 (파이프의 `y`는 받지 않는다). EOF(Windows `NUL` 포함)는 `취소했다. 바꾼 것이 없다.` | 0. 취소 · 쓰기 실패 1. 인자 오류 2 |
| `clew privacy show` | 없음 | 위 "`show` 출력" | 0 |
| `clew privacy wipe` | `--yes` | 지울 파일 수 (대상별) → 확인 → `지움: <대상> <n>개` 줄들 → `salt: 새 값으로 바꿨다` → `남김: profile/ · consent · pause` | 0. 취소 · 일부 실패 1 |
| `clew report` | `--weeks N` (1 ~ 12, 기본 1) | 위 "`report`" | 0 |

`profile/` 저장소가 없으면 `edit` · `later`는 M2 큐 명령처럼 "`clew init`을 먼저 실행한다"로 1을 낸다 (`commands.pending.start`). `privacy` · `report`는 profile 없이도 동작한다.

### M3 알림 모듈 스텁 계약 (M4가 만든다)
M3 전에 M4가 만든 인터페이스의 이력이다. "M4 (스텁)" 열은 지금 동작이 아니다. 지금 동작은 "M3이 채우는 것" 열 · 알림 설계 4항 · `clew/core/notice.py`다. 두 파일은 네트워크 모듈을 import하지 않는다 (M3 ②).

| 함수 · 형식 | 반환 | M4 (스텁) | M3이 채우는 것 |
|---|---|---|---|
| `notice.active_count(now=None) -> int` | 대기 건수 | 완성 ("M4 산출물 표" 대기 건수) | 훅 경로에서 여는 파일 수 상한 20 (R1) |
| `notice.notice_text(count) -> str` | 알림 1줄 | 완성: 알림 설계 4항 문구. 언어는 한국어만 | 바꾸지 않는다 (다른 언어는 만들지 않는다: 결재 2026-12-05) |
| `notice.notice_line(agent, now=None) -> str \| None` | 출력할 1줄 또는 `None` | 빈도 제한 없음: `active_count > 0`이면 `notice_text`, 아니면 `None`. 파일을 쓰지 않는다 | 빈도 제한 (`notified.<agent>.json` 읽기 · 쓰기, 알림 설계 4항) |
| `status.status_line(now=None) -> str` | `clew status` 1줄 | 완성: M3 ① 형식 (`제안 N건`의 N = `active_count`) + 수집이 꺼져 있으면 ` · 수집 꺼짐 (<이유>)` (⑤ 결재로 끝 칸이 바뀌었다. M3은 이 형식을 쓴다). 승인 규칙 수는 profile이 없으면 0, `GitError`면 `?`. 마지막 신호 = `signal_store.span()`의 가장 늦은 `ts` | 바꾸지 않는다 |
| `notified.<agent>.json` | — | 형식만 정한다: `{"v": 1, "last": "<YYYY-MM-DDTHH:MM:SSZ>"}`. M4는 읽기(`show`) · 지우기(`wipe`)만 | 쓰기. 알린 제안 id `"ids": [...]`를 더했다 (`ids` 없는 옛 파일도 읽는다) |

- 훅(`hook.py`)에서 `notice`를 부르는 연결, `commands/status.py`, 폴백 1줄, `--no-notice`는 M3이다. M4는 훅에 멈춤 검사만 더한다.

### M5 산출물 표
M5가 만드는 것의 정의다 (v0.13 확정값). 워커 분할 · 함수 계약은 `docs/M45_분할.md`다.

| 항목 | 정의 |
|---|---|
| 모듈 | 명령: `commands/{cost,update,packs}.py`. core: `cost.py` · `update.py` · `lifecycle.py` · `packs.py`. 기존 파일에 추가: `doctor`의 점검 · 경고, `region.region_body`, `profile_repo.git_at`, `evolve`의 입력 `cleanup` · 제출 `used`, `install.uninstall`의 팩 제거. 저장소에 `packs/manifest.json` |
| `doctor` 점검 | 아래 "`doctor` 점검 표". 출력은 `문제: <이유>` 또는 `경고: <이유>` 다음 줄 `  고치는 명령: <명령>`. 종료 코드 1 = 문제가 1개 이상. 점검 중 예외(`GitError` · `OSError` · `ValueError`)는 그 점검의 문제 1줄로 바꾼다 (doctor가 죽지 않는다) |
| 토큰 환산식 | 토큰 ≈ ⌈ASCII 글자 수 / 4⌉ + ASCII 밖 글자 수. 외부 패키지 없음. 근사다 (측정으로 맞추지 않았다. 비교용이고 청구 계산에 쓰지 않는다) |
| `cost` 대상 | `profile.json`의 `agents`마다 관리 구간 대상 파일 (M1 산출물 표). 관리 구간 = 파일의 마커 사이 바이트 (`region.region_body`). 구간이 없으면 `render()` 결과로 계산하고 `(sync 전)`을 붙인다. 파일 전체 바이트도 같이 보인다 (Antigravity 상한은 파일 단위다: `research/00_종합.md` 44줄) |
| `cost` 출력 | 에이전트마다 `<agent>: 관리 구간 <B>바이트 ≈ <T>토큰 · 파일 전체 <F>바이트 ≈ <U>토큰`. 끝에 `합계 (관리 구간): 약 <ΣT>토큰/턴 (근사: ASCII 4자 = 1토큰, 그 밖 1자 = 1토큰)`. 그 뒤 크기 경고 줄. 종료 코드 0. profile 없음 · 깨진 마커 1 |
| 규칙 크기 경고 | 관리 구간 > 18,000바이트 (24,000의 75%) → `경고: <agent> 관리 구간 <B>바이트가 18,000바이트(24,000의 75%)를 넘는다. 정리: /evolve 또는 clew rollback`. Antigravity 파일 전체 > 24,000바이트 → `경고: antigravity 파일 전체 <F>바이트가 24,000바이트를 넘는다. 넘는 부분은 읽히지 않는다`. `cost` · `doctor` · `evolve`가 같은 함수(`cost.size_warnings`)를 쓴다 |
| 규칙 "사용" 판정 | `/evolve` 세션의 에이전트가 제출 파일 최상위 `used`에 이번 세션에서 실제로 따른 규칙 ID를 쓴다 (근거: `research/06_neon_추가개선.md` 19줄의 `last_triggered`). `clew evolve --submit`이 `rule_use.json`에 규칙마다 마지막 사용 날짜와 제출 날짜를 남긴다. 규칙 본문 · 대화는 남기지 않는다. 제출 파일의 `proposals`는 0 ~ 20개로 바뀐다 (제안 0건이어도 `used`를 제출한다). `used`는 목록이어야 하고, 규칙 ID 형식이 아닌 항목은 버리며 앞 200개까지 받는다. 제안 저장 중 쓰기 실패가 있으면 사용 기록을 남기지 않는다 |
| `rule_use.json` | `{"v": 1, "evolve_days": ["2026-12-04", …], "used": {"<규칙 ID>": "2026-12-04"}}`. 날짜는 UTC. `evolve_days`는 최근 60일 · 중복 없음 · 오름차순. `used`는 커밋된 규칙 ID만 남긴다 (없는 ID는 버린다. 지운 규칙의 키는 다음 쓰기 때 뺀다). 원자적 교체. 깨진 파일은 빈 값으로 본다. `wipe`가 지운다 |
| 60일 미사용 | 세 조건을 모두 만족하면 후보: ① 규칙 ID의 시각이 60일 넘게 지났다 ② `used` 날짜가 없거나 60일 넘게 지났다 ③ 최근 60일의 `evolve_days`가 3일 이상이다. ③이 아니면 판정하지 않는다 ("판정 보류". `/evolve`를 거의 안 쓰면 모든 규칙이 미사용으로 보이는 오판을 막는다) |
| 중복 | 적용 에이전트(`agents:`)가 겹치는 규칙 쌍의 본문을 정규화(소문자, 공백 연속 → 1칸, `.,!?;:` 제거)한 뒤 `difflib.SequenceMatcher(None, a, b).ratio() >= 0.9`이면 후보. 쌍은 ID 오름차순 1번. 규칙 수가 n이면 n²/2회 비교다 (수백 건까지 허용) |
| 상충 | 로컬 계산으로 판정하지 않는다 (뜻을 봐야 한다). `/evolve` 지시문이 "현재 규칙끼리 상충하거나 `cleanup` 후보가 있으면 `replace` · `remove` 제안으로 정리한다. 병합은 `replace` 1건 + `remove` 건이다"를 담는다. 실발동은 U10 |
| 정리 제안 경로 | ① `clew doctor` 경고: `정리 후보: <id> 60일 미사용` · `정리 후보: <id1> · <id2> 중복 (0.93)` · `정리 판정 보류: 최근 60일 /evolve <d>일 (3일 미만)` (승인 규칙이 1개 이상일 때만), 고치는 명령 `/evolve` ② `clew evolve --prepare` 입력 JSON에 `"cleanup": {"judged": true, "evolve_days": 3, "unused": […], "duplicates": [["<id1>", "<id2>", 0.93]], "over_budget": ["<agent>"]}`. 제안 생성 · 승인은 M2 흐름 그대로다 (로컬 계산이 `pending/`를 만들지 않는다) |
| `update` 출처 | 저장소 루트(`adapters.repo_root()`)의 git 업스트림 (`@{u}`. 보통 `origin/main`). 받는 것 = 저장소의 추적 파일 (코드 · 규칙 조각 · 어댑터 · 스킬 원본 · `packs/manifest.json`). 받지 않는 것 = `~/.clew/` (`profile/` · `pending/` · `runtime.json`) · `%LOCALAPPDATA%\clew\` · 에이전트 설정 파일. 보내는 사용자 데이터는 없다 (1절 "외부 전송 없음"과 맞다) |
| `update` 순서 | ① 검사: 저장소 루트에 `.git` · 브랜치에 있음 (detached 거부) · 추적 파일 변경 없음 (`git status --porcelain --untracked-files=no`) · 업스트림 있음 ② `git fetch` (환경 `GIT_TERMINAL_PROMPT=0`, `GIT_*` 제거, 120초) ③ `HEAD` = `@{u}`이면 `최신이다`로 0 ④ fast-forward가 아니면 거부 (로컬 커밋이 있다) ⑤ 미리보기: `git log --oneline HEAD..@{u}` · `git diff --stat HEAD @{u}` · 바뀌면 1줄씩 "관리 구간 조각이 바뀐다"(`clew/core/fragments/` · `clew/adapters/*/*.md` · `clew/adapters/*/vault/*.md`) · "스킬 원본이 바뀐다"(`clew/adapters/*/evolve/` · `clew/adapters/codex/clew.rules` · `clew/agents/`) ⑥ 확인 (`--yes`) ⑦ `git merge --ff-only --no-overwrite-ignore @{u}` ⑧ 새 코드로 `sync`: 하위 프로세스 `[sys.executable, "-m", "clew", "sync"]` (+ `--yes`면 같이), 작업 폴더 = 저장소 루트. sync가 자체 미리보기 · 확인을 한다 ⑨ 스킬 원본이 바뀌었으면 "`clew init`을 다시 실행해 스킬을 갱신한다" 1줄 ⑩ 되돌리기 1줄: `git -C "<저장소>" reset --keep <이전 HEAD>` 뒤 `clew sync` |
| `update` 종료 코드 | 0 = 최신 · 적용 완료. 1 = 검사 실패 · fetch 실패 · 거부 · 취소 · sync 실패 (`코드는 갱신됨 · 반영 실패: clew sync를 실행한다`). 인자 오류 2. `profile/`은 읽지도 쓰지도 않는다 |
| `packs/manifest.json` | 아래 "팩 매니페스트 스키마". M5의 첫 내용은 빈 목록이었다. 지금 항목은 `packs/manifest.json`이 정본이다 (로컬 팩 + 외부 스킬). 외부 스킬은 공개 전에 등록한다 (결재 2026-12-07) |
| 팩 설치 · 제거 | 아래 "팩 설치 · 제거 순서" |

**`doctor` 점검 표** (위에서부터 출력한다)

| 점검 | 판정 | 고치는 명령 |
|---|---|---|
| Python 3.11 · 64비트 · `runtime.json` · git (M1) | 문제 | 지금 그대로 (`winget …` · `install.cmd`) |
| profile 저장소 없음 · `profile.json` 없음 | 문제 | `clew init` |
| `profile.json` JSON 구문 오류 | 문제 | 먼저 `git -C "<profile>" diff HEAD -- profile.json`으로 확인한 뒤 `git -C "<profile>" checkout HEAD -- profile.json` |
| `profile.json` 형식 · 값 오류 | 문제 | `<profile>/profile.json`에서 오류가 가리키는 키를 고친다 |
| `state.json`에 `salt` 없음 (훅이 신호를 모두 버린다) | 문제 | `clew init` |
| `profile.json`의 에이전트인데 clew 훅 엔트리가 없음 | 문제 | `clew init` |
| 켠 선택 훅 · 선택 파일이 없음 | 문제 | `clew init` |
| 제거한 뒤에도 Orca 프로필에 clew 훅이 남음 | 문제 | `clew uninstall`을 다시 실행한다 |
| 설치 뒤 아직 clew 훅이 없는 Orca 프로필 | 안내 (종료 코드 제외) | Orca 세션을 새로 시작한다 |
| 설정한 볼트 폴더가 없음 | 문제 | `clew init --orca-vault <새 경로>` |
| `extras`에 모르는 이름 | 경고 | `clew update` |
| 관리 구간 마커가 깨짐 (`plan_sync()`의 `RegionError`) | 문제 | `<파일>에서 <!-- BEGIN CLEW --> · <!-- END CLEW --> 줄을 1쌍으로 고친 뒤 clew sync` |
| 관리 구간이 최신이 아님 (`plan_sync()` 결과가 비지 않음) | 경고 | `clew sync` |
| 60일 지난 신호가 있음 (`signal_store.span()`의 첫 `ts`) | 경고 | `clew pending` (큐 명령이 시작할 때 지운다) |
| 동의 미기록 | 경고 `동의 기록이 없어 수집하지 않는다` | `clew privacy consent` (J13. 동의 `아니오`는 사용자가 고른 값이라 경고하지 않는다) |
| 수집 멈춤 (`pause` 참) | 경고 `수집이 멈춰 있다` | `clew privacy resume` |
| 규칙 크기 (`cost.size_warnings`) | 경고 | `/evolve` 또는 `clew rollback` |
| 정리 후보 · 판정 보류 (`lifecycle.candidates`) | 경고 | `/evolve` |
| 에이전트별 훅 설치 · 검증 상태, Codex 폴백, 비-clew 같은 이벤트 훅 (M2) | 안내 | 지금 그대로 |
| 대기 건수 · 훅 발동 상태 | — | M3 ⑤ (M5는 만들지 않는다) |

**팩 매니페스트 스키마** (`packs/manifest.json`, UTF-8 JSON. 모르는 필드는 무시한다. 하나라도 틀리면 매니페스트 전체를 거부한다)

| 필드 | 규칙 |
|---|---|
| `v` (최상위) | 정수 1 |
| `packs` (최상위) | 배열. 항목마다 아래 필드 |
| `name` | `^[a-z0-9][a-z0-9-]{0,39}$`. 매니페스트 안에서 겹치지 않는다. 설치 폴더 이름이다. `evolve`는 쓸 수 없다 (clew 스킬) |
| `kind` | `"skill"`만 (v1.0). 폴더에 `SKILL.md`가 있어야 한다 |
| `description` | 1 ~ 200자 1줄 |
| `source` | `https://`로 시작하는 git URL, 또는 `"local"` (저장소의 `packs/<name>/`). `file://` URL은 시험만 받는다 (`load_manifest(allow_file=True)`, 로컬 전송). 평소 실행은 거부한다 |
| `commit` | `source`가 git URL이면 필수: `^[0-9a-f]{40}$`. `"local"`이면 없음 (저장소 커밋이 고정한다) |
| `path` | 출처 저장소 안의 상대 경로 (`/` 구분, `..` · 절대 경로 · 드라이브 문자 금지). 없으면 저장소 루트. `"local"`이면 없음 |
| `license` | 1 ~ 64자 (SPDX 식별자, 예: `MIT`). 미리보기에 보인다 |
| `agents` | `claude` · `codex` · `antigravity`의 부분 목록, 1개 이상 |

**팩 설치 · 제거 순서**
1. 대상 폴더 = `profile.json`의 `agents` ∩ 팩의 `agents`마다 `adapters.skill_target(<agent>).parent / <name>` (실제 경로 기준 중복 제거).
2. 미리보기: `name` · `description` · `source` · `commit` · `license` · 대상 폴더(링크면 실제 경로 병기)와 상태 → 확인 (`--yes`).
3. 대상에 폴더가 있고 `.clew-pack.json`이 없으면 그 대상은 건너뛰고 경고한다 (비-clew 폴더). 다운로드 전에 직전 중단 잔여물(`.clew-old`, `.clew-new`)을 먼저 복구 · 정리한다. 같은 버전이고 설치한 그대로(`_is_pristine`)이면 재설치를 생략한다. 팩 설치 · 제거는 `lock.held`로 직렬화한다.
4. 내려받기 (git URL): 임시 폴더(`tempfile.mkdtemp(prefix="clew-pack-")`)에 `git init` → `fetch --depth 1 --filter=blob:none --no-tags origin <commit>` → `path`가 있으면 `sparse-checkout init --no-cone` + `set /<path>/` → `checkout --detach FETCH_HEAD` → `git rev-parse HEAD`가 `commit`과 다르면 거부 (`core.symlinks=false` 유지). 환경은 `update`와 같다 (`GIT_TERMINAL_PROMPT=0`, `GIT_*` 제거, 120초).
5. 복사 원본 = `<임시>/<path>` (`"local"`이면 `repo_root()/packs/<name>`). `resolve()`가 원본 저장소 안이고, 폴더이고, `SKILL.md`가 있고, 파일 500개 · 합계 5MB 이하여야 한다. `.git`은 복사하지 않는다. 링크는 복사하지 않는다.
6. 단일 처분 규칙: 대상 폴더가 "설치한 그대로"(표식의 `files` 해시와 실제 파일 목록이 대소문자 포함 일치, 링크 · 정션 없음)이면 삭제하고, 아니면(추가 · 수정 · 링크 · 옛 표식 · 손상된 표식) `~/.clew/backup/packs/` 아래 겹치지 않는 이름으로 통째 `os.rename`하고 경로를 알린다 (`os.rename` 실패 시 아무것도 지우지 않고 실패). v0.14.6: 다른 볼륨이라 실패하면(`EXDEV`, 스킬 루트가 다른 드라이브로 가는 정션) 같은 볼륨인 실제 스킬 루트의 부모 아래 `clew-pack-backup/`으로 통째 `os.rename`한다. 에이전트가 스킬로 읽는 폴더 밖이고 `uninstall` 뒤에도 남는다. 파일 단위 복사 후 삭제는 하지 않는다.
7. 임시 폴더를 지운다 (읽기 전용 git 객체는 쓰기 권한을 준 뒤 지운다).
8. `remove <name>` · `clew uninstall`: 같은 단일 처분 규칙을 적용한다 (실제 경로 기준으로 1번만 처리). 실제로 지우거나 옮긴 대상이 0개면 `remove`는 종료 코드 1이다. `~/.clew/backup/packs/`는 `uninstall` 뒤에도 남는다.

**매니페스트 밖 수동 설치물 (v0.14.0)**: `kind`가 `"skill"`이 아닌 플러그인 `agent-band` · `agent-guard`(Orca 플러그인)와 `clew-band`(`packs/claude-plugins/clew-band/`, Claude 플러그인)는 매니페스트에 넣지 않는다. 소스만 두고 각 README의 절차로 사용자가 직접 설치한다 (설치기 코드 0줄. `clew-band`는 기존 Claude 플러그인 폴더에 복사하고 `CLAUDE_CODE_PLUGIN_DIRS`를 건드리지 않는다. 결재 2026-12-07).

**명령 (M5)**

| 명령 | 인자 | 출력 | 종료 코드 |
|---|---|---|---|
| `clew doctor` | 없음 | "`doctor` 점검 표" | 0. 문제가 있으면 1 |
| `clew cost` | 없음 | 위 "`cost` 출력" | 0. profile 없음 · 깨진 마커 1 |
| `clew update` | `--yes` | 위 "`update` 순서"의 미리보기 · 확인 · 결과 | 위 "`update` 종료 코드" |
| `clew packs` | 없음 | 팩마다 `<name>  <license>  <commit 앞 7자 \| local>  <agents>  <상태>`. 상태 = 대상 폴더들의 `packs.state`가 모두 같으면 그 값 (`설치됨 \| 없음 \| 다른 커밋 \| 비-clew 폴더`), 다르면 `일부` | 0. 매니페스트 오류 1 |
| `clew packs install <name>` | `--yes` | 미리보기 → 확인 → `설치: <폴더>` 줄들 · 경고 줄 | 0 (설치 또는 이미 최신 생략). 없는 이름 · 매니페스트 오류 · 내려받기 실패 · SHA 불일치 · 크기 초과 · 설치 0건 · 취소 1 |
| `clew packs remove <name>` | `--yes` | 지울 폴더 → 확인 → `지움: <폴더>` | 0. 지울 것 없음 · 취소 1 |

### M4 · M5 시험 규칙 (네트워크)
- 워커와 무인 진행은 실제 원격에서 내려받지 않는다. `update` · `packs` 시험의 출처는 임시 폴더의 git 저장소뿐이다 (`git init --bare` + 로컬 경로 또는 `file://`).
- 시험은 출처가 로컬인지 단언한다. 시험 중 `socket.socket`을 예외를 던지게 바꾸고도 통과한다 (git 하위 프로세스는 로컬 전송만 쓴다).
- `https://` 출처 · 실제 업스트림으로의 `fetch`는 아래 U6 · U7이다.

### M4 · M5 사용자 승인 항목
M4 · M5 워커는 아래를 하지 않는다. 총괄이 통합 시험을 끝낸 뒤 사용자에게 결재를 받는다.

| # | 항목 | 바꾸는 곳 · 필요한 손 |
|---|---|---|
| U6 | 실제 `wisp update` (실제 업스트림 fetch · 저장소 갱신). 전제: 업스트림 설정 (push 대상 · 시점은 사용자가 정한다) | 네트워크 · 배포 저장소 |
| U7 | `packs/manifest.json` 실제 항목 (외부 스킬 7개의 출처 URL · 라이선스 · commit SHA 조회, `docs/자산_이전표.md` 38 · 39행) + 실제 `wisp packs install` | 네트워크 · 에이전트 스킬 폴더 |
| U8 | `wisp edit`가 실제 메모장 · `%EDITOR%`를 열고 닫힐 때까지 기다리는지 (Windows 11 메모장) | 사용자 화면 · 손 |
| U9 | 실제 `%LOCALAPPDATA%\wisp`에서 `privacy pause` · `wipe` (실제 데이터 삭제) | 실제 데이터 |
| U10 | `/evolve` 세션이 `used` · `cleanup` 지시(중복 · 상충 정리 제안)를 따르는지 (U4와 같이) | 에이전트 실행 |

### 설정 JSON 편집 규칙 (M1)
- 백업 · 임시 파일 이름은 `.`으로 시작한다 (Orca는 `.` 파일을 프로필로 복사하지 않는다).
- Orca 프로필은 Orca가 다시 직렬화한다. 프로필에서는 바이트 복원을 보장하지 않는다. 완료 기준은 clew 엔트리 0개다.
- 편집은 텍스트 수준 삽입 · 제거다. 재직렬화(`json.dumps`)를 하지 않는다 (바이트 동일 기준). `m0/a/m0a_hooks.py`는 재사용하지 않는다.
- clew 엔트리는 훅 `command`에 든 진입 파일 이름 `clew-hook.py`로 식별한다. 경로 경계가 있는 파일 이름 전체만 본다 (`my-clew-hooks/` · `grep -v clew-hook` 같은 사용자 훅은 아니다). 설치기는 이 엔트리만 추가 · 제거한다. 추가는 배열 끝에 한다.
- 사용자의 기존 훅(`korean-reply-guard`, `read-handoff-after-compact`, Orca 상태 훅)은 수정 · 삭제하지 않는다. `clew init` · `doctor`는 같은 이벤트에 같은 이름 · 기능의 비-clew 훅이 있으면 중복 등록을 건너뛰고 안내한다.
- M1 = 설치기 골격 + 더미 엔트리 시험. M2 = 실제 엔트리.
- 에이전트별 훅 엔트리 JSON 골격 (`<명령>`은 `clew-hook.py`를 담은 command 문자열. `timeout` 10은 M0a 값):

| 에이전트 | 설정 파일 | 엔트리 JSON 형태 | 출처 · 확인 상태 |
|---|---|---|---|
| Claude | `~/.claude/settings.json` (Orca 채팅은 프로필 `settings.json`. Orca가 복사하고 `uninstall`이 지운다: R10) | `{"hooks": {"<이벤트>": [{"hooks": [{"type": "command", "command": "<명령>", "timeout": 10}]}]}}` | `m0/a/m0a_hooks.py` `add_hooks`. 발동 확인 (`m0/a/out/probe.claude.jsonl`) |
| Codex | `~/.codex/hooks.json` (신뢰 기록은 `config.toml`의 `hooks.json:<이벤트>:<그룹>:<훅>`. 쓰지 않는다) | Claude와 같음 | 같은 코드. 로드 · 발동 · 신뢰 승인 후 동작 미확인 (M1 시험으로 확정) |
| Antigravity | `~/.gemini/config/hooks.json` | `{"clew-hook": {"<이벤트>": [{"type": "command", "command": "<명령>", "timeout": 10}]}}`. `<명령>`은 `cmd /c "…"`로 감싼다 | 같은 코드. 발동 확인 (`m0/a/out/probe.antigravity.jsonl`) |

단계 번호(M0a ~ M6)는 이동하지 않는다. 이유: ① `docs/`, `research/`, 결정 기록, `ROADMAP.md`가 M0b · M3 · M4를 가리킨다. ② 취소 단계는 "취소"로 남기는 쪽이 이력이 맞다. ③ M3(알림)은 M2의 `pending/` · 훅 프로세스가 먼저 필요하다. M3이 작아졌지만 M4와 합치지 않는다 (M3이 알림 · `clew status`를 전담한다).

## 5. 위험과 대안

| 단계 | 위험 | 대안 |
|---|---|---|
| M0a | 앱이 전역 훅을 부르지 않음 | 앱별 대체 1개 (`wisp` 명령 실행 때 세션 파일 1회 스캔 또는 `/wisp-log`). 앱 1개가 실패해도 나머지로 진행 |
| M0a | Codex 신뢰 전 무발동 (거짓 음성) · Antigravity `allow`로 권한 우회 | 신뢰 승인 단계 + `config.toml` 백업 · diff. probe는 `ask`만 출력 |
| M0a | 훅 설정 원복 실패 | 백업 → 설치 → 원복 → `diff` 0건을 한 스크립트로 묶는다. 실패하면 백업을 직접 복사해 되돌리고 보고 |
| M0a | Windows Defender 때문에 훅 콜드 스타트가 150~400ms로 느려짐 | 실행 시간(ms) 칸으로 실측. 느리면 훅을 기록만 하고 즉시 종료하도록 줄임 |
| M1 | 지인 PC의 Python 환경 편차 | 위험 5건 대응 + `clew doctor`로 증상별 고칠 명령 제시 |
| M2 | 신호에 개인정보가 섞임 | 2중 거르기 + 정규식 시험. 실패 시 해당 필드를 저장 대상에서 제거 |
| R1 · M3 | 사용자가 에이전트를 안 열면 제안을 못 본다. 제안이 쌓인다 | `clew status` 한 줄과 `clew doctor`에 대기 건수를 넣는다. 나중에 b(트레이 + 토스트)가 같은 큐를 읽는다. 큐에 상한(20건)과 30일 만료를 둔다 (알림 설계 5항 7) |
| R2 · M3 | Codex에서 훅이 안 돈다 (신뢰 승인 전 무발동, 승인 후는 미검증) | 폴백: `clew status` · `clew doctor`. 설치기는 `trusted_hash`를 쓰지 않는다 (원칙 5). 사용자가 신뢰 승인을 하면 같은 훅이 돈다. M2에서 승인 후 동작을 시험한다 |
| R3 · M2 · M3 | 훅이 90~185ms (절대 경로 기준. `py -3`는 M2가 상한을 정할 때 비교한다) 걸려 에이전트 응답이 느려진다 | 프로세스 1개 (알림 설계 3항). 알림 모듈은 최대 20개 JSON만 읽는다. 시간 상한을 넘기면 출력 없이 exit 0. M2 · M3에서 콜드 · 웜 시간을 측정한다 |
| R4 · M2 착수 전 | 훅 stdout이 모델 컨텍스트에 들어가 토큰을 쓴다 (원칙 3) | M2 착수 전 실측으로 확인한다 (4절). 쓰면 문구를 줄이고 빈도를 낮춘다. 미확인 |
| R5 · M2 착수 전 | 알림이 에이전트 UI에 안 보인다 | M2 착수 전 실측. 안 보이면 에이전트별로 폴백을 쓴다 (M3 완료 기준 ④) |
| R6 · M3 | 알림을 무시해 승인 습관이 사라진다 (피로) | 건수만 보이고 빈도 제한이 있다. 승인 전 변경 없음은 원칙 1이 지킨다 |
| R7 · M2 | 상주가 없어 신호 60일 삭제가 늦다 (명령을 오래 안 쓰면 60일이 지난 신호가 남는다) | 삭제는 `clew` 명령 · `/evolve` 실행 때 한다. 한계를 M2 시험 설명에 적는다. 훅이 삭제하게 하지 않는다 (훅은 읽기 · append만). `clew doctor`가 60일이 지난 신호가 있으면 경고 1줄을 낸다 (M5) |
| R8 · M3 | `notified.<agent>.json` 동시 쓰기 · 손상 (같은 에이전트의 Orca 병렬 세션) | 원자적 교체, 마지막 쓰기가 이긴다. 최악 = 알림 1회 중복 · 누락. 손상 시 무시하고 한 번 더 알린다. 시험 1개. 예외 문구는 신호 경로 2항에 있다 |
| R9 · 전체 | 되살리기가 어려워진다 (코드 · 문서 흩어짐) | `research/25_PLAN_v0.6_변경안.md` 7절 커밋 표와 6절 "그대로 둔다" 기본값. 이동은 승인 뒤에만 한다 |
| R10 · M2 | Orca 채팅은 `~/.claude`가 아닌 프로필 `settings.json`을 읽는다 (M0a 확인). 알림 훅이 Orca 채팅에서 안 돈다. Orca가 설정을 다시 쓰면 clew 엔트리가 사라질 수 있다. 프로필이 여러 개일 수 있다 | `init`은 `~/.claude`만 쓴다. Orca가 세션 시작 때 키 단위로 프로필에 동기화한다 (Orca 1.4.290 코드). `uninstall`만 찾은 Orca 프로필에서 clew 엔트리를 지운다 (사용자 결재 2026-12-05 B′). 프로필 `OSError`(잠김 · 쓰기 거부 · 하드링크)는 오류이고 shim을 남긴다. 깨진 JSON · UTF-8 아님은 경고다. 프로필에는 백업을 만들지 않는다 (사용자 결재 2026-12-05). `pause`를 맨 먼저 쓴다. 설치기는 식별자 파일을 열지 않고 `settings.json`만 연다. `clew doctor`가 프로필마다 엔트리 존재를 감지하고 차이를 알린다. 미검증은 R2의 폴백으로 둔다 |
| R11 · M2 | `pending/`의 `payload`(규칙 본문)가 큐 파일에 남아 개인정보가 새 나간다 | `/evolve`가 저장 전 개인정보 정규식 검사를 한다 (원칙 2 · 신호 경로 4항). `clew privacy wipe`가 큐를 지운다. 시험은 M2의 정규식 시험에 포함한다 |
| R12 · M2 | 제안은 사용자가 `/evolve`를 실행해야 생긴다. 알림은 이미 만든 제안의 건수만 센다. 실행하지 않으면 제안이 없다 | 한계로 둔다. "`/evolve` 실행 가능" 알림은 M3 결과를 본 뒤 정한다 (채택 보류) |
| M1~M5 | 개발 중 커밋에 개인정보가 섞임 | pre-commit 가드를 M1에서 설치한다 (M6까지 미루지 않음) |
| M6 | 과거 기록에 개인정보가 남아 공개 | 새 저장소는 기록 없이 시작한다 (결정됨). 옛 커밋의 OS 사용자명 3건도 이 방식으로 처리하고 지금 저장소는 그대로 둔다 (결재 2026-12-04). 스캔 0건이 공개 조건 |

## 6. 자르기 순서

범위를 추가하면 아래 순서로 1개 이상 뺀다 ("하나 넣으면 하나 빼기"). 넘칠 때도 같은 순서다 (위가 먼저). 넘침은 사용자 판정으로 발동한다. v0.14.0 수정과의 관계: 새로 넣은 21행 · 66행은 이미 이전표 · M6 범위 안의 행이고(66행만 "판단 불가"였다가 사용자 결재 2026-12-07로 들어왔다), 76 · 77행은 오히려 "옮기지 않음"으로 뺐다. 그래서 범위 추가가 아니라 이 규칙이 발동하지 않는다. 기존 07 번호를 구현하는 수단(`approve/reject` = #13, `uninstall` = 원칙 6, 신호 보존 기한 = #12)은 범위 추가가 아니다.
각 항목 끝의 "같이 바꾼다"는 그 항목을 자를 때 함께 고치는 곳이다.
1. 07 #22 주간 한 줄 보고. 같이 바꾼다: M4 `report` 기준, `stats.json` (2절 "저장 파일 표" · M4 `wipe` 목록)
2. 07 #7 외부 스킬 팩(`packs/manifest.json`). 같이 바꾼다: 3절 이전표(`docs/자산_이전표.md`)의 `packs` 배정 행 (위치를 `없음`으로), M5 `packs` 기준
3. 07 #4 규칙 수명의 60일 정리 · 병합 제안. 같이 바꾼다: M5 "60일 미사용 · 중복 · 상충" 기준, `rule_use.json` (2절 "저장 파일 표" · M4 `wipe` 목록), 제출 파일의 `used`와 `/evolve` 입력 `cleanup` (신호 60일 삭제는 #12라서 남는다)
4. 07 #6 `wisp cost` (`wisp update`는 자르지 않는다. 사용자 결재 2026-12-04). 같이 바꾼다: M5 `cost` 기준

**절대 안 자르는 것**: 자기 진화(제안 후 승인) · 개인정보 거르기와 공개 전 스캔 0건 · 권한 · 신뢰 설정을 쓰지 않는 규칙 · 롤백 · 원복 가능한 설치 · 핵심 규칙(#3).

## 7. 변경 이력

| 버전 | 날짜 | 변경 | 이유 |
|---|---|---|---|
| v0.13 | 2026-12-04 | M4 · M5 착수 설계: "M4 산출물 표" (편집기 판정 1초 · `later` 기본 1일 · `stats.json` 형식 · `state.json` 깨짐 = 멈춤 · `wipe` 5곳과 순서 · `privacy resume` · `show` · `report`), "M3 알림 모듈 스텁 계약", "M5 산출물 표" (`doctor` 점검 표 · 토큰 환산식 · 크기 경고 · `used`와 `rule_use.json` · 미사용 · 중복 · 상충 판정 · `update` 출처와 순서 · 팩 매니페스트 스키마와 설치 · 제거), 네트워크 시험 규칙, U6 ~ U10. 저장 파일 표에 `rule_use.json`. 열린 질문 J13 · J14 | 총괄 지시 D3. 보고: `research/37_M45설계_보고.md`. 분할: `docs/M45_분할.md` |

v0.1 ~ v0.12.1 행 · "v0.6에서 뺀 요구" 표는 `docs/PLAN_변경이력.md`로 옮겼다 (C-7).

## 8. 질문

### 결정된 질문 (2026-12-04)
| # | 질문 | 결론 | 반영 위치 |
|---|---|---|---|
| Q1 | M0a의 "앱 6행 전부" | 설치된 앱의 행만 필수. "미설치"와 "설치됨 · 미실행"을 구분. 미설치 앱은 M2 어댑터에서 "미검증(폴백 기본)" | 4절 M0a · M2 |
| Q2 | Rust가 이길 때 뺄 항목 | M0b 결재 때 정한다. SmartScreen 위험을 결과 표에 같이 올린다. **M0b 취소로 소멸 (v0.6)** | 4절 M0b, 5절 |
| Q3 | 07 #20 이벤트 선별 정본 | M2(훅에서 거름). 알림(M3)은 이벤트 선별과 별개다. 선별은 신호 수집(M2)만 쓴다 | 3절 표, 4절 M2 · M3 |
| Q4 | `init` · `doctor` 분할 | M1 골격, M5 완성 | 3절 표 6번 |
| Q5 | 폴더 이름 변경 시점 | PLAN 사용자 승인 직후, M0a · M0b 시작 전 | 완료 (ROADMAP 2단계 7번) |
| Q6 | `wisp update`를 자르기 목록에서 뺄까 (Z5) | 뺀다 (추천) | 6절 |
| Q7 | 말투 수치 저장 방식 (I3) | 턴별 숫자 60일 보관 (추천). 훅은 4수치만 append, EMA는 읽는 쪽 계산. **폐기 (v0.6, 말투 4수치 삭제)** | 2절 신호 경로, 4절 M2 |
| Q8 | 공유할 지인 GitHub 아이디 | 사용자가 "내가 알아서 공유할게"로 정했다 (`docs/결정_기록.md` 2026-12-04). 할 일에서 뺀다 | 결정 기록 |

### 결정된 질문 (v0.6, 2026-12-04, "추천대로")
v0.6 결정 표(v0.6 Q1 ~ Q13 · N1 · N2)는 `docs/PLAN_변경이력.md`로 옮겼다 (C-7).

### 위임된 결정 표
본문이 "M1 · M2 · M3 · M4가 정한다"로 넘긴 값이다. 값 칸이 가정값이면 그 단계가 확정한다.

| 항목 | 기본값 | 결정 주체 | 기한 |
|---|---|---|---|
| 훅 시간 상한 | 100ms. 기준 = `main()` 진입 뒤 `perf_counter` (알림 설계 3항 7호) | 총괄 (v0.12. 네온 검토 전) | 확정 |
| 재알림 간격 | 24시간 (사용자 결재 2026-12-05 "추천대로") | 사용자 | M3 |
| `preview` 크기 상한 | 32KB | 총괄 (v0.12 16KB → v0.13.5 네온 N2 검토 반영) | 확정 |
| `pending/` 쓰기 재시도 | 50ms 간격 최대 5회 | 총괄 (v0.12. 네온 검토 전) | 확정 |
| `clew later` 기본 일수 N | 1일, 범위 1 ~ 30 (M4 산출물 표) | 총괄 (v0.13. 네온 검토 전) | 확정 |
| `clew edit` 대체 입력 · 편집기 대기 판정 | `--text "<본문>"`. 수정 시각 불변 + 1초 안 종료 = "바로 끝남" (M4 산출물 표) | 총괄 (v0.13. 네온 검토 전) | 확정. 실제 편집기는 U8 |
| `stats.json` 형식 · 보존 · `state.json` 깨짐 처리 · `wipe` 순서 | M4 산출물 표 (12주, 깨짐 = 멈춤, `new_salt` 먼저) | 총괄 (v0.13. 네온 검토 전) | 확정 |
| `notified.<agent>.json` 형식 | `{"v": 1, "last": "<시각>"}` (M3 알림 모듈 스텁 계약) | 총괄 (v0.13) | 확정. 쓰기는 M3 |
| 토큰 환산식 · 크기 경고 | ⌈ASCII/4⌉ + ASCII 밖 글자 수. 관리 구간 18,000바이트 · Antigravity 파일 24,000바이트 (M5 산출물 표) | 총괄 (v0.13. 네온 검토 전) | 확정 (근사. 측정 없음) |
| 규칙 "사용" 판정 · 미사용 · 중복 기준 | `/evolve`의 `used` → `rule_use.json`. 60일 · `/evolve` 3일 이상 · 중복 비율 0.9 (M5 산출물 표) | 총괄 (v0.13. 네온 검토 전) | 확정. 실발동은 U10 |
| `update` 출처 · 팩 매니페스트 스키마 | 저장소 업스트림 `@{u}` fast-forward만. 스키마 · 설치 순서 (M5 산출물 표). `file://` 출처는 시험만 (v0.13.5) | 총괄 (v0.13. 네온 N2 검토 반영) | 확정. 실제 원격은 U6 · U7 |
| 승인 규칙 수 정의 | `profile/rules/*.md` 파일 수 (M1 산출물 표) | 총괄 (v0.10 채택) | 확정 |
| Orca 채팅 설치법 (R10) | `~/.claude`만 `init`이 쓰고, `uninstall`만 찾은 Orca 프로필을 정리 (`research/42` 7절 B′) | 사용자 결재 2026-12-05 | 확정. 실발동은 U5 |
| 프로필 키 이름 | `language` (기본 `"ko"`) · `agents` · `orca`(`vault` · `roles`) · `extras` (M1 산출물 표. `orca` · `extras`는 v0.14.0) | 총괄 (v0.10 채택) | 확정 |
| 신호 선택 필드 허용 값 · `error_class` 범주 · `quick_retry` 간격 | M2 산출물 표 · `/evolve` 입력 1항 (30초) | 총괄 (v0.12. 네온 검토 전) | 확정. 실제 값 대조는 U3 |
| `salt` 재발급 주체 | `clew privacy wipe`가 지운 직후 새 값을 쓴다 (J9). 첫 발급은 `init`. 훅은 읽기만 한다 | 총괄 (v0.12) | 확정 |
| `/evolve` 호출 계약 · 반복 오류 기준 N | 호출 계약표 (4절). N = 같은 `proj`에서 UTC 하루 3회 | 총괄 (v0.12. 네온 검토 전) | 확정. 실발동은 U4 |
| 알림 끄기 방식 · 폴백 판정 저장 위치 | `--no-notice` 인자 또는 `runtime.json`의 `notice` 키 중 하나 | 총괄 + 네온 | M3 시작 |

### 결정된 질문 (2026-12-04, "전부 추천대로")
| # | 질문 | 결론 | 반영 위치 |
|---|---|---|---|
| J11 | 훅 command의 Python 형식 (R3 · 위험 5). 기동 실측: `py -3` 166 ~ 359ms, 절대 경로 68 ~ 111ms. 턴마다 2회 발동한다 | (a) 훅만 `runtime.json`의 절대 경로를 쓴다. shim은 `py -3`을 유지한다. Python을 올려 경로가 끊기면 `wisp doctor`가 감지하고 `wisp init` 재실행이 고친다. 구현됨 (v0.13.4) | 2절 위험 5, 4절 M2 산출물 표 |
| J13 | 동의(`consent`)가 신호 수집을 막는가 (07 #21 "설치 때 동의") | (a) 동의가 `yes`일 때만 수집한다. `init`이 따로 묻는다 (`--yes`는 동의로 보지 않는다). 이미 설치한 사용자는 `wisp privacy consent`를 실행할 때까지 수집하지 않는다. 구현됨 (v0.13.4). 문구 `수집: 꺼짐 (동의 미기록 · 멈춤)`, doctor는 동의 미기록만 경고 | 4절 M4 · "M4 산출물 표" · "M5 산출물 표" `doctor` |
| J14 | 로컬 팩 3개(`harvest` · `design-clash` · `agent-band`, `docs/자산_이전표.md` 14 · 40 · 51행)를 언제 옮기는가 | (b) 셋 다 M6의 이전 작업으로 옮긴다. M5 워커는 로컬 팩을 옮기지 않았다 | 3절 "이전 단계" |

### 열린 질문
위 "위임된 결정 표"가 위임된 결정의 정본이다. 그 밖의 열린 질문은 없다.

---

## v1.1 증분 계획 (하네스 재조합 · 세컨드 브레인 반쪽 보충 · Phase 2 · 3 확장)

- **범위 기준 (결재 6 · 7 · Phase 2 · 3 일괄 착수 승인)**: 위 1 ~ 8절(v1.0)은 완료 · 동결 기준선으로 유지한다. v1.1은 `docs/결정_기록.md` 2026-12-09 결재 1 ~ 9, 1E 편입 결재, 그리고 같은 날의 Phase 2 · Phase 3 일괄 착수 승인(`결재 9` 보류 해제 포함)에 따른 증분이다 (근거: `research/49_숙의_종합_청사진_v02.md`, `research/51_하네스_재조합_종합_결과보고서.md`).
- **명칭 · 순서**: `clew v1.1`로 명명하고, Python 코어 변경이 없는 `Step 0 → Step 1a`부터 착수해 `Step 1b` → `Phase 2` → `Phase 3` 순으로 구현 · 검토를 완료했다.
- **크로스플랫폼 편입**: 초기 v1.1 착수 시 범위 밖이었던 macOS · Linux 크로스플랫폼 지원은 2026-12-09 Phase 2 · Phase 3 일괄 착수 승인으로 편입 · 구현 완료했다(`install.sh`, 플랫폼별 `local_dir()` · 잠금 · 경로 처리).

### 불변 제약 (v1.1)
1. **v1.0 원칙 1 ~ 8 유지**: 원칙 개정 0건. 미리보기 → 승인 → 백업 → 원복과 권한 · 신뢰 설정 비침습을 그대로 지킨다.
2. **`pending/` 텍스트 규칙 전용**: `pending/` 큐와 `/evolve`는 텍스트 규칙(`rules/<id>.md`)만 다룬다. 스키마 변경 0건이며 MCP · 스킬 패치를 섞지 않는다.
3. **에이전트 MCP 설정 파일 직접 편집 금지**: `.claude.json`, Codex `config.toml` 등 에이전트 MCP 설정 파일 직접 쓰기 0곳. MCP 지원은 출력 전용(`clew mcp print`)과, Phase 2에서 추가된 사람 확인 창 승인 후 공식 CLI(`claude`/`codex`) 위임 실행(`clew mcp apply`)으로 한정한다(Windows `.cmd` shim은 안전상 수동 명령 안내).
4. **앱데이터 · 선택 훅 경계 (Phase 2 · Phase 3 보류 해제 반영)**: 초기 `결재 9`에서 보류했던 항목은 2026-12-09 일괄 착수 승인으로 해제 · 구현 완료했다.
   - `vault_index.sqlite3`: `local_dir()` 아래 두는 읽기 전용 파생 캐시(Obsidian 볼트 파일 무변경, 언제든 삭제 · `clew vault reindex`로 재생성 가능).
   - `projects/<proj-hash-12>/rules/*.md`: `local_dir()` 아래 두는 사용자 로컬 격리 프로젝트 규칙(팀 Git 저장소 무오염, `clew project add/remove`는 사람 승인 필요).
   - `verify-gate`: Claude `Stop` 시점 수정된 `.py` 파일 구문 검증 선택 훅(`extras` 등록, 기본 끔, 저장 상태 없음).

### 단계 표 (Step 0 · Step 1a · Step 1b · Phase 2 · Phase 3)

| 단계 | 세부 항목 | 내용 | 상태 · 근거 결재 |
|---|---|---|---|
| **Step 0** | 기준선 · 문서 대조 (코드 0줄) | 격리 HOME 3개 에이전트 `clew cost` 및 `packs/*/SKILL.md` · `clew/agents/*.md` `description` 바이트 기준선 실측(`docs/v1.1_Step0_기준선.md`), `PLAN.md` v1.1 절 개설, `superpowers` 라이선스 · 표기 조건 및 3개 에이전트 공식 문서(스킬 자동 호출 · MCP 환경변수 참조 문법) 대조 | 완료 (결재 6 · 7) |
| **Step 1a** | `1a-1` 리뷰 양식 보강 | `clew/agents/relay-review.md`에 2판정 단락(① 요구 · 범위 및 `git diff --stat` 대비 시험 · 증거 판정 → 불통과 시 ② 생략) 반영 | 완료 (결재 1 · 7) |
| | `1a-2` 인계 · 함정 기록 | `packs/handoff/SKILL.md`에 `docs/함정_기록.md` 원본 덧붙이기(append-only) + `HANDOFF.md` 마지막 10줄 사본 색인 반영 | 완료 (결재 5) |
| | `1a-3` 규율 로컬 팩 2종 | `packs/spec/SKILL.md`, `packs/tdd-debug/SKILL.md` 작성 및 `packs/manifest.json` 등록 (스킬당 60줄 상한, 자동 호출 허용 + 소규모 예외 명시, `tdd-debug`에 `superpowers` 변명 반박표 내장) | 완료 (결재 1 · 2 · 8) |
| | `1a-4` 협업 조각 다이어트 | `clew/core/fragments/30_collaboration.md` 안전 · 참조 6줄(2 · 4 · 6 · 7 · 10 · 14줄) 유지 + 총괄 8줄을 `packs/collab-lead/SKILL.md`로 분리하고 `clew/adapters/orca/10_orca.md`에 90B 이내 안내 줄 연결 (`tests/test_orca_adapter.py` 제약 준수) | 완료 (결재 3) |
| | `1a-5` 세컨드 브레인 역조회 | `packs/recall/SKILL.md` 신설 — `orca.vault` 읽기 전용 3계층 조회(`wiki/_index.md` → 관련 노트 1 ~ 3개 → `[[wikilink]]` 1-hop) | 완료 (결재 8) |
| **Step 1b** | `1b-1` `clew cost` 확장 | `clew/core/cost.py` · `clew/commands/cost.py`에 설치된 `clew` 스킬 · 에이전트 `description` 바이트 합 로컬 계측 추가 + 단위 시험 | 완료 (결재 7) |
| | `1b-2` `clew mcp print` | `clew/commands/mcp.py` (`clew mcp print <카탈로그>`) 출력 전용 레시피 + `guard.scan` 비밀값 3종 경고 + 볼트 연동용 `tobi/qmd` 예시 카탈로그 · 문서 포함 + 단위 시험 | 완료 (결재 4 · 9) |
| | `1b-3` 초기 설정 메인 지정 (1E) | 멀티 에이전트 초기 설정 시 메인 에이전트 지정 및 역할 배정표 설정 기능 (`profile.json` · 미리보기/승인 흐름 유지) + 단위 시험 | 완료 (1E 편입 결재) |
| **Phase 2** | `2a` 볼트 FTS5 trigram 검색 | `clew/core/vault_search.py` · `clew/commands/vault.py` (`clew vault search` · `clew vault reindex`) — 볼트 읽기 전용 증분 파생 인덱스(`local_dir()/vault_index.sqlite3`) | 구현 · 검토 완료 (2026-12-09 보류 해제) |
| | `2b` `verify-gate` 선택 훅 | `clew/core/adapters.py` · `clew-hook.py` — Claude `Stop` 시점 수정된 `.py` 구문 검증 선택 훅(기본 끔, 저장 상태 없음) | 구현 · 검토 완료 (2026-12-09 보류 해제) |
| | `2c` `clew mcp apply` | `clew/core/mcp.py` · `clew/commands/mcp.py` (`clew mcp apply <카탈로그> [--dry-run]`) — 비밀값 3종 차단 + 사람 확인 창 승인 후 공식 CLI(`claude`/`codex`) 위임 실행(Windows `.cmd` shim은 안전상 수동 명령 안내) | 구현 · 검토 완료 (2026-12-09 승인) |
| **Phase 3** | `3a` CLI 영문 전환 (`CLEW_LANG`) | `clew/core/i18n.py` — `CLEW_LANG=en` 환경변수 또는 `profile.json` `language: "en"`으로 CLI 영문 출력 전환 | 구현 · 검토 완료 (2026-12-09 승인) |
| | `3b` macOS · Linux 크로스플랫폼 | `install.sh` + 플랫폼별 `local_dir()` · 파일 잠금 · 경로 처리 확장 | 구현 · 검토 완료 (2026-12-09 승인) |
| | `3c` `clew project` 격리 규칙 | `clew/core/project_rules.py` · `clew/commands/project.py` (`clew project add/list/show/remove/path`) — 팀 Git 무오염 `local_dir()/projects/<proj-hash-12>/rules/*.md` 모듈형 규칙 | 구현 · 검토 완료 (2026-12-09 승인) |

### 완료 기준 (v1.1)
1. **Step 0**: `docs/v1.1_Step0_기준선.md`에 3개 에이전트 `clew cost` 실측치와 스킬 · 에이전트 `description` 바이트 기준선 표가 기록되고, `PLAN.md` v1.0 절 무변경 상태로 v1.1 절이 개설된다. (완료)
2. **Step 1a**: `Step 0` 기준선 대비 관리 구간 순절감(목표 에이전트당 약 300토큰)이 확인되고, 신규 로컬 팩 4종(`spec` · `tdd-debug` · `collab-lead` · `recall`)이 매니페스트에 등록되며 기존 시험(`test_orca_adapter.py` · `test_packs.py` 등)이 통과한다. (완료)
3. **Step 1b**: `clew cost` 확장 · `clew mcp print` · 1E 메인 에이전트 지정 단위 시험이 통과하고, 에이전트 MCP 설정 파일 쓰기 0건 및 `pending/` 규칙 전용 제약이 유지된다. (완료)
4. **Phase 2 · Phase 3**: `clew vault search`/`reindex`, `verify-gate` 선택 훅, `clew mcp apply`, `CLEW_LANG=en`, macOS · Linux 크로스플랫폼(`install.sh`), `clew project` 격리 규칙의 구현 · 단위 시험 · Claude 독립 검토가 완료되고 `python tools/pre_commit.py --all`이 종료 코드 0으로 통과한다. (완료)
