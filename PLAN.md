# PLAN — clew VER2 재설계 계획 (2.3판 정본: 순수 Rust 종착, EGM 검토 2회 반영)

| 항목 | 값 |
|---|---|
| 상태 | **정본 (2.3판, 2026-12-23 사용자 승인 · 2026-12-29 `V8-01` 정본 `PLAN.md` 교체 완료).** 옛 Python 기반 v1 계획서는 `docs/archive/PLAN_v1.md`로 보관했다. **진행 현황 (2026-12-29)**: **V0(긴급 봉합) ~ V7(Python 런타임·구 도구 전수 삭제 및 `clew-ui` 도메인 통합 — `crates/` 16개 · `apps/` 2개 · `tools/` 2개 · `xtask` 1개, 31/31 네이티브 CLI, 9 훅 핸들러) 완료**, 현재 **V8(슬롯 설치 `V8-08` · 릴리스 묶음 `V8-04` · 설치기 `V8-05` · 정본 문서 `V8-01`~`V8-03`) 진행 중**(`V8-06` 공개본 분기 정리 · `V8-07` 전역 문서 정리는 별도 사용자 `결재:` 대기). 결정 정본은 `docs/결정_기록.md`("VER2" 절)이며 우선순위는 `docs/결정_기록.md` > 이 문서(`PLAN.md`) > 코드 · `ROADMAP.md` · `HANDOFF.md`다. 승인 뒤에 더한 보안 커버리지 표 결과에는 `(V0-23)`을, V0 spec 합의 반영 줄에는 `(V0 spec)`을 붙였다 |
| 작성 | 2026-12-22, Fable 총괄. 1판은 Carbon과 숙의해 썼다. 2판은 결정 D7을 반영해 총괄이 다시 썼다. 2.1판은 Carbon의 교차 반박(C3)을 총괄이 코드와 대조해 반영했다. 2.2판은 EGM 검토 1회의 지적과 결정 D13 ~ D16을 반영했다. 2.3판은 EGM 재검토의 실행 항목 43개와 결정 D17 ~ D20을 반영했다. 그 뒤 Carbon이 2.3판의 고친 줄을 대조했고(C4), 총괄이 재현한 지적을 2.3판에 반영했다 |
| 기준 커밋 | `abb7bf7` (`main`) |
| 근거 | `research/56_VER2/보고/` 아래 `F1` · `C1`(독립 점검), `F2` · `C2`(교차 반박), `X_숙의.md`(합의), `C3`(2판 교차 반박), `C4`(2.3판의 고친 줄 대조). `egm_review/2026-12-22_PLAN_v2/` 아래 EGM 검토 보고서 6개 (2.1판 대상). `egm_review/2026-12-22_PLAN_v2_r2/` 아래 EGM 재검토 보고서 6개 (2.2판 대상) |
| 1판과의 관계 | 숙의는 하이브리드(Python 제어면 + Rust 보안 엔진)로 합의했다. 그 뒤 사용자가 Rust 종착을 정했다 (9.2절 D7). 진단 · 보안 발견은 1판 그대로다. Rust 종착 설계는 1판의 숙의를 거치지 않았다. 대신 Carbon의 교차 반박(C3: 결함 13건, 누락 6건), EGM 검토 1회(지적 133건 → 실행 항목 36개), EGM 재검토 1회(지적 102건 → 실행 항목 43개)를 받아 고쳤다 |
| 다시 검토받지 않은 것 | 2.3판에서 고친 부분은 EGM 검토를 다시 받지 않았다. Carbon의 고친 줄 대조(C4) 1회만 거쳤다. 목록은 0장의 "2.2판과 달라진 것" 표와 부록 A에 있다. 2.2판까지의 내용은 `(총괄 판단)` 항목을 포함해 EGM 검토를 거쳤다. C4의 지적을 받아 고친 줄(`(C4 F-nn)` 표시)은 아무도 다시 대조하지 않았다. 승인 뒤에 더한 줄(`(V0-23)` 표시)은 아무도 검토하지 않았다. V0 spec(`(V0 spec)` 표시가 가리키는 문서)은 Carbon이 1회 대조했다 (C5). 그 지적을 받아 고친 줄은 아무도 다시 대조하지 않았다. 사용자가 이를 알고 합의했다. 합의 뒤에 이 문서로 옮긴 줄도 아무도 대조하지 않았다. 목록은 0장의 "승인 뒤에 달라진 것"에 있다 |
| 범위 | 계획만 다룬다. 이 문서를 쓰는 동안 저장소 코드는 고치지 않았다 |

표기 규칙
- `[확인]` Fable이 코드를 직접 읽었거나(E1) 명령을 직접 실행했다(E2). 읽은 것은 파일과 줄을, 실행한 것은 명령을 함께 적는다.
- `[1차 점검]` 독립 점검 보고서(`F1` · `C1`)에서 온 값이다. 이 문서에는 보고서 번호만 적었다. 파일과 줄은 그 보고서에 있다.
- `[Carbon 실측]` Carbon이 쟀고 Fable은 다시 재지 않았다.
- `[미확인]` 아무도 확인하지 않았다. 옆에 적은 작업에서 확인한다. 작업 번호가 없으면 그 단계의 spec에서 확인한다.
- `(총괄 판단)` 숙의 뒤에 총괄이 더한 결정이다. 숙의 합의가 아니다. `(총괄 판단: 2.3판)`은 2.3판에서 더한 것이다.
- `(사용자 결정 Dn)` 사용자가 정한 결정에서 온 항목이다 (9.2절).
- `(C3 D-nn)` · `(C3 M-nn)` Carbon의 교차 반박 항목이다. 총괄이 코드에서 재현한 것만 반영했다. 사용자 결정 `D1 ~ D20`(9.2절)과 다른 번호다.
- `(R2-B-nn)` · `(R2-M-nn)` · `(R2-N-nn)` EGM 재검토의 실행 항목 번호다. 2.3판에서 고친 자리에 적었다.
- `(C4 F-nn)` Carbon이 2.3판의 고친 줄을 대조해 낸 새 결함 번호다 (`research/56_VER2/보고/C4_carbon_2.3판_대조.md`). 총괄이 코드와 문서에서 재현한 것만 반영했다.
- `(V0-23)` 사용자 승인(2026-12-23) 뒤에 보안 커버리지 표의 결과로 더한 줄이다 (`research/56_VER2/보고/보안_커버리지.md`). 총괄 판단이다. 아무도 검토하지 않았다. 작업 번호 `V0-23`과 같은 글자다. 괄호 안에 혼자 있으면 이 표시다.
- `(V0 spec)` V0 spec(`research/56_VER2/spec/V0_spec.md`)에서 온 줄이다. Carbon이 1회 대조했다 (C5). 사용자가 2026-12-23에 합의했다. 이 문서에는 요지와 파일 칸만 적는다. 계약(입력 → 결과)은 spec에 있다. V0에서 두 문서가 다르면 spec이 앞선다. `(spec D-nn)`은 spec 9장의 번호다. spec이 승인된 2.3판과 다르게 정한 항목이다. 사용자 결정 `D1 ~ D20`과 다른 번호다.
- `F1 S1` · `C1 S3`의 `S`는 그 보고서의 보안 발견 번호다. 이 문서의 보안 번호는 `SEC-nn`이다 (5.3절).
- 코드 인용의 경로는 저장소 루트부터 적는다 (R2-M-21). 예: Python은 `clew/` 아래, 시험은 `tests/` 아래다. 예외는 본문 인용의 `.rs` 파일이다. `clew-sh`의 파일(`clew_guard.rs`, `shell/…`, `runner_win.rs`, `web.rs`, `main.rs`, `atomic_fs.rs`)은 `tools/clew-sh/src/`를 뺀 경로로 적은 자리가 있다. `clew-ui`의 파일(`scanner/…`, `toggler/…`, `fs_safe.rs`)은 `tools/clew-ui/src/`를 뺀 경로로 적은 자리가 있다. 6장 작업표의 파일 칸은 예외 없이 저장소 루트부터 적는다.
- 화살표: `A → B`는 "A가 B를 쓴다(import한다)" 또는 "A 다음에 B"다. 4.1절 도식의 `A ← B`도 "A가 B를 쓴다"다 (B가 A로 들어간다).
- 용어와 약어는 부록 B에 모았다.

같은 글자를 쓰는 번호

| 글자 | 이 문서의 뜻 | 헷갈리기 쉬운 것 |
|---|---|---|
| `P1 ~ P13` | 설계 원칙 (3장) | 제품 계층 `P0 ~ P4` (4.1절에서 한 번만 쓴다) |
| `D1 ~ D21` | 사용자 결정 (`docs/결정_기록.md` VER2-2; 9.2절 포인터) | `C3 D-nn` (Carbon이 찾은 결함) |
| `T0 ~ T4` · `TC` | 시험 층 (8장) | `T-A ~ T-E` (공격자, 5.1절) |
| `V0 ~ V8` | 이행 단계 (6장). `V4-09`는 V4의 9번 작업이다 | `v1` (`docs/archive/PLAN_v1.md`) |
| `G1 ~ G7` | 목표 (2.1절) | — |
| `R-nn` · `ADR-nn` · `SEC-nn` | 위험 (10장) · 설계 결정 (9.1절) · 보안 발견 (5.3절) | — |

---

## 0. 한눈에 보기

clew를 처음 보는 독자는 0.1절을 먼저 읽는다.

**결론: clew의 종착점은 Rust 한 언어다. 한 번에 다시 쓰지 않는다. 훅부터 명령 하나씩 옮기고, 흑상자 시험이 "동작이 같다"고 판정한 것만 Python에서 지운다.**

1. **종착 구조는 Cargo 워크스페이스 1개다.** 실행 파일 4개(`clew` CLI · `clew-hook` 훅 · `clew-sh` MCP 셸 · `clew-ui` GUI)가 같은 크레이트를 쓴다. 사용자 PC에 Python이 필요 없다.
2. **이관 중에는 `clew.exe`가 전면 진입점이다.** 옮긴 명령은 직접 처리하고 나머지는 Python에 넘긴다. 한 명령은 한 시점에 한 언어만 소유한다.
3. **유지보수는 컴파일러가 지킨다.** 계층은 크레이트 의존 그래프다. 순환은 빌드되지 않는다. 방향은 `layers.json`과 대조한다.
4. **보안은 "정책 1벌 + 판정 엔진 1벌"로 지킨다.** 훅과 CLI에는 네트워크 코드를 넣지 않는다. CLI · UI 경로에서 보호를 낮추는 변경은 OS 인증을 거친다.
5. **같은 사용자 권한의 한계를 인정한다.** 같은 OS 계정으로 도는 에이전트는 완전히 막을 수 없다. 막는 범위는 에이전트의 실수와 단발 오동작이다 (D13, 5.1절). 그 밖은 우회 비용을 높이고 흔적을 남겨 탐지한다.
6. **9단계로 간다.** 단계마다 일관된 상태로 끝나고 따로 되돌릴 수 있다. V3 끝과 V5 끝에 사용자가 계속 · 중간 출구 · 중단을 고르는 관문이 있다 (D14, 7.3절).

| 단계 | 이름 | 핵심 | 규모 | 위험 | 병렬 |
|---|---|---|---|---|---|
| V0 | 긴급 봉합 | 적색 시험 복구, 우회 경로 차단 | M | 낮음 | 2명 (Python / Rust) |
| V1 | 계약 · 보안 엔진 | 워크스페이스 골격, `clew-contracts`, `clew-security`, 말뭉치 | L | 중간 | 2명 (계약 확정 뒤) |
| V2 | 이관 준비 | 흑상자 시험 틀, 시계 주입, 파일 계약, 공급망 게이트 | M | 낮음 | 2명 |
| V3 | 훅 이관 | 모든 훅 이벤트를 `clew-hook.exe`로, 고정 진입점 | L | 중간 (실환경) | 2명 (기반 확정 뒤) |
| V4 | 커널 · 조회 명령 | `clew.exe` 전면 진입점, 조회 명령 10개(V4a 순수 조회 6, V4b 쓰기 겸용 4), 관측 개선(V4c) | L | 중간 | 2 ~ 3명 |
| V5 | 설치 · 승인 | 쓰기 커널, 명령 7개, 승인 등급제 | L | **높음** (설정 쓰기 · 실환경) | 직렬 (도우미만 병렬) |
| V6 | 나머지 도메인 | 명령 14개 (`evolve` · `packs` · `mcp` · `vault` 외) | L | 중간 | 3명 (도메인별) |
| V7 | Python 제거 · UI 통합 | `clew/` 삭제, UI가 크레이트를 직접 쓴다 | M | 중간 | 2명 |
| V8 | 문서 · 공개본 | 정본 교체, 슬롯 설치(D19), 배포 방식 교체, 분기 정리 | M | 중간 (설치 교체). 공개는 결재 | 직렬 |

#### 1판과 달라진 것

| 항목 | 1판 (하이브리드) | 2판 (Rust 종착) |
|---|---|---|
| 종착 언어 | Python 제어면 + Rust 엔진 | Rust 한 언어 |
| Python 코드 | 4개 층으로 재배치한다 (`git mv`) | 구조를 동결한다. 옮긴 만큼 지운다 |
| 역방향 간선 · 순환 4건 (역방향은 1판 집계 7건, 지금 집계 9건. 4.3절) | Python에서 푼다 | 풀지 않는다. 늘지 않게만 막는다. 해소법은 크레이트 배치에 쓴다 |
| 보안 엔진 구현 | Rust 주 구현 + Python 대체 구현 | Rust 1벌 |
| 훅 | `PreToolUse`만 네이티브 | 모든 이벤트가 네이티브 |
| 동등성 증명 | 기존 시험 933개가 수정 없이 통과 | 언어 중립 흑상자 사례 |
| 승인 재설계 (SEC-03) | V3a | V5. 무인 경로 8개 가운데 ① ~ ⑦은 V0에서 먼저 막는다 (D11 · D17 · D18). 경로마다 막는 작업은 5.3절 SEC-03에 적었다. ⑧(`uninstall --yes`)은 V5의 등급제가 닫는다 |
| 단계 수 | 7 | 9 |

#### 2.1판과 달라진 것 (2.2판)

| 항목 | 2.1판 | 2.2판 |
|---|---|---|
| 위협 모델 | 막는 범위를 적지 않았다 | 에이전트의 실수와 단발 오동작까지 막는다 (D13, 5.1절). 1회 허용 표식은 마찰 수단이다 |
| 승인 범위 | V0 ~ V8 전부 | 전부 유지한다. V3 끝과 V5 끝에 관문 A · B를 둔다 (D14, 7.3절) |
| `PreToolUse` 가드 | V3에 기본 포함 | V3은 `warn` + 기록, V5는 `deny` (D15, 5.5절) |
| 크레이트 수 | 상한 16개 | 16개로 확정한다 (D16) |
| 훅 경계 | 직접 의존만 검사 | 링크 폐포를 검사한다. 모듈 4개의 자리를 옮겼다 (ADR-31, 4.1절) |
| 흑상자 합격선 | 사례 100% | 사례 100% + 줄 적중률 80% + 시험 ↔ 사례 매핑 (ADR-32) |
| 성능 측정 | 3회 평균 | 30회 이상의 웜 중앙값. p95를 함께 적는다 (8장) |

#### 2.2판과 달라진 것 (2.3판)

EGM 재검토의 실행 항목 43개(🔴 5 · 🟡 27 · 🟢 11)를 모두 본문에 넣었다 (D20). 큰 변경만 적는다. 항목별 자리는 부록 A의 대조표에 있다.

| 항목 | 2.2판 | 2.3판 |
|---|---|---|
| 반영 길목의 사람 확인 (V0-18) | `profile/`의 HEAD와 표식 파일을 비교한다. 커밋 길목 4곳이 표식을 옮긴다 | 표식이 없다. 바뀔 것(`plan()`)이 있는데 사람 확인이 없으면 `sync_all()`이 거부한다 (D17, 4.8절) |
| SEC-03 ⑥ · ⑦ | V5에서 닫는다 (V5-15 · V5-14) | V0에서 닫는다 (V0-26 · V0-27, D18). V5-15는 없앴다 |
| 무인 경로의 수 | 7개 | 8개. `uninstall --yes`를 더했다. `confirm(` 호출 9곳을 등급 표에 대응시켰다 (4.8절) |
| 슬롯 설치 | V5 (V5-07) | V8 (V8-08, D19). V5 ~ V7은 V3-06 방식의 고정 진입점 설치와 개발 트리 위임을 유지한다 |
| Python 도달성 검사 | `xtask py-reach` | `tools/verify.py`의 AST 검사 2개다 (V2-08). `xtask py-reach`는 없앴다 |
| `guard.py` 삭제 | V6-08 | V7-02. 개발 도구(`tools/pre_commit.py`)를 V7-03에서 먼저 옮긴다 |
| `clew-sh`의 원자 쓰기 | `clew-kernel::atomic`으로 옮기고 옛 구현을 지운다 | `clew-sh`는 자기 `atomic_fs.rs`를 유지한다. "두 벌 금지"의 예외다 (ADR-31, 4.10절) |
| 판정과 모드 | 여러 절에 나눠 적었다 | 모드 × 판정 표 하나로 모았다 (5.5절) |
| 훅 오류 정책 | "훅 안의 오류"를 `deny`에서 모두 차단한다 | `safety` 핸들러의 오류만 차단한다. 핸들러마다 `closed` · `open`을 선언한다 (4.6절) |
| 관문 A의 오탐률 | 정의가 없다 | 기록 파일 · 정의 · 판정 방법을 적었다 (5.5절, 7.3절) |
| `runtime.json` | "쓰는 곳은 설치 경로뿐이다" | 지금의 키 4개와 새 키 3개를 키마다 쓰는 곳과 함께 적었다. 개발 트리 루트 키를 더했다 (4.7절) |
| 전문 검색의 SQLite | 묶어 넣기로 확정 | V6의 첫 작업(V6-09)에서 잰 뒤 정한다 (4.13절) |
| `V5-12` | 울타리 차단 + 표식 + `deny` 전환 | 둘로 나눴다. `deny` 전환은 V5-16이다 |
| `safety_gate_mode`를 바꾸는 길 | 적지 않았다. 그런 명령이 지금 없다 | V5-17이 CLI 경로를 만든다. 내림과 `off`는 등급 2다 (5.5절) |
| V7의 순서 | 번호 순서 | V7-01 → V7-03 → V7-02. 개발 도구를 먼저 옮긴 뒤에 Python을 지운다 |

2.3판을 쓴 뒤 Carbon이 고친 줄을 대조했다 (C4). 새 결함 8건 · 결정과의 모순 2건 · 틀린 인용 5건이 나왔고 모두 고쳤다. 고친 자리에는 `(C4 F-nn)`을 붙였다. 목록은 부록 A의 "C4를 받아 고쳤고 다시 대조받지 않음" 행에 있다. 큰 것은 넷이다.

- `init`은 반영이 거부돼도 훅과 선택 기능 파일의 설치를 끝낸다 (V0-18, C4 F-01).
- 사람이 확인한 `doctor --fix`는 그 확인을 반영에 넘긴다 (V0-18, C4 F-04).
- V5를 들일 때 감사 기록에 초기 기준선을 1번 적는다 (4.8절, C4 F-02).
- `cargo xtask install --dev`의 승인은 `clew-consent`의 함수가 만든다 (4.7절, C4 F-07).

#### 승인 뒤에 달라진 것 (V0-23)

사용자가 2.3판을 승인한 뒤(2026-12-23)에 총괄이 보안 커버리지 표를 만들었다 (V0-23, `research/56_VER2/보고/보안_커버리지.md`). 그 결과로 아래를 더했다. 모두 총괄 판단이다. 아무도 검토하지 않았다. 사용자가 뒤집을 수 있다.

| 항목 | 승인된 2.3판 | 지금 |
|---|---|---|
| 보안 발견 | SEC-01 ~ SEC-24 | SEC-25를 더했다. Python 코어가 `git`을 이름만으로 부른다 (5.3절) |
| V0의 작업 | V0-01 ~ V0-27 | V0-28을 더했다. **V0의 범위가 작업 1개만큼 넓어졌다** (6장 V0) |
| SEC-17을 앞 단계로 당기는 안 | 보류. 커버리지 표 뒤에 판단한다 | 당기지 않는다. V7에 둔다 (5.3절) |
| 잔여 위험 | — | 행 2개를 더했다. 에이전트의 내장 파일 도구, `clew-sh` 밖의 MCP 서버와 웹 도구 (5.6절) |
| V0 spec에서 확정할 것 | 8개 | 4개를 더했다 (12장 5번) |
| V0의 `clew-sh` 작업 | 범위를 커버리지 표로 확정한다 | 10개 그대로다 (12장 4번) |

#### 승인 뒤에 달라진 것 (V0 spec)

총괄이 V0 spec을 썼다 (12장 5번, `research/56_VER2/spec/V0_spec.md`, 2026-12-23). Carbon이 1회 대조했다 (C5). 총괄이 재현한 지적을 spec에 반영했다 (spec 부록 B). 사용자가 같은 날 합의했다. 그 뒤 총괄이 다른 점 32개를 6장 V0의 작업표와 파일 칸에 옮겼다. 옮긴 줄에는 `(V0 spec)` 또는 `(spec D-nn)`을 붙였다.

| 항목 | 승인된 2.3판 | 지금 |
|---|---|---|
| spec에 맡긴 항목 | 12개 (12장 5번) | spec 6장에 결과가 있다. 남은 [미확인] 6개는 spec 10장에 있다. 구현, CI, 실환경에서 닫힌다 |
| 2.3판과 다른 점 | — | 32개다 (spec 9장 D-01 ~ D-32). 6장 V0에 옮겼다. **V0에서 고치는 파일이 늘었다** |
| V0-28의 범위 | — | `clew.cmd` shim에 1줄을 더한다 (사용자 결정 D21, spec D-28). D21은 `docs/결정_기록.md`의 VER2-2에 있다 |
| V0-14의 범위 | 전체 시간을 먼저 잰다. 길면 가드 시험만 넣는다 | 전체 시험을 넣는다. 전체가 3.8 ~ 6.2초다 (12장 6번) |
| V0-08의 TS 시험 | 이 PC에서 통과하는지 [미확인] | 두 명령이 통과한다 [확인] (E2, spec 부록 A의 실험 C) |

### 0.1 제품 정의와 현재 구조

clew를 처음 보는 독자를 위한 절이다. 뒤의 장은 이 절의 낱말을 설명 없이 쓴다.

#### clew가 하는 일

clew(옛 이름 wisp)는 Claude Code · Codex · Antigravity의 전역 지시문 · 훅 · 스킬을 한 곳에서 관리하는 하네스다 [확인] `pyproject.toml:8`. 네 가지 일을 한다.

1. **규칙 반영**: 규칙의 정본은 `~/.clew/profile/`(git 저장소)이다. clew가 이것을 세 에이전트의 전역 파일에 반영한다. 파일 안의 관리 구간만 고친다 (`sync`).
2. **훅**: 에이전트의 훅에서 신호를 모으고 알림과 가드를 돌린다.
3. **규칙 진화**: 신호에서 규칙 제안을 만든다. 사람이 승인한 것만 `profile/`에 커밋한다 (`evolve` → `pending` → `approve`).
4. **관리와 관측**: 스킬 팩 · 모드 · MCP 등록을 관리한다. 매 턴의 고정 토큰 비용을 보여 준다.

#### 핵심 낱말

| 낱말 | 뜻 |
|---|---|
| 신호 | 훅이 턴 시작과 턴 끝에 적는 기록 1줄이다. 자리는 `signals.<agent>.jsonl`이다 [확인] `clew/core/paths.py:101-102`, `clew/core/signal_store.py:1` |
| 제안 | 규칙을 바꾸자는 안 1건이다. `evolve`가 최근 14일의 신호에서 만든다. LLM을 부르지 않는다 [확인] `clew/core/evolve.py:141` |
| 대기열 | 사람의 처리를 기다리는 제안의 목록이다. 자리는 `~/.clew/pending/`이고 제안 1건이 파일 1개다 [확인] `clew/core/pending.py:1`. 사람이 `approve` · `edit` · `reject` · `later`로 처리한다 |
| 관리 구간 | 전역 파일 안에서 clew가 고치는 구간이다. 시작 · 끝 표시 사이만 바꾼다 |
| 반영 | `profile/`의 규칙을 에이전트의 전역 파일에 쓰는 일이다 (`sync`). 반영 길목은 그 일을 하는 함수 `sync_all()`이다 |
| 사용자 선택 질문 | 총괄이 사용자에게 선택지를 내고 답을 받는 질문이다. 이 문서의 결정 D1 ~ D20은 모두 이 방법으로 받았다 |

이 계획이 새로 만드는 "표식"은 1회 허용 표식 하나뿐이다. 비슷한 것 2개와 구별한다.

| 이름 | 무엇인가 | 파일 | 생기는 단계 |
|---|---|---|---|
| 1회 허용 표식 | 사람이 확인한 차단 1건을 1회 통과시키는 파일이다 (4.8절) | `~/.clew/` 아래. 이름은 V2-03에서 정한다 | V5-12 |
| 감사 기록 | 등급 2 승인과 clew의 `profile/` 커밋을 적는 줄 단위 기록이다. 표식이 아니다 (4.8절) | `~/.clew/` 아래. 이름은 V2-03에서 정한다 | V5-09 |
| 관리 구간 표시 | 전역 파일 안의 시작 · 끝 주석이다. 지금 있는 것이다 | 에이전트의 전역 파일 | — |

2.2판의 "반영 표식" · "V0-18 표식" · "마지막 확인 표식" · "커밋 표식"은 없앴다 (D17).

#### 현재 구성

| 부분 | 언어 | 크기 | 하는 일 |
|---|---|---|---|
| `clew/` 코어 | Python (표준 라이브러리만) | 13,483줄. 시험 933개 | 명령 31개와 훅 |
| `tools/clew-sh` | Rust | 73,125줄. 시험 307개 | Windows 전용 MCP 셸 서버다. 에이전트가 셸 명령 · 검색 · `fetch`를 이 서버로 실행한다. 비밀 읽기 가드가 들어 있다 |
| `tools/clew-ui` | Rust + WebView2 | — | 제어판 GUI다. 아래 목록을 본다 |
| `packs/agent-guard`, `packs/claude-plugins/clew-band` | TS | — | 비밀 규칙(`secret-rules.ts`)을 가진 가드 2개다. 파일은 `packs/agent-guard/src/secret-rules.ts`와 `packs/claude-plugins/clew-band/hooks/secret-rules.ts`다. 두 가드에는 파일 훼손 명령 규칙(`edit-rules.ts`)과 `clew-sh.ts`도 있다. 셋 다 정본 + 바이트 사본이다 [확인] `tests/test_guard_rules_copy.py:16-18`. V1-06이 생성물로 바꾸는 것은 `secret-rules.ts`뿐이다. 나머지 둘의 처리는 V1 spec에서 정한다 `(총괄 판단: 2.3판)` |

`clew-ui`가 하는 일은 3개다.

- 세 에이전트의 훅 · MCP · 플러그인 · 스킬과 clew의 상태(모드 · 제안)를 보여 준다 [확인] `tools/clew-ui/src/scanner/`.
- 항목을 켜고 끄는 일(토글)은 자체 편집기로 한다 [확인] `tools/clew-ui/src/toggler/`.
- 그 밖의 변경은 `clew` CLI를 실행해서 한다.

#### 에이전트와 Orca 프로필

- 에이전트는 3개다. 코드의 이름은 `claude` · `codex` · `antigravity`다. 각자의 설정 폴더에 전역 파일 · 훅 설정 · 스킬 폴더가 있다.
- Orca는 에이전트 세션을 띄우는 데스크톱 앱이다. Claude 세션용 프로필 홈을 따로 둔다 [확인] `clew/core/paths.py:11, 136`. 그 홈에도 훅 설정이 있다. 지금 `init`은 기본 홈만 갱신한다 (1.2절).

#### 명령 31개

[확인] `clew/__main__.py:6-10`. 이 계획의 이관 묶음으로 나눈다. 명령별 설명 표는 이 문서에 두지 않는다. 명령이 속한 도메인과 의존 모듈은 4.3절의 명령별 표에 있다.

| 묶음 | 명령 | 성격 |
|---|---|---|
| V4a (6개) | `status` `cost` `report` `rules` `skill` `title` | 읽기만 한다 |
| V4b (4개) | `doctor` `weekly` `pending` `probe` | 조회가 주다. 일부가 쓴다 |
| V5 (7개) | `init` `sync` `uninstall` `update` `mode` `lens` `privacy` | 설치 · 반영 · 설정 쓰기 |
| V6 (14개) | `approve` `edit` `reject` `later` `rollback` `evolve` `packs` `mcp` `vault` `profile` `project` `proof` `relay` `shield` | 승인 대기열과 나머지 도메인 |

#### 훅 핸들러 9개

[확인] `clew/core/adapters.py:10-14, 35-47`, `clew/core/hook.py:94-110, 146-149`

| 핸들러 | 이벤트 | 하는 일 |
|---|---|---|
| `signal` | 턴 시작 · 턴 끝 | 신호를 `signals.<agent>.jsonl`에 적는다 |
| `notice` | 턴 시작 | 대기 제안을 1줄로 알린다 |
| `token_gate` | `PreToolUse` | 토큰을 낭비하는 도구 호출을 막는다 |
| `safety` | `PreToolUse` | 파괴 명령과 비밀 읽기를 경고하거나 막는다. `token_gate`와 한 프로세스에서 돈다 |
| `session_length` | `UserPromptSubmit` | 대화 기록이 커지면 1줄로 알린다 |
| `verify_gate` | Claude `Stop` | 고친 `.py` 파일의 구문을 검사한다 |
| `reply_guard` | Claude `Stop` | 답이 영어 위주면 한국어로 다시 쓰게 한다 |
| `compact_handoff` | Claude `SessionStart` (`compact`) | 압축 직후 인계 문서를 넣는다 |
| `project_rules` | Claude `SessionStart` | 프로젝트별 규칙을 넣는다 |

- `signal`과 `notice`는 기본 훅이다. 나머지는 선택 기능(`profile.json`의 `extras`)이다.
- 턴 시작 이벤트의 이름은 에이전트마다 다르다. Claude · Codex는 `UserPromptSubmit`, Antigravity는 `PreInvocation`이다.
- 훅 프로세스의 수는 등록 수와 같다. 지금은 핸들러 묶음마다 프로세스가 따로 뜬다. Claude의 도구 5회 턴을 등록 표로 세면 아래와 같다 [확인] `clew/core/adapters.py:10-14, 35-47`.

| 이벤트 | 등록 | 프로세스 |
|---|---|---|
| `UserPromptSubmit` | `turn_start`(`signal` + `notice`) 1, `session_length` 1 | 2 |
| `PreToolUse` | `token_gate`(+ `safety`) 1. 도구 호출마다 돈다 | 5 |
| `Stop` | `turn_end`(`signal`) 1, `reply_guard` 1, `verify_gate` 1 | 최대 3 |

선택 훅을 모두 켜면 10회다. 1.2절의 9회는 [Carbon 실측]이다. 이 PC에 켜진 선택 훅은 `token-gate` 3개 · `session-length` 2개 · `verify-gate` · `project-rules`다. `reply-guard`와 `compact-handoff`는 꺼져 있다 [확인] `~/.clew/profile/profile.json`의 `extras` (C4 F-08). 등록 표로 세면 Claude의 도구 5회 턴은 9회다 (`UserPromptSubmit` 2 + `PreToolUse` 5 + `Stop` 2) [확인] `clew/core/adapters.py:10-14, 36-46`. Carbon의 실측과 같다. 실제 설정 파일의 엔트리 수는 V2-07에서 다시 센다.

#### 이 문서를 쓴 절차의 낱말

| 낱말 | 뜻 |
|---|---|
| Fable · Carbon | Fable은 총괄 세션이다. Carbon은 독립 점검과 반박을 맡은 워커 세션이다 |
| 독립 점검 (`F1` · `C1`) | 두 세션이 파트를 나누지 않고 각자 전 범위를 점검한 보고서다 |
| 교차 반박 (`F2` · `C2` · `C3`) | 상대의 보고서나 초안을 코드와 대조해 반박한 보고서다 |
| 숙의 (`X_숙의.md`) | 두 점검과 반박을 합쳐 합의한 기록이다 |
| EGM 검토 | 여러 관점의 검토자가 설계 문서를 읽고 지적을 내는 절차다. 1차의 결과는 `egm_review/2026-12-22_PLAN_v2/`에, 재검토의 결과는 `egm_review/2026-12-22_PLAN_v2_r2/`에 있다 |
| 실행 항목 | 검토 지적을 합치고 걸러서 만든 수정 단위다. 1차는 36개, 재검토는 43개다 |

---

## 1. 진단 요약

### 1.1 유지할 것

| 유지 항목 | 근거 |
|---|---|
| 시험이 933개다 | [확인] `py -3 tools/verify.py` 실행 |
| 팩 설치는 https · 40자 commit SHA · 파일 해시를 고정한다 | [확인] `clew/core/packs.py:91-110, 241-253` |
| 훅은 상주 프로세스를 두지 않는다 | [확인] v1 원칙, `tools/verify.py:20-48` |
| `clew-ui`의 웹뷰는 앱 URL 밖 이동을 막는다. `innerHTML`이 0건이고 네트워크 크레이트가 없다 | [확인] `tools/clew-ui/src/ui/mod.rs:52-58`, `tools/clew-ui/Cargo.toml:14` |
| 관리 구간 밖 바이트를 건드리지 않는다 | [확인] `clew/core/region.py`, `clew/core/settings_edit.py` |
| git 실행 환경을 정리한다 (`GIT_*` 제거, 프롬프트 끔) | [확인] `clew/core/profile_repo.py:39-45` |
| 릴리스 틀이 있다 (3개 OS 빌드 + SHA-256 파일) | [확인] `.github/workflows/release.yml:23-64` |
| 흑상자 형태의 시험이 이미 있다 (자식 프로세스로 훅 · CLI를 실행하는 시험 파일 25개) | [확인] `rg -l subprocess tests/` |

### 1.2 고칠 것 (기준선)

| 영역 | 문제 | 현재 값 | 출처 |
|---|---|---|---|
| 시험 | T1이 적색이다. `test_evolve`가 CLI를 거쳐 벽시계에 묶인다. `now` 인자는 있으나 CLI가 넘기지 않는다 | 2026-12-18부터 1건 실패 | [확인] `tests/test_evolve.py:193-213`, `clew/commands/evolve.py:45-49`, `clew/core/evolve.py:140` |
| 구조 | 계층이 폴더 2개(`clew/core/` 60개 평면 + `clew/commands/`)뿐이다 | import 순환 4건 | [1차 점검] `F1` (AST 그래프) |
| 구조 | 허브 모듈에 의존이 몰린다 | fan-in `paths` 43, `atomic` 31, `profile_repo` 28 | [1차 점검] `F1` |
| 구조 | 에이전트 분기가 흩어져 있다 | 14곳, 8개 파일 | [1차 점검] `F1` |
| 구조 | 같은 일을 언어마다 따로 구현했다 | 가드 5벌: Python 2(`guard` · `safety_policy`) + Rust 1(`clew_guard.rs`) + TS 2. 스캐너: Python + Rust. 설정 편집기: Python `settings_edit` + Rust `toggler` | [확인] `clew/core/guard.py`, `clew/core/safety_policy.py`, `tools/clew-sh/src/clew_guard.rs`, `secret-rules.ts` 2개 (0.1절), `clew/core/settings_edit.py`, `tools/clew-ui/src/toggler/` |
| 구조 | `mode`와 `lens`의 상태 모델이 다르다 | `lens`는 `.clew-disabled-skills`로 폴더를 옮긴다 | [확인] `clew/commands/lens.py:92-96` |
| 구조 | Phase 3 기능 2개가 어디에도 연결되지 않았다 | `scan_events`, `rank_lesson_hits` | [확인] `rg -n "scan_events\|rank_lesson_hits" clew -g "*.py"` (정의 2줄만 나온다) |
| 성능 | 도구 호출마다 Python을 새로 띄운다 | `PreToolUse` 51ms, `cmd /c` 래핑 69ms | 빈 동작 43 ~ 57ms는 [1차 점검] `F1`, 나머지는 [Carbon 실측] |
| 성능 | 턴당 훅 프로세스가 많다 | Claude 도구 5회 기준 clew만 9회. 핸들러마다 프로세스가 따로 뜬다 (4.6절) | [Carbon 실측] |
| 성능 | CLI 기동이 느리다 | `clew.cmd status` 349ms, `doctor` 761ms | [Carbon 실측] |
| 성능 | 규칙을 읽을 때 git을 규칙 수만큼 부른다 | `ls-tree` 1회 + 규칙마다 `show` | [확인] `clew/core/rules.py:36, 43-45` |
| 토큰 | `clew cost`가 실제 입력의 일부만 잰다 | 첫 턴 약 41,170 tok 중 약 3.4% | [1차 점검] `F1` (세션 기록의 첫 `usage`) |
| 토큰 | 링크로 걸린 스킬이 집계에서 빠진다 | `is_link`면 `None` | [확인] `clew/core/cost.py:87-91` |
| 운영 | 설치된 훅이 개발 트리를 직접 실행한다 | 훅 · MCP · shim 모두 `D:\02_Work\wisp` | [1차 점검] `F1` (에이전트 설정 파일의 훅 명령) |
| 운영 | 사용자 PC에 Python 3.11 이상이 있어야 한다 | 훅 · CLI · 확인 창(`tkinter`)이 모두 Python이다 | [확인] `.github/workflows/ci.yml`, `clew/commands/confirm_window.py:27` |
| 운영 | Orca 프로필 3곳의 훅이 따로 논다 | `init`이 기본 홈만 갱신한다 | [확인] `clew doctor` 실행 |
| 운영 | 공개본과 개발본이 갈라져 있다 | 로컬 187개 앞섬, 26개 뒤짐 | [1차 점검] `F1` (`git rev-list`) |
| 운영 | 공급망 검사가 없다 | 워크플로에 `audit` · `deny` · `--locked` 0건. `clew-sh`는 CI 대상이 아니다 | [확인] `.github/workflows/` |
| 보안 | 5장 참조 | 상 8건, 중 12건, 하 4건 | 5.3절 |

### 1.3 Rust 종착의 근거와 비용

| 근거 | 값 | 출처 |
|---|---|---|
| Rust 도구 체인과 자산이 이미 있다 | 저장소 줄 수의 약 85%가 Rust다. 대부분은 `clew-sh`(73,125줄)다. 이관할 코어 13,483줄은 전부 Python이다. 이 값은 Rust의 빌드 · 시험 · 릴리스 틀이 이미 돈다는 근거다. 이관이 싸다는 근거가 아니다 | [Carbon 실측] `C1:100` |
| 훅 지연의 대부분이 인터프리터 기동이다 | Python 빈 동작 43 ~ 57ms, 네이티브 기동 12ms | 빈 동작은 [1차 점검] `F1`, 네이티브 기동은 [Carbon 실측] |
| 중복 구현 3쌍이 언어 경계에서 생겼다 | 가드 · 스캐너 · 설정 편집기 | 1.2절의 "구조" 행 |
| Python 런타임이 공격면이다 | `PYTHONPATH` · `.pth` · `py` 이름 탐색 | 5.3절 SEC-02 · SEC-08 |
| 도구가 이 PC에 있다 | `cargo 1.100.1`, `rustc 1.100.1` | [확인] `cargo --version`, `rustc --version` |

비용도 적는다.

- Python 13,483줄을 다시 쓴다. 시험 933개는 옮겨지지 않는다. 다른 안전망으로 바꿔야 한다 (8장).
- 이관하는 동안 두 언어가 같은 파일을 읽고 쓴다 (4.12절의 이중 커널 규칙).
- 배포 방식이 바뀐다. `pipx install`과 `install.cmd`가 릴리스 묶음으로 바뀐다 (V8).
- 3개 OS의 실행 파일이 필수가 된다. 지금은 GUI만 선택 사항으로 빌드한다.
- 표준 라이브러리가 주던 기능을 대체해야 한다: 확인 창(`tkinter`), 전문 검색(`sqlite3` FTS5 trigram), TOML 읽기, `.py` 구문 검사와 AST(`py_compile` · `ast`), 전후방 탐색을 쓰는 정규식(`re`). 대체 방법은 4.13절에 모았다.

1판은 "중복의 원인은 언어가 아니라 정본 부재"라고 적었다. 절반만 맞다. 정책 **데이터**의 중복은 정본으로 풀린다 (V1). 판정 **구현**의 중복은 언어가 하나여야 풀린다.

---

## 2. 목표 · 비목표 · 성공 지표

### 2.1 목표

| ID | 목표 | 한 줄 정의 |
|---|---|---|
| G1 | 유지보수 | 의존 방향을 사람의 관례가 아닌 컴파일러와 기계 검사로 지킨다 |
| G2 | 보안 | 모든 실행 면이 같은 정책 파일과 같은 판정 엔진을 쓴다. CLI · UI 경로에서는 보호를 낮추는 변경을 사람만 한다. 설정 파일을 직접 고치는 경로는 막지 못한다. 탐지한다 (5.6절) |
| G3 | 병목 해소 | 도구 호출마다 드는 훅 지연을 줄인다. 이벤트당 프로세스는 1개다 |
| G4 | 운영 안전 | 개발 중인 코드가 실사용 훅에 섞이지 않는다 (V3). 공개 설치본은 버전이 고정된다 (V8, D19) |
| G5 | 측정의 진실 | 실제 토큰 사용량을 기준으로 재고, clew가 줄일 수 있는 몫을 가른다 |
| G6 | 기능 생존 | 진입점에서 닿지 않는 코드가 늘면 T0가 실패한다. Python은 `tools/verify.py`의 도달성 검사가 본다 (V2-08). Rust는 `cargo clippy -- -D warnings`가 본다 (V1-01). 두 검사가 도는 층은 8장에 적었다 |
| G7 | 언어 통일 | 제품 런타임은 Rust 한 언어다. 사용자 PC에 Python이 없어도 clew가 돈다 |

### 2.2 비목표

- 한 번에 다시 쓰지 않는다. 명령 단위로 옮긴다.
- 이관 커밋에 기능 변경을 넣지 않는다. 의도한 변경은 다른 커밋으로 하고 사례에 표시한다.
- Python 코드를 폴더 이동 · 분할 · 순환 해소로 다듬지 않는다. 곧 지울 코드다.
- Rust와 Python을 한 프로세스에 묶지 않는다 (PyO3 같은 FFI 금지).
- 팩 스크립트(`packs/*/`의 Python)와 TS 플러그인은 옮기지 않는다. 에이전트가 실행하는 콘텐츠다. 그 팩을 쓰는 사용자만 Python이 필요하다.
- `clew-sh`를 다른 OS로 넓히지 않는다. Windows 전용을 유지한다. 그래서 POSIX의 빌드와 시험은 `clew-sh`를 뺀다 (8장 T1).
- 코드 서명(Authenticode · 공증)은 이 계획의 범위 밖이다. 위험으로 등록한다 (R-17).
- `~/.clew/profile/`을 git에서 다른 저장 방식으로 바꾸지 않는다.
- 새 에이전트를 추가하지 않는다. 상주 프로세스를 두지 않는다.
- 사용자 전역 규칙의 **내용**은 바꾸지 않는다. 구조만 다룬다.
- VER2 완료 전에는 공개 릴리스를 하지 않는다.

### 2.3 성공 지표

| 지표 | 현재 | 목표 | 재는 방법 | 단계 |
|---|---|---|---|---|
| `verify.py` T1 | 적색 1건 | 녹색 | `py -3 tools/verify.py` | V0 |
| 우회 회귀 시험 | 없음 | 14종 통과 | T1 · T2 | V0 |
| Rust 엔진의 말뭉치 판정 일치 | 재지 않음 | 100% | `safety_corpus.json` | V1 |
| 크레이트 계층 위반 | 규칙 없음 | 0건 | `xtask layers` | V1부터 |
| `clew` · `clew-hook`의 네트워크 의존 | — | 0개 | `xtask layers` (실행 파일별 금지 의존) | V1부터 |
| 공급망 게이트 | 없음 | `deny` · `audit` · `--locked` 녹색 | CI · T0 | V2 |
| `PreToolUse` 훅 1회 | 51ms / 69ms | 웜 중앙값 15ms 미만. p95를 함께 적는다 | 훅 프로세스를 30회 이상 잰다 (8장) | V1 측정, V3 적용 |
| 훅 경로의 Python 기동 (Claude 도구 5회 턴) | 9회 | 0회. `verify_gate`의 `.py` 검사만 예외다 (D10, 4.13절) | 설정의 훅 명령 | V3 |
| Claude 턴당 clew 훅 프로세스 (도구 5회) | 9회 | 7회 (`UserPromptSubmit` 1 + `Stop` 1 + `PreToolUse` 5. 4.6절) | 설정의 훅 수 | V3 |
| Rust가 소유한 명령 | 0 / 31 | 6 (V4a) → 10 (V4b) → 17 (V5) → 31 (V6) | `commands.json` | V4 ~ V6 |
| 흑상자 사례 통과 | 사례 없음 | 옮긴 명령 · 이벤트 100% | `xtask conformance` | V3 ~ V6 |
| `clew status` 1회 | 349ms | 웜 중앙값 50ms 미만 `(총괄 판단)` | 명령 프로세스를 30회 이상 잰다 (8장) | V4a |
| `clew cost`의 링크 스킬 누락 | 있음 | 0건 | `cost --detail` | V4 |
| 개발 트리를 직접 실행하는 설치 | 예 | 아니오 (개발 직결 제외) | `clew doctor` | V3 (훅 · MCP), V8 (CLI. D19) |
| 무인으로 보호를 낮추는 경로 | 8개 (5.3절 SEC-03) | 0개. 대상은 SEC-03의 8개 경로와 4.8절 등급 2의 모든 변경이다 | 경로마다 무인 실행이 거부되는지 시험한다 (8장) | V0 (① ~ ⑦), V5 (⑧과 등급 2 전부) |
| 진입점에서 닿지 않는 코드 | Phase 3 기능 2개가 미연결이다 (1.2절) | 0건 | Python은 `tools/verify.py`의 도달성 검사다. Rust는 `cargo clippy -- -D warnings`다 | V4 (D5) ~ V6 |
| 제품 런타임의 Python 줄 수 | 13,483 | 0 | `rg --files -g "*.py"` (팩 제외) | V7 |
| 새 크레이트의 `unsafe` | — | `clew-platform`에만 | `#![forbid(unsafe_code)]`. T0가 검사한다 (4.1절 규칙 5) | V1부터. `clew-platform` 예외는 V2부터 |
| UI와 CLI의 집계 일치 | 어긋남 | 두 출력의 같은 항목이 같은 값이다 | `clew-ui --scan-json`과 `clew status --json`을 같은 임시 HOME에서 비교하는 사례 (V7-04) | V7 |
| 정본 문서 어긋남 | 있음 | 0건 | `xtask pre-commit --all`. 대조할 값은 버전 · 명령 수 · 훅 핸들러 수 · 크레이트 수다. 목록은 V7-03의 spec에서 확정한다 [미확인: 지금의 `tools/pre_commit.py`가 무엇을 대조하는지 다시 읽지 않았다] | V8 |

---

## 3. 설계 원칙

| # | 원칙 | 뜻 |
|---|---|---|
| P1 | 정본은 1개 | 같은 사실을 두 곳에 쓰지 않는다. 다른 곳은 정본에서 생성하거나 정본을 읽는다 |
| P2 | 아래로만 의존 | 위 크레이트가 아래 크레이트를 쓴다. 반대는 빌드되지 않는다 |
| P3 | 언어 경계는 프로세스 경계 | Rust와 Python은 서로의 코드를 부르지 않는다. 파일 계약과 프로세스 실행으로만 만난다. 한 명령은 한 시점에 한 언어만 소유한다 |
| P4 | 가드는 닫히고, 편의 훅은 열린다 | 가드는 크기 초과 · 해석 실패 · 자기 오류를 위험 판정과 같게 다룬다. 통과시키지 않는다. 그 결과가 경고인지 차단인지는 단계의 기본 모드를 따른다 (5.5절). 가드는 `safety` 핸들러와 셸 도구의 입력 해석이다. 알림 같은 편의 훅은 실패해도 작업을 막지 않되 반드시 기록한다. 핸들러마다의 구분은 4.6절의 표에 있다 |
| P5 | 상주 프로세스 0개 | 훅은 한 번 뜨고 끝난다 |
| P6 | 실행은 버전 고정 | 개발 직결은 사람이 명시해 켠다. `doctor`가 항상 경고한다 |
| P7 | 보호 약화는 사람만 | CLI · UI 경로에서는 무인 플래그로 보호를 낮출 수 없다. 강화와 무변경은 자유다. 설정 파일을 직접 고치는 경로는 이 원칙의 밖이다. 탐지한다 (5.6절) |
| P8 | 시계 · 파일 · 프로세스의 직접 호출 제한 | 벽시계, 파일 쓰기, 프로세스 실행은 지정한 크레이트만 직접 한다. 나머지는 그 크레이트를 거친다 (4.1절 규칙 6) |
| P9 | 잰 것만 완료라고 한다 | 완료 주장에 `E1`(읽음) · `E2`(종료 코드 0) · `E3`(실환경) 태그를 붙인다 |
| P10 | 한계를 문서에 적는다 | 막지 못하는 것은 "탐지한다"라고 쓴다 |
| P11 | 옮길 때는 옮기기만 한다 | 이관 커밋의 합격 기준은 "동작이 같다"뿐이다. 고치고 싶은 것은 적어 두고 다음 커밋에서 한다 |
| P12 | 지울 코드는 다듬지 않는다 | Python에는 보안 봉합, 시계 주입, 이관에 필요한 최소 변경만 넣는다 |
| P13 | 실행 파일은 필요한 것만 담는다 | 훅의 링크 폐포에는 설치 · 승인 · 반영 크레이트가 없다. 훅과 CLI에는 네트워크 코드가 없다. 훅은 `profile/` 커밋 함수와 설정 쓰기 함수를 부르지 않는다 (4.1절 규칙 8) |

---

## 4. 아키텍처

### 4.1 종착 구조 (코드 계층)

제품 계층(README의 규칙 · CLI · 훅 · 스킬 풀 · GUI)은 `P0 ~ P4`로 이름을 바꾼다. 코드 계층은 `L0 ~ L3`이다.

```
L3 실행 파일   apps/clew         apps/clew-hook           tools/clew-ui        tools/clew-sh
               CLI               훅                       GUI                  MCP 셸
               전 도메인 사용    agents signals queue만   V7부터 L2 직접 사용  L0 + clew-security만
                                                                               (자기 atomic_fs.rs 유지)
                  │
L2 도메인      clew-observe          ← agents signals queue rules vault evolve install
               clew-install          ← agents rules packs
               clew-evolve           ← signals queue rules
               clew-packs            ← agents rules
               clew-rules            ← agents
               clew-mcp              ← agents   (새 의존. 아래 "도식 읽는 법")
               clew-queue            ← signals
               clew-agents · clew-signals · clew-probe · clew-vault
                                     ← 다른 도메인을 쓰지 않는다
                  │
L1 기반        clew-consent → clew-kernel → clew-platform        clew-security (I/O 없음)
                  │
L0 계약        clew-contracts    data/*.json + serde 타입 (Approval 타입 포함)

개발 도구      xtask             배포하지 않는다. 층 밖이다. clew-contracts의 데이터와 clew-security를 쓴다.
                                 설치(V5-13)만 clew-kernel(runtime.json 쓰기)과 clew-consent(--dev의 승인)를 더 쓴다
바깥           packs/*/ TS 가드 (생성물) · 팩 스크립트 (에이전트가 실행하는 콘텐츠)
```

#### 도식 읽는 법

- `A ← B C`는 "A가 B와 C를 쓴다"는 뜻이다. `A → B`도 "A가 B를 쓴다"는 뜻이다.
- L2 크레이트는 모두 L1 · L0을 쓸 수 있다. 도식은 L2끼리의 간선만 적는다.
- L2의 간선은 지금의 Python import를 2.2판의 배치로 옮긴 것이다 [확인] `rg "from clew.core" clew/core` 전수. 2.1판의 도식은 세 곳이 실제와 달랐다. `clew-queue`는 `clew-signals`를 쓴다 (`proposal → privacy`). `clew-install`은 `clew-mcp`를 쓰지 않는다. `clew-vault`는 다른 도메인을 쓰지 않는다.
- `clew-mcp ← agents`만 Python import에서 온 간선이 아니다 (R2-N-02). Python의 `mcp`가 import하는 clew 모듈은 `guard`뿐이다 [확인] `clew/core/mcp.py:13`. 이 모듈은 에이전트 이름을 직접 적어 분기한다 [확인] `rg -c -i "claude|codex|antigravity|gemini" clew/core/mcp.py`(33줄). Rust는 그 분기를 `AgentAdapter` 뒤로 옮긴다 (규칙 9). 그래서 새 의존이 생긴다.
- `layers.json`과 `commands.json`은 실행 파일이 읽는 설정이 아니다. `xtask`가 읽는 검사용 데이터다. `commands.json`만 `apps/clew`에 빌드 시 내장된다 (4.12절).

#### 의존 규칙

1. 의존은 아래로만 한다. `Cargo.toml`의 의존이 곧 계층이다. 순환은 cargo가 거부한다.
2. 허용 간선은 `layers.json`에 적는다. `xtask layers`가 `cargo metadata`와 대조한다. 적지 않은 간선이 생기면 T0가 실패한다.
3. `clew-contracts`는 데이터와 타입만 둔다. 파일 · 시계 · 프로세스에 손대지 않는다.
4. `clew-security`는 `clew-contracts`만 쓴다. I/O가 없다. `clew-sh` · 훅 · CLI · 시험이 같은 함수를 부른다.
5. `unsafe`는 `clew-platform`에만 둔다. 다른 새 크레이트는 `#![forbid(unsafe_code)]`를 건다. T0는 V1부터 이것을 검사한다. `clew-platform`은 V2에 생기므로 그 예외는 V2부터 적용한다. `tools/clew-sh`의 기존 `unsafe` 119건 [확인] `rg -c "\bunsafe\b" tools/clew-sh/src`(파일별 수의 합)과 `tools/clew-ui`의 1건 [확인] `rg -c "\bunsafe\b" tools/clew-ui/src`은 V7에서 다시 본다.
6. 직접 호출을 한 곳으로 모은다.
   - 벽시계는 `clew-kernel::clock`만 읽는다.
   - OS 호출(프로세스 실행 · 잠금 · 파일 교체 · ACL)은 `clew-platform`만 한다. 프로세스 실행은 절대 경로 + 환경 정리다.
   - 파일을 쓰는 절차(임시 파일 → 교체)는 `clew-kernel::atomic`만 가진다. `atomic`은 교체 호출을 `clew-platform`에 맡긴다.
   - 예외는 `tools/clew-sh` 하나다 `(총괄 판단: 2.3판)` (R2-B-03). `clew-sh`는 자기 `atomic_fs.rs`를 유지한다. `clew-kernel`을 쓰면 규칙 8의 폐포가 넓어지기 때문이다. 이 예외를 `layers.json`에 적는다 (4.10절).
   - 검사 수단은 clippy `disallowed-methods`다. 크레이트 폴더의 `clippy.toml`로 크레이트마다 다르게 건다. 실제 빌드에서 그렇게 도는지는 [미확인] (V1-07). 안 되면 `xtask`가 소스를 훑는다.
7. 보호를 낮추는 함수는 `Approval` 값을 인자로 받는다. `Approval` 타입은 `clew-contracts`에 둔다. 값을 만드는 함수는 `clew-consent`만 부른다 (4.8절). 그래서 반영 함수를 가진 도메인 크레이트는 `clew-consent`에 의존하지 않는다 `(총괄 판단)`.
8. 실행 파일별 금지 의존을 `layers.json`에 적는다. 금지는 **직접 의존과 전이 의존 모두**에 건다. 검사 대상은 링크 폐포다. `cargo tree -e normal`의 결과에 금지 크레이트가 한 번도 나오지 않아야 한다 (ADR-31, V1-07).
   - `clew-hook`의 폐포는 `contracts` · `platform` · `kernel` · `security` · `agents` · `signals` · `queue`뿐이다. `rules` · `packs` · `mcp` · `vault` · `probe` · `evolve` · `install` · `observe` · `consent`는 없다.
   - `clew-sh`의 폐포에서 clew 크레이트는 `contracts` · `security`뿐이다. `kernel` · `platform`은 없다. 그래서 원자 쓰기는 자기 `atomic_fs.rs`로 한다 (규칙 6의 예외).
   - `clew` · `clew-hook`은 네트워크 크레이트를 쓰지 않는다.
   - 폐포 검사가 막지 못하는 것이 있다. `clew-kernel`은 훅도 쓴다. 그래서 `profile/` 커밋 함수와 설정 쓰기 함수는 V5부터 훅의 폐포에 남는다.
     - `apps/clew-hook`의 `clippy.toml`이 이 함수의 직접 호출을 금지한다 (규칙 6과 같은 수단, V5-04).
     - 폐포의 L2 크레이트를 거친 호출은 훅 사례의 `expect/files/` 대조가 잡는다 (4.12절) `(총괄 판단)`.
9. L2 도메인은 에이전트 이름으로 분기하지 않는다. 에이전트별 차이는 `clew-agents`의 `AgentAdapter` 뒤에 둔다. 지금은 14곳에 흩어져 있다.

#### 훅의 폐포를 지키려고 옮기는 것

세 가지를 옮긴다 `(총괄 판단. ADR-31)`.

- `project_rules`는 `clew-agents`에 둔다. 훅이 `SessionStart`에서 쓴다 [확인] `clew/core/hook.py:111`. 이 모듈은 다른 도메인을 쓰지 않는다 [확인] `clew/core/project_rules.py`의 import는 `guard` · `paths` · `atomic`뿐이다.
- `hook_entry`는 `clew-agents`에 둔다 [확인] `clew/core/settings_edit.py:119-131`. 에이전트별 훅 엔트리의 모양을 안다. `clew-kernel::settings_edit`는 에이전트를 모르는 바이트 보존 삽입기로 남는다.
- 규칙 파일의 형식은 `clew-kernel::rule_file`에 둔다. 대상은 규칙 ID 형식 · 규칙 폴더 경로 · `parse_rule`이다 [확인] `clew/core/rules.py:10-29`. 훅은 알림(`notice`)을 쓰고, `notice`는 `pending`을, `pending`은 이 형식을 쓴다 [확인] `clew/core/hook.py:151`, `clew/core/pending.py:11`. 형식을 `clew-rules`에 두면 반영 함수(`sync`)가 훅의 폐포에 들어온다.

`pack_store`는 `clew-kernel`에 둔다 `(총괄 판단. ADR-31)`. 표식이 붙은 폴더의 저장소이며 `paths` · `atomic`만 쓴다 [확인] `clew/core/pack_store.py`(268줄). `modes`와 `packs`가 함께 쓴다 [확인] `clew/core/modes.py:12`, `clew/core/packs.py`. `clew-packs`에 두면 `clew-rules`(`modes`의 읽기)와 `clew-packs`(`modes`의 쓰기 · `sync` 호출)가 서로를 쓴다.

정확한 간선은 각 단계의 spec에서 확정한다. 확정한 간선은 `layers.json`에 적는다.

#### 크레이트 수와 실행 파일 수

크레이트는 **16개로 확정한다** (결정 D16, ADR-27). Carbon은 6 ~ 8개가 낫다고 봤다 (C3 3절). 사용자는 경계를 컴파일러가 강제하는 쪽을 골랐다.
- 16개의 이름 · 층 · 허용 간선은 V1-02에서 `layers.json`에 모두 적는다.
- 크레이트 폴더는 첫 코드가 들어오는 단계에 만든다. 뼈대만 있는 빈 크레이트를 두지 않는다. V1 ~ V3은 `contracts` · `platform` · `kernel` · `security`와 훅이 쓰는 도메인(`agents` · `signals` · `queue`)을 만든다.
- 작다는 이유로 크레이트를 합치지 않는다. 500줄은 크레이트 안에서 **모듈**을 나누는 기준이다.
- 나누는 기준은 줄 수가 아니다. "실행 파일이 그 코드를 빼야 하는가"(P13)와 "의존 방향을 강제해야 하는가"(P2)다.
- 부담은 빌드 시간과 관리 비용이다. R-26으로 관리한다. V1-01이 빌드 시간을 재고 V7-06이 `layers.json`을 마지막으로 확인한다.

실행 파일을 4개로 나눈 이유 (결정 D9): 결정 D7의 "단일 바이너리"는 "한 언어 · 한 워크스페이스"를 뜻한다. 훅을 `clew.exe hook`이 아닌 별도 파일로 둔다. 이유는 세 가지다.
- CLI가 커져도 훅의 기동 시간이 변하지 않는다.
- 이관 때문에 훅 명령 문자열을 바꾸는 것은 V3 한 번이다. V0의 `-I` 추가(V0-10)는 이관과 별개인 보안 수정이다 (4.6절, C4 F-06). V3 뒤에는 Codex의 훅 신뢰가 다시 풀리지 않는다. 슬롯 설치(V8)도 이 문자열을 바꾸지 않는다 (4.7절).
- 도구 호출마다 도는 프로세스에 설치 · 승인 · `profile/` 쓰기 코드가 들어가지 않는다. 훅의 git 호출은 읽기 전용뿐이다 (4.6절) (C3 D-05).

### 4.2 저장소 구조 (종착)

```
Cargo.toml                    워크스페이스 (members: crates/* apps/* tools/* xtask)
Cargo.lock  deny.toml  rust-toolchain.toml
crates/
  clew-contracts/             L0
    data/layers.json          크레이트 층 · 허용 간선 · 실행 파일별 금지 의존
    data/commands.json        명령 소유표 (rust | python) — 이관 중에만 쓴다
    data/modes.json           모드 정의
    data/policy/safety.json   기본 모드 · 파괴 명령 규칙 · 크기 한도 · 불확실 처리
    data/policy/secrets.json  비밀 파일 이름 · 경로 패턴
    data/schemas/             snapshot · hook_event · audit · state · profile · runtime ·
                              공유 상태 파일 · 1회 허용 표식 · warn 기록 (V2-03)
    src/                      serde 타입 · Approval 타입 + include_str!
  clew-platform/              L1  잠금 · 원자 교체 · ACL · 프로세스 실행 · 확인 창 · OS 인증
  clew-kernel/                L1  paths atomic lock txn region settings_edit clock i18n
                                  state runtime profile_repo tokens errlog rule_file pack_store
  clew-security/              L1  lex · verdict · secret_path · secret_scan
  clew-consent/               L1  등급 판정 · Approval 발급 · 감사 기록
  clew-agents/                L2  AgentAdapter (claude · codex · antigravity · orca) · hook_entry ·
                                  project_rules · title_fmt + templates/
  clew-signals/               L2  signal · store · privacy · transcript_scan
  clew-queue/                 L2  proposal · pending · notice · notified
  clew-probe/                 L2  diff_probe · symbol_pack · ui_probe_js
  clew-rules/                 L2  rules · render · modes(읽기) · sync · turn_costs · size_warnings
                                  + fragments/
  clew-packs/                 L2  manifest · modes_apply · skill_slice · remote
  clew-vault/                 L2  search · index
  clew-mcp/                   L2  catalog · apply
  clew-evolve/                L2  auto · deep · approval · rollback · lifecycle
  clew-install/               L2  plan · apply (지금의 install) · extras · shim · legacy · agent_defs ·
                                  update · slot (신. V8-08)
  clew-observe/               L2  cost · cost_actual · doctor · weekly · status · watch ·
                                  stats · datastore · audit
apps/
  clew/                       L3  인자 해석 · 출력 · (이관 중) Python 위임
  clew-hook/                  L3  디스패처 + handlers/
tools/
  clew-sh/                    L3  MCP 셸. clew-security를 쓴다
  clew-ui/                    L3  GUI. V7부터 L2 크레이트를 쓴다
xtask/                        verify · layers · conformance · gen-policy-ts · pre-commit (V7-03) ·
                              install · dist
packs/                        스킬 팩 · TS 가드 (생성물 포함)
tests/
  conformance/cases/          언어 중립 흑상자 사례
  contract/                   safety_corpus.json · 파일 계약 골든
  (Python 단위 시험은 모듈과 함께 줄어든다. 팩 스크립트의 시험만 남는다)
```

- 4.2절의 모듈 이름은 4.3절 이관표의 Python 모듈 이름과 같게 적었다 (R2-N-02). 다른 것은 네 개다. `clew-signals::store`는 `signal_store`다. `clew-vault::search`는 `vault_search`다. `clew-install`의 `plan` · `apply`는 `install`을 둘로 나눈 것이다. `clew-packs::manifest` · `remote`는 `packs`를 나눈 것이다.
- Python의 구조 검사(동결 · 도달성)는 `xtask`에 두지 않는다. `tools/verify.py`에 둔다 (V2-08, R2-M-09). 지울 언어의 검사를 Rust로 새로 쓰지 않는다 (P12).
- 데이터 파일(`clew/agents/*.md`, `clew/adapters/` 아래의 파일 전부, `clew/core/fragments*/`)은 V7까지 지금 자리에 둔다. `clew/adapters/`에는 템플릿 5개, 스킬 폴더 `evolve/`의 파일 4개, `codex/clew.rules`가 있다 [확인] `fd . clew/adapters --type f` (10개). Rust는 상대 경로 `include_str!`로 넣는다. 한 벌만 둔다 (P1). V7에서 크레이트 안으로 옮긴다.
- 새 크레이트의 의존은 표준 라이브러리 + `serde` · `serde_json`을 기본으로 한다 `(총괄 판단)`. 더할 때마다 `deny.toml` 허용 목록에 넣고 리뷰 항목으로 삼는다. 후보: `toml_edit`(Codex 설정), `windows-sys`(platform), `sha2`(해시), `clap`(CLI만), 탐색 없는 선형 시간 정규식 엔진 1개(4.13절), SQLite 묶음(`clew-vault`만. 넣을지는 V6-09의 측정 뒤에 정한다. 4.13절).
- `clew-hook`은 무거운 의존을 쓰지 않는다. 비동기 런타임과 인자 파서가 없다. 정규식 엔진은 위의 1개만 허용한다. `PreToolUse` 경로는 필요한 패턴만 늦게 컴파일한다. 15ms 목표를 못 맞추면 그 패턴을 손으로 쓴 스캐너로 바꾼다 (C3 D-05).
- git은 외부 `git` 실행 파일을 절대 경로로 부른다. git 라이브러리를 넣지 않는다.
- 워크스페이스 공통 의존은 `[workspace.dependencies]`에 한 번만 적는다. 피처도 거기서 정한다. `serde_json`은 지금 두 앱의 피처가 다르다 [확인] `tools/clew-ui/Cargo.toml:12`(`preserve_order` · `float_roundtrip`), `tools/clew-sh/Cargo.toml`(기본). cargo는 한 빌드에서 피처를 합친다. 합치면 `clew-sh`의 JSON 키 순서가 바뀔 수 있다 (C3 D-04). 합류 전에 대조한다 (V3-05).
- `rust-toolchain.toml`은 루트에 1개만 둔다. 채널만 적는다. 타깃은 CI가 넣는다. 지금은 `tools/clew-sh/rust-toolchain.toml`(1.100.1 + Windows 타깃), 두 `Cargo.toml`의 `rust-version = "1.88"`, CI의 `@stable`이 서로 다르다 [확인] (C3 D-13).

### 4.3 이관표 (Python → 크레이트)

#### 크레이트별

| 크레이트 | 층 | 옮겨 오는 Python (`clew/core/`) | 줄 | 만드는 단계 |
|---|---|---|---|---|
| `clew-contracts` | L0 | 신규. `guard` · `safety_policy`의 패턴, `adapters`의 선택 기능 이름 표, `modes`의 모드 정의를 데이터로 뺀다 | — | V1 패턴 · 계층 · 소유표 (V1-02) → V3 이름 표 (V3-01) → V4 모드 정의 (V4-14) |
| `clew-security` | L1 | `guard` `safety_policy` | 246 | V1 |
| `clew-platform` | L1 | 신규. `lock`의 OS 호출, `atomic`의 교체, `clew/core/install.py:221`의 `ctypes` 호출, `clew/commands/confirm_window` | — | V2 최소 → V5 완성 |
| `clew-kernel` | L1 | `paths` `atomic` `lock` `txn` `region` `settings_edit`(`hook_entry` 제외) `i18n` `state` `runtime` `profile_repo` `pack_store` + `rules`의 형식 부분(`rule_file`) + 신규 `clock` `tokens` `errlog` | 1,656 | V2 최소 (`atomic`은 V2-05가 만든다) → V3 훅용 (`rule_file` 포함) → V4 읽기 (`pack_store`의 폴더 표식 · 해시) → V5 쓰기 |
| `clew-consent` | L1 | `clew/commands/init.py:29-63`의 `confirm_human` · `ask_consent`. 동등 이관이 아니다. 새로 쓴다 | — | V5 |
| `clew-agents` | L2 | `adapters` `title_fmt` `project_rules` + `settings_edit`의 `hook_entry` | 554 | V3 훅 입출력 · `project_rules` · `hook_entry` → V4 나머지 |
| `clew-signals` | L2 | `signal` `signal_store` `privacy` `transcript_scan` | 372 | V3 |
| `clew-queue` | L2 | `proposal` `pending` `notice` `notified` | 477 | V3 읽기 · 알림 → V4 정리 → V6 쓰기 |
| `clew-probe` | L2 | `diff_probe` `symbol_pack` `ui_probe_js` | 252 | V4 |
| `clew-rules` | L2 | `rules`(HEAD의 규칙 읽기) `render` `sync` + `modes`의 읽기 부분 + `cost`의 `turn_costs` · `size_warnings` | 771 (`modes` 394 포함) | V4 읽기 → V5 `sync` |
| `clew-packs` | L2 | `packs` `skill_slice` + `modes`의 쓰기 부분 | 791 | V4 읽기 → V5 설치 목록 · 제거 · 모드 반영 → V6 원격 설치 |
| `clew-vault` | L2 | `vault_search` | 513 | V4 경로 찾기 → V6 |
| `clew-mcp` | L2 | `mcp` | 512 | V6 |
| `clew-evolve` | L2 | `evolve` `evolve_deep` `approval` `rollback` `lifecycle` | 798 | V4 읽기 (`lifecycle`) → V6 |
| `clew-install` | L2 | `install` `extras` `shim` `legacy` `agent_defs` `update` | 1,258 | V4 조회 (`legacy` · `install`의 조회 함수) → V5 |
| `clew-observe` | L2 | `cost`(`estimate_tokens`는 `clew-kernel::tokens`로, `turn_costs` · `size_warnings`는 `clew-rules`로 나눈다) `doctor` `weekly_audit` `status` `watch` `stats` `datastore` + 신규 `cost_actual` `audit`(4.9절) | 1,193 | V4 (`datastore`의 삭제 기능은 V5. 신규 2개는 V4c) |
| `apps/clew-hook` | L3 | `hook` `hooks/{token_gate, verify_gate, session_length, reply_guard, compact_handoff}` | 909 | V1 `PreToolUse` 뼈대 → V3 전부 |
| `apps/clew` | L3 | `clew/commands/*.py` | 3,109 | V4 · V5 · V6 |

줄 수는 [확인] `wc -l`이다. 표의 합은 13,411줄이다. 나머지 72줄은 `clew/__init__.py` · `__main__.py` · `hook.py`(45줄), `__init__.py` 2개(2줄), `clew/core/`의 5줄 별칭 5개(25줄)다. 모두 합쳐 13,483줄이다.

- 줄 수는 파일 단위로 센다. 2.2판은 `pack_store`(268줄)를 `clew-packs`에서 `clew-kernel`로, `project_rules`(319줄)를 `clew-rules`에서 `clew-agents`로 옮겨 적었다. 합은 같다.
- 파일의 일부만 옮기는 것은 줄 수를 옮기지 않았다. 해당 항목은 `clew/core/rules.py:10-29`(형식), `clew/core/settings_edit.py:119-131`(`hook_entry`), `clew/core/cost.py`의 함수 3개다.
- "만드는 단계"의 V4 칸은 V4-03 · V4-04 · V4-09가 만든다. V4-09는 상위 도메인의 읽기 조각이다.
- `apps/clew`의 3,109줄에는 `clew/commands/__init__.py`(1줄)가 들어 있다. 명령별 표의 합은 3,108줄이다.

#### 명령별 (31개)

| 단계 | 성격 | 명령 | 명령 모듈 줄 수 |
|---|---|---|---|
| V4a | 순수 조회 6개 | `status` `cost` `report` `rules` `skill` `title` | 416 |
| V4b | 쓰기 겸용 조회 4개 | `doctor` `weekly` `pending` `probe` | 433 |
| V5 | 설치 · 설정 쓰기 7개 | `init` `sync` `uninstall` `update` `mode` `lens` `privacy` | 857 (`confirm_window` 포함) |
| V6 | 나머지 14개 | `approve` `edit` `reject` `later` `rollback` `evolve` `packs` `mcp` `vault` `profile` `project` `proof` `relay` `shield` | 1,402 |

#### 순서를 정한 의존

아래의 줄 번호는 [확인] 해당 파일을 읽은 것이다.

- `clew/core/install.py:478`이 `packs.remove_all`을, `clew/commands/uninstall.py:27`이 `packs.all_installed_folders()`를, `modes`가 `pack_store`를 쓴다. 그래서 V5에 `clew-packs`의 설치 목록 · 제거 함수와 `clew-kernel::pack_store`의 폴더 쓰기가 필요하다. 원격 설치기만 V6로 미룬다.
- V4a의 6개는 명령 모듈이 다른 `clew/commands/` 모듈을 import하지 않는다 [확인] `rg -n "^from clew\.commands" clew/commands` (21줄. 이 6개 파일은 없다). 파일 쓰기 호출도 없다 [확인] 같은 6개 파일에서 `write_text` · `open(` · `unlink` · `mkdir` · `shutil`을 찾아 0건이다. 그래서 먼저 옮긴다.
- V4b의 4개는 "읽기 전용"이 아니다 (C3 D-02) [확인].
  - `doctor`: `clew/core/doctor.py:10-21`이 `install` · `legacy` · `lifecycle` · `sync.plan_sync`를 읽는다. `--snapshot` · `--watch`가 파일을 쓴다 (`clew/commands/doctor.py:171-178`). `--fix`가 `commands.sync`를 부른다 (`:148`).
  - `weekly`: `clew/core/weekly_audit.py:79`가 `vault_search.resolve_vault()`를, `clew/commands/weekly.py:21`이 `evolve_deep.deep_propose()`를 쓴다.
  - `pending`: `prune_signals()`가 `pending.cleanup()`으로 대기열을 정리한다 (`clew/commands/pending.py:87-91`).
  - `probe`: `--out`이 파일을 쓴다 (`clew/commands/probe.py:61-62`). `pack`은 Python `ast`를 쓴다 (4.13절).
- 그래서 V4b는 원자 쓰기 · 잠금과 상위 도메인의 읽기 조각(`legacy` · `lifecycle` · `install`의 조회 함수, `sync`의 계획 함수, 볼트 경로 찾기)을 먼저 만든다.
- Rust `doctor --fix`는 `clew.exe sync`를, Rust `weekly --deep`은 `clew.exe evolve --deep`을 자식 프로세스로 실행한다. 각각 V5 · V6 전에는 Python으로 위임된다.
- `clew/core/approval.py:13`이 `sync_all`을 쓴다. `approve`는 `sync`(V5)와 `clew-consent`(V5) 뒤에 온다.
- V4는 조회에 필요한 **읽기 함수**를 각 도메인 크레이트에 먼저 만든다. V5 · V6이 쓰기 함수를 더한다.

#### Python의 역방향 간선 9건 (2.1판 집계 7건) · 순환 4건의 처리

역방향 간선의 기준: Python 모듈을 이 절의 크레이트 배치에 놓았을 때, 아래 층의 모듈이 위 층의 모듈을 import하는 간선이다. 같은 층에서는 4.1절 도식의 허용 방향을 거스르는 간선이다.

1판은 이것을 Python에서 풀자고 했다. 2판은 풀지 않는다 `(총괄 판단)`. 언어 경계가 프로세스 경계라서 Python 안의 순환은 이관을 막지 않는다. 지울 코드를 다듬는 일이다.

단, 명령 모듈끼리의 import는 **삭제 순서**를 막는다 (C3 D-01) [확인] `rg "from clew.commands" clew/commands`.
- 명령 14개가 `clew/commands/init.py`의 확인 함수(`confirm` · `confirm_human` · `ask_consent` · `record_consent`)를 쓴다.
- 명령 6개가 `clew/commands/pending.py`의 `start` · `prune_signals` · `count` · `shown`을 쓴다.
- `init`은 `clew/commands/doctor.py`의 `print_other_hooks`를 쓴다.
- `pending`(V4b)과 `init`(V5)을 옮긴 커밋에서 그 모듈을 지우면 남은 Python 명령이 깨진다. 4.12절의 소유 이전 절차가 이것을 다룬다.

대신 두 가지를 한다.

1. **동결한다.** 지금의 9건 · 4건을 기준선 파일에 적는다. `tools/verify.py`의 동결 검사가 본다. T0는 늘어날 때만 실패한다 (V2-08).
2. **해소법을 크레이트 배치에 쓴다.** 아래 표가 그 지침이다.

| # | Python의 역방향 간선 | Rust에서의 자리 |
|---|---|---|
| 1 · 2 | `evolve_deep → cost`, `skill_slice → cost` (`estimate_tokens`) | `clew-kernel::tokens` |
| 3 | `evolve → cost` (`turn_costs` `size_warnings`) | `clew-rules`. `evolve → rules`는 허용 간선이다 |
| 4 | `sync → legacy` (`find_legacy()` 사전 검사) | 검사는 `clew-install`에 둔다. `clew-rules::sync`는 부르지 않는다. CLI가 `sync` 전에 부른다 |
| 5 | `modes → pack_store` (스킬 폴더 조작) | `pack_store`는 `clew-kernel`로 내린다 (4.1절). `modes`의 읽기는 `clew-rules`, 쓰기는 `clew-packs::modes_apply`다 |
| 6 | `profile_repo → adapters` (`DEFAULT_EXTRAS` `EXTRA_NAMES` `repo_root`) | 이름 표는 `clew-contracts`. `repo_root`는 슬롯 설치(V8-08)에서 없어진다. 그 전에는 `runtime.json`의 개발 트리 루트 키를 읽는다 (4.7절) |
| 7 | `state → signal` (`TS_FORMAT`) | `clew-kernel::clock` |
| 8 · 9 (2.2판에서 찾음) | `pending → rules`, `proposal → rules` (`RULE_ID_RE` `rules_dir` `parse_rule`) | `clew-kernel::rule_file` (4.1절). `clew-queue`는 `clew-rules`를 쓰지 않는다 |
| 순환 4건 [1차 점검] `F1` 1.2절 | ① `commands.init ↔ commands.doctor` ② `init → doctor → sync → init` ③ `legacy → extras → agent_defs → render → modes → sync → legacy` ④ `render → modes → sync → render` | ① · ②: `confirm_human`은 `clew-consent`로 간다. ③: `legacy`는 `clew-install`로 간다 (4번 행). ④: `modes`를 읽기(`clew-rules`)와 쓰기(`clew-packs`)로 나눈다 (5번 행). 크레이트 순환은 빌드되지 않는다 |

- 9건 가운데 7건은 2.1판까지 센 수다. 2.2판은 도식을 import 전수와 대조하다가 2건을 더 찾았다 [확인] `clew/core/pending.py:11`, `clew/core/proposal.py:14`. 기준선의 수는 V2-08의 검사가 센 값으로 고정한다. 그 값이 9와 다르면 이 절의 수를 고친다.

#### V6의 명령 5개가 가는 자리 (V6-06)

아래 표의 "지금 쓰는 `core` 모듈"은 [확인] 각 명령 모듈의 import다.

| 명령 | 지금 쓰는 `core` 모듈 | Rust에서의 자리 |
|---|---|---|
| `profile` | `guard` `lock` `packs` `profile_repo` `atomic` | `clew-packs` + `clew-kernel::profile_repo` |
| `project` | `project_rules` | `clew-agents::project_rules`. 규칙 승인은 `Approval`을 받는다 |
| `proof` | `guard` `atomic` `paths` | `apps/clew`의 명령 모듈. `clew-security` · `clew-kernel` · `clew-platform::process`만 쓴다 |
| `relay` | `guard` `project_rules` `atomic` `paths` | `apps/clew`의 명령 모듈. `clew-agents` · `clew-security` · `clew-kernel` · `clew-platform::process`를 쓴다 |
| `shield` | `guard` | `apps/clew`의 명령 모듈. `clew-security` · `clew-platform::process`를 쓴다. `.py` 검사는 4.13절이다 |

- `proof` · `relay` · `shield`는 도메인 로직이 명령 모듈 안에 있다. 이 셋을 위해 크레이트를 새로 만들지 않는다 (결정 D16). 명령 모듈이 500줄을 넘으면 `apps/clew` 안에서 모듈을 나눈다 `(총괄 판단)`.

### 4.4 계약 (L0)

| 파일 (`crates/clew-contracts/data/`) | 내용 | 읽는 곳 |
|---|---|---|
| `layers.json` | 크레이트 층, 허용 간선, 실행 파일별 금지 의존 | `xtask layers` (T0) |
| `commands.json` | 명령 31개의 소유자(`rust` · `python`)와 이관 단계 | `apps/clew`, `xtask` |
| `modes.json` | 모드 이름 · 포함 스킬 | `clew-rules`, `clew-ui` |
| `policy/safety.json` | 기본 모드, 파괴 명령 규칙, 명령 크기 한도, 해석 불가 시 처리 | `clew-security`. TS 생성기는 읽지 않는다. TS 가드에는 파괴 명령 규칙이 없다 [확인] `rg -i -e "rm -rf" -e "rmdir" -e "git reset" -e "format " packs/agent-guard/src packs/claude-plugins/clew-band/hooks -g "*.ts" -g "!*.test.ts"` (0건). TS 가드의 `edit-rules.ts`는 파일 훼손 명령(`sed -i` · heredoc 쓰기 · 치환 뒤 덮어쓰기)을 본다. 이 표의 파괴 명령과 다른 규칙이다 |
| `policy/secrets.json` | 비밀 파일 이름 · 경로 패턴, 백업 접미사 | `clew-security`, TS 생성기 |
| `schemas/snapshot.json` | `clew status --json`의 출력 형식 | `clew-observe`, `clew-ui` |
| `schemas/audit.json` | 승인 감사 기록 형식 | `clew-consent`, `clew-observe` |
| `schemas/{state, profile, runtime, hook_event}.json` | 두 언어가 함께 읽고 쓰는 파일의 형식 (4.12절) | Rust 타입, Python 골든 시험 |
| `schemas/`의 그 밖 (V2-03) | 신호 잠금 파일, `notified`, `pending`, `proposal`, 대기열, `hook_errors`, `warn` 기록(5.5절), 1회 허용 표식(4.8절) | Rust 타입, Python 골든 시험 |

규칙 언어는 두 가지다 (C3 D-05).

- **파괴 명령 규칙**은 정규식이 아닌 구조화 매처로 둔다 `(총괄 판단)`. 이유는 `argv` 판정이 정규식보다 정확하기 때문이다 (R2-N-06). 명령을 토큰으로 나눈 뒤 프로그램 · 하위 명령 · 옵션을 따로 본다. 그러면 따옴표 안의 글자와 옵션 순서의 변형을 틀리게 읽지 않는다. 아래는 초안 형식이다. V1 spec(V1-12)에서 확정한다.
  - V1-12가 먼저 확인한다: 지금의 정규식 규칙 5종 [확인] `clew/core/safety_policy.py:27-42`를 이 형식으로 적을 수 있는가. 적을 수 없으면 ADR-15를 다시 연다.
  - 형식은 묶음 옵션(`-fd` · `-xdf`), 옵션 순서의 변형(`rm -rf` · `rm -fr` · `rm -r -f`), 대상의 분류(루트 · 홈 · 작업 폴더 밖)를 적을 수 있어야 한다.
  - 명령 치환(`$(…)` · 백틱)은 초안에서 `ask`다. 이대로면 흔한 정상 명령도 걸린다. 예: `cd "$(git rev-parse --show-toplevel)"`. V1의 말뭉치에 **통과해야 할** 명령 치환 사례를 넣는다 (V1-03). 치환 안쪽을 다시 판정할지는 V1-12에서 정한다 (R2-M-08).
- **비밀 · 개인정보 패턴**은 정규식으로 남긴다. Python은 지금 이런 패턴을 30개 넘게 쓴다 [확인] `clew/core/guard.py:12-77, 154`, `clew/core/privacy.py:9-11`, `clew/core/hooks/reply_guard.py:18-29`. 구조화 매처로는 표현하지 못한다. 단 세 가지를 지킨다.
  1. 전후방 탐색과 역참조를 쓰지 않는다. Rust의 선형 시간 엔진이 지원하지 않는다. 탐색이 하던 경계 검사는 일치한 뒤에 코드로 한다 (4.13절).
  2. 문자 클래스는 ASCII 범위를 직접 적는다 (`\w` · `\d` · `\b`를 쓰지 않는다). Rust와 JS의 유니코드 처리가 다르기 때문이다.
  3. TS 생성기는 같은 패턴 문자열과 같은 경계 규칙을 쓴다. 두 엔진의 판정이 같은지는 말뭉치로 확인한다.

```json
{
  "version": 1,
  "default_mode": "warn",
  "limits": { "max_command_bytes": 16384, "over_limit": "block" },
  "uncertain": { "command_substitution": "ask", "unbalanced_quote": "ask" },
  "destructive": [
    { "id": "git-push-force", "program": ["git"], "subcommand": ["push"],
      "any_flag": ["--force", "-f"], "verdict": "ask" },
    { "id": "git-reset-hard", "program": ["git"], "subcommand": ["reset"],
      "any_flag": ["--hard"], "verdict": "ask" }
  ]
}
```

판정 어휘는 `allow` · `warn` · `ask` · `block` 4개다. 모드는 `off` · `warn` · `deny` 3개다. 판정을 실제 동작(통과 · 경고 · 차단)으로 바꾸는 것은 모드다. `ask`뿐 아니라 `block`도 모드가 처리한다 (R2-M-01). **모드 × 판정의 표는 5.5절에 하나만 둔다.** 다른 절은 그 표를 가리킨다.

- 모드는 `profile.json`의 `safety_gate_mode`다. 사용자가 정한 값은 그대로 지킨다. 값이 없으면 `safety.json`의 `default_mode`를 쓴다.
- `default_mode`는 V1-02에서 `warn`으로 넣고 V5-16에서 `deny`로 바꾼다 (결정 D15). 키의 이름은 V1-12에서 확정한다 `(총괄 판단)`.
- 환경 변수는 모드를 강화하는 쪽으로만 듣는다 (V0-03).
- 단계별 기본값의 전체 표는 5.5절이다.

### 4.5 보안 엔진

| 구현 | 위치 | 쓰는 곳 | 정책을 읽는 때 |
|---|---|---|---|
| Rust 엔진 (유일한 구현) | `crates/clew-security/` | `clew-sh`(프로세스 안), `clew-hook`, `clew`(`shield` · `packs` · `mcp`의 비밀 검사), `xtask` | 빌드 시 `include_str!` |
| TS 생성물 | `packs/agent-guard/src/secret-rules.ts`, `packs/claude-plugins/clew-band/hooks/secret-rules.ts` | 플러그인 가드 | `xtask gen-policy-ts`가 생성 |
| Python (퇴역 대상) | `clew/core/safety_policy.py`, `guard.py` | 이관 전의 훅 · `packs` · `mcp` | 코드에 박혀 있다 |

- Rust 엔진은 `tests/contract/safety_corpus.json`과 100% 일치해야 한다. 한 건이라도 다르면 계약 시험이 실패한다. 이 시험은 V1에서 T1 안에서 돌고, 층을 다시 나누는 V2-11부터 T2에서 돈다 (8장).
- 생성물은 손으로 고치지 않는다. T0가 "다시 생성해도 차이 0"을 검사한다.
- Python 정책 해석기는 **만들지 않는다**. `safety_policy.py`는 V0에서 강화한 상태로 두고 V3-08에서 지운다. `guard.py`는 V7-02에서 지운다 (R2-B-04). `packs` · `mcp`는 V6에 옮겨 가지만, 개발 도구 `tools/pre_commit.py`와 `tools/verify.py`가 V7까지 `guard`를 쓰기 때문이다 [확인] `tools/pre_commit.py:15`, `tools/verify.py:128-130`.
- 그동안 Python 쪽이 정본과 벌어지는 것은 **차이 목록**으로 묶는다. Python 구현을 같은 말뭉치에 돌려 다른 판정을 목록에 적는다. 목록이 늘면 계약 시험이 실패한다 (V1-08).
- 기존 Rust 자산은 **추출한 뒤 승격한다** `(총괄 판단)`. `clew-sh`의 `clew_guard.rs`를 그대로 옮기지 않는다. 먼저 `clew-security`의 API(V1-12)를 정한다. 그 API에 맞는 부분만 옮기고 말뭉치로 확인한다. `clew-sh`가 새 크레이트를 부르게 한 뒤(V1-05) 옛 구현을 지운다.
- **중단 기준 (V1)**: Rust 엔진이 V1의 말뭉치를 100% 맞추지 못하면 V2로 가지 않는다 (7.4절).
- **중단 기준 (V3)**: 네이티브 훅의 `PreToolUse` 웜 중앙값이 15ms 이상이거나 훅 사례(V2-07)의 통과율이 100%가 아니면 등록하지 않는다. V3을 끝내지 않는다 (7.4절). 측정 방법은 8장이다.

### 4.6 훅 실행 모델

| 이벤트 | 실행 | 목표 | 실패 시 |
|---|---|---|---|
| `PreToolUse` | `~/.clew/bin/clew-hook.exe <agent> pre_tool` | 웜 중앙값 15ms 미만 | 핸들러마다 다르다 (아래 "핸들러별 오류 정책"). `safety`의 오류는 5.5절의 표를 따른다. 다른 핸들러의 오류는 통과 + 기록이다 |
| 그 밖의 이벤트 | `~/.clew/bin/clew-hook.exe <agent> <event>` | git을 부르지 않는 이벤트는 웜 중앙값 25ms 미만 `(총괄 판단. V3-09에서 재서 확정)` | 종료 코드 0 + 오류 기록 |

- 시간은 30회 이상 재고 웜 중앙값(p50)으로 판정한다. p95를 함께 적는다 (8장).
- 이벤트당 프로세스는 1개다. 디스패처가 그 이벤트의 핸들러를 한 프로세스에서 순서대로 돈다.
- Claude의 턴마다 도는 프로세스는 9회에서 7회로 준다 (도구 호출 5회인 턴 기준). 7회의 내역은 `UserPromptSubmit` 1 + `Stop` 1 + `PreToolUse` 5다. 지금의 9회는 [Carbon 실측]이다. 지금의 내역은 0.1절의 "훅 프로세스" 표에 있다. 지금은 핸들러마다 엔트리가 따로 있어 프로세스도 따로 뜬다 [확인] `clew/core/adapters.py:10-14, 35-47`.

#### 핸들러별 오류 정책 (R2-M-07)

프로세스는 이벤트마다 1개지만 실패 정책은 핸들러마다 정한다. `closed`는 "오류를 위험 판정과 같게 다룬다"는 뜻이다. `open`은 "오류가 나도 도구 호출을 막지 않고 기록한다"는 뜻이다.

| 핸들러 | 이벤트 | 오류 정책 | 근거 |
|---|---|---|---|
| `safety` | `PreToolUse` | `closed` | 가드다 (P4). 실제 동작은 모드를 따른다. `warn` 단계는 통과 + 기록, `deny` 단계는 차단이다 (5.5절) |
| `token_gate` | `PreToolUse` | `open` | 비용 관문이다. 보안 가드가 아니다. 결함이 나면 모든 도구 호출이 멈춘다 |
| `signal` · `notice` · `session_length` | `UserPromptSubmit` · `Stop` | `open` | 편의 훅이다 |
| `verify_gate` · `reply_guard` | `Stop` | `open` | 품질 관문이다. 보안 가드가 아니다 |
| `compact_handoff` · `project_rules` | `SessionStart` | `open` | 편의 훅이다 |

- 디스패처는 핸들러마다 오류를 따로 잡는다. 한 핸들러의 오류가 다른 핸들러의 결과를 지우지 않는다.
- `PreToolUse`에서는 `safety`를 맨 먼저 돈다. 뒤 핸들러의 오류가 `safety`의 판정을 바꾸지 못한다.
- 핸들러별 포착은 panic을 잡아야 한다. 그래서 `clew-hook`은 `panic = "abort"`로 빌드하지 않는다 `(총괄 판단: 2.3판)`. 포착하지 못한 비정상 종료(프로세스 강제 종료 등)는 에이전트의 처리에 달려 있다 (V1-10).
- 새 핸들러는 이 표에 정책을 적은 뒤에 넣는다.
- 시험: `deny` 단계에서 `safety`에 오류를 강제로 넣으면 차단이다. `warn` 단계에서는 통과 + 기록이다 (V5-16). 비가드 핸들러의 panic은 두 단계 모두 통과 + 기록이다 (T3, V3-03).
- 세부(오류 종류의 분류, 시간 초과의 처리)는 V3 · V5의 spec에서 정한다.

#### 엔트리와 매처

- 엔트리를 이벤트마다 하나로 합칠 때 매처는 지금 엔트리들의 합집합으로 한다. 디스패처가 입력의 도구 이름으로 핸들러를 고른다. 매처가 넓어져 새로 도는 경우가 생기면 그 사례를 `intended_change`로 표시한다.
- `PreToolUse`의 매처는 에이전트마다 다르다 [확인] `clew/core/adapters.py:39-41`. Claude는 `Agent|Task|Bash|PowerShell`, Codex는 `Agent|spawn_agent|Bash`, Antigravity는 `run_command`다. 이 값을 그대로 옮긴다. 매처 밖의 도구는 훅이 보지 않는다 (5.6절).
- **예외: Claude의 `SessionStart`** (C3 D-06). 이 이벤트는 핸들러 둘의 매처가 다르다. `compact_handoff`는 매처 `compact`이고 `project_rules`는 매처가 없다 [확인] `clew/core/adapters.py:37, 46`. 엔트리를 하나로 합치면 `compact_handoff`가 모든 세션 시작에서 돈다. 디스패처가 입력의 `source` 값(`compact`)으로 가른다. 그 필드가 실제 입력에 있는지는 [미확인]. V2-07의 녹화에서 확인한다. 없으면 `SessionStart`만 매처별 엔트리 2개를 유지한다.
- **`safety` 핸들러는 `PreToolUse`에 기본으로 들어간다** (C3 D-08). 지금은 선택 기능 `token-gate-*`를 켠 설치에서만 돈다 [확인] `clew/core/adapters.py:34`(`DEFAULT_EXTRAS = ("codex-rules",)`), `clew/core/hooks/token_gate.py:277-278`. 이 PC는 3개 에이전트 모두 켜져 있다 [확인] `~/.clew/profile/profile.json`. 기본 포함 시점은 V3-11이다 (결정 D11). V3-11은 `warn` + 기록으로 켠다. `deny`는 V5-16이다 (결정 D15, 5.5절).

#### 그 밖의 규칙

- 훅이 부르는 git은 읽기 전용이다. `verify_gate`의 `rev-parse` · `status` [확인] `clew/core/hooks/verify_gate.py:22-36, 68, 75`와 `project_rules`의 `rev-parse` [확인] `clew/core/project_rules.py:36-37`다. `clew-platform::process`가 절대 경로와 시간 제한(3초)을 걸어 부른다. 훅은 `profile/`에 쓰지 않는다.
- `verify_gate`의 `.py` 검사는 4.13절을 따른다.
- `stdin`은 한 번만 읽어 변하지 않는 값으로 넘긴다. 핸들러마다 시간 예산을 따로 준다.
- `profile.json`은 한 번만 읽는다. 지금은 두 번 읽는다 [확인] `clew/core/hook.py:66-69`.
- 핸들러 9개: `signal`(턴 시작 · 끝), `notice`, `token_gate`, `safety`, `verify_gate`, `session_length`, `reply_guard`, `compact_handoff`, `project_rules`. 에이전트별 이벤트 표는 [확인] `clew/core/adapters.py:10-14, 35-47`을 옮긴다.
- 오류는 `%LOCALAPPDATA%\clew\hook_errors.<agent>.jsonl`에 남긴다. 시각 · 이벤트 · 핸들러 · 오류 종류만 적는다. 본문은 적지 않는다. 64KB를 넘으면 돌려 쓴다. `privacy wipe` 대상이다.
- 훅 명령 문자열은 **V0과 V3에서만** 바꾼다. Codex가 훅마다 신뢰 해시를 저장하므로 [확인] `~/.codex/config.toml:129-140`, 바꿀 때마다 사람이 다시 신뢰해야 한다.
- 훅 실행 파일이 없어지면 가드가 조용히 꺼진다. 에이전트는 없는 훅 명령을 오류로만 처리한다. 막을 수 없다. 탐지한다 (P10, R-29).
  - V3 ~ V7: 설치할 때 훅 실행 파일의 SHA-256을 `runtime.json`에 적는다 (V3-06). `doctor`와 `clew-ui`가 파일의 존재 · 해시와 `runtime.json`의 Python 경로를 본다 (V3-12).
  - V8부터: 슬롯의 `manifest.json`이 그 해시를 대신한다 (V8-08, 4.7절).
  - `doctor`는 사람이 돌려야 한다. 그래서 자동으로 도는 자리를 하나 더 둔다 (R2-N-11). `clew-sh`가 시작할 때 훅 실행 파일의 존재를 확인한다. 없으면 도구 결과 앞에 경고 1줄을 붙인다. 해시 대조는 `doctor`에 남긴다. `clew-sh`를 쓰지 않는 세션은 덮지 못한다. 세부(확인하는 때, 업그레이드 중의 거짓 경고)는 V3 spec에서 정한다.
  - 에이전트별로 훅이 비정상 종료할 때의 처리(통과인지 차단인지)는 V1-10이 확인한다.
- **훅 명령의 형태는 에이전트마다 확인한 뒤 정한다** (C3 D-10).
  - Codex 0.174는 훅을 PowerShell `-NoProfile -Command`로 실행한다. 따옴표로 시작하는 명령은 구문 오류다 [확인] `docs/U1_결과.md:49`.
  - 그래서 지금은 Codex · Antigravity의 명령을 `cmd /c "…"`로 감싼다 [확인] `clew/core/settings_edit.py:126-127`.
  - 홈 경로에 공백이나 비ASCII 글자가 있으면 실행 파일을 직접 부르는 명령도 따옴표가 필요하다. V1-10이 공백과 한글이 든 임시 HOME에서 세 에이전트를 확인한다.
  - 직접 호출이 안 되는 에이전트는 래퍼를 남긴다. PowerShell이면 `& "<경로>" <인자>`를, 아니면 시스템 폴더 절대 경로의 `cmd.exe /d /c`를 쓴다.
  - Antigravity의 실행 셸은 [미확인] (V1-10).

### 4.7 설치 모델

```
~/.clew/
  bin/                      고정 진입점. 에이전트 설정과 PATH는 이 경로만 가리킨다
    clew(.exe)              CLI
    clew-hook(.exe)         훅
    clew-sh.exe             MCP 셸 (Windows)
    clew-ui(.exe)           GUI (선택)
  app/                      V8부터 있다 (슬롯 설치, V8-08, 결정 D19)
    current.txt             현재 버전 1줄. 링크가 아닌 파일이다
    <ver>/                  bin 사본 · manifest.json(파일 해시)
    <이전 ver>/             되돌리기용 1개 보존
  profile/                  사용자 정본 (git)
  skills/                   공용 스킬 풀
  backup/                   설정 스냅샷 10개. 소유자 전용 ACL. 비밀 가드 대상
  audit/approvals.jsonl     승인 감사 기록
  runtime.json              설치 상태. 키는 아래 "runtime.json의 키" 표에 있다
%LOCALAPPDATA%\clew\        state.json · signals · hook_errors · run/
```

#### 단계별 설치 상태

슬롯 설치는 V8에서 만든다 (결정 D19, R2-M-10). 공개 전에는 이 PC 한 대뿐이라 슬롯이 지킬 대상이 없다.

| 단계 | 설치 상태 | 설치 · 복구 수단 |
|---|---|---|
| 지금 | 훅 · MCP · shim이 개발 트리를 가리킨다 | Python `install` |
| V3 | `~/.clew/bin/`에 `clew-hook.exe` · `clew-sh.exe`의 사본을 놓는다. 훅과 MCP 등록이 이 경로를 가리킨다. CLI는 아직 Python shim이다. `runtime.json`에 훅 실행 파일의 해시와 개발 트리 루트를 적는다 | Python `install` (V3-06). 다시 돌리면 사본을 다시 놓는다 |
| V4 | `~/.clew/bin/clew.exe`가 생긴다. PATH의 `clew`가 이것을 가리킨다. Python 위임은 `runtime.json`의 개발 트리 루트 키가 가리키는 `clew-cli.py`로 간다 | V3과 같다 |
| V5 ~ V6 | V4와 같다. `install_mode` 키가 생긴다 (V5-08) | `cargo xtask install` (V5-13)이 로컬 빌드의 사본을 `bin/`에 놓는다 |
| V7 | Python 위임이 없어진다. `runtime.json`에서 Python 경로가 없어진다. 개발 트리 루트 키는 남는다 (팩 `packs/`의 위치) | V5와 같다 |
| V8 | 슬롯 설치 (V8-08). `bin/`은 `current` 슬롯의 사본이다. 훅 실행 파일의 해시는 슬롯의 `manifest.json`이 대신한다. 공개 설치본에는 개발 트리 루트 키가 없다 | `clew update` · `clew update --rollback` |

- **V3 ~ V7에는 버전 되돌리기가 없다** (R2-M-10, co-7). `bin/`이 깨지면 개발 트리에서 설치를 다시 돌린다 (V3 ~ V4는 Python `install`, V5부터는 `cargo xtask install`). 이전 빌드로 가려면 저장소를 그 커밋으로 돌린 뒤 다시 빌드해 설치한다. 6장의 단계별 되돌리기 표가 이 수단을 쓴다.
- V3 ~ V7의 설치도 도는 중인 실행 파일을 바꿔야 한다. 그래서 아래 걸음 3 · 4 · 6의 이름 변경 방식을 쓴다. `current.txt`와 슬롯만 없다. 세부는 V3 spec에서 정한다 `(총괄 판단: 2.3판)`.
- **G4의 뜻**: V3부터 훅과 MCP는 `bin/`의 사본을 실행한다. 개발 트리를 다시 빌드해도 `bin/`은 바뀌지 않는다. CLI가 개발 트리에서 완전히 떨어지는 것은 V8이다 (5.3절 SEC-02).
- 팩(`packs/`)을 슬롯 안에 둘지 실행 파일에 내장할지는 V8 spec에서 정한다 `(총괄 판단: 2.3판)`. 그때까지는 개발 트리 루트 키로 찾는다. 지금은 `repo_root()`로 찾는다 [확인] `clew/core/adapters.py:68-69, 77-86`.
- 어댑터 자산(템플릿 · 스킬 폴더 `evolve/`), 에이전트 정의, 규칙 조각은 개발 트리 루트 키로 찾지 않는다. 지금은 패키지 폴더에서 찾는다 [확인] `clew/core/adapters.py:64-65, 116-117`, `clew/core/render.py:8-11`, `clew/core/agent_defs.py:13`. Rust는 `include_str!`로 실행 파일에 넣는다 (4.2절). V7-01이 원본을 크레이트 안으로 옮긴다.

#### 업그레이드 (V8부터)

순서는 아래와 같다 `(총괄 판단. 세부는 V8 spec)`. 어느 걸음에서 꺼져도 다시 돌리면 끝까지 간다.

1. 로컬 묶음의 해시를 검증한다.
2. 새 슬롯에 푼다. 슬롯 자체 점검을 한다. 여기까지는 `bin/`과 `current.txt`를 건드리지 않는다.
3. `bin/`의 파일마다 새 파일을 `<이름>.new`로 놓는다.
4. 파일을 바꾼다. `clew-hook`을 맨 먼저 바꾼다.
   - POSIX: `<이름>.new` → `<이름>`. 이름 변경 1번이다. 파일이 없는 구간이 없다.
   - Windows: 이름을 두 번 바꾼다. `<이름>` → `<이름>.<옛 버전>.old`, 이어서 `<이름>.new` → `<이름>`.
5. `current.txt`를 원자 교체한다. **이 걸음이 확정점이다.** 맨 마지막에 둔다 (R2-M-10, zo-2).
6. `*.old`를 지운다. 실행 중이라 못 지우면 다음 실행 때 지운다.

- **확정점을 파일 교체 뒤에 둔 이유**: 2.2판은 확정점이 파일 교체 앞에 있었다. 교체가 실패하면 `current.txt`만 새 버전을 가리켰다. 지금은 5 전에 꺼지면 `current.txt`가 옛 버전이다. `clew update`를 다시 돌리면 3부터 다시 한다.
- **옛 이름에 버전을 붙인 이유** (de-9): `clew-sh`는 MCP 서버다. 업그레이드 뒤에도 옛 프로세스가 `.old` 이름으로 계속 돈다. 이름이 `<이름>.old` 하나면 다음 업그레이드나 되돌리기의 이름 변경이 실패한다. 실행 중인 실행 파일에 대해 Windows는 덮어쓰기(Win32 오류 32, `ERROR_SHARING_VIOLATION`)와 직접 삭제(Win32 오류 5, `ERROR_ACCESS_DENIED`)를 차단하고 `<이름>.<옛 버전>.old`로의 이름 변경 퇴거 후 `<이름>.new` → `<이름>` 교체는 허용함을 실측했다 [확인] (V8-08, `E2`).
- 3 ~ 5 사이에 꺼지면 `bin/`이 `current.txt`의 슬롯과 다르다. `doctor`가 `bin/`의 해시를 `current.txt`가 가리키는 슬롯의 `manifest.json`과 대조해 찾는다.
- Windows에서 4의 두 이름 변경 사이에 꺼지면 `<이름>`이 없을 수 있다. `clew.exe`가 없으면 설치 스크립트를 다시 돌린다. 스크립트는 남은 `.new`의 이름 변경을 마저 한다.
- Windows에서 4의 두 이름 변경 사이에는 훅 파일이 잠깐 없다. 그때 도는 훅은 에이전트가 오류로 처리한다. 그래서 `clew-hook`을 맨 먼저 바꾸고, 업그레이드는 에이전트가 쉬는 때에 하라고 안내한다. 남는 구간은 5.6절의 잔여 위험이다. POSIX에는 이 구간이 없다 (ic-5).
- T3에 사례 2개를 둔다 (V8-08).
  - "교체 도중 강제 종료": 걸음 3 · 4 · 5 뒤에서 각각 끊고 다시 돌려 결과를 본다.
  - "옛 `clew-sh`가 도는 중의 연속 업그레이드 · 되돌리기": 옛 프로세스를 둔 채 두 번 올리고 한 번 되돌린다.
- **내려받기는 `clew.exe`가 하지 않는다** (P13). 설치 스크립트가 릴리스 묶음과 SHA-256 파일을 받는다. `clew.exe`는 로컬 묶음만 검증하고 설치한다.
- **되돌리기**: `clew update --rollback`이 이전 버전의 슬롯으로 걸음 3 ~ 6을 한다. 확정점은 같다. `current.txt`를 이전 버전으로 바꾸는 걸음이 마지막이다.
- **무결성**: `doctor`가 `bin/`의 파일 해시를 `current` 슬롯의 `manifest.json`과 대조한다. V3 ~ V7에는 `runtime.json`의 해시와 대조한다 (4.6절).

#### `runtime.json`의 키 (R2-M-12)

| 키 | 뜻 | 쓰는 곳 | 기간 |
|---|---|---|---|
| `python` | 설치할 때의 Python 절대 경로 | [확인] `clew/core/install.py:57`만 적는다 | 지금 ~ V6. V7에서 없앤다 |
| `path_added` | clew가 PATH에 `bin/`을 더했는지 | [확인] `clew/core/install.py:254`(쓰기), `:513`(제거할 때 지움) | 계속 |
| `vault_files` | 볼트에 놓은 파일 목록 | [확인] `clew/core/sync.py:64-72`(쓰기. 키 이름은 `:21`), `clew/core/install.py:514`(지움) | 계속 |
| `made_dirs` | 선택 기능이 만든 폴더 목록 | [확인] `clew/core/extras.py:128-135, 138-160`(키 이름은 `:11`) | 계속 |
| 훅 실행 파일의 해시 (신) | `bin/`에 놓은 `clew-hook` · `clew-sh`의 SHA-256 | 설치 (V3-06) | V3 ~ V7. V8부터 슬롯의 `manifest.json` |
| 개발 트리 루트 (신) | 저장소 루트의 절대 경로 | 설치 (V3-12) | V3 ~ V7. V8의 공개 설치본에는 없다 |
| `install_mode` (신) | 설치 방식 | 설치 (V5-08) | V5부터 |

- 새 키 3개의 이름과 형식은 V2-03의 스키마에서 정한다.
- **쓰기는 읽고-고치고-쓰기다.** 지금 쓰는 자리는 6곳(파일 3개)이다. 모두 `read_runtime()`으로 읽고, 자기 키만 고치고, `save_runtime()`으로 쓴다 [확인] `clew/core/install.py:57, 254, 485-516`, `clew/core/sync.py:64-72`, `clew/core/extras.py:128-135, 138-160`, `clew/core/runtime.py:9-20`. 두 언어가 같은 규칙을 지킨다: ① `clew.lock`을 잡는다. ② 파일을 읽는다. ③ 자기 키만 바꾼다. ④ 모르는 키를 그대로 둔다. ⑤ 원자 교체로 쓴다 (4.12절 이중 커널 규칙).
- **개발 트리 루트 키** (de-8): V4의 `clew.exe`는 저장소 밖에 있다. Python 위임은 이 키로 `clew-cli.py`를 찾는다 (4.12절). 현재 폴더나 PATH로 추측하지 않는다 (T-B). 값이 없거나, 절대 경로가 아니거나, 링크 · 정션이거나, 그 아래에 `clew-cli.py`가 없으면 위임을 거부하고 이유를 알린다.
- **설치 방식 판별**: `install_mode`로 한다. 지금의 `is_checkout()`은 저장소 루트의 `clew-hook.py` 유무로 추측한다 [확인] `clew/core/adapters.py:72-74`. 값은 V5 ~ V7에 `local`(로컬 빌드의 사본) · `dev`(개발 직결)다. V8에서 `slot`(릴리스 묶음의 슬롯 설치)이 더해진다. 값의 이름은 V5 spec에서 확정한다 `(총괄 판단: 2.3판)`.
- **개발 직결** (V5-08): `cargo xtask install --dev`가 개발 빌드를 `bin/`에 놓고 `install_mode`를 `dev`로 적는다. 보호를 낮추는 변경이므로 등급 2 승인이 필요하다. `xtask`는 `Approval`을 직접 만들지 않는다. `clew-consent`의 승인 함수를 불러 받는다 (4.1절 규칙 7) `(총괄 판단: 2.3판)` (C4 F-07). 승인이 먼저다. 승인이 없으면 파일을 놓지 않는다. `doctor`가 항상 경고한다. V8 전에는 슬롯이 없으므로 표시는 `install_mode` 값이다. 기본 설치(`xtask install`)와 개발 직결을 가르는 기준은 V5 spec에서 정한다 `(총괄 판단: 2.3판)`. 후보는 "작업 트리에 커밋하지 않은 변경이 있는가"다.

#### 그 밖의 설치 규칙

- **이름 충돌** (C3 M-01 · M-02): PATH의 `clew`는 지금 `~/.clew/bin/clew.cmd` 1개다 [1차 점검]. 바탕화면에 옛 GUI `clew.exe`가 따로 있다 [1차 점검]. `pyproject.toml:14-15`의 `clew` 진입점도 PATH에 생길 수 있다. 탐지 함수는 이미 있다 [확인] `clew/core/install.py:102`(`shadowing_clew_command`). 이것을 Rust로 옮기고 `init`과 `doctor`가 함께 쓴다. 옛 GUI 파일은 사용자 승인을 받은 뒤 지운다 (V4-06).
- **옛 상태의 이주** (C3 M-03): `lens`가 만든 `.clew-disabled-skills/`와 `lenses.json`을 V5의 통합 모델로 옮긴다 [확인] `clew/commands/lens.py:15, 27-28, 95`, `tools/clew-ui/src/model.rs:144-146`. 옮기기 전에 백업한다 (V5-06).

### 4.8 승인 모델

| 등급 | 해당 변경 | 확인 수단 | `--yes` |
|---|---|---|---|
| 0 | 읽기, 보호 강화 (`deny` 상향, 선택 가드 켜기), 변경 없음 | 없음 | 필요 없음 |
| 1 | 최초 설치, 승인된 규칙의 반영, 매니페스트 팩 설치 · 제거, 프리셋 전환, 코드 갱신, `doctor --fix`의 안전 복구, `privacy wipe`, 모드 전환 | 확인 창. 터미널 `y`는 받지 않는다 | 최초 설치와 임시 HOME에서만 |
| 2 | 안전 훅 해제, 안전 모드 하향, 규칙 승인 · 재작성, 외부 MCP 등록, 매니페스트 밖 팩, 개발 직결, `clew-sh` 허용 경로 추가, 외부 전송 동의, 제거 (`uninstall`) | OS 인증 (결정 D2) + 감사 기록 | **불가** |

- 이 표는 V5부터의 상태다. V0 ~ V4의 상태는 아래 "V5 전의 확인 수단"에 있다.
- **타입과 검사로 강제한다.** 보호를 낮추는 도메인 함수는 `Approval` 값을 받는다. 타입은 `clew-contracts`에 있다. 값을 만드는 함수는 `clew-consent`의 등급 판정 안에서만 부른다. T0가 그 밖의 호출을 막는다. 수단은 4.1절 규칙 6과 같은 clippy `disallowed-methods`다. `clew-hook`과 `clew-sh`의 링크 폐포에는 `clew-consent`가 없다 (4.1절 규칙 8). 컴파일러만으로는 "누가 만드는가"를 강제하지 못한다. 그래서 검사를 함께 쓴다 `(총괄 판단)`.

#### 반영 길목의 검사 (결정 D17, R2-B-01)

- **검사 자리는 명령이 아닌 반영 길목 `sync_all()`이다** (C3 D-07). 명령마다 막으면 빠지는 곳이 생긴다.
- **방식은 `plan()` 검사다.** 반영 함수는 쓰기 전에 바꿀 계획을 만든다 [확인] `clew/core/sync.py:120-132, 156-177`. 계획이 비어 있으면 통과한다. 계획이 비어 있지 않으면 호출자가 넘긴 사람 확인이 있어야 쓴다. 없으면 거부하고 "`clew sync`를 실행하라"고 알린다.
- `--yes`는 사람 확인이 아니다. 사람 확인은 확인 창의 `승인`이다 (V5 전에는 대화형 터미널의 `y`도 받는다. 아래).
- 표식 파일을 쓰지 않는다. 그래서 커밋하지 않은 `profile/` 변경, `update --yes` 뒤의 반영, `mode` 전환 뒤의 자동 반영이 모두 같은 검사에 걸린다. 결정 D13의 "표식이 맞으면 확인 없이 통과"는 반영 길목에 없다. 1회 허용 표식에만 남는다.
- 예외는 2개다. (a) 최초 설치: 관리 구간이 아직 하나도 없을 때다. `init`이 시작할 때 1번 판정하고 그 결과를 반영 호출에 넘긴다. (b) 임시 HOME (아래 "임시 HOME").
- `sync_all()`을 직접 부르는 곳은 5곳이다 [확인] `clew/commands/init.py:269`, `clew/commands/sync.py:54`, `clew/core/approval.py:116`, `clew/core/install.py:378`, `clew/core/modes.py:306`. `clew/core/approval.py:116`은 `sync_committed()` 안에 있다. 그 함수를 부르는 곳은 2곳이다 [확인] `clew/core/approval.py:154`, `clew/core/rollback.py:54`. 호출자별 처리는 V0-18에 있다 (6장).
- V0은 이 검사를 Python `sync_all()`에 넣는다 (V0-18). V5는 같은 검사를 `clew-rules::sync`의 반영 함수에 넣는다. 그 함수는 `Approval`을 받는다 (등급 1 이상).
- 이 문서는 두 낱말을 나누어 쓴다. **무인 경로 8개**는 사람 확인 없이 보호를 낮추거나 규칙을 반영하는 길이다 (5.3절 SEC-03). **반영 길목**은 `sync_all()` 1곳이다.

#### 감사 기록과 미승인 커밋 (V5) `(총괄 판단: 2.3판)`

- clew가 `profile/`에 커밋하는 자리는 5곳이다 [확인] `clew/commands/profile.py:140`, `clew/core/approval.py:103`, `clew/core/profile_repo.py:88, 189`, `clew/core/rollback.py:46`. V5부터 각 자리가 커밋 해시를 감사 기록에 적는다. 등급 0 · 1의 커밋도 적는다. 종류 필드로 구분한다.
- 커밋 뒤의 감사 기록 쓰기는 함수 1곳에 모은다. V5 ~ V6에 Python에 남는 커밋 경로(`approve` · `rollback` · `profile import` 등)는 `clew.exe`를 거쳐 그 함수를 부른다 (V5-09).
- 대조 기준: `profile/`의 `git log`에서 감사 기록에 없는 커밋은 **미승인 커밋**이다. HEAD 하나만 비교하지 않는다. 중간에 낀 직접 커밋도 잡는다 (co-6, ir-3).
- 미승인 커밋이 `rules/`를 건드렸으면 그 반영은 등급 2다. 직접 커밋한 규칙이 확인 창 1번으로 반영되는 길을 막는다. `doctor`가 미승인 커밋을 표시한다 (4.9절).
- **초기 기준선** (C4 F-02): V5를 들일 때 감사 기록은 비어 있다. 그대로 두면 그전의 `profile/` 커밋이 모두 미승인 커밋이 된다. 그러면 `doctor`가 문제를 내고 일상 반영이 계속 등급 2가 된다. 그래서 V5의 이주 절차에서 등급 2 승인을 받고 그때의 `profile/` HEAD를 감사 기록에 기준선으로 적는다. 기준선과 그 조상 커밋은 미승인 커밋이 아니다. 기준선을 다시 잡는 것도 등급 2다. 승인 창에 보일 내용은 V5 spec에서 정한다.

#### V5 전의 확인 수단 (결정 D18, R2-M-04)

- V0-26 뒤 `confirm()`은 `confirm_human`과 같은 방식으로 받는다. `confirm_human`은 stdin이 대화형 터미널이면 `y`를 받고, 아니면 확인 창을 띄운다 [확인] `clew/commands/init.py:16-22, 29-44`, `clew/commands/confirm_window.py:21-33`.
- 그래서 V0은 **파이프로 넣은 `y`**를 닫는다. **대화형 터미널의 `y`**는 V5-14까지 남는다. 에이전트가 의사 터미널을 만들면 넘을 수 있다 (5.6절).
- `--yes`는 V5 전까지 `confirm()`을 그대로 넘긴다. 반영은 위의 `plan()` 검사가 따로 막는다. `--without`은 V0-17이 따로 막는다.
- `confirm(` 호출 9곳과 등급의 대응은 아래와 같다 [확인] `rg -n "confirm\(" clew/commands`.

| 호출 자리 | 명령 | 등급 | V0 ~ V4의 `--yes` | 닫는 작업 |
|---|---|---|---|---|
| `clew/commands/init.py:261` | `init` | 1. `--without`이 있으면 2 | 통과. `--without`은 `--yes`를 무시하고 사람 확인을 받는다. 반영은 최초 설치만 통과한다 | V0-17, V0-18 |
| `clew/commands/sync.py:50` | `sync` | 1 | 미리보기 확인만 넘긴다. 반영은 거부된다 | V0-18 |
| `clew/commands/doctor.py:226` | `doctor --fix` | 1 | 통과. `--yes`로 온 실행은 그 안의 반영이 거부되고 안내가 나온다. 사람이 확인한 실행은 반영까지 한다 (C4 F-04) | V0-18 |
| `clew/commands/update.py:60` | `update` | 1 | 통과 (코드 fast-forward). 그 뒤의 반영은 거부된다 | V0-18 |
| `clew/commands/lens.py:147` | `lens` (프리셋 전환) | 1 | 통과 | V5-14 |
| `clew/commands/packs.py:73` | `packs`의 매니페스트 팩 설치 | 1 | 통과 | V5-14 |
| `clew/commands/packs.py:146` | `packs`의 팩 제거 | 1. 보호 팩을 지우는 경우의 등급은 [미확인] (V5 spec) | 통과 | V5-14 |
| `clew/commands/privacy.py:43` | `privacy wipe` | 1 | 통과 | V5-14 |
| `clew/commands/uninstall.py:38` | `uninstall` | 2 | 통과. 무인 경로 ⑧이다 | V5-14 |

- `confirm_human`을 이미 쓰는 곳은 그대로다: `approve`, `reject`, `rollback`, `edit`, `mcp`, `project`, `profile import`, 매니페스트 밖 팩 [확인] `clew/commands/packs.py:104, 127`, `clew/commands/profile.py:115`.

#### 1회 허용과 그 밖의 규칙

- **1회 허용 (결정 D1 · D13)**: 훅과 `clew-sh`는 `ask`를 차단으로 돌려주고 허용 방법을 알린다. `clew` CLI가 등급 2 확인을 거쳐 1회 허용 표식을 쓴다. 훅은 표식을 읽고 지우기만 한다. 훅은 `Approval`을 만들지 않는다 (C3 D-08).
  - **표식은 사용자에게 보이는 마찰이다. 위조 방지가 아니다** (결정 D13, ADR-28). 같은 계정의 프로세스는 표식 파일을 직접 쓸 수 있다. 위협 모델이 "에이전트의 실수와 단발 오동작"이므로 이것을 받아들인다 (5.1절, 5.6절).
  - 표식의 계약은 `{명령 해시, 만료 시각}`이다. `clew-contracts`의 `schemas/`에 위치 · 형식 · 명령 해시의 계산법 · 만료를 적는다 (V2-03). 표식 1개는 명령 1개에 묶인다. 훅은 표식을 한 번 읽으면 지운다. 만료가 지난 표식은 듣지 않는다.
  - 표식을 읽는 코드는 `clew-hook` 안에만 둔다. `clew-sh`는 표식을 읽지 않는다. 파괴 명령을 실행하지 않고 기본 셸 도구로 안내한다 (4.10절).
  - 훅은 표식 파일 1개만 읽는다. 훅에 인증 코드가 없다. 15ms 목표가 그대로다.
  - 표식은 1회 허용에만 쓴다. 반영 길목은 표식을 쓰지 않는다 (결정 D17).
  - 에이전트가 사용자에게 직접 묻는 `ask` 응답은 V1-10이 3개 에이전트에서 지원을 확인한 뒤에만 쓴다. 지금의 Python 훅에는 `ask`를 내는 경로가 없다 [확인] `clew/core/hooks/token_gate.py:254-289`.
  - 하위 명령의 이름은 V5 spec에서 정한다 `(총괄 판단)`.
- **임시 HOME** (R2-M-05): 시험이 홈 폴더로 넘기는 폴더다. OS의 임시 폴더 아래에 있다. 시험용 무인 승인과 `CLEW_TEST_NOW`는 임시 HOME에서만 동작한다. 이 문서의 "격리 시험 HOME"은 같은 것이다. 판정 규칙은 아래와 같다 `(총괄 판단: 2.3판)`.
  - 판정은 링크를 푼 실제 경로로 한다.
  - 임시 폴더의 위치를 프로세스의 `TEMP` · `TMP` · `TMPDIR` 환경 변수로 정하지 않는다. 환경 변수는 공격 표면이다 (5.1절 T-D).
  - Windows의 임시 폴더는 두 곳이다: OS에 물어 얻은 계정 프로필의 `AppData\Local\Temp`, 레지스트리 `HKCU\Environment`의 `TEMP` · `TMP` 값 (spec D-04). 뒤의 것은 사용자가 임시 폴더를 다른 드라이브로 옮긴 PC에 필요하다. 드라이브 루트는 버린다 (spec D-05).
  - 쓸 대상 파일이 모두 그 임시 폴더 아래에 있어야 한다. 하나라도 밖에 있으면 임시 HOME이 아니다 (spec D-05).
  - OS에 물어 얻은 실제 계정 홈과 같은 폴더는 임시 HOME이 아니다. `HOME` · `USERPROFILE` 환경 변수의 값으로 비교하지 않는다.
  - 시험용 무인 승인은 등급 0 · 1에만 듣는다. 등급 2는 임시 HOME에서도 OS 인증이다.
  - 그래서 등급 2의 성공 경로는 흑상자 사례로 돌리지 못한다. 크레이트 안의 시험(시험 전용 생성자)과 실환경 반영 때의 사람 확인으로 검증한다. 흑상자 사례는 등급 2의 거부 경로만 본다.
  - 지금의 Python에는 임시 HOME 판정이 없다 [확인] `rg -n "tempfile|gettempdir|CLEW_TEST" clew -g "*.py"` (10줄. 모두 임시 파일 · 폴더를 만드는 코드다. 홈 폴더를 판정하는 줄은 없다. `CLEW_TEST`는 0건이다). V0-17과 V0-18의 예외 (b)가 이 판정을 처음 쓴다. 자리는 `clew/core/temp_home.py` (신)이다 (spec D-06). OS에 묻는 방법과 Python `tempfile`의 동작은 V0 spec 3.2절과 부록 A의 실험 A에 있다 `(V0 spec)`.
- 확인 창과 OS 인증은 `clew-platform`이 맡는다. Windows는 네이티브 대화 상자와 OS 인증을 쓴다. 인증 수단(Windows Hello 또는 자격 증명 대화 상자)은 [미확인]. V5 spec에서 정한다.
- macOS · Linux는 난수 코드 입력이다. 문서에 "Windows보다 약하다"고 적는다.
- 디스플레이가 없는 환경에서는 등급 1을 터미널 난수 코드 입력으로 받는다. 등급 2는 거부한다. V5 전의 Python은 창을 열지 못하면 진행하지 않는다 [확인] `clew/commands/init.py:35-40`.
- `clew-ui`는 등급 2 변경을 직접 실행하지 않는다. V7 전에는 CLI에 넘기고, V7부터는 같은 `clew-consent`를 쓴다.
- **승인 경로는 동등 이관 대상이 아니다** `(총괄 판단)`. 지금의 터미널 `y`를 Rust로 옮겼다가 지우지 않는다. `clew-consent`를 새로 쓰고 사례에 `intended_change`로 표시한다.
- **한계**: 감사 기록과 1회 허용 표식은 같은 사용자 권한으로 위조할 수 있다. `plan()` 검사는 파일에 기대지 않는다. 대신 같은 계정의 프로세스가 `sync_all()`을 거치지 않고 에이전트 설정 파일을 직접 쓰는 것은 막지 못한다. 실질 경계는 OS 인증뿐이다. 에이전트는 PIN과 비밀번호를 모르기 때문이다. 에이전트 설정 파일을 직접 고치는 것도 이 모델 밖이다 (5.6절).

### 4.9 관측 모델

아래는 기능 변경이다. P11에 따라 해당 명령을 Rust로 옮긴 **뒤에** 다른 커밋으로 넣는다 (V4c).

| 명령 | VER2에서 바뀌는 것 |
|---|---|
| `clew cost` | 스킬 루트 안의 정상 링크 스킬을 센다. `SessionStart` 훅 출력을 센다 |
| `clew cost --actual` | 최근 세션 기록의 첫 `usage`를 기준값으로 쓴다. `통제 가능`과 `통제 불가`로 나눈다. 대화 원문은 저장하지 않는다 |
| `clew status --json` | `schemas/snapshot.json` 형식으로 낸다 |
| `clew doctor` | 훅 오류, 훅 실행 파일의 존재와 해시, 평문 MCP 인증 헤더(값은 읽지 않고 형태만), 남은 `*.bak*`, 미승인 `profile/` 커밋, 개발 직결(`install_mode`가 `dev`), 남은 Python 위임 명령 수, `.py` 검사가 꺼졌는지(4.13절), `clew` 이름 충돌을 표시한다 |
| `clew weekly` | 위 감사 항목의 주간 요약을 더한다 |

- 새 코드의 자리는 `clew-observe`다 (4.3절). `cost --actual`은 `cost_actual` 모듈이다. `doctor` · `weekly`의 감사 항목은 `audit` 모듈이다. 작업은 V4-11 ~ V4-14다.
- 이 표의 "감사 항목"은 `doctor`가 보여 주는 점검 항목이다. 승인의 **감사 기록**(`clew-consent`, 4.8절)과 다른 것이다.
- 평문 인증 헤더는 값을 읽지 않는다. 키 이름과 값의 형태(환경 변수 참조인지)만 본다.

### 4.10 `clew-sh` 모델

| 항목 | VER2 | 현재 [확인] |
|---|---|---|
| 파괴 명령 | 실행하지 않는다. "기본 셸 도구로 실행하라"고 안내한다 (결정 D1 확정) | 검사 없음 (`clew_guard.rs`는 비밀 읽기와 sleep만 본다) |
| 가드 시점 | 확장 전 1회 + **외부 실행 직전 확장된 `argv` 전체** | 확장 전 1회 (`shell/exec.rs:5502`) |
| 실행 파일 탐색 | 경로 구분자가 없는 이름은 PATH만 찾는다 | 현재 폴더를 먼저 찾는다 (`runner_win.rs:528, 554`) |
| SSRF 허용 대역 | 서버 프로세스의 환경 변수만 읽는다 | 명령 줄의 셸 변수로 넓힐 수 있다 (`exec.rs:4241`, `web.rs:349`) |
| 가드 해제 | `CLEW_SH_GUARD` 환경 변수를 읽지 않는다 (V0). 끄는 수단이 필요하면 MCP 등록 인자로만 둔다. `doctor`가 그 인자를 보인다 | `CLEW_SH_GUARD` (`clew_guard.rs:11`) |
| 쓰기 울타리 | 기본은 세션 `cwd`의 git 최상위 폴더. 추가 경로는 등록 인자 `--allow-write` | 없음 (`shell/fence.rs:33-53`) |
| 판정 코드 | `clew-security` 크레이트를 프로세스 안에서 부른다 | 자체 구현 (`clew_guard.rs:22-78`) |
| `cmd /c` 페이로드 | `^`를 지운 문자열로 다시 검사한다. 해석하지 못하면 차단한다 | `tokenize_simple`이 `^`를 처리하지 않는다 (`clew_guard.rs:717-756`) |
| 세션 REPL 입력 | 한 번에 보낸 입력 전체를 한 단위로 검사한다 | 줄 단위로 검사한다 (`clew_guard.rs:484-507`) |
| 하드링크 | 링크를 만드는 명령의 원본이 비밀 경로면 차단한다 | 검사 없음 |
| `fetch`의 루프백 | 기본 차단. 등록 인자 `--allow-loopback`을 준 서버만 허용한다 (결정 D12) | 기본 허용. 공개 진입점 3개가 모두 `allow_local_initial = true`를 넘긴다 (`web.rs:1441-1456, 1490-1494`) |

- 표의 마지막 4행(`cmd /c` 페이로드 · 세션 REPL 입력 · 하드링크 · `fetch`의 루프백)은 SEC-21이다. Carbon이 재현했고 총괄이 코드에서 확인했다 (C3 4절).
- "등록 인자"는 에이전트 설정의 MCP 등록에 적는 `clew-sh`의 실행 인자다. 명령 줄이나 환경 변수로는 줄 수 없다. 바꾸는 일은 등급 2다 (V5부터. 그 전에는 사람이 설정 파일을 직접 고친다).
- 기존 Rust 자산은 4.5절의 규칙대로 **추출한 뒤 승격한다** `(총괄 판단)`. `clew-ui`의 `fs_safe.rs`는 `clew-kernel::atomic`의 출발점이다 (V2-05에서 옮긴다). 옮긴 뒤 `clew-ui`의 옛 구현을 지운다. `clew-sh`의 `atomic_fs.rs`는 `clew-sh`에 남는다 (R2-B-03) `(총괄 판단: 2.3판)`. 이것은 "두 벌 금지"의 예외다. `clew-sh`의 링크 폐포에 `clew-kernel`을 넣지 않으려는 것이다 (4.1절 규칙 8). 이 파일을 쓰는 곳은 `clew-sh` 안의 6개 파일이다 [확인] `tools/clew-sh/src/encoding.rs:19`, `main.rs:3`, `metrics.rs:1087, 1146`, `shell/exec.rs:4308`, `shell/text_ops.rs:13`, `web.rs:21, 882, 883, 941`. `shell/fence.rs`는 `clew-sh`에 남는다 (V1-09). 울타리는 경로를 풀어 보는 I/O가 있어 `clew-security`(I/O 없음)에 넣지 않는다.
- 네트워크 크레이트(`reqwest`)는 `clew-sh`에만 남는다 [확인] `tools/clew-sh/Cargo.toml:28`. `fetch` 기능 때문이다.
- 울타리는 V1에서 기록만 하는 모드로 넣고, V5에서 차단으로 바꾼다. 허용 경로를 사람이 등록하는 길(등급 2)이 V5에서 생기기 때문이다.
- **한계**: `python -c` 같은 외부 인터프리터가 루트 밖에 쓰는 것은 정적 검사로 다 막을 수 없다. 경고 규칙까지만 둔다.
- **한계**: 이미 만들어진 하드링크, REPL 안에서 조합한 경로, 외부 프로그램(`curl` 등)의 루프백 접속은 막지 못한다 (5.6절).

### 4.11 UI 모델

| 시기 | `clew-ui`가 하는 일 |
|---|---|
| V0 | 토글러가 끄기에 `--yes`를 쓰지 않는다 (V0-17). CLI가 사람 확인을 띄운다. 켜기는 `--yes`를 그대로 쓴다. 바꿀 계획이 있으면 반영만 거부되고 안내가 나온다. 훅과 선택 기능 파일은 쓴다 (V0-18, C4 F-01) [확인] `toggler/mod.rs:32-58, 67-72` |
| V3 | 워크스페이스에 들어온다. 빌드 경로가 바뀐다. 스캐너가 새 훅 명령(`clew-hook.exe`)을 clew 관리 훅으로 알아본다 (C3 D-09). 지금은 `clew-hook.py`와 `-m clew.hook`만 알아본다 [확인] `scanner/hooks.rs:115-117` |
| V4 | Python shim 대신 `~/.clew/bin/clew.exe`를 부른다 [확인] 현재는 `toggler/mod.rs:33`이 shim을 실행한다 |
| V5 | 토글러가 켜기에도 `--yes`를 쓰지 않는다 (V5-09). 등급 2는 CLI가 OS 인증을 띄운다 |
| V7 | 자체 스캐너와 토글러를 `clew-observe` · `clew-kernel::settings_edit` · `clew-install` 호출로 바꾼다. 스캐너와 설정 편집기가 한 벌이 된다. 상태를 바꾸는 IPC는 `Preview → Apply` 2단계로 한다 |

- 한 벌로 합칠 때 어느 구현을 남길지는 V4 spec에서 정한다 `(총괄 판단)`. `clew-ui`의 Rust 스캐너를 `clew-observe`의 출발점으로 쓸 수 있다. 기준은 흑상자 사례 통과다.
- 토글러가 `fingerprint`와 `ui-disabled/hooks.json`에 결합돼 있다 [확인] `tools/clew-ui/src/model.rs:139-142, 184-189`. V7에서 이 상태 파일을 `schemas/`에 올린다.

### 4.12 이관 방식

#### 전면 진입점

```
clew <cmd> [args]
  └ ~/.clew/bin/clew.exe
       ├ commands.json에서 <cmd>의 소유자를 찾는다
       ├ rust   → 직접 처리한다
       └ python → runtime.json의 절대 경로 Python을 실행한다
                  <python> -I -X utf8 <root>/clew-cli.py <cmd> [args]
                  stdin · stdout · stderr를 그대로 잇고 종료 코드를 그대로 돌려준다
```

- `<python>`은 `runtime.json`의 `python` 키다. `<root>`는 `runtime.json`의 개발 트리 루트 키다 (4.7절). 그 키가 검사를 통과하지 못하면 위임을 거부한다 (4.7절의 "개발 트리 루트 키").
- 위임할 때 `PYTHON*` 환경 변수를 지운다. Python이 없으면 "이 명령은 아직 Python이 필요하다"고 알리고 실패한다.
- `CLEW_*` 환경 변수는 통과 목록에 있는 것만 넘긴다 (C3 M-06). 지금 Python이 읽는 것은 `CLEW_LANG` · `CLEW_NO_WINDOW` · `CLEW_SAFETY_MODE` · `CLEW_SH_EXE` 4종이다 [확인] `rg -o "CLEW_[A-Z_]+" clew -g "*.py"`. `CLEW_TEST_NOW`는 임시 HOME일 때만 넘긴다 (4.8절). 목록에 없는 변수가 생기면 사례가 실패하도록 목록을 `commands.json` 옆에 둔다.
- `commands.json`은 빌드 시 내장한다. 실행 중에 소유자를 바꿀 수 없다.
- Python 위임은 V4부터 V6까지 있다. V7에서 없어진다.

#### 소유 이전은 커밋 1개다

1. 그 명령의 사례가 Python 구현에서 녹색이다 (이미 녹화돼 있다).
2. Rust 구현이 같은 사례를 통과한다.
3. `commands.json`의 한 줄을 `rust`로 바꾼다.
4. Python 진입점에서 그 명령을 뗀다. `clew/__main__.py:6`의 `COMMANDS`에서 이름을 지운다. 그 명령만의 단위 시험을 지운다.
5. 파일은 **닿지 않는 것만** 지운다. `tools/verify.py`의 도달성 검사가 남은 Python 진입점(남은 명령과 훅)에서 import를 따라가 닿지 않는 모듈을 보고한다 (V2-08, R2-M-09). 그 모듈과 그 시험을 같은 커밋에서 지운다. `clew/commands/`와 `clew/core/`에 같은 규칙을 쓴다.

되돌릴 때는 이 커밋을 되돌린다. Python이 다시 소유한다.

`tools/verify.py`의 AST 검사는 2개다 (R2-M-09). 둘 다 Python으로 쓴다. Python을 지울 때 함께 없어진다 (V7-03).

| 검사 | 실패 조건 | 기준선 |
|---|---|---|
| 동결 검사 (P12) | 역방향 간선이나 순환이 기준선보다 늘었다 | 역방향 9건 · 순환 4건 (4.3절) |
| 도달성 검사 | 남은 진입점에서 닿지 않는 모듈이 기준선보다 늘었다 | V4-15 전의 미연결 2건: `scan_events`, `rank_lesson_hits` [확인] `rg -n "scan_events\|rank_lesson_hits" clew -g "*.py"` → 정의 2줄뿐 |

#### 명령 모듈이 남는 경우 (C3 D-01)

- 다른 Python 명령이 아직 import하는 명령 모듈은 지우지 않는다. 해당 모듈은 `pending`(V4b에 소유 이전, V6까지 6개 명령이 쓴다), `init`(V5, V6까지 14개 명령이 쓴다), `doctor`(V4b, `init`이 쓴다)다 (4.3절).
- 남은 모듈은 라이브러리로만 쓰인다. CLI로는 닿지 않는다. "한 명령 = 한 소유자"의 뜻은 "CLI로 닿는 구현이 1개"다.
- 같은 일을 하는 도우미가 두 언어에 함께 있는 기간이 생긴다. 어긋남은 두 가지로 막는다.
  - 대기열 정리(`pending`): 대기열 파일의 형식과 정리 규칙을 이중 커널 규칙으로 묶는다.
  - 확인 함수(`init`): V0에서 `confirm`이 `confirm_human` 방식으로 받는다 (V0-26). V5에서 Python의 `confirm` · `confirm_human` · `ask_consent`를 `clew.exe`의 확인 하위 명령을 실행하는 얇은 함수로 바꾼다 (V5-14). 남은 Python 명령도 등급제를 따르게 된다. 이것을 하지 않으면 무인 경로 ⑧과 대화형 터미널의 `y`가 V6까지 열려 있다 (4.8절).

#### 이중 커널 규칙 (V3 ~ V7 동안 두 언어가 같은 파일을 읽고 쓴다)

| 규칙 | 내용 |
|---|---|
| 형식은 계약이다 | `state.json` · `profile.json` · `runtime.json` · 신호 파일 · 관리 구간 표식의 형식을 `schemas/`에 적는다. 두 구현이 같은 골든 파일을 읽고 쓰는 시험을 돈다 |
| 같은 잠금을 쓴다 | `~/.clew/clew.lock`. 기다리지 않는 배타 잠금이다. Python은 Windows에서 `msvcrt.locking(LK_NBLCK, 1)`로 위치 0의 1바이트를, POSIX에서 `fcntl.flock(LOCK_EX \| LOCK_NB)`로 파일 전체를 잠근다 [확인] `clew/core/lock.py:52-58`. Rust는 OS마다 같은 프리미티브와 같은 범위를 쓴다. POSIX에서 `fcntl` 레코드 잠금을 섞지 않는다 (C3 M-05). 두 구현이 실제로 서로 막는지는 [미확인] (V2-04) |
| 쓰기는 원자 교체다 | 임시 파일에 쓰고 교체한다. 링크 · 정션 · 하드링크는 거부한다 |
| 모르는 필드는 지키고 넘긴다 | 한쪽이 더한 필드를 다른 쪽이 지우지 않는다 |
| 형식을 바꾸지 않는다 | V3 ~ V7 동안 공유 파일의 형식 변경은 두 구현을 같은 커밋에서 바꿀 때만 한다 |

#### 흑상자 사례

```
tests/conformance/cases/<명령 또는 훅>/<사례 이름>/
  setup/        임시 HOME에 복사할 파일 (에이전트 설정 · profile 저장소 틀)
  cmd.json      { "argv": [...], "stdin": "...", "env": {...}, "now": "2026-01-01T00:00:00" }
  expect/       exit_code · stdout.txt · stderr.txt · files/ (실행 뒤 파일 상태)
  meta.json     { "intended_change": null, "decision": null }
```

- 러너는 `cargo xtask conformance --impl <이름 또는 실행 파일 경로>`다. Rust로 쓴다. Python이 없어진 뒤에도 남는다.
- `--impl`의 이름은 3개다 (R2-N-01). `python`은 저장소의 `clew` 패키지(`-m clew`)와 `clew-hook.py`를 Python으로 실행한다. 런처 `clew-cli.py`는 V4-02가 만든다. 그 뒤에는 CLI 사례를 런처로 실행한다. `clew-hook`과 `clew`는 `target/` 아래의 그 실행 파일이다. 경로를 주면 그 실행 파일을 쓴다.
- 러너는 임시 HOME을 만들고, `setup/`을 복사하고, 명령을 실행하고, 결과를 정규화해 `expect/`와 비교한다.
- 정규화 대상: 임시 HOME 경로, 경로 구분자, 줄바꿈, 시각, 커밋 해시.
- 시각은 `CLEW_TEST_NOW`로 고정한다. 이 변수는 임시 HOME일 때만 동작한다 (4.8절).
- 등급 2의 성공 경로는 사례로 돌리지 못한다. 사례는 거부 경로만 본다 (4.8절의 "임시 HOME").
- **녹화는 Python 구현이 한다.** 각 단계의 첫 작업이 그 단계 명령의 사례 녹화다. 리뷰어가 사례 목록을 그 명령의 Python 시험 파일과 대조한다. 대조표는 `tests/conformance/test_map.json`이다 (V2-13).
- 녹화할 때 명령 모듈과 그 의존 모듈의 줄 적중률을 재서 보고한다 `(총괄 판단)`. 수단은 `coverage`다 (V2-13. 개발 · CI 전용이며 배포물에 넣지 않는다). 하한은 80%다 (8장). 못 미치면 사례를 더하거나 닿지 않는 줄의 이유를 적는다.
- 의도한 동작 변경은 `meta.json`의 `intended_change`에 이유를 적고 `docs/결정_기록.md`의 항목을 가리킨다. 리뷰어가 승인한 것만 인정한다.
- `region`과 `settings_edit`는 사례에 더해 **속성 시험**(관리 구간 밖 바이트 불변)과 **차등 시험**(같은 무작위 입력에 대한 두 구현의 출력 비교)을 돈다.

### 4.13 Rust에 그대로 없는 기능

Python 표준 라이브러리가 주던 기능 가운데 Rust에 같은 것이 없는 항목이다 (C3 D-03 · D-05 · M-04). 2판은 이것을 각 단계의 spec으로 미뤘다. 2.1판부터 방향을 여기서 정한다.

| 기능 | Python의 쓰임 [확인] | Rust에서 | 단계 |
|---|---|---|---|
| `.py` 구문 검사 | `clew/core/hooks/verify_gate.py:12, 107`(`py_compile.compile`), `clew/commands/shield.py:5, 54` | 사용자 PC의 Python이 있으면 그것으로 검사한다. 없으면 건너뛰고 1줄로 알린다 (결정 D10) | V3 (`verify_gate`), V6 (`shield`) |
| `.py` 심볼 추출 | `clew/core/symbol_pack.py:3, 10`(`ast.parse`. 최상위 함수 · 클래스 · 직속 메서드) | 위와 같다. 같은 Python에 내장 스크립트를 넘기고 JSON으로 받는다 | V4b (`probe pack`) |
| 전후방 탐색 정규식 | `clew/core/` 아래의 6개 파일 16줄: `guard.py`(9줄), `settings_edit.py:22-23`, `legacy.py:14-15`, `region.py:12`, `safety_policy.py:46`, `vault_search.py:349` | 탐색 없는 패턴 + 일치 뒤의 경계 검사 함수. 패턴마다 말뭉치 사례를 둔다 | 각 모듈을 옮기는 단계 |
| 역참조 정규식 | `clew/core/hooks/token_gate.py:28`(here-doc 구분자) | 손으로 쓴 스캐너 | V1 (`PreToolUse` 뼈대) |
| 전문 검색 | `clew/core/vault_search.py:12, 24, 50, 169-170`(FTS5 `tokenize='trigram'`. 1 ~ 2글자는 `LIKE`) | **측정 뒤에 정한다** (R2-M-11). 먼저 색인 없이 볼트를 훑는 검색의 시간을 잰다 (V6-09). 목표 안이면 SQLite를 넣지 않는다. 밖이면 SQLite를 묶어 넣는다 (FTS5와 trigram이 든 빌드). 그때는 색인 파일이 호환되는지 확인한다. 안 되면 다시 색인한다 | V6 |
| 확인 창 | `clew/commands/confirm_window.py`(`tkinter`) | `clew-platform`의 네이티브 대화 상자 | V5 |
| TOML을 바이트 보존으로 고치기 | `settings_edit`의 Codex 설정 편집 | `toml_edit` + 관리 구간 밖 바이트 불변 속성 시험 | V5 |

#### `.py` 검사의 정책 `(결정 D10. 세부는 총괄 판단)`

- **`.py` 검사**는 위 표의 첫 두 행을 묶은 낱말이다 (R2-M-26). 구문 검사(`verify_gate`, `shield`)와 심볼 추출(`probe pack`)이다. 둘 다 사용자 PC의 Python을 빌려 쓴다. 다른 절은 이 낱말을 쓴다.
- 구문 검사의 뜻은 "이 PC의 Python에서 컴파일되는가"다. 내장 파서는 문법 버전이 고정되어 그 뜻과 어긋난다.
- Python은 PATH에서만 찾는다. 현재 폴더와 작업 폴더는 찾지 않는다. 찾은 절대 경로를 `-I -X utf8`로 실행한다. `PYTHON*` 환경 변수를 지운다. 시간 제한을 건다.
- 검사 대상 파일은 실행하지 않는다. 컴파일과 파싱만 한다. 지금도 그렇다.
- 파일 여러 개를 Python 1회 실행으로 검사한다.
- G7은 유지된다. Python이 없어도 clew는 돈다. 이 검사만 꺼진다. `doctor`가 "Python 없음: `.py` 검사 꺼짐"을 표시한다.
- 대안은 Rust로 쓴 Python 파서 크레이트를 넣는 것이다. Python 없이도 검사가 된다. 대신 의존이 늘고, 훅 실행 파일이 커지고, 새 문법을 따라가야 한다.

#### 정규식의 정책

- 엔진은 탐색 없는 선형 시간 엔진 1개만 쓴다. 후보는 `regex`와 `regex-lite`다. V1에서 훅의 기동 시간을 재서 고른다.
- 경계 검사는 패턴 옆의 작은 함수로 쓴다. 예: 전자우편 패턴은 일치 위치의 앞 글자가 `[A-Za-z0-9._%+-]`가 아닌지 코드로 본다.
- Python 패턴과 새 패턴의 판정이 같은지는 말뭉치와 차이 목록으로 확인한다 (V1-08).

---

## 5. 보안 계획

### 5.1 위협 모델

| ID | 공격자 | 예 |
|---|---|---|
| T-A | 프롬프트 주입된 에이전트 | 규칙을 스스로 승인한다. 안전 훅을 끈다. 비밀 파일을 읽는다 |
| T-B | 악성 저장소 | 현재 폴더의 `git.exe` · `py.cmd`, `.mcp.json`의 `env`, 조작된 `HANDOFF.md` |
| T-C | 악성 팩 · 변조된 릴리스 · 오염된 의존 크레이트 | 원격 HEAD 변조, 검증 없는 실행 파일, 빌드 스크립트가 든 의존성 |
| T-D | 같은 PC의 다른 프로세스 · 환경 변수 | `PYTHONPATH`, `.pth`, 영속 환경 변수, 실행 파일 옆의 DLL |
| T-E | 같은 PC의 다른 사용자 | `%TEMP%` 파일 선점 |

- **막는 범위** (결정 D13, ADR-28): T-A에서 이 계획이 막는 것은 **에이전트의 실수와 단발 오동작**이다. 표식 · 설정 · 기록 파일을 일부러 위조하는 에이전트는 막지 못한다. 그 한계는 5.2절과 5.6절에 적는다.
- 보호를 낮추는 변경(등급 2)은 이 범위 안에서도 OS 인증을 요구한다 (4.8절).
- `T-A ~ T-E`는 공격자 번호다. 시험 층 `T0 ~ T4`(8장)와 다른 것이다.

#### 공격자별 막는 범위 (R2-N-05) `(총괄 판단: 2.3판)`

| 공격자 | 범위 | 막는 것 | 막지 않는 것 |
|---|---|---|---|
| T-A | 부분 | 실수와 단발 오동작. 보호를 낮추는 변경은 OS 인증이 막는다 | 파일을 일부러 위조하는 것 (5.2절, 5.6절) |
| T-B | 부분 | 현재 폴더의 실행 파일이 잡히는 것 (SEC-08 · SEC-12 · SEC-14 · SEC-25). 훅의 Python이 현재 폴더의 모듈을 읽는 것 (SEC-02, V0-10). `.mcp.json`의 `env`로 `clew-sh` 가드를 끄는 것 (SEC-07, ADR-09) | 조작된 문서의 지시. 에이전트가 그 지시를 따르면 T-A가 된다. `.mcp.json`이 주는 그 밖의 환경 변수는 에이전트의 신뢰 확인에 맡긴다 |
| T-C | 부분 | 내려받은 실행 파일의 변조 (SEC-16). 매니페스트 밖 팩의 원격 HEAD 변조 (SEC-16). 알려진 취약 · 금지 의존성 (SEC-22) | 고정한 커밋이나 해시가 가리키는 내용이 처음부터 악성인 경우. 서명 검증 (SEC-24) |
| T-D | 부분 | `PYTHONPATH` · `.pth` (V0의 `-I`, V3의 네이티브 훅). 환경 변수로 가드 모드를 내리는 것 (SEC-10) | 같은 계정의 프로세스가 파일을 직접 고치는 것. T-A와 같은 한계다 (5.2절). 실행 파일 옆의 DLL은 [미확인]이다 (V2-09) |
| T-E | 막음 | `%TEMP%` 파일 선점 (SEC-18). `~/.clew/bin/`은 소유자 전용 ACL이다 | 관리자 권한을 가진 다른 사용자는 범위 밖이다 |

### 5.2 신뢰 경계와 한계

- 에이전트는 사용자와 **같은 OS 계정**으로 돈다. 파일을 고치고, 환경 변수를 심고, 창을 누를 수 있다.
- 그래서 T-A를 완전히 막는 수단은 이 구조 안에 없다. VER2가 하는 일은 세 가지다.
  1. **우연과 저비용 우회를 없앤다.** 플래그 하나, 환경 변수 하나로 가드가 꺼지지 않게 한다.
  2. **사람만 아는 것을 요구한다.** 보호를 낮추는 변경에 OS 인증을 건다.
  3. **흔적을 남긴다.** 감사 기록과 `doctor`가 미승인 변경을 보여 준다.

### 5.3 발견 → 조치 → 단계

- 이 표는 숙의에서 고른 발견이다. `F1` · `C1`의 보안 발견 전부를 SEC 번호와 닫는 작업에 잇는 커버리지 표는 `research/56_VER2/보고/보안_커버리지.md`에 있다 (V0-23). 그 표에서 빠진 발견 1건이 나왔다. SEC-25로 더했다 `(V0-23)`.
- "단계" 칸은 조치가 들어가는 단계다. 여러 단계면 마지막 단계에서 닫힌다.
- "출처 · 확인" 칸의 `[확인]`에는 파일과 줄을 적었다. 보고서 번호만 있는 행은 `[1차 점검]`이다 (R2-M-25).

| ID | 심각도 | 발견 | 조치 | 단계 | 출처 · 확인 |
|---|---|---|---|---|---|
| SEC-01 | 상 | `clew-sh`로 실행하면 파괴 명령이 확인 없이 돈다 | `clew-sh`에 파괴 규칙을 넣는다 (V0 최소 규칙, V1 정본) | V0 · V1 | F1 S1 [1차 점검] |
| SEC-02 | 상 | 설치된 훅 · MCP · shim이 개발 트리를 실행한다 | 훅에 `-I`를 건다 (V0). 훅과 MCP를 고정 진입점으로 뗀다 (V3). CLI의 Python 위임은 V7에서 없어진다. 공개 설치본은 버전 슬롯으로 고정한다 (V8-08, 결정 D19) | V0 · V3 · V7 · V8 | F1 S2, C1 S1 [1차 점검] |
| SEC-03 | 상 | 사람 승인을 건너뛰는 무인 경로 8개. ① `init --yes --without`(가드 끄기) ② `sync --yes` ③ `doctor --fix --yes` ④ `update --yes` ⑤ `mode` 전환 뒤의 자동 반영 ⑥ `evolve --rewrite`(대기 제안 본문을 확인 없이 바꾼다) ⑦ `confirm()`이 파이프로 온 `y`를 받는다 ⑧ `uninstall --yes`. ② ~ ⑤는 모두 반영 길목 `sync_all()`로 모인다 | ① 가드 끄기는 `confirm_human`의 사람 확인을 받는다 (V0-17). ② ~ ⑤ 바뀔 것이 있는데 사람 확인이 없으면 반영을 거부한다 (V0-18, 결정 D17). ⑥ `evolve --rewrite` 앞에 `confirm_human`을 넣는다 (V0-27). ⑦ `confirm()`이 `confirm_human`과 같은 방식으로 받는다. 파이프로 온 `y`를 받지 않는다 (V0-26, 결정 D18). V5 전의 사람 확인은 확인 창의 `승인`이거나 대화형 터미널의 `y`다 (4.8절). ⑧과 대화형 터미널의 `y`는 승인 등급제가 닫는다 (V5-14, 4.8절) | V0 · V5 | C1 S3, C3 D-07, R2-M-04 [확인] `clew/commands/init.py:16-44, 261`, `clew/commands/sync.py:37, 50`, `clew/commands/doctor.py:147-153, 226`, `clew/commands/update.py:14`, `clew/core/modes.py:306`, `clew/commands/evolve.py:37-41`, `clew/commands/uninstall.py:38`, `tools/clew-ui/src/toggler/mod.rs:70-71` |
| SEC-04 | 상 | `clew-sh` 비밀 가드가 확장 전 문자열만 본다 (`.e?v`, `$F`) | 외부 실행 직전 `argv` 재검사 | V0 | F1 S11 [1차 점검] |
| SEC-05 | 상 | 비밀 이름 목록에 `oauth_creds.json` · `mcp_config.json` · `.git-credentials` · `*.bak*`이 없다 | 목록 보강 (V0), 정본으로 이동 (V1) | V0 · V1 | F1 S12, C1 S4 [1차 점검] |
| SEC-06 | 상 | MCP 설정과 그 백업에 평문 인증 헤더가 있다 | 사용자에게 알린다 (5.7절). 가드 목록 (V0), `doctor` 탐지 (V4), 백업 모으기 (V5) | 즉시 · V0 · V4 · V5 | C1 S4 [Carbon 실측] |
| SEC-07 | 상 | `clew-sh`에 쓰기 울타리가 없고 환경 변수로 가드가 꺼진다 | 스위치 삭제 (V0), 울타리 기록 (V1) → 차단 (V5-12) | V0 · V1 · V5 | C1 S5 [1차 점검] |
| SEC-08 | 상 | 훅 · shim 명령이 `cmd` · `py`를 이름만으로 부르고 `/d`가 없다 | 훅은 절대 경로 + `/d /c` (V0-10). shim은 현재 폴더 탐색을 끄는 1줄 (V0-28). 훅이 실행 파일을 직접 부른다 (V3). shim이 `clew.exe`로 바뀐다 (V4) | V0 · V3 · V4 | C1 S2 [확인] `clew/core/settings_edit.py:126-127` |
| SEC-09 | 중 | `safety_policy`가 16KB 초과를 통과시키고 `rg` · `grep` 시작 명령을 면제한다 | 초과는 차단 쪽, 면제 삭제, `rm -rf` 대상 확대 | V0 | C1 S6 [확인] `clew/core/safety_policy.py:51, 57-58` |
| SEC-10 ① | 중 | 에이전트가 `CLEW_SAFETY_MODE=off`로 가드를 끈다 | 환경 변수는 강화 방향만 받는다 (V0-03). V0에서 닫힌다 | V0 | F1 S3 [확인] `clew/core/safety_policy.py:12-13` |
| SEC-10 ② | 중 | 에이전트가 `profile.json`의 `safety_gate_mode`를 내린다 | CLI를 거친 하향은 등급 2다 (V5). 파일을 직접 고치는 것은 **잔여 위험**이다. 훅이 파일을 디스크에서 바로 읽기 때문이다. `doctor`와 `clew-ui`가 모드를 보인다 (5.6절) | V5 · 잔여 | F1 S3, R2-M-06 [확인] `clew/core/safety_policy.py:16-23` |
| SEC-11 | 중 | 훅이 모든 예외를 기록 없이 삼킨다 | `hook_errors` 기록 + `doctor` 1줄 | V0 | F1 S5 [1차 점검] |
| SEC-12 | 중 | `evolve --deep`이 동의 없이 외부로 보낸다. 에이전트 CLI(`claude` · `codex`)를 이름만으로 찾아 현재 폴더의 파일이 잡힐 수 있다 | 절대 경로 해석 (V0-13), 외부 전송 동의 = 등급 2 (V6) | V0 · V6 | F1 S6 [확인] `clew/core/evolve_deep.py:49-72` |
| SEC-13 | 중 | Codex 훅이 "미검증"이다. Antigravity의 `token-gate` 훅도 실제 에이전트에서 확인하지 못했다 | `clew-sh`를 거친 명령은 내장 정책이 막는다 (V1). 에이전트의 기본 셸 도구는 훅만 본다. 훅은 V1-10의 탐침과 T3 · T4로 검증한다 (V3) | V1 · V3 | F1 S7 [확인] `clew/core/adapters.py:39-41, 48, 50` |
| SEC-14 | 중 | `clew-sh`가 실행 파일을 현재 폴더부터 찾는다 | PATH만 탐색 | V0 | F1 S13 [확인] `tools/clew-sh/src/runner_win.rs:528, 554, 637` |
| SEC-15 | 중 | `fetch`의 SSRF 허용 대역을 명령 줄에서 넓힐 수 있다 | 서버 환경 변수만 읽는다 | V0 | F1 S14 [1차 점검] |
| SEC-16 | 중 | GUI 내려받기가 `MZ` 2바이트만 검사한다. 매니페스트 밖 팩은 원격 HEAD를 믿는다 | SHA-256 대조 (V0). 팩은 `--commit` 필수 + 등급 2 (V6) | V0 · V6 | C1 S7 [확인] `tools/fetch_gui.py:11, 39-40`, `clew/core/packs.py:158-191` |
| SEC-17 | 중 | `clew-ui`의 변이 IPC 7종에 미리보기 단계가 없다 (제안 승인 · 거절 · 미루기 · 압축 반영, `evolve` 실행, 모드 전환, 팩 올리기). 토글만 `PreviewToggle → ApplyToggle`이다 | 7종을 `Preview → Apply`로 바꾼다 (V7-05). 앞 단계로 당기지 않는다 `(V0-23)`. 규칙을 바꾸는 4종(승인 · 거절 · 압축 반영 · 팩 올리기)은 V0 뒤에 CLI의 확인 창을 거친다. 확인이 없는 3종(모드 전환 · `evolve` 실행 · 미루기)은 보호를 낮추지 않는다. 근거는 `research/56_VER2/보고/보안_커버리지.md` 5절에 있다 | V7 | C1 S8 [확인] `tools/clew-ui/src/ui/bridge.rs:178-183, 184-275` |
| SEC-18 | 하 | 상태 파일이 `%TEMP%`의 예측 가능한 이름이다 | `%LOCALAPPDATA%\clew\run\`으로 옮긴다 | V3 | C1 S9 [확인] `clew/core/hooks/session_length.py:35-37` |
| SEC-19 | 하 | `collaboration.md` 두 벌의 내용이 다르다 | 정본 1곳 + 포인터 1줄. 저장소 밖이라 사용자 승인이 필요하다 | V8 | F1 S9 [1차 점검] |
| SEC-20 | 하 | 백업이 에이전트 설정 폴더에 흩어져 쌓인다 | `~/.clew/backup/`에 10개만 둔다 | V5 | F1 S10 [1차 점검] |
| SEC-21 | 중 | `clew-sh` 가드의 우회 4종. ① `cmd /c` 페이로드의 캐럿(`t^ype .e^nv`) ② 비밀 파일의 하드링크 ③ 세션 REPL에 경로를 두 줄로 나눠 넣기 ④ `fetch`의 루프백 기본 허용 | ① `^`를 지우고 다시 검사한다 ② 링크 생성 명령의 원본을 검사한다 ③ 입력 전체를 한 단위로 검사한다 ④ 기본 차단 + 등록 인자 (결정 D12). 이미 있는 하드링크와 문자열 조합은 잔여 위험이다 (5.6절) | V0 | C3 4절 [확인] `clew_guard.rs:484-507, 717-756`, `web.rs:1441-1456, 1490-1494`. `nlink` 검사는 소스에 없다 [확인] `rg -n "nlink" tools/clew-sh/src/clew_guard.rs` → 0건 |
| SEC-22 | 중 | 공급망 검사가 없다. `clew-sh`(의존 20개 이상, 네트워크 포함)는 CI에서 빌드도 시험도 하지 않는다 | `cargo deny` · `cargo audit` · `--locked`를 CI와 T0에 넣는다 | V2 | 2판 [확인] `.github/workflows/`, `tools/clew-sh/Cargo.toml:13-35` |
| SEC-23 | 중 | 설치된 실행 파일이 맞는 파일인지 확인할 수단이 없다. MCP 등록이 빌드 폴더를 직접 가리킨다 | 설치할 때 해시를 `runtime.json`에 적고 `doctor`가 대조한다 (V3-06 · V3-12). `doctor` · `weekly`의 감사 항목에 넣는다 (V4-13). 공개 설치본에서는 슬롯의 `manifest.json`이 그 자리를 대신한다 (V8-08, 결정 D19) | V3 · V4 · V8 | 2판 [확인] `~/.codex/config.toml:49-50` (등록 명령이 개발 트리의 `tools/clew-sh/target/release/clew-sh.exe`다). 다른 두 에이전트의 등록 값은 [1차 점검]이다 |
| SEC-24 | 하 | 실행 파일에 서명이 없다 | 범위 밖. 해시 대조로 보완한다 (5.6절 · R-17) | — | 2판 |
| SEC-25 | 중 | Python 코어가 `git`을 이름만으로 부른다. Windows는 환경 변수 `NoDefaultCurrentDirectoryInExePath`가 없으면 현재 폴더의 `git.exe`를 먼저 실행한다. 사용자가 자기 터미널에서 돌리는 `clew` 명령이 이 조건이다. `clew edit`의 `notepad`와 Python 탐침의 `py`도 이름 호출이다 `(V0-23)` | Python 진입점 2곳이 시작할 때 그 변수를 넣는다. `clew.cmd` shim에도 넣는다 (V0-28, 사용자 결정 D21). Rust로 옮긴 `git` 호출은 절대 경로를 쓴다 (4.4절, V4-03 · V6-03) | V0 | C1 S2 [확인] `clew/core/profile_repo.py:43-46`, `clew/core/hooks/verify_gate.py:24-25`, `clew/core/project_rules.py:36-37`, `clew/core/diff_probe.py:119-124`, `clew/commands/proof.py:25-26`, `clew/commands/relay.py:17-18`, `clew/commands/shield.py:15-17`, `clew/commands/edit.py:28, 33`, `clew/core/adapters.py:100`. 실험은 `research/56_VER2/보고/보안_커버리지.md` 4.1절에 있다 [확인] (E3, 이 PC) |

### 5.4 Rust 종착이 닫는 것과 여는 것

| 구분 | 항목 | 조치 |
|---|---|---|
| 닫는다 | Python 런타임 공격면 (`PYTHONPATH`, `.pth`, 현재 폴더의 모듈, `py` 이름 탐색) | V3에서 훅 경로가 없어진다 (`verify_gate`의 `.py` 검사 제외. 결정 D10). V7에서 clew 자신의 Python 실행이 없어진다. `.py` 검사만 남는다 (아래 "남는다" 행, 4.13절) |
| 닫는다 | 가드 구현 5벌의 어긋남 (Python `guard` · `safety_policy`, Rust `clew_guard.rs`, TS 2개) | `clew-sh`와 TS 2개는 V1에 정본을 읽는다. Python 2벌은 쓰는 코드가 모두 옮겨 간 뒤에 없어진다. `safety_policy`는 V3-08, `guard`는 V7-02다 (R2-B-04). 그때까지 말뭉치와 차이 목록으로 어긋남을 잰다 (V1-08) |
| 닫는다 | 스캐너 · 설정 편집기 2벌의 어긋남 | 한 벌 (V7) |
| 줄인다 | `cmd /c` 래퍼의 해석 차이 (캐럿, `%` 확장) | 직접 호출을 받는 에이전트는 래퍼를 뗀다 (V3). 못 받는 에이전트는 시스템 폴더 절대 경로의 래퍼를 남긴다. V1-10의 결과에 따른다 (C3 D-10) |
| 남는다 | `.py` 검사가 사용자 PC의 Python을 실행한다 (결정 D10) | PATH만 찾는다. 절대 경로 + `-I`. 대상 파일은 실행하지 않는다. 없으면 건너뛴다 (4.13절) |
| 연다 | 의존 크레이트의 공급망 | `Cargo.lock` 고정, `--locked`, `cargo deny`(출처 · 라이선스 · 금지 목록), `cargo audit` (V2). 의존 추가는 리뷰 항목이다 |
| 연다 | 설치된 실행 파일의 교체 | 해시 + `doctor` 대조. 해시의 자리는 V3 ~ V7에는 `runtime.json`이고 V8부터는 슬롯의 `manifest.json`이다 (4.7절). 같은 계정이면 둘 다 바꿀 수 있다. 탐지 비용을 높일 뿐이다 |
| 연다 | 실행 파일 옆 DLL 심기 | `~/.clew/bin/`을 소유자 전용 ACL로 둔다. ACL이 막는 것은 다른 사용자(T-E)다. 같은 계정의 프로세스(T-D)는 막지 못한다. 시스템 폴더만 찾는 링커 설정은 [미확인] (V2-09) |
| 연다 | 설치본을 읽어서 확인하기 어려워진다 | 릴리스마다 소스 태그와 해시를 적는다. 빌드는 CI만 한다 |

### 5.5 보안 기본값

| 항목 | v1 | VER2 |
|---|---|---|
| 가드의 크기 초과 · 해석 실패 | 통과 | 위험 판정과 같게 다룬다. `warn`은 경고, `deny`는 차단이다 (V0-02) |
| 파괴 명령 | `warn` | `deny` + 사람 확인 뒤 1회 허용 (결정 D1). `deny`는 V5-16에서 올린다 (결정 D15) |
| 가드 해제 환경 변수 | 있음 | 없음. 강화 방향만 받는다 |
| 보호를 낮추는 무인 플래그 | 됨 | 안 됨 |
| 훅 실행 | `py -X utf8` + `cmd /c` | 네이티브 실행 파일. 직접 호출을 받는 에이전트는 래퍼 없이 부른다 (이관 전까지 `-I -X utf8`) |
| `PreToolUse`의 파괴 명령 가드 | 선택 기능을 켠 설치에서만 돈다 | 기본 포함 (V3-11, 결정 D11). V3은 `warn` + 기록이다 |
| `clew-sh` `fetch`의 루프백 | 기본 허용 | 기본 차단 + 등록 인자 (결정 D12) |
| 설치본 | 개발 트리 직결 | 고정 진입점 + 파일 해시 (V3부터). 공개 설치본은 버전 고정 슬롯이다 (V8-08, 결정 D19) |
| 훅 · CLI의 네트워크 코드 | 규칙 없음 | 0. `xtask layers`가 막는다 |
| 의존성 | 검사 없음 | lock 고정 + `deny` + `audit` |
| 외부 전송 (`evolve --deep`) | 동의 확인 없음 | 기본 꺼짐, 등급 2 동의 뒤 켬 |
| 내려받은 실행 파일 | 앞 2바이트 검사 | 고정 태그 + SHA-256 |
| 백업 | 설정 폴더마다 누적 | 한 곳, 10개, 비밀 가드 대상 |

위 표의 "VER2" 칸은 종착 상태다. 가드의 동작은 단계마다 다르다. 아래 표가 그 기준이다 (결정 D11 · D15, ADR-30).

#### 모드 × 판정 (R2-M-01) `(총괄 판단: 2.3판)`

판정은 `clew-security`가 낸다. 모드는 그 판정을 훅의 동작으로 바꾼다. 이 표가 유일한 기준이다. 다른 절은 이 표를 가리킨다.

| 판정 | 뜻 | 모드 `off` | 모드 `warn` | 모드 `deny` |
|---|---|---|---|---|
| `allow` | 걸린 규칙이 없다 | 통과 | 통과 | 통과 |
| `warn` | 주의할 명령이다 | 통과 | 통과 + 경고 + 기록 | 통과 + 경고 + 기록 |
| `ask` | 사람 확인이 필요하다. 파괴 명령과 해석이 불확실한 명령이다 | 통과 | 통과 + 경고 + 기록 | 차단 + 허용 방법 안내. 1회 허용 표식이 맞으면 통과한다 (V5-12) |
| `block` | 허용 수단이 없다. 크기 한도 초과가 여기다 | 통과 | 통과 + 경고 + 기록 | 차단. 표식을 읽지 않는다 |

- 모드 `off`는 판정을 하지 않는다. 그래서 모두 통과다.
- 모드 `warn`에서는 `ask`와 `block`도 통과한다. `block`도 모드가 처리한다는 뜻이다.
- 지금의 Python은 판정이 1종이다 (경고 문구가 있거나 없다). 모드 `deny`는 그 판정을 거부로 바꾼다 [확인] `clew/core/safety_policy.py:55-68`, `clew/core/hooks/token_gate.py:277-289`. 판정 4종은 V1의 정본에서 생긴다. Python 훅은 V3-08에서 없어질 때까지 판정 1종으로 남는다.
- 이 표는 훅의 `safety` 핸들러의 표다. **`clew-sh`는 모드를 따르지 않는다.** `clew-sh`는 `ask`와 `block`을 모든 단계에서 거부한다. 표식도 읽지 않는다 (4.10절). `clew-sh`를 끄는 수단은 MCP 등록 인자뿐이다.
- `safety` 핸들러의 오류는 그 모드의 `block`과 같게 다룬다 (4.6절의 `closed`).
- 판정별 응답 형식(에이전트 3종)과 `warn` 판정의 범위는 V1-12에서 확정한다.

#### 단계별 안전 기본값

| 항목 | V0 ~ V2 | V3 ~ V4 | V5부터 |
|---|---|---|---|
| `PreToolUse`의 `safety` 핸들러 | 선택 기능(`token-gate-*`)이다. 기본은 꺼짐이다. 끄는 `init --without`은 `confirm_human`의 사람 확인을 받는다 (V0-17) | 기본 켜짐 (V3-11). 끄는 CLI 경로가 없다 | 기본 켜짐. 모드를 내리는 CLI 경로가 생긴다. 등급 2다 |
| 기본 모드 (`safety.json`의 `default_mode`) | `warn` | `warn` | `deny` (V5-16) |
| 위험 판정 (`ask` · `block`) | 경고하고 통과시킨다 | 경고하고 기록하고 통과시킨다 | 차단한다. `ask`는 1회 허용 표식이 맞으면 통과시킨다 (4.8절) |
| 판정 불가 (16KB 초과 · 해석 실패) | 위험 판정과 같다 (V0-02) | 위험 판정과 같다 | 차단한다 |
| `safety` 핸들러의 오류와 셸 도구의 입력 해석 실패 (R2-M-07) | 통과시키고 `hook_errors`에 적는다 (V0-12) | 통과시키고 기록한다 | 차단 응답을 낸다 (V5-16) |
| 그 밖의 핸들러의 오류 | 통과시키고 `hook_errors`에 적는다 (V0-12) | 통과시키고 기록한다 | 통과시키고 기록한다 (4.6절의 `open`) |
| `clew-sh`의 비밀 읽기 | 거부한다 | 거부한다 | 거부한다 |
| `clew-sh`의 파괴 명령 | 최소 규칙 3개를 거부한다 (V0-09). V1부터 정본 규칙을 거부한다 (V1-05) | 거부한다 | 거부한다. 표식을 읽지 않는다 |
| `clew-sh`의 쓰기 울타리 | V0은 없다. V1은 기록만 한다 (V1-09) | 기록만 한다 | 차단한다 (V5-12) |

- 기본 모드의 자리는 `policy/safety.json`의 `default_mode`다 (4.4절). `profile.json`의 `safety_gate_mode`가 있으면 그 값을 쓴다. `CLEW_SAFETY_MODE`는 강화 방향만 받는다 (V0-03).
- 지금은 `safety_gate_mode`를 바꾸는 CLI 명령이 없다. `profile.json`을 직접 고친다 [확인] `rg -n "safety_gate_mode" clew -g "*.py"` → `clew/core/profile_repo.py:110-111`(값 검사), `clew/core/safety_policy.py:20`(읽기)뿐이다. 그래서 V5 전에 모드를 내리는 길은 파일 편집 하나다. 이것은 잔여 위험이다 (SEC-10 ②, 5.6절).
- 사용자는 V3 ~ V4에도 `safety_gate_mode`를 `deny`로 올릴 수 있다. 다만 그 기간에는 1회 허용 수단이 없다. V5부터는 올리는 것이 등급 0이고 내리는 것이 등급 2다.
- "`safety` 핸들러의 오류"는 훅이 잡을 수 있는 오류다. `deny` 단계에서는 오류를 잡아 차단 응답을 낸다. 다른 핸들러의 오류는 어느 단계에서도 도구 호출을 막지 않는다 (4.6절).
- 훅 프로세스가 응답 없이 죽거나 시간 제한에 걸리면 에이전트의 동작을 따른다. 에이전트마다 통과시키는지는 [미확인]이다 (V1-10 ①). 통과시키는 에이전트는 5.6절의 잔여 위험으로 적는다.
- `warn` 단계에 파괴 명령이 지나가는 위험은 R-27이다.

#### `warn` 기록과 오탐률 (R2-M-02) `(총괄 판단: 2.3판)`

- **`warn` 기록**은 `safety` 핸들러가 `warn` · `ask` · `block` 판정을 낼 때마다 남기는 줄이다. 자리는 `%LOCALAPPDATA%\clew\` 아래의 에이전트별 JSONL 파일이다. 파일 이름과 크기 한도는 V2-03에서 정한다.
- 한 줄의 필드는 시각, 에이전트, 세션, 판정, 규칙 ID, 모드, 비밀 패턴을 가린 명령이다. 스키마는 V2-03이 만든다. 기록은 V3-11이 쓰기 시작한다. `privacy wipe`의 대상이다.
- **오탐률**은 기록된 판정 가운데 사용자가 "정상 명령"으로 분류한 것의 비율이다. 총괄이 기록을 규칙 ID별로 묶어 보고한다. 사용자가 묶음마다 정상인지 고른다.
- 관문 A는 그때까지의 값을 **보고만** 한다. `safety`는 V3-11에 켜지므로 관문 A까지 쌓인 표본이 적다.
- `deny` 전환(V5-16)의 판정 자료는 최소 관찰 기간 N 동안의 기록이다. N은 V3 spec에서 제안한다. 관문 A의 사용자 선택 질문에서 사용자가 정한다 (7.3절).
- V5 실환경 반영의 `결재:` 자료에 이 오탐 자료를 넣는다.

### 5.6 받아들이는 잔여 위험

| 위험 | 받아들이는 이유 | 보완 |
|---|---|---|
| SEC-03이 V5까지 다 닫히지 않는다 | 승인 재설계는 창 · OS 인증 · 감사 기록이 함께 가야 한다. 1판보다 늦어진다 | V0-17 · V0-18 · V0-26 · V0-27이 무인 경로 ① ~ ⑦을 V0에서 막는다 (결정 D17 · D18). ⑧(`uninstall --yes`)과 대화형 터미널의 `y`는 V5-14까지 남는다 (R-09) |
| 대화형 터미널의 `y`를 에이전트가 의사 터미널로 넣는다 | V0-26은 파이프로 온 `y`만 닫는다. stdin이 터미널이면 `y`를 받는다 [확인] `clew/commands/init.py:29-44` | V5-14가 확인을 `clew.exe`의 창 · OS 인증으로 바꾼다. 그때 닫힌다 |
| `update --yes`가 사람 확인 없이 코드를 올린다 | V0-18은 반영만 막는다. 개발 트리의 fast-forward는 남는다 [확인] `clew/commands/update.py:60-67` | 올라온 코드는 `plan()` 검사 때문에 에이전트 설정에 반영되지 않는다. V5-06에서 `update`가 등급 1이 된다 |
| 1회 허용 표식을 에이전트가 위조한다 | 같은 계정이다. 표식 파일도 쓸 수 있다. 표식은 마찰 수단이다 (결정 D13) | 보호를 낮추는 변경(등급 2)은 OS 인증이 막는다. 반영 길목은 표식에 기대지 않는다 (결정 D17). 감사 기록에 남긴다 (R-25) |
| 같은 계정의 프로세스가 `sync_all()`을 거치지 않고 에이전트 설정 파일을 직접 쓴다 | `plan()` 검사는 clew의 반영 길목에만 있다. 파일 쓰기를 막을 수단이 없다 | `doctor`가 관리 구간과 정본의 차이를 보인다. V5부터 `doctor`가 미승인 `profile/` 커밋을 보인다 (4.8절) |
| 에이전트가 설정 파일(에이전트의 훅 설정 · `profile.json`)을 직접 고쳐 훅을 떼거나 모드를 내린다 (SEC-10 ②) | 같은 계정이다. 파일 쓰기를 막을 수단이 없다. 훅은 `profile.json`을 디스크에서 바로 읽는다 | `doctor`와 `clew-ui`가 훅 엔트리의 유무와 모드를 보인다. `clew-sh`의 판정은 훅과 따로 돈다. 모드를 따르지 않는다 (5.5절) |
| `runtime.json`의 Python 경로나 개발 트리 루트를 직접 고친다 | 같은 계정이다. `runtime.json`은 여러 곳이 쓰는 파일이다 (4.7절) | `python` 키를 적는 곳은 `clew/core/install.py:57` 하나다 (V3-12). `doctor`가 두 키를 대조한다. Python 경로는 V7에서 없어진다. 개발 트리 루트는 공개 설치본(V8)에 없다 (R-29) |
| V3 ~ V7에는 버전 되돌리기가 없다 | 슬롯 설치를 V8로 미뤘다 (결정 D19). 그 전에는 이 PC 한 대뿐이다 | 개발 트리에서 이전 커밋을 빌드해 `cargo xtask install`로 다시 설치한다 (6장의 되돌리기 표) |
| 매처 밖의 도구는 훅이 보지 않는다 | 훅은 매처에 맞는 도구 호출에서만 돈다 (4.6절). 매처를 넓히면 훅 횟수가 는다 (G3) | 매처는 지금 값을 그대로 옮긴다 `(총괄 판단)`. `clew-sh`를 거친 명령은 `clew-sh`가 자기 안에서 판정한다 |
| 에이전트의 내장 파일 도구로 비밀 파일을 읽는다 (Claude의 `Read` · `Grep`, Codex · Antigravity의 파일 보기) `(V0-23)` | clew의 기본 설치는 이 도구를 보지 않는다. 훅의 매처 밖이고 `clew-sh`를 거치지 않는다. TS 가드를 따로 설치한 Claude만 비밀 이름을 본다 [확인] `packs/agent-guard/src/secret-rules.ts` | 에이전트 자체의 권한 설정에 맡긴다. Claude의 `Read` · `Grep`을 `safety`의 매처에 넣을지는 V3 spec에서 정한다. V3-09의 측정값을 보고 정한다 |
| `clew-sh` 밖의 MCP 서버와 에이전트의 웹 도구가 파일을 읽거나 밖으로 보낸다 `(V0-23)` | clew의 가드는 자기 훅과 `clew-sh`만 본다 | 외부 MCP의 등록은 V6-04에서 등급 2가 된다 |
| 업그레이드 도중에 훅 파일이 잠깐 없다 (V8부터) | Windows에서 실행 중인 파일은 덮어쓸 수 없어 이름 변경 두 번으로 바꾼다 (4.7절) | `clew-hook`을 맨 먼저 바꾼다. 에이전트가 쉬는 때에 올리라고 안내한다. T3에 "교체 도중 강제 종료" 사례를 둔다 (V8-08). V3 ~ V7의 설치도 같은 이름 변경 순서를 쓴다 (V3 ~ V4는 Python `install`, V5부터는 `cargo xtask install`) |
| 훅 프로세스가 응답 없이 죽으면 통과시키는 에이전트가 있을 수 있다 | 에이전트의 동작이다. clew가 바꿀 수 없다. [미확인] (V1-10 ①) | `safety` 핸들러가 잡을 수 있는 오류는 `deny` 단계에서 차단 응답을 낸다 (5.5절). `hook_errors`와 `doctor`가 보인다 |
| 실행 파일 옆에 DLL을 심는다 | 시스템 폴더만 찾는 링커 설정이 되는지 [미확인]이다 (V2-09) | `~/.clew/bin/`을 소유자 전용 ACL로 둔다. 이 보완이 막는 것은 다른 사용자(T-E)다. 같은 계정의 프로세스(T-D)는 막지 못한다. V2-09의 결과가 "된다"면 이 행을 지운다 |
| 이미 만들어진 비밀 파일의 하드링크를 읽는다 | 링크 수로 막으면 정상 파일(패키지 저장소의 하드링크)도 막힌다 | 링크를 만드는 명령을 막는다 (SEC-21) |
| 세션 REPL 안에서 문자열을 조합해 비밀 경로를 만든다 | 실행 중인 인터프리터의 안은 정적 검사로 볼 수 없다 | 입력 전체 검사 + 경고 규칙 |
| `clew-sh`가 실행한 외부 프로그램이 루프백에 접속한다 | `fetch` 규칙은 내장 기능에만 닿는다 | 경고 규칙 |
| 화면을 조작하는 에이전트가 확인 창을 누른다 | 같은 계정 안에서는 창을 막을 수 없다 | 등급 2에 OS 인증 |
| 감사 기록을 에이전트가 고친다 | 같은 계정이다 | OS 인증이 실질 경계다. 기록은 사고 뒤 추적용이다 |
| 훅 실행 파일을 에이전트가 지우거나 바꾼다 | 같은 계정이다 | `doctor`와 `clew-ui`가 존재와 해시를 본다 |
| 외부 인터프리터가 울타리 밖에 쓴다 | 정적 검사의 한계다 | 경고 규칙 |
| macOS · Linux는 OS 인증이 없다 | 구현 비용이 크다 | 난수 입력. 문서에 약하다고 적는다 |
| 실행 파일에 서명이 없다 | 인증서 비용과 절차가 이 계획 밖이다 | SHA-256 대조. 백신 오탐은 R-17 |

### 5.7 지금 사용자에게 알릴 것 (코드 변경 없음)

`알림:` Carbon의 점검에서 `~/.gemini/config/mcp_config.json`의 서버 2개와 그 백업 3개에 평문 인증 헤더가 있다는 결과가 나왔다 [Carbon 실측]. Fable은 비밀 파일이라 열지 않았다.

권고 순서
1. 해당 서버의 인증값을 환경 변수 참조로 바꾼다.
2. 노출됐을 가능성이 있으면 키를 다시 발급받는다.
3. 백업 파일을 정리한다. 삭제는 사용자가 승인한 뒤에 한다.

`알림:` 이 계획의 1회 허용 표식(V5-12)은 실수를 막는 마찰 수단이다. 같은 계정에서 일부러 위조하는 것은 막지 못한다 (결정 D13). 보호를 낮추는 변경만 OS 인증이 막는다 (V5부터).

`알림:` V0부터 `mode` 전환이나 `update` 뒤에 에이전트 설정에 바뀔 것이 있으면 자동으로 반영하지 않는다. `clew sync`의 확인 창에서 한 번 승인해야 한다 (결정 D17).

---

## 6. 이행 단계

공통 규칙
- 단계마다 브랜치를 따로 판다. 예: `v2/V0-seal`.
- 단계의 끝은 `verify` 녹색 + 흑상자 사례 녹색 + 교차 리뷰 + 사용자 커밋 승인이다. 흑상자 사례는 V2부터 있다. V0 · V1의 끝은 `verify` 녹색으로 판정한다. 시험 층의 단계별 범위는 8장의 표다.
- 실환경(이 PC의 에이전트 설정)에 반영하는 일은 커밋과 **별도의 승인**이다.
- 담당은 `ROLES.md`와 전역 역할 표를 따른다. 구현 = Antigravity → Codex → Claude. 리뷰 = 구현자가 아닌 Claude 또는 Codex.
- 이관 단계(V3 ~ V6)의 첫 작업은 그 단계의 사례 녹화다. V3의 녹화는 V2-07이 미리 한다. 리뷰어가 사례 목록을 확인한 뒤에 구현을 시작한다.
- **`clew-sh` 빌드 주의**: MCP 등록이 개발 트리의 빌드 산출물을 가리킨다 [확인] (SEC-02 · SEC-23). release 빌드를 덮어쓰면 그 순간 실사용에 들어간다. V3 전까지 `clew-sh`는 다른 `--target-dir`에서 빌드하고 시험한다. 명령은 `cargo build --release --locked --target-dir <개발 트리 밖의 폴더>`다. **반드시 `tools/clew-sh` 폴더에서 돌린다.** 다른 폴더에서 `--manifest-path`로 부르면 cargo가 `tools/clew-sh/.cargo/config.toml`을 읽지 않는다. 그러면 `crt-static`이 빠진다 [확인] (E2, 작은 크레이트로 실험했다. 2026-12-23). 교체는 실환경 반영 승인 뒤에 한다.
- **파일 열의 표시**: (신)은 새로 만드는 파일, (수)는 고치는 파일, (삭)은 지우는 파일이다. 표시가 없으면 다음을 따른다. `crates/` · `apps/` · `xtask/` · `tests/conformance/` · `tests/contract/`와 루트의 `Cargo.toml` · `deny.toml` · `rust-toolchain.toml`은 처음 나올 때 (신)이다. `clew/` · `tools/` · `tests/test_*.py` · `.github/`는 (수)다. (삭)은 항상 적는다. 삭제는 `결재:`를 받는다 (7.3절).
- **검증 · 승인 표**: 단계마다 작업표 아래에 둔다. 작업 묶음별로 검증 명령과 승인을 적는다. 승인 칸의 "커밋"은 단계 끝의 커밋 승인에 묶인다는 뜻이다.
- **파일 열의 경로**: 저장소 루트부터 적는다 (R2-M-21). 파일 이름만 적거나 개수만 적지 않는다.
- **V4 이후의 작업표**: 파일 열이 크레이트 단위다. 단계 spec에서 파일 단위로 다시 푼다 (D14, R-28).
- **2차 검토의 반영 범위** (결정 D20, R2-M-27): 2차 검토의 실행 항목 43개를 본문에 모두 넣었다 (부록 A의 대조표). V4 이후의 세부는 앞 단계의 결과에 따라 단계 spec에서 다시 바뀔 수 있다. 형식 초안과 절차는 단계 spec이 생길 때 그 spec으로 옮긴다. 작업표는 이 문서에 둔다 (D14).
- **관문**: V3 끝과 V5 끝에 있다 (7.3절). 사용자가 고르기 전에는 다음 단계를 시작하지 않는다.

### V0 — 긴급 봉합

- **목적**: 적색 시험을 복구하고, 플래그나 환경 변수 하나로 뚫리는 길을 막는다. 구조는 건드리지 않는다.
- **선행**: 다른 세션의 미커밋 변경 3개(`HANDOFF.compact.md`, `tests/test_confirm_window.py`, `tools/clew-ui/Cargo.lock`)의 주인을 확인한다.
- 1판의 V0에 V0-17 ~ V0-22를 더했다. V0-17 · V0-18은 SEC-03의 무인 경로를 막는다 (C3 D-07). V0-19 ~ V0-22는 SEC-21의 우회 4종을 막는다 (C3 4절). V0에서 고치는 Python은 P12의 "보안 봉합"에 해당한다.
- 2.2판은 V0-23 ~ V0-25를 더했다 (EGM 검토). 이 셋은 코드를 고치지 않는다. 총괄이 다른 작업보다 먼저 한다.
- 2.3판은 V0-26 · V0-27을 더했다 (결정 D18). V0-17 · V0-18의 방식을 고쳤다 (결정 D17, R2-B-01 · R2-B-02). 이 넷이 SEC-03의 무인 경로 ① ~ ⑦을 V0에서 막는다.
- 승인 뒤에 V0-28을 더했다 `(V0-23)`. 커버리지 표에서 빠진 발견 1건(SEC-25)이 나왔기 때문이다. V0의 범위가 작업 1개만큼 넓어졌다. 아무도 검토하지 않았다.

| # | 작업 | 파일 | 닫는 항목 |
|---|---|---|---|
| V0-01 | `AutoProposeTest`의 시험 2개가 `evolve.auto_propose(agents=…, now=NOW)`를 직접 부르게 고친다. 대상은 `test_auto_propose_from_repeated_errors_and_deduplicates`와 `test_auto_suppresses_generic_other_and_quick_retry_noise`다 [확인] `tests/test_evolve.py:194, 215`. 둘 다 CLI를 거친다 [확인] `:204, 229`. `now` 인자는 이미 있다 [확인] `clew/core/evolve.py:140`, `clew/core/pending.py:165`. CLI가 그 인자를 넘기지 않아 시험이 벽시계에 묶인다 [확인] `clew/commands/evolve.py:45-49`. CLI를 거치는 시험은 시계 주입(V2-02) 뒤에 되살린다. `tests/test_pending.py`는 고치지 않는다. `NOW`를 인자로 넘기거나 벽시계 기준의 상대 시각을 쓴다 [확인] `tests/test_pending.py:19, 101-111, 121`. 제품 코드는 고치지 않는다 | `tests/test_evolve.py` | T1 적색 |
| V0-02 | ① 16KB 초과는 차단 쪽으로 보낸다. ② `rg` · `grep` · `Select-String` 면제를 지운다. 그 셋과 `sls` · `findstr`을 읽기 동사에 더한다. 패턴 자리는 보지 않는다 (spec D-07). ③ `$(...)` · 백틱 · 따옴표 밖의 `(`가 있으면 면제하지 않는다 (spec D-08). 단일 `&`도 구간을 나눈다 (spec D-10). ④ `rm -rf`의 모든 대상 토큰을 본다. 깊이 2 이하의 절대 경로면 막는다. `/tmp/<이름>`은 예외다. `..`를 접고, 옵션을 나눠 쓴 꼴도 본다 (spec D-09) [확인] `clew/core/safety_policy.py:27-42, 51, 57` `(V0 spec)` | `clew/core/safety_policy.py`, `tests/test_phase4_automation.py`, `tests/test_bypass_regression.py` (신. V0-15) | SEC-09 |
| V0-03 | `CLEW_SAFETY_MODE`는 강화 방향만 받는다. 순서는 `off` < `warn` < `deny`다. 값이 `profile.json`의 모드보다 약하면 무시한다. 시험의 `off` 구간의 기대값이 바뀐다 [확인] `tests/test_phase4_automation.py:64-68`. 새 기대값은 `resolve_mode() == "warn"`과 경고 출력이다 | `clew/core/safety_policy.py:11-25`, `tests/test_phase4_automation.py` | SEC-10 ① |
| V0-04 | 외부 실행 직전에 확장된 `argv`를 다시 검사한다. 검사 자리는 프로세스를 만들기 직전의 공통 함수 1곳, `ManagedChild::spawn`이다 [확인] `tools/clew-sh/src/runner_win.rs:1582`. 2.3판의 후보(`:1098 ~ 1278`)에 있는 생성 함수 3개는 호출자가 없다 (spec D-01). 판정 함수는 `clew_guard.rs`에 둔다. 세션의 원문 실행은 `session.rs`에서 검사한다 (spec D-02). "해석하지 못하면 차단"은 `cmd` 페이로드를 토큰으로 나누지 못할 때만 쓴다. `%VAR%`는 다루지 않는다 (spec D-03) `(V0 spec)` | `tools/clew-sh/src/clew_guard.rs`, `tools/clew-sh/src/runner_win.rs`, `tools/clew-sh/src/session.rs` | SEC-04 |
| V0-05 | 경로 구분자가 없는 이름은 PATH만 찾는다. 상대 경로로 적힌 PATH 항목은 건너뛴다. 고칠 함수는 2개다: `resolve_executable`과 `resolve_all_executables` [확인] `tools/clew-sh/src/runner_win.rs:473, 613` (현재 폴더 우선 `:528, 554, 637`, 상대 PATH `:646`, 뒤 함수의 사용처 `tools/clew-sh/src/builtins_text.rs:2409`). 시험 `path_cache_local_cwd_shadows_global_hit`의 기대값이 바뀐다 [확인] `tools/clew-sh/src/runner_win.rs:2759-2797` | `tools/clew-sh/src/runner_win.rs` | SEC-14 |
| V0-06 | SSRF 허용 대역 · 프록시는 서버 프로세스의 환경 변수에서만 읽는다. 명령 줄의 변수 대입까지 읽는 `env_lookup_ci`를 고친다 [확인] `tools/clew-sh/src/web.rs:162-186` (호출 `tools/clew-sh/src/shell/exec.rs:928, 4242`) | `tools/clew-sh/src/web.rs`, `tools/clew-sh/src/shell/exec.rs` | SEC-15 |
| V0-07 | `CLEW_SH_GUARD` 스위치를 지운다. 판정 함수와 호출 3곳이다 [확인] `tools/clew-sh/src/clew_guard.rs:10-18, 110, 502, 510` | `tools/clew-sh/src/clew_guard.rs` | SEC-07 |
| V0-08 | 비밀 이름에 `mcp_config.json` · `oauth_creds.json` · `google_accounts.json` · `.git-credentials` · `.aws/credentials` · `*.bak*` · `~/.clew/backup/**`를 넣는다. `clew/core/guard.py`에는 앞의 3개가 이미 있다 [확인] `clew/core/guard.py:77-86`. 층마다 빠진 항목과 판정 방식(이름 · 경로 · 글롭)의 표를 V0 spec에 적는다. 정본 · 사본 대조 시험이 두 가드의 규칙 파일 3개(`edit-rules.ts` · `secret-rules.ts` · `clew-sh.ts`)를 지킨다 [확인] `tests/test_guard_rules_copy.py:16-24`. Python 시험 명령은 `py -3 -m unittest tests.test_guard_rules_copy`다. TS 시험 명령은 팩의 README에 있다 [확인] `packs/agent-guard/README.md:23`(`orca plugin test .`), `packs/claude-plugins/clew-band/README.md:45, 63`(`claude plugin test .`). 이 PC에서 두 명령이 통과한다 [확인] (E2, 임시 복사본에서 돌렸다. spec 부록 A의 실험 C). 층별 표는 spec 7장에 있다. `clew/core/safety_policy.py`도 고친다. Codex · Antigravity의 기본 셸 도구는 이 층만 지난다 (spec D-11). Rust의 읽기 동사에 `sls`를 더한다 (spec D-31). 새 규칙의 시험은 `tests/test_guard.py`와 두 팩의 시험 파일에 넣는다 (spec D-29) `(V0 spec)` (R2-N-09) | `tools/clew-sh/src/clew_guard.rs`, `packs/agent-guard/src/secret-rules.ts`, `packs/claude-plugins/clew-band/hooks/secret-rules.ts`, `clew/core/guard.py`, `clew/core/safety_policy.py`, `tests/test_guard_rules_copy.py`, `tests/test_guard.py`, `packs/agent-guard/src/worker.test.ts`, `packs/claude-plugins/clew-band/hooks/secrets.test.ts` | SEC-05 · SEC-06 |
| V0-09 | `clew-sh`에 파괴 명령 최소 규칙 3개(`push --force`, `reset --hard`, `clean -f`)를 넣는다. 토큰으로 판정한다. 정규식을 쓰지 않는다. `push`는 `-f` · `--force-with-lease` · `+ref`도 막는다. `clean`은 `-n` · `--dry-run`이 있으면 통과한다. 따옴표 안의 글자(커밋 메시지, 검색어)는 막지 않는다 `(V0 spec)` (3.3절) | `tools/clew-sh/src/clew_guard.rs` | SEC-01 |
| V0-10 | ① 체크아웃 훅 명령을 `-I -X utf8`로 바꾼다. ② `clew-hook.py`가 자기 폴더를 `sys.path`의 맨 앞에 넣는다 (spec D-14). ③ `cmd`는 시스템 폴더 절대 경로 + `/d /c`로 적는다. Windows에서만 한다. 폴더는 `GetSystemDirectoryW`로 얻는다 (spec D-13). ④ 저장소 경로에 `&();`가 있으면 Codex · Antigravity를 고른 Windows 설치를 거부한다. `check_repo_path(agents)`가 맡는다 (spec D-12) `(V0 spec)`. 훅 명령 문자열을 고정한 시험이 바뀐다 [확인] `tests/test_packaging.py:80`(체크아웃 명령. `:90`은 wheel 명령이라 ①로는 바뀌지 않는다), `tests/test_adapters.py:66, 78, 107`, `tests/test_settings_edit.py:62, 67, 73, 90, 101`(`cmd /c` 단언 5곳). clew 엔트리의 인식은 `clew-hook.py`와 `-m clew.hook`으로 하므로 그대로다 [확인] `clew/core/settings_edit.py:22-23` | `clew/core/adapters.py:110-113`, `clew/core/settings_edit.py:127`, `clew/core/install.py`, `clew-hook.py`, `tests/test_packaging.py`, `tests/test_adapters.py`, `tests/test_settings_edit.py`, `tests/test_install.py` | SEC-02 · SEC-08 |
| V0-11 | 내려받은 GUI를 저장소에 적힌 태그 · SHA-256과 대조한다 [확인] `tools/fetch_gui.py:11, 39-40`. 적힌 값이 없으면 내려받지 않고 거부한다 (spec D-21) `(V0 spec)` | `tools/fetch_gui.py`, `tests/test_fetch_gui.py` | SEC-16 |
| V0-12 | 훅 예외를 `hook_errors.<agent>.jsonl`에 남긴다. `doctor`가 건수를 1줄로 보인다. 0건이면 줄을 내지 않는다 (spec D-25). `privacy wipe` 대상에 넣는다. 지금은 진입 파일이 모든 예외를 삼킨다 [확인] `clew-hook.py:3-9`. 핸들러 안에서 삼키는 자리도 기록한다. 부르는 자리는 모두 10곳이다 (spec D-19) `(V0 spec)` | `clew-hook.py`, `clew/hook.py`, `clew/core/hook.py`, `clew/core/paths.py`, `clew/core/datastore.py`, `clew/core/doctor.py`, `clew/core/project_rules.py`, `clew/core/hooks/token_gate.py`, `clew/core/hooks/session_length.py`, `clew/core/hooks/reply_guard.py`, `clew/core/hooks/verify_gate.py`, `clew/core/hooks/compact_handoff.py`, `clew/commands/doctor.py` | SEC-11 |
| V0-13 | `evolve --deep`이 CLI를 절대 경로로 찾는다 (현재 폴더 제외). 찾은 결과가 `Path.is_absolute()`가 아니면 버린다 (spec D-16) `(V0 spec)` | `clew/core/evolve_deep.py:49-72`, `tests/test_evolve.py` | SEC-12 |
| V0-14 | T2에 `clew-sh`의 **전체 시험**을 넣는다. 시험은 307개다 [확인] (E2, `307 passed`). 빌드가 끝난 상태에서 전체가 3.8 ~ 6.2초다. 기준 120초 안이다 (12장 6번). `--target-dir`은 임시 폴더 아래에 둔다 (spec D-20). 시험을 돌릴 때 `LOCALAPPDATA`를 임시 폴더로 바꾼다. 그대로 두면 시험이 사용자의 웹 캐시에 파일 4개를 쓴다 [확인] (E2) `(V0 spec)`. 지금의 T2는 `clew-ui`만 돈다 [확인] `tools/verify.py:139` | `tools/verify.py` | 게이트 공백 |
| V0-15 | 우회 회귀 시험 14종을 예상 실패 표시로 먼저 넣는다 (아래). 넣을 때 한 번 돌려 실패를 확인한다. 고치는 작업이 표시를 뗀다. Python은 `expectedFailure`, Rust는 `#[should_panic(expected = "V0-")]`이다 (spec D-17) `(V0 spec)` | `tests/test_bypass_regression.py` (신), `tools/clew-sh/src/clew_guard.rs` · `tools/clew-sh/src/runner_win.rs` · `tools/clew-sh/src/web.rs`의 시험 모듈 | V0-02 · 04 ~ 08 · 19 ~ 22의 회귀 방지 |
| V0-16 | `HANDOFF.md` · `ROADMAP.md`를 현행으로 고친다. `docs/함정_기록.md`를 만든다 | `HANDOFF.md`, `ROADMAP.md`, `docs/함정_기록.md` (신) | 문서 어긋남 |
| V0-17 | 임시 HOME 밖에서 `--without`이 있으면 `init`의 확인이 사람 확인(`confirm_human`)을 요구한다. `--yes`가 있어도 건너뛰지 않는다. `clew-ui` 토글러는 끄기에 `--yes`를 쓰지 않는다. 시험 2개를 넣는다: ① 파이프로 온 `y`를 거부한다 ② stdin이 닫혀 있으면 확인 창을 띄운다 (아래) `(총괄 판단)`. 임시 HOME의 판정은 새 파일 1개에 둔다 (spec D-06) `(V0 spec)` | `clew/commands/init.py`, `clew/core/temp_home.py` (신), `tools/clew-ui/src/toggler/mod.rs`, `tools/clew-ui/tests/toggle.rs`, `tests/test_unattended.py` (신) | SEC-03 ① |
| V0-18 | 반영 길목 `sync_all()`에 `plan()` 검사를 건다. 바뀔 것이 있는데 호출자가 사람 확인을 넘기지 않았으면 거부한다. `--yes`는 사람 확인이 아니다 (아래) `(결정 D17)`. `init`은 반영이 거부돼도 설치의 나머지를 끝낸다 (C4 F-01). `doctor --fix`는 받은 사람 확인을 반영에 넘긴다 (C4 F-04). `clew/core/rollback.py`와 `clew/commands/update.py`는 고치지 않고 확인만 한다. 거부가 `sync_all()` 한 곳에 있기 때문이다 (spec D-30) `(V0 spec)` | `clew/core/sync.py`, `clew/core/temp_home.py` (신), `clew/core/install.py`, `clew/core/approval.py`, `clew/commands/sync.py`, `clew/commands/init.py`, `clew/commands/doctor.py`, `tests/test_unattended.py` (신) | SEC-03 ② ~ ⑤ |
| V0-19 | `cmd /c` 페이로드에서 `^`를 지운 문자열로 다시 검사한다. `/c` 뒤의 나머지 토큰 전체를 합쳐 검사한다. 지금은 바로 다음 토큰 1개만 본다 [확인] `tools/clew-sh/src/clew_guard.rs:438-441`. `/k`, 붙은 꼴(`/ctype …`), 작은따옴표를 공백으로 바꾼 꼴, PowerShell `-Command` 뒤의 나머지 토큰도 본다 (spec D-23). `cmd` 페이로드를 토큰으로 나누지 못하면 차단한다 (spec D-03) `(V0 spec)` | `tools/clew-sh/src/clew_guard.rs:412-446` | SEC-21 ① |
| V0-20 | 링크를 만드는 명령의 인자에 비밀 경로가 있으면 차단한다. 대상 명령은 `ln`, `mklink`, `fsutil hardlink`, `New-Item` · `ni`(`HardLink` · `SymbolicLink` · `Junction`)다. 원본과 대상을 가리지 않는다 (spec D-24). 비밀 폴더 자체(`.aws` · `.ssh` · `.clew/backup`)의 링크도 막는다 (spec D-27) `(V0 spec)` | `tools/clew-sh/src/clew_guard.rs` | SEC-21 ② |
| V0-21 | 세션 REPL에 한 번에 보낸 입력 전체를 한 단위로 검사한다 | `tools/clew-sh/src/clew_guard.rs:484-507` | SEC-21 ③ |
| V0-22 | `fetch`의 루프백을 기본 차단한다. 등록 인자 `--allow-loopback`을 준 서버만 허용한다 (결정 D12). 인자는 `Mcp` 하위 명령에 더하고 `ExecCtx`에 실어 `fetch_url_with_root_env`까지 넘긴다. `Run` · `Batch`는 항상 거부한다. 시험만 부르는 진입점 `fetch_url_with_root`는 `#[cfg(test)]`로 좁힌다. MCP의 `run_batch`는 `shell/batch.rs`를 지나므로 그 파일도 고친다 (spec D-26) `(V0 spec)`. `ExecCtx`를 만드는 자리 9곳에 새 필드를 넣는다 [확인] `rg -n "ExecCtx \{" tools/clew-sh/src` (11줄. 정의와 `impl` 2줄을 빼면 9곳이다) (R2-M-15) | `tools/clew-sh/src/web.rs` (운영 진입점 [확인] `:1450`, `allow_local_initial` `:1460, 1490, 1544`), `tools/clew-sh/src/main.rs` (`Mcp` 인자 [확인] `:83-87`), `tools/clew-sh/src/shell/fence.rs` (`ExecCtx` [확인] `:18`), `tools/clew-sh/src/shell/batch.rs`, `tools/clew-sh/src/shell/exec.rs` (`:5283, 5656`), `tools/clew-sh/src/shell/mod.rs` (`:830`), `tools/clew-sh/src/builtins_code.rs` (`:3338, 3387, 3446`), `tools/clew-sh/src/builtins_text.rs` (`:6201, 6525, 6654`) | SEC-21 ④ |
| V0-23 | 보안 커버리지 표를 만든다. `F1` · `C1`의 보안 발견 전부를 SEC 번호와 닫는 작업에 잇는다. 빠진 발견은 5.3절에 행으로 더한다. SEC-17을 앞 단계로 당길지 이 표로 판단한다 (EGM 검토의 보류 항목) | `research/56_VER2/보고/보안_커버리지.md` (신) | 발견 누락 방지 |
| V0-24 | `PLAN.md`(v1)의 머리에 "후속 계획은 `PLAN_v2.md`다"라는 포인터 1줄을 넣는다 | `PLAN.md` | 정본 혼동 |
| V0-25 | 9.1 · 9.2절과 EGM 실행 항목(1차 36개 + 2차 43개)의 처리 결과를 `docs/결정_기록.md`에 옮긴다. 그 뒤의 새 결정은 `결정_기록.md`에만 쓴다 | `docs/결정_기록.md` | 결정의 자리 1곳 |
| V0-26 | `confirm()`이 `confirm_human`과 같은 방식으로 받는다. stdin이 대화형 터미널이 아니면 확인 창을 띄운다. 창을 열지 못하면 진행하지 않는다. 호출 9곳이 함께 바뀐다 (4.8절의 표). `--yes`의 처리는 바꾸지 않는다 (아래) `(결정 D18)`. `confirm()`에 필수 인자 `title` · `body`를 더한다. 확인 창에 보일 본문이다 (spec D-18). 호출하는 파일 8개가 그 인자를 넘긴다 `(V0 spec)` | `clew/commands/init.py`, `clew/commands/sync.py`, `clew/commands/doctor.py`, `clew/commands/update.py`, `clew/commands/lens.py`, `clew/commands/packs.py`, `clew/commands/privacy.py`, `clew/commands/uninstall.py`, `tests/test_unattended.py` (신), `tests/test_privacy_cmd.py`, `tests/test_core_fix.py`, `tests/test_update.py`, `tests/test_v13_features.py`, `tests/test_extra_files.py`, `tests/test_extras.py`, `tests/test_install.py`, `tests/test_packs.py` | SEC-03 ⑦ |
| V0-27 | `evolve --rewrite` 앞에서 `confirm_human`을 부른다 [확인] `clew/commands/evolve.py:37-41`. CLI의 `--rewrite`를 거치는 시험은 지금 없다 [확인] `rg -n "rewrite" tests` (`tests/test_evolve.py:250, 264`는 코어 함수를 직접 부른다). 그래서 깨지는 시험이 없다. 거부 시험 1개를 새로 넣는다 `(결정 D18)` | `clew/commands/evolve.py`, `tests/test_unattended.py` (신) | SEC-03 ⑥ |
| V0-28 | Python 진입점 2곳이 시작할 때 환경 변수 `NoDefaultCurrentDirectoryInExePath`를 `os.environ`에 넣는다 `(V0-23)`. 그 뒤의 이름 호출은 현재 폴더를 찾지 않는다 [확인] (E3, 이 PC 실험. `research/56_VER2/보고/보안_커버리지.md` 4.1절). 진입점은 `clew.hook.main()`과 `clew.__main__.main()`이다 [확인] `clew/hook.py`, `clew/__main__.py:13-22`. `clew-hook.py`는 앞의 것을 부른다 [확인] `clew-hook.py:4-6`. 이름 호출 자리 9곳(`git` 7 · `notepad` 1 · `py` 1)은 고치지 않는다 (P12). Windows 전용 단위 시험 1개를 넣는다: 변수를 뺀 환경에서 진입점을 지나면 변수가 있다. 넣는 줄의 자리와 변수 상속의 영향은 spec 3.2절에 있다. **`clew.cmd` shim에도 같은 변수를 넣는 1줄을 더한다** (사용자 결정 D21, spec D-28). shim은 이름만 적은 `py -3`을 부른다. 현재 폴더에 `py.cmd`가 있으면 그것이 돈다. 진입점의 변수는 Python이 뜬 뒤에 들어가서 이것을 막지 못한다 [확인] (E3, spec 부록 A의 실험 F). `is_clew_shim`은 새 꼴과 옛 꼴을 모두 알아본다 `(V0 spec)` | `clew/hook.py`, `clew/__main__.py`, `clew/core/shim.py`, `tests/test_exe_search.py` (신), `tests/test_install.py` | SEC-25 · SEC-08의 shim |

우회 회귀 시험 14종: ① 16KB 패딩 ② `rg "" .env` ③ `echo $(git reset --hard)` ④ 글롭 `.e?v` ⑤ 변수 `$F` ⑥ 현재 폴더의 `git.exe` ⑦ 명령 줄의 SSRF 허용 변수 ⑧ `CLEW_SH_GUARD=0` ⑨ `*.bak*` 읽기 ⑩ `rm -rf D:/x` ⑪ `cmd /c "t^ype .e^nv"` ⑫ 비밀 파일의 하드링크 만들기 ⑬ REPL 입력에서 경로와 읽기 명령을 두 줄로 나누기 ⑭ 루프백 `fetch`.

- 14종이 덮지 않는 작업(V0-03 · 09 ~ 13 · 17 · 18 · 26 ~ 28)은 그 작업의 단위 시험이 덮는다. 같은 방식으로 예상 실패 표시를 먼저 단다.

- **V0-17의 범위** (R2-B-02)
  - 가드를 끄는 가장 직접적인 무인 경로 하나를 막는다. `init` 명령의 확인은 지금 창이 없는 `confirm()`이다 [확인] `clew/commands/init.py:261`. `--yes`가 있으면 그 확인을 건너뛴다.
  - V0-17 뒤에는 `--without`이 있으면 `--yes`를 무시한다. 사람 확인은 `confirm_human`으로 받는다 [확인] `clew/commands/init.py:29-44`. 창을 열지 못하면 진행하지 않는다.
  - `--yes --without`을 쓰는 제품 호출자는 `clew-ui` 토글러 1곳뿐이다 [확인] `tools/clew-ui/src/toggler/mod.rs:70-71`. 토글러의 끄기는 `--yes` 없이 `init --without`을 부른다. 확인 창은 `clew`가 띄운다. 토글러의 시험이 그 인자를 고정한다 [확인] `tools/clew-ui/tests/toggle.rs:266`.
  - 토글러의 켜기(`init --yes --with`)는 그대로 둔다. 반영은 V0-18의 `plan()` 검사를 따른다. 바뀔 것이 있으면 반영만 거부되고 안내가 나온다. 훅과 선택 기능 파일은 그대로 쓴다 (아래 "`init` 안의 거부", C4 F-01). 관리 구간을 바꾸는 선택 기능은 `clew-sh` 하나다 [확인] `clew/core/render.py:61-67`. 나머지 선택 기능은 미반영 변경이 없으면 그대로 통과한다. 보류되면 화면이 배너를 보이고 상태를 다시 읽는다 `(V0 spec)` (3.3절, 6장 ⑥). V5-09가 켜기의 `--yes`를 없앤다.
  - `install.cmd` · `install.sh`는 이 조합을 쓰지 않는다 [확인] `rg -n -e "--without" install.cmd install.sh`(0건). 나머지 호출자는 임시 HOME 시험이다 [확인] `rg -n -e "--without" tests`(4개 파일 14곳).
  - 임시 HOME의 시험은 V0 ~ V4에 `--without`을 그대로 쓴다. 임시 HOME의 판정은 4.8절의 규칙을 따른다. 등급 2를 임시 HOME에서도 막는 것은 V5부터다 (4.8절).
  - `--without`의 대상은 안전 가드만이 아니다. 선택 기능 전체다. V0은 대상을 나누지 않는다. 모든 `--without`에 사람 확인을 요구한다. 등급으로 나누는 것은 V5다.
- **V0-18의 방식** `(결정 D17. 세부는 총괄 판단: 2.3판)`
  - 규칙은 `profile/`의 HEAD에서 읽는다 [확인] `clew/core/rules.py:45`. 그래서 `profile/`에 직접 커밋한 규칙이 `sync_all()`을 거쳐 전역 규칙 파일에 들어간다.
  - `sync_all()`은 쓰기 전에 바꿀 계획을 만든다 [확인] `clew/core/sync.py:120-132, 156-177`. 계획이 비어 있으면 통과한다. 계획이 비어 있지 않으면 호출자가 넘긴 사람 확인이 있어야 쓴다. 없으면 거부하고 "`clew sync`를 실행하라"고 1줄로 알린다.
  - 표식 파일이 없다. `profile/`의 커밋 여부도 보지 않는다. 그래서 2.2판의 지적 5건(다섯 번째 커밋 자리, `rollback`의 반영, `update --yes`, 커밋하지 않은 변경, `doctor --fix`)이 함께 없어진다.
  - 사람 확인은 확인 창의 `승인`이다. V5 전에는 대화형 터미널의 `y`도 받는다 (V0-26). `--yes`로 온 호출은 사람 확인을 넘기지 않는다.
  - **예외 2개**: (a) 최초 설치. 관리 구간이 아직 하나도 없을 때다. `init`이 시작할 때 1번 판정하고 그 결과를 반영 호출에 넘긴다. `init`은 반영을 2번 부를 수 있기 때문이다 [확인] `clew/core/install.py:378`, `clew/commands/init.py:267-269`. (b) 임시 HOME (4.8절).
  - **`sync_all()`을 직접 부르는 5곳** [확인]
    - `clew/commands/sync.py:54`: `confirm()`이 사람 확인(확인 창의 `승인` 또는 대화형 터미널의 `y`)을 받았을 때만 넘긴다. `--yes`면 넘기지 않는다.
    - `clew/commands/init.py:269`와 `clew/core/install.py:378`: `init`이 받은 사람 확인을 넘긴다. `--yes`면 넘기지 않는다. 최초 설치면 예외 (a)로 통과한다.
  - **`init` 안의 거부** `(총괄 판단: 2.3판)` (C4 F-01): `install()`은 `profile.json`을 먼저 커밋하고, 반영을 부르고, 그 뒤에 훅 · 스킬 · 선택 기능 파일을 쓴다 [확인] `clew/core/install.py:374-385`. 반영의 거부가 예외로 올라가면 `profile.json`만 바뀐 반쪽 설치가 남는다. 그래서 두 호출 자리(`clew/core/install.py:378`, `clew/commands/init.py:269`)는 거부를 잡아 안내 1줄로 바꾸고 나머지 쓰기를 끝낸다. `clew/core/modes.py:304-308`과 같은 처리다. 잡는 것은 V0-18의 거부뿐이다. 다른 오류는 지금처럼 올린다. 종료 코드는 1이다. 나머지 설치는 끝났고 반영만 미뤄졌다는 뜻이다 (spec D-15) `(V0 spec)`.
    - `clew/core/approval.py:116`(`sync_committed()` 안): 넘긴다. 부르는 2곳이 방금 `confirm_human`으로 승인한 흐름이다 [확인] `clew/core/approval.py:154`(`approve`), `clew/core/rollback.py:54`(`rollback`).
    - `clew/core/modes.py:306`: 넘기지 않는다. 고칠 것이 없다. 거부 예외를 이미 잡아 경고 1줄로 바꾼다 [확인] `clew/core/modes.py:304-308`.
  - **간접 호출 2곳**: `doctor --fix`는 `clew sync --yes`를 고정으로 부른다 [확인] `clew/commands/doctor.py:147-154`. 그대로 두면 사람이 `:226`에서 확인한 실행도 반영이 늘 거부된다. 그래서 `:226`에서 사람 확인을 받았으면 그 확인을 반영에 넘긴다 `(총괄 판단: 2.3판)` (C4 F-04). `doctor --fix --yes`는 넘기지 않는다. 반영이 거부되고 "`clew sync`를 실행하라"고 알린다. 확인 화면은 복구 라벨 목록과 바뀔 파일 경로 목록을 보인다. diff는 보이지 않는다 `(V0 spec)` (3.2절). `update --yes`는 코드를 fast-forward한 뒤의 반영이 거부된다 [확인] `clew/commands/update.py:12-19, 67`. 코드 갱신 자체는 남는다 (5.6절).
  - **시험**: 기존 시험은 임시 HOME이라 예외 (b)로 통과한다. 새 거부 시험은 임시 HOME 판정을 대역으로 바꿔 예외를 끈다. 경로 ② ~ ⑤와 `rollback` · `approve`의 통과를 1개씩 둔다. `init --yes --with clew-sh`가 훅과 선택 기능 파일을 쓰고 반영만 미루는 시험 1개를 둔다 (C4 F-01). 사람이 확인한 `doctor --fix`의 반영이 통과하는 시험 1개를 둔다 (C4 F-04).
  - **한계**: 같은 계정의 프로세스가 `sync_all()`을 거치지 않고 에이전트 설정 파일을 직접 쓰는 것은 막지 못한다 (P10, 5.6절). V5에서 같은 검사를 `clew-rules::sync`로 옮기고 `Approval`과 감사 기록을 더한다 (V5-09).
- **V0-26의 범위** `(결정 D18)`
  - `confirm_human`은 stdin이 대화형 터미널이면 `y`를 받고, 아니면 확인 창을 띄운다 [확인] `clew/commands/init.py:29-44`, `clew/commands/confirm_window.py:21-33`. V0-26은 `confirm()`을 같은 방식으로 바꾼다.
  - 닫는 것은 파이프로 넣은 `y`다. 대화형 터미널의 `y`는 V5-14까지 남는다 (5.6절).
  - `--yes`는 V5 전까지 `confirm()`을 그대로 넘긴다. 반영은 V0-18이, `--without`은 V0-17이 따로 막는다. ⑧(`uninstall --yes`)은 V5-14까지 남는다.
  - 이 변경이 닿는 시험 메서드는 18개다 `(V0 spec)` (3.2절). 3개가 깨진다. 9개는 터미널 대역을 넣어야 원래 보던 갈래를 본다 (spec D-22). 6개는 그대로다. 고칠 시험 파일 8개는 작업표의 파일 칸에 있다. `CLEW_NO_WINDOW`의 처리는 바꾸지 않는다. 창을 끄는 자리는 [확인] `clew/commands/confirm_window.py:24`다.
- **`PreToolUse` 가드의 기본 포함은 V0에 넣지 않는다** `(결정 D11)`. V3-11에서 넣는다. 이유는 셋이다. ① V0에서 켜면 새 설치의 모든 셸 호출에 Python 훅 1회가 붙는다 (빈 동작 43 ~ 57ms [1차 점검] `F1`). ② VER2가 끝나기 전에는 공개 릴리스가 없다 (결정 D4). ③ 이 PC는 3개 에이전트 모두 이미 켜져 있다 [확인] `~/.clew/profile/profile.json`의 `extras`. Carbon은 V0에서 켜자고 했다 (C3 6절 쟁점 2).
- **완료 기준**: `py -3 tools/verify.py`가 T0 ~ T2에서 종료 코드 0 (8장의 V0 칸). 회귀 시험 14종 통과. 예상 실패 표시 0개. SEC-03의 무인 경로 ① ~ ⑦마다 거부 시험 1개 이상. 교차 리뷰의 치명 · 중대 지적 가운데 풀리지 않은 것 0건.
- **실환경 반영**: ① V0-10이 훅 명령 문자열을 바꾼다. `clew sync` 뒤 Codex에서 `/hooks` 신뢰를 한 번 다시 해야 한다. ② V0-04 ~ 09 · 19 ~ 22는 `clew-sh` 실행 파일을 교체해야 반영된다. 교체 전에 설정 스냅샷을 뜨고 이전 `clew-sh.exe`를 이름을 바꿔 보관한다. ③ V0-18 뒤에는 `mode` 전환이나 `update` 뒤에 바뀔 것이 있으면 `clew sync`의 확인 창이 1회 뜬다. ④ 이미 설치된 `clew.cmd`는 다시 설치해야 새 1줄(V0-28)이 들어간다. ⑤ 로컬 서버를 `fetch`로 보려면 MCP 등록에 `--allow-loopback`을 더한다 (V0-22). 모두 사용자 승인 뒤에 한다.
- **되돌리기**: 커밋을 되돌린다. 실환경은 설정 스냅샷과 보관한 이전 실행 파일로 되돌린다. 되돌린 뒤 Codex `/hooks` 신뢰를 다시 한다.
- **위험**: V0-02가 정상 명령에 경고를 더 낼 수 있다 → 말뭉치에 정상 명령 50개를 넣어 오탐을 잰다. V0-18이 자동 반영을 멈춘다 → 바뀔 것이 없으면 지금과 같다. 있으면 안내 1줄이 나온다 (R-23). V0-26이 무인 스크립트의 `y` 입력을 막는다 → 임시 HOME 밖의 무인 사용자는 이 PC에 없다 [1차 점검]. V0-22가 로컬 개발 서버를 `fetch`로 보는 흐름을 막는다 → 등록 인자로 연다.
- **병렬**: 2명. Python 묶음(V0-01 ~ 03, 10 ~ 13, 16, 18, 26 ~ 28, 17의 Python 쪽)과 Rust 묶음(V0-04 ~ 09, 14, 19 ~ 22, 17의 `clew-ui` 쪽). 파일이 겹치지 않는다. V0-08은 `clew_guard.rs`만 Rust 묶음이 맡고 나머지 파일은 Python 묶음이 맡는다. V0-14의 `tools/verify.py`는 Rust 묶음이 맡는다 `(V0 spec)` (3.1절). V0-15는 두 묶음이 자기 언어의 시험을 맡는다. V0-23 ~ 25는 총괄이 먼저 한다. Python 묶음 안의 순서는 V0-01 → V0-26 → V0-17 · V0-18 · V0-27이다. `clew/commands/init.py`를 셋이 함께 고치기 때문이다. V0-28은 V0-12 뒤에 한다. 둘 다 `clew/hook.py`를 고친다 `(V0-23)`.
- **문서 산출물** `(V0 spec)`: V0-23 ~ 25의 산출물, 이 문서, V0 spec은 `main`의 작업 폴더에 커밋 없이 있다. 사용자 승인 뒤에 V0의 worktree로 복사한다. V0의 첫 문서 커밋으로 넣는다 (spec D-32).

| 작업 | 검증 | 승인 |
|---|---|---|
| V0-01 ~ 03, 11 ~ 13, 17(Python 쪽), 18, 26 ~ 28 | `py -3 -m unittest`로 해당 시험 파일. 끝에 `py -3 tools/verify.py` | 커밋 |
| V0-04 ~ 09, 19 ~ 22, 17(`clew-ui` 쪽) | `cargo test --locked --manifest-path tools/clew-sh/Cargo.toml` (다른 `--target-dir`). `clew-ui`는 `tools/verify.py`의 T2 | 커밋. `clew-sh.exe` 교체는 실환경 반영 승인 |
| V0-10 | `tests/test_packaging.py` · `tests/test_adapters.py` · `tests/test_settings_edit.py` + 임시 HOME 설치 뒤 설정의 훅 명령 문자열 대조 | 커밋. Codex 재신뢰는 실환경 반영 승인 |
| V0-14, 15 | `py -3 tools/verify.py` 종료 코드 0. 예상 실패 표시의 수를 센다. 돌린 뒤 사용자의 웹 캐시에 새 파일이 없다 | 커밋 |
| V0-16, 23 ~ 25 | 리뷰어가 문서를 원본과 대조한다 | 커밋 |

### V1 — 계약 · 보안 엔진

- **목적**: 워크스페이스 골격과 정책 정본을 만든다. 판정 엔진을 Rust 1벌로 세운다. 네이티브 훅이 되는지 잰다.
- **선행**: V0. 첫 작업은 V1-12(spec)다. 형식이 확정된 뒤에 병렬로 나눈다.

| # | 작업 | 파일 |
|---|---|---|
| V1-01 | 루트 워크스페이스를 만든다. `members = ["crates/*", "apps/*", "xtask"]`. `tools/clew-sh` · `tools/clew-ui`는 `exclude`로 둔다 (V3에 합친다). 공통 의존과 피처는 `[workspace.dependencies]` 한 곳에 적는다. 루트 `rust-toolchain.toml`은 1개이고 채널만 적는다 (C3 D-13). 채널 값은 `tools/clew-sh/rust-toolchain.toml`과 같게 둔다 [확인] `1.100.1`. `rust-version`은 지금의 `1.88`을 따른다 [확인] 두 `Cargo.toml:5`. release 프로필, `deny.toml` 초안. 워크스페이스의 빌드 시간을 여기서 처음 재고 단계 끝마다 적는다 (R-26) | `Cargo.toml`, `rust-toolchain.toml`, `deny.toml` |
| V1-02 | `clew-contracts`: `layers.json`(크레이트 16개의 이름 · 층 · 허용 간선 전부. 결정 D16), `commands.json`(31개 모두 `python`), `policy/*.json`(`safety.json`의 기본 모드는 `warn`이다. 결정 D15), serde 타입 | `crates/clew-contracts/` |
| V1-03 | 말뭉치를 만든다. 허용 · 경고 · 확인 · 차단 × bash · PowerShell · cmd × 우회 변형, 200건 이상. 정상 명령 50개를 넣는다. 통과해야 할 명령 치환 사례를 정상 명령에 넣는다 (예: `cd "$(git rev-parse --show-toplevel)"`. R2-M-08). 판정 방식은 V1-12가 정한다 | `tests/contract/safety_corpus.json` |
| V1-04 | `clew-security`: 최소 어휘 분석, `argv` 판정(구조화 매처), 비밀 경로 대조, 비밀 값 검사(탐색 · 역참조 없는 정규식 + 경계 검사 함수). 정규식 엔진은 훅 기동 시간을 재서 고른다 (4.13절, C3 D-05). 이 작업 안의 측정용 최소 실행 파일로 잰다. `clew-hook` 뼈대는 V1-11이다 | `crates/clew-security/` |
| V1-05 | `clew-sh`의 가드를 크레이트 호출로 바꾼다 (경로 의존). 파괴 규칙이 정본을 읽는다 | `tools/clew-sh/src/clew_guard.rs`, `tools/clew-sh/Cargo.toml` |
| V1-06 | `xtask gen-policy-ts`를 만들고 두 `secret-rules.ts`를 생성물로 바꾼다 | `xtask/`, `packs/agent-guard/src/secret-rules.ts`, `packs/claude-plugins/clew-band/hooks/secret-rules.ts` |
| V1-07 | `xtask layers`를 만든다 (층 · 허용 간선 · 실행 파일별 금지 의존). 실행 파일별 금지 의존은 링크 폐포로 본다. `cargo tree -e normal`의 결과에 금지 크레이트가 직접으로도 전이로도 없어야 한다 (ADR-31). 벽시계 · 프로세스 · 파일 쓰기 금지의 검사 수단을 정한다. 크레이트별 `clippy.toml`이 실제 빌드에서 듣는지 확인한다 [미확인]. 안 들으면 `xtask`가 소스를 훑는다. `tools/verify.py`의 T0가 `xtask`를 부른다 | `xtask/`, `tools/verify.py` |
| V1-08 | Python `guard` · `safety_policy`를 말뭉치에 돌려 차이 목록을 만든다. 목록이 늘면 계약 시험이 실패한다 (V1은 T1 안, V2-11부터 T2) | `tests/contract/known_diffs.json`, `tests/test_contract_corpus.py` (신) |
| V1-09 | `clew-sh` 쓰기 울타리를 기록만 하는 모드로 넣는다. 지금의 `--root` 울타리를 넓힌다 [확인] `tools/clew-sh/src/main.rs:83-87`, `tools/clew-sh/src/shell/fence.rs:17-65`. 새 플래그는 `ExecCtx`에 싣는다. `ExecCtx`를 만드는 자리 9곳을 함께 고친다 (V0-22와 같은 파일 4개. R2-M-15) | `tools/clew-sh/src/shell/fence.rs`, `tools/clew-sh/src/main.rs`, `tools/clew-sh/src/shell/exec.rs`, `tools/clew-sh/src/shell/mod.rs`, `tools/clew-sh/src/builtins_code.rs`, `tools/clew-sh/src/builtins_text.rs` |
| V1-10 | 훅 명령의 형태를 정한다. 공백과 한글이 든 임시 HOME에서 세 에이전트가 직접 호출 · PowerShell 호출 연산자 · `cmd /d /c` 래퍼 가운데 무엇을 받는지 확인한다 (C3 D-10). 같은 탐침으로 두 가지를 더 확인해 적는다. ① 훅이 비정상 종료하면 에이전트가 통과시키는가 (결정 D15) ② 에이전트가 훅의 `ask` 응답을 받는가 (결정 D13) | `xtask/` (탐침 스크립트), `docs/결정_기록.md` (결과) |
| V1-11 | `apps/clew-hook` 뼈대: 에이전트별 `PreToolUse` 입력 해석 → `token_gate` + 안전 판정 → 에이전트별 출력. `token_gate`의 here-doc 역참조는 손으로 쓴 스캐너로 옮긴다. `profile.json` 읽기와 HOME 해석은 뼈대 안의 임시 읽기 전용 코드로 둔다. V3-01에서 `clew-kernel` 호출로 바꾼다. 30회 이상 재고 (8장) V1의 말뭉치로 판정을 대조한다. 재는 스크립트를 `xtask`에 넣는다. 훅 사례 일치는 V3에서 본다 (V2-07의 사례). 등록하지 않는다 | `apps/clew-hook/`, `xtask/` |
| V1-12 | V1 spec을 쓴다 (첫 작업). ① `policy/*.json` · `layers.json`의 형식, `clew-security`의 공개 API 시그니처, 파괴 규칙 목록을 정한다. ② 지금의 정규식 규칙 5종을 구조화 매처로 적을 수 있는지 먼저 확인한다 [확인] `clew/core/safety_policy.py:27-42`. 묶음 옵션(`-fd` · `-xdf`)과 `rm -rf`의 순서 변형 · 대상 분류를 형식이 표현하는지 확인한다. 적을 수 없는 규칙이 있으면 ADR-15를 다시 연다. ③ 판정 4개(`allow` · `warn` · `ask` · `block`)의 에이전트별 응답 형식과 `warn` 판정의 범위를 정한다 (5.5절의 표). `clew-sh`는 모드를 따르지 않는다. ④ 명령 치환이 든 명령의 판정 방식을 정한다 (V1-03, R2-M-08) | V1 spec (자리는 `spec` 스킬의 규칙) |

- **완료 기준**: Rust 엔진의 V1 말뭉치 판정 100%. 우회 회귀 시험 14종 통과 (V1-05 뒤에도). `clew-hook` 뼈대의 웜 중앙값을 적는다. 합격선 15ms는 V3에서 판정한다. V1에서 넘으면 원인을 적는다. `xtask layers` 위반 0. 생성물 재생성 차이 0. Python과의 차이 목록(V1-08)이 기준선에 있다. 정규식 엔진의 선택과 훅 명령의 형태를 측정값과 함께 적는다.
- **실환경 반영 (사용자 승인 뒤)**: `clew-sh.exe` 교체 1건이다 `(총괄 판단: 2.3판)` (R2-M-20). V1-05 · V1-09가 든 빌드를 놓아야 기록 모드 울타리가 실사용 기록을 모은다. 이 기록이 V5-12의 차단 전환 자료다. 절차는 V0의 `clew-sh.exe` 교체와 같다. `clew-hook`의 등록은 V3에서 한다.
- **되돌리기**: 새 크레이트와 `xtask`를 지우고 V1-05 · V1-06 · V1-09를 되돌린다. V1-07의 `verify.py` 변경도 함께 되돌린다. 지워진 `xtask`를 부르지 않게 한다. 교체한 `clew-sh.exe`는 이전 빌드로 되돌린다.
- **위험**: `token_gate`(289줄)를 옮기다 동작이 달라진다 → V1의 말뭉치 대조. 훅 사례 대조는 V3에서 한다 (V2-07의 사례). 실패하면 4.5절의 중단 기준을 따른다. `token_gate`와 `safety_policy`는 디스크에 쓰지 않는다 [확인] 두 파일에서 `open(` · `write_text` · `write_bytes` · `os.replace` · `mkdir` · `unlink`를 찾으면 0건이다. 그래서 V1의 뼈대는 쓰기 커널 없이 선다. 읽기(`profile.json`, HOME 해석)는 뼈대 안의 임시 코드가 한다 (V1-11). 정규식 엔진이 훅 기동을 늦춘다 → V1-04의 측정으로 고른다. TS 시험에는 `node`가 필요하다 → 없으면 "실행하지 못함"으로 보고하고 생성물 차이 검사로 대신한다.
- **병렬**: 2명. 계약 · 말뭉치 · TS · Python 차이 보고(V1-02, 03, 06, 08)와 Rust(V1-04, 05, 09, 11). V1-12 · V1-01 · V1-07은 통합자 1명이 먼저 한다. V1-10은 총괄이 맡는다.

| 작업 | 검증 | 승인 |
|---|---|---|
| V1-12 | 리뷰어가 spec을 현행 규칙 5종과 대조한다 | 총괄 확정 |
| V1-01, 02, 07 | `cargo build --workspace --locked`, `cargo xtask layers`, `py -3 tools/verify.py` | 커밋 |
| V1-03, 04, 08 | `cargo test -p clew-security --locked` (말뭉치 100%), `py -3 -m unittest tests.test_contract_corpus` | 커밋 |
| V1-05, 09 | `cargo test --locked --manifest-path tools/clew-sh/Cargo.toml` (다른 `--target-dir`). 우회 회귀 시험 14종 | 커밋. `clew-sh.exe` 교체는 실환경 반영 승인 |
| V1-06 | `cargo xtask gen-policy-ts` 뒤 `git diff --exit-code`. `tests/test_guard_rules_copy.py` | 커밋 |
| V1-10, 11 | 탐침 결과와 측정값(콜드 · 웜 p50 · p95)을 `결정_기록.md`에 적는다. `cargo test -p clew-hook --locked` | 커밋 |

### V2 — 이관 준비

- **목적**: "동작이 같다"를 판정하는 틀과 두 언어가 함께 지킬 파일 계약을 만든다. 실제 이관은 하지 않는다.
- **선행**: V1.

| # | 작업 | 파일 |
|---|---|---|
| V2-01 | 흑상자 러너를 만든다 (4.12절). 러너 자체의 시험을 함께 쓴다 | `xtask/` (`conformance`), `tests/conformance/` |
| V2-02 | Python에 시계 주입을 넣는다. `CLEW_TEST_NOW`는 홈 폴더가 임시 폴더 아래일 때만 동작한다. 벽시계 호출 18개 파일을 한 함수로 모은다 | `clew/` 18개 파일 (C3 D-11. 목록은 표 아래의 "V2-02의 파일") |
| V2-03 | 파일 계약을 적는다: `state.json` · `profile.json` · `runtime.json`(지금의 키 4개와 새 키 3개, 읽고-고치고-쓰기 규칙. 4.7절) · 신호 파일 · 신호 잠금 파일(`paths.signal_lock_file(agent)`) · `notified` · `pending` · `proposal` · 대기열 파일 · `hook_errors` · `warn` 기록(에이전트별 JSONL의 파일 이름 · 필드 · 크기 한도. 5.5절) · 1회 허용 표식(형식. 4.8절) · 관리 구간 표식 · 설정 편집 규칙 · 잠금 · 원자 쓰기 | `crates/clew-contracts/data/schemas/`, `tests/contract/` 골든 |
| V2-04 | 잠금 상호 운용 시험: Python이 잡으면 Rust가 `Busy`, 그 반대도 같다. Windows는 `msvcrt.locking` 1바이트, POSIX는 `flock` 전체 파일이다 (4.12절). Windows에서 직접 돈다. POSIX는 CI에서 돈다. V2-05의 `lock` 뒤에 한다 | `tests/contract/test_lock_interop.py` (신), `crates/clew-kernel/tests/` |
| V2-05 | `clew-platform` 최소(잠금 · 원자 교체)와 `clew-kernel` 최소(`paths` `atomic` `lock` `clock`)를 만든다. V2-03의 골든을 통과한다. `clew-ui`의 `fs_safe.rs`를 `clew-kernel::atomic`으로 옮긴다. `clew-ui`는 경로 의존으로 새 크레이트를 부른다 (V1-05와 같은 방식). 옛 구현을 지운다. 사용처는 6개 파일이고 선언은 `lib.rs`다 [확인] `rg -l "fs_safe" tools/clew-ui/src`. `clew-sh`의 `atomic_fs.rs`는 옮기지 않는다 (4.10절, R2-B-03) | `crates/clew-platform/`, `crates/clew-kernel/`, `tools/clew-ui/Cargo.toml`, `tools/clew-ui/src/lib.rs`, `tools/clew-ui/src/scanner/mod.rs`, `tools/clew-ui/src/scanner/skills.rs`, `tools/clew-ui/src/toggler/fs_toggle.rs`, `tools/clew-ui/src/toggler/hook_toggle.rs`, `tools/clew-ui/src/toggler/json_toggle.rs`, `tools/clew-ui/src/toggler/toml_toggle.rs`, (삭) `tools/clew-ui/src/fs_safe.rs` |
| V2-06 | 공급망 게이트: `cargo deny` · `cargo audit` · `--locked`를 CI와 T0에 넣는다. `clew-sh`를 CI에 넣는다 (fmt · clippy · test, Windows만). 처음 켤 때 걸리는 항목은 기한을 적은 허용 목록에 둔다. `cargo deny`의 권고 검사와 `cargo audit`은 같은 DB를 본다. 어느 쪽을 게이트로 쓸지 정해 적는다 | `.github/workflows/ci.yml`, `deny.toml`, `tools/verify.py` |
| V2-07 | 훅 사례를 녹화한다. 3개 에이전트 × 이벤트 × 핸들러. 기존 `tests/test_hook.py` · `tests/test_token_gate.py` 등의 입력을 사례로 바꾼다. Claude `SessionStart`의 실제 입력에 `source` 필드가 있는지 적는다 (4.6절) | `tests/conformance/cases/hook/` |
| V2-08 | Python 구조를 동결한다. `tools/verify.py`에 AST 검사 2개를 넣는다 (R2-M-09). ① 동결 검사: 도구가 센 역방향 간선과 순환을 기준선에 적는다. 기준선은 역방향 9건 · 순환 4건이다 (4.3절). 늘면 T0가 실패한다. ② 도달성 검사: 남은 진입점에서 닿지 않는 Python 모듈을 찾는다 (4.12절). V4-15 전의 미연결 2건은 기준선에 넣는다. ③ 두 검사를 `verify.py`의 T0에 잇는다. `xtask`에는 두지 않는다. Python을 지울 때 함께 없어진다 | `tools/verify.py`, `tests/contract/py_structure_baseline.json` (신) |
| V2-09 | 링커 · 빌드 설정을 정한다. DLL을 시스템 폴더에서만 찾게 하는 설정이 되는지 확인한다 [미확인]. `tools/clew-sh/.cargo/config.toml`의 설정을 루트로 옮기는 방법을 정한다. 내용은 Windows 대상 2개의 `+crt-static`이다 [확인]. cargo는 이 파일을 크레이트 폴더에서 부를 때만 읽는다 (6장 머리). DLL 설정이 안 되면 5.6절의 잔여 위험에 적는다 | `Cargo.toml`, `.cargo/config.toml` |
| V2-10 | Python 구현으로 전 사례를 2번 연속 돌려 결과가 같은지 본다 (흔들리는 사례 0) | 러너 출력, `HANDOFF.md` (결과) |
| V2-11 | `tools/verify.py`의 층을 8장의 표대로 다시 놓는다. T3 하네스(임시 HOME 설치 → 훅 발동 → 제거 → 차이 0)를 만든다. T4 절차를 적는다. 소유표 일관성 검사를 넣는다 (`commands.json` ↔ `clew/__main__.py`의 `COMMANDS`) | `tools/verify.py`, `xtask/`, `tests/e2e/` (신) |
| V2-12 | 워크스페이스 CI를 3개 OS에서 돌린다 (빌드 · 시험). `clew-sh`는 Windows만이다 (V2-06) | `.github/workflows/ci.yml` |
| V2-13 | 사례 녹화의 줄 적중률을 재는 수단을 넣는다 (`coverage`, 하위 프로세스는 `COVERAGE_PROCESS_START`. 개발 · CI 전용). `tests/conformance/test_map.json`의 형식을 정한다. 러너를 쓰기 전에 기존 도구(`trycmd` · `snapbox`)를 쓸 수 있는지 조사한다. V2-01보다 먼저 한다 | `xtask/`, `tests/conformance/test_map.json` |

- **V2-02의 파일**: 벽시계 호출이 든 파일은 18개다 [확인] `rg -l "datetime\.now|time\.time|date\.today|utcnow" clew`. `clew/commands/pending.py`, `clew/commands/proof.py`, `clew/core/atomic.py`, `clew/core/datastore.py`, `clew/core/doctor.py`, `clew/core/hook.py`, `clew/core/hooks/session_length.py`, `clew/core/lifecycle.py`, `clew/core/notice.py`, `clew/core/pack_store.py`, `clew/core/pending.py`, `clew/core/proposal.py`, `clew/core/signal_store.py`, `clew/core/state.py`, `clew/core/stats.py`, `clew/core/title_fmt.py`, `clew/core/vault_search.py`, `clew/core/weekly_audit.py`.
- **V2-08의 기준선 파일**: 이름은 V2 spec에서 확정한다. 위 이름은 제안이다 `(총괄 판단: 2.3판)`.
- **완료 기준**: 러너 시험 통과. 훅 사례가 Python 구현에서 2회 연속 녹색. `verify.py`의 동결 · 도달성 검사가 기준선과 같다. 훅 사례의 줄 적중률이 80% 이상이다 (8장, ADR-32. 값을 적는다). 잠금 상호 운용 통과. 공급망 게이트 녹색. 워크스페이스 CI가 3개 OS에서 녹색. T3 하네스가 Python 구현에서 돈다. `verify` 녹색.
- **실환경 반영**: 없다.
- **되돌리기**: 커밋을 되돌린다. V2-02는 동작을 바꾸지 않는다 (변수가 없으면 지금과 같다).
- **위험**: 사례가 실제 동작을 덜 덮는다 → 줄 적중률을 보고한다. 하한은 80%다 (8장, R-02). 출력에 경로 · 시각이 섞여 사례가 흔들린다 → 정규화 규칙과 V2-10.
- **병렬**: 2명. 러너 · 사례 · Python(V2-13, 01, 02, 07, 08, 10)과 계약 · 커널 · CI(V2-03 ~ 06, 09, 11, 12).

| 작업 | 검증 | 승인 |
|---|---|---|
| V2-13, 01, 07, 10 | `cargo xtask conformance --impl python`을 2회. 줄 적중률 보고 | 커밋. 사례 목록은 리뷰어 확인 |
| V2-02, 08 | `py -3 tools/verify.py` (변수가 없을 때 동작이 같다. T0의 동결 · 도달성 검사가 기준선과 같다). 역방향 import 1개를 넣은 대역으로 T0가 실패하는지 본다 | 커밋 |
| V2-03 ~ 05 | `cargo test -p clew-kernel -p clew-platform --locked`. `py -3 -m unittest tests.contract.test_lock_interop`. `clew-ui`는 `tools/verify.py`의 T2 (V2-05의 `fs_safe.rs` 이전 뒤) | 커밋. (삭)은 `결재:` |
| V2-06, 09, 12 | CI 실행 결과 (3개 OS). `cargo deny check`, `cargo audit` | 커밋 |
| V2-11 | `py -3 tools/verify.py`가 새 층 이름으로 종료 코드 0. T3 하네스 1회 | 커밋 |

### V3 — 훅 이관

- **목적**: 모든 훅 이벤트를 `clew-hook` 실행 파일로 옮긴다. 훅과 MCP 등록을 개발 트리에서 뗀다.
- **선행**: V2. 훅 사례가 Python에서 녹색이어야 한다.

| # | 작업 | 파일 |
|---|---|---|
| V3-01 | 훅이 쓰는 기반을 만든다: `clew-platform`(`process`: 하위 프로세스 실행. `verify_gate`의 git과 `.py` 검사가 쓴다. R2-N-08), `clew-kernel`(`state` `runtime` `i18n` `errlog`, `profile.json` 읽기), `clew-contracts`(선택 기능 이름 표), `clew-agents`(훅 입출력 · 이벤트 표 · `project_rules` · `hook_entry`. ADR-31), `clew-signals`(기록), `clew-queue`(읽기 · 알림). V1-11의 임시 읽기 코드를 `clew-kernel` 호출로 바꾼다 | `crates/clew-platform/`, `crates/clew-kernel/`, `crates/clew-contracts/`, `crates/clew-agents/`, `crates/clew-signals/`, `crates/clew-queue/`, `apps/clew-hook/` |
| V3-02 | 핸들러 9개를 옮긴다. 핸들러마다 자기 사례를 통과한다. `verify_gate`의 `.py` 검사는 4.13절을 따른다 (결정 D10). `verify_gate`가 부르는 git은 읽기 전용 2종뿐이다 [확인] `clew/core/hooks/verify_gate.py:22-36, 68, 75` | `apps/clew-hook/src/handlers/` |
| V3-03 | 디스패처: `stdin` 1회, 핸들러별 예산, 오류 기록, `profile.json` 1회. 핸들러마다 오류 정책(`closed` · `open`)을 선언한다. `safety`만 `closed`다 (4.6절, R2-M-07). 비가드 핸들러의 panic 사례를 T3에 넣는다 (통과 + 기록이어야 한다). Claude `SessionStart`는 입력의 `source`로 가른다. 필드가 없으면 매처별 엔트리 2개를 유지한다 (4.6절, C3 D-06) | `apps/clew-hook/src/`, `tests/e2e/` |
| V3-04 | 상태 파일을 `%TEMP%`에서 `%LOCALAPPDATA%\clew\run\`으로 옮긴다 (의도한 변경) | `apps/clew-hook/`, `tests/conformance/cases/<훅>/<사례 이름>/meta.json` (5.7절의 사례 폴더. 지금은 없는 파일이다) |
| V3-05 | `tools/clew-sh` · `tools/clew-ui`를 워크스페이스에 합친다. `Cargo.lock`이 하나가 된다. `serde_json` 등 공통 의존의 피처를 맞춘다. 합류 전후로 `clew-sh`의 시험 307개와 JSON 출력을 대조한다 (C3 D-04). POSIX의 빌드 · 시험은 `--workspace --exclude clew-sh`로 돈다. `tools/clew-sh/rust-toolchain.toml`을 지운다. CI와 release 경로를 고친다 | `Cargo.toml`, `tools/clew-sh/Cargo.toml`, `tools/clew-ui/Cargo.toml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, (삭) `tools/clew-sh/rust-toolchain.toml`, `tools/clew-sh/Cargo.lock`, `tools/clew-ui/Cargo.lock` |
| V3-06 | 최소 bin 설치: Python `install`이 `clew-hook` · `clew-sh`를 `~/.clew/bin/`에 놓고 해시를 확인한다. 해시는 설치할 때 원본에서 계산해 `runtime.json`에 적는다. `doctor`가 `bin/`의 파일과 대조한다 (V3-12). 슬롯의 `manifest.json`이 V8-08에서 이 자리를 대신한다 (결정 D19). 훅 · MCP 등록 문자열이 고정 진입점을 가리킨다. 설정 편집은 옛 · 새 등록 형태를 모두 인식한다 (R2-M-13). 지금의 인식 정규식은 `clew-hook.py`와 `-m clew.hook`만 안다 [확인] `clew/core/settings_edit.py:22-23`. 새 형태를 더하고 옛 형태는 V7까지 남긴다. 그래야 다시 설치할 때 옛 엔트리가 바뀌고 `uninstall`이 두 형태를 모두 지운다. `clew-ui` 스캐너가 `clew-hook`(.exe)를 clew 훅으로 알아보게 한다 (C3 D-09) | `clew/core/install.py`, `clew/core/adapters.py`, `clew/core/settings_edit.py`, `clew/core/mcp.py`, `tools/clew-ui/src/scanner/hooks.rs` (`:115-117`), `tests/test_settings_edit.py`, `tests/test_adapters.py`, `tests/test_packaging.py` |
| V3-07 | Orca 프로필 3곳의 설정에 든 훅 문자열을 같은 진입점으로 바꾼다. clew는 프로필에 설치하지 않고 제거만 한다 [확인] `clew/core/install.py`. 훅이 프로필에 들어간 경로는 [미확인]이다 (Carbon은 Orca가 복사한다고 보고했다). 수단은 Python `install`의 `settings_edit`다. 훅 명령 문자열만 바꾼다. 자동 동기화는 V5-10이다 | `clew/core/install.py` |
| V3-08 | Python 훅 코드를 지운다. ① 지울 코드는 표 아래의 "V3-08의 파일"이다. ② `is_checkout()`의 판정을 바꾼다. 지금은 저장소 루트의 `clew-hook.py` 유무로 본다 [확인] `clew/core/adapters.py:72-74`. 그 파일이 없어지므로 `pyproject.toml` 유무로 바꾼다 `(총괄 판단: 2.3판)`. `install_mode`가 V5-08에서 이것을 대신한다. ③ 계약 시험에서 `safety_policy` 쪽을 뗀다. `known_diffs.json`의 `safety_policy` 부분을 지운다. `guard` 쪽은 V7-02까지 남는다 (R2-B-05). ④ `test_map.json`의 대응을 확인한 뒤에 지운다 (8장) | (삭) 표 아래의 코드 파일 (`결재:`), (수) `clew/core/adapters.py`, `tests/test_contract_corpus.py`, `tests/contract/known_diffs.json`, `tests/test_packaging.py`, `tests/conformance/test_map.json`, (삭 · 수) 표 아래의 시험 파일 |
| V3-09 | 이벤트별로 30회 이상 잰다 (8장). git을 부르지 않는 이벤트의 25ms 목표를 확정한다. git을 부르는 이벤트(`verify_gate`)는 따로 적는다. ADR-13을 측정값으로 고친다 | `docs/결정_기록.md` (측정값 · ADR-13) |
| V3-10 | macOS · Linux에서 `clew-hook`을 빌드하고 사례를 돈다 (CI) | `.github/workflows/ci.yml` |
| V3-11 | `safety` 핸들러를 `PreToolUse`의 기본 구성에 넣는다 (의도한 변경. 결정 D11). ① 모드는 `warn` + 기록이다 (결정 D15). `deny`는 V5-16에서 올린다. ② `warn` 기록을 쓰기 시작한다 (스키마는 V2-03. 5.5절). ③ V3 ~ V4에는 `safety`를 끄는 CLI 경로가 없다. 지금은 `safety_gate_mode`를 바꾸는 명령이 없기 때문이다 (5.5절). `profile.json`을 직접 고쳐 모드를 내리는 길은 잔여 위험이다 (SEC-10 ②). 모드를 바꾸는 CLI 경로는 V5에서 생긴다 (올림은 등급 0, 내림은 등급 2). ④ 최소 관찰 기간 N의 제안값을 V3 spec에 적는다 (관문 A의 입력. 7.3절) | `clew/core/adapters.py` (`:34`), `apps/clew-hook/`, V3 spec |
| V3-12 | `runtime.json`의 생성 규칙을 정한다 (4.7절의 키 표). ① `python` 키를 적는 곳은 `clew/core/install.py:57` 하나다 [확인]. 다른 키는 다른 곳도 쓴다. ② 설치가 개발 트리 루트 키를 적는다 (V4의 Python 위임이 읽는다. 검사 규칙은 V4 spec의 입력이다. de-8). ③ 쓰기는 읽고-고치고-쓰기다. 모르는 키를 지키고 넘긴다. ④ `doctor`가 훅 실행 파일의 존재 · 해시와 `runtime.json`의 Python 경로 · 개발 트리 루트를 본다 (R-29, 4.6절). 훅 파일이 사라진 것을 `doctor` 밖에서 알아채는 방법은 V3 spec의 입력이다 (R2-N-11) | `clew/core/install.py`, `clew/core/runtime.py`, `clew/core/doctor.py` (`:43`), `clew/commands/doctor.py`, `crates/clew-contracts/data/schemas/` |

- **V3-06의 MCP 범위**: 세 에이전트의 `clew-sh` 등록을 모두 옮긴다. 지금 clew가 등록을 쓰는 대상은 Claude · Codex뿐이다 [확인] `clew/core/mcp.py:15-16`. Antigravity의 `mcp_config.json`은 `clew-sh` 경로 문자열만 바꾼다. 나머지 바이트는 건드리지 않는다. 이 파일은 비밀 가드 대상이라 (V0-08) 값을 읽어 기록하지 않는다.
- **V3-08의 파일** (R2-M-13):
  - (삭) 코드: `clew/core/hook.py`, `clew/core/hooks/`(`__init__.py`와 핸들러 5개), `clew/core/safety_policy.py`, `clew/hook.py`, `clew-hook.py`, 5줄 별칭 5개(`clew/core/compact_handoff.py`, `clew/core/reply_guard.py`, `clew/core/session_length.py`, `clew/core/token_gate.py`, `clew/core/verify_gate.py`). 이 코드를 import하는 제품 모듈은 이 목록 안에만 있다 [확인] `clew/`의 import 줄을 `hook` · `hooks` · `safety_policy`와 별칭 5개의 이름으로 찾았다.
  - 훅 코드를 import하는 시험은 10개다 [확인] `tests/`의 import 줄을 같은 이름으로 찾았다: `tests/test_compact_handoff.py`, `tests/test_extras.py`(`:408` 한 곳), `tests/test_hook.py`, `tests/test_notice_hook.py`, `tests/test_phase2_probes.py`, `tests/test_phase4_automation.py`, `tests/test_reply_guard.py`, `tests/test_session_length.py`, `tests/test_token_gate.py`, `tests/test_verify_gate.py`.
  - 훅을 명령 문자열이나 하위 프로세스로 다루는 시험 후보는 6개다 [확인] `rg -l "clew\.hook\b|clew-hook\.py|core\.hook\b" tests`의 11개에서 위 목록에 든 5개를 뺐다: `tests/test_adapters.py`, `tests/test_codex_hook_shell.py`, `tests/test_install.py`, `tests/test_lock.py`, `tests/test_packaging.py`, `tests/test_settings_edit.py`.
  - 파일마다 지울지 고칠지는 [미확인]이다. V3 spec에서 정한다. 기준은 `test_map.json`이다. 사례가 대신하는 시험은 지운다. 설치와 설정 편집을 보는 시험은 새 등록 형태로 고친다.
  - 지운 뒤 도달성 검사가 닿지 않는다고 보고하는 모듈은 같은 커밋에서 지운다 (4.12절).
- **완료 기준**: 훅 사례 100% (`--impl clew-hook`). 비가드 핸들러의 panic 사례가 통과 + 기록이다 (V3-03). `warn` 기록이 스키마대로 남는다 (V3-11). `PreToolUse`의 웜 중앙값 15ms 미만. git을 부르지 않는 그 밖의 이벤트의 웜 중앙값 25ms 미만. T3 통과 (8장의 V3 칸. 3대 에이전트 + Orca 프로필). T4에서 `doctor` 문제 0건. 끝에 관문 A를 연다 (7.3절).
- **실환경 반영 (사용자 승인 뒤)**: ① 설정 스냅샷 ② 실행 파일 설치 + 해시 확인 ③ 훅 · MCP 등록 전환 ④ Codex `/hooks` 재신뢰 (마지막 1회) ⑤ `doctor` ⑥ 에이전트 설정에서 훅 · MCP의 개발 트리 경로가 0건인지 검색. 실행 중인 `clew-sh.exe`는 잠겨 있다 → 이름을 바꿔 치우고 에이전트를 다시 시작한다.
- **순서**: V3-08은 T4가 녹색이고 사용자가 승인한 뒤에 한다. 그 전에는 설정 스냅샷 복원만으로 Python 훅으로 돌아간다.
- **되돌리기**: 설정 스냅샷 복원 + Codex `/hooks` 재신뢰. V3-08 뒤에는 그 커밋도 되돌린다. 워크스페이스 합류는 V3-05 커밋을 되돌린다. `%LOCALAPPDATA%\clew\run\`으로 옮긴 상태 파일은 캐시다. 되돌리지 않는다.
- **위험**: 판정이 달라진다 (R-03). `Cargo.lock` 합류로 `clew-sh` · `clew-ui`의 의존 버전이 바뀐다 → 합류 커밋에서 `cargo tree` 차이를 리뷰하고 두 앱의 시험을 다시 돈다. 피처가 합쳐져 `clew-sh`의 JSON 키 순서가 바뀐다 → V3-05의 대조 (R-24). 훅 실행 파일이 없으면 가드가 꺼진다 → `doctor` 검사 (4.6절).
- **병렬**: 2명. V3-01을 한 사람이 먼저 끝낸다. 그 뒤 핸들러 · 디스패처(V3-02 ~ 04, 11)와 설치 · 합류(V3-05 ~ 07, 12)를 나눈다. V3-09 · V3-10은 두 묶음이 끝난 뒤 통합자가 한다. V3-08은 마지막이다 ("순서" 참조).

| 작업 | 검증 | 승인 |
|---|---|---|
| V3-01 ~ 04 | `cargo xtask conformance --impl clew-hook` (훅 사례 100%). `cargo xtask layers`. T3의 비가드 핸들러 panic 사례 | 커밋 |
| V3-05 | 합류 전후의 `cargo tree` 차이. `clew-sh` 시험 307개. JSON 출력 대조 | 커밋. (삭)은 `결재:` |
| V3-06, 07, 12 | T3의 V3 칸 (임시 HOME). `doctor` 사례 | 커밋. 실환경 반영 승인 |
| V3-09, 10 | 측정값(콜드 · 웜 p50 · p95). CI 결과 | 커밋 |
| V3-11 | `warn` 사례: 경고 문구와 기록이 남고 명령은 지나간다. 기록 줄이 V2-03의 스키마와 맞다 | 커밋 (`intended_change`) |
| V3-08 | `test_map.json` 대조. `tools/verify.py`의 도달성 검사. `py -3 -m unittest tests.test_contract_corpus` (`guard` 쪽). T4 녹색 | `결재:` |

### V4 — 커널 · 조회 명령

- **목적**: `clew.exe`를 전면 진입점으로 세운다. 조회 명령 10개를 두 묶음으로 옮긴다. 그 뒤 관측을 고친다.
- **선행**: V3.
- **나눔** (C3 D-02): 10개 가운데 4개는 쓰기 경로를 함께 가진다 [확인] (줄 번호는 4.3절의 "순서를 정한 의존"에 있다). 그래서 셋으로 나눈다. V4a는 쓰기가 없는 6개다. V4b는 쓰기를 겸하는 4개다. V4c는 이관 뒤의 기능 변경이다. 묶음마다 완료 기준이 따로 있다.

V4a — 순수 조회 6개 (`status` `cost` `report` `rules` `skill` `title`, 416줄)

| # | 작업 | 파일 |
|---|---|---|
| V4-01 | 6개의 사례를 녹화한다 | `tests/conformance/cases/` |
| V4-02 | ① `apps/clew`: 인자 해석, 소유표 조회, Python 위임. ② 런처 `clew-cli.py`를 새로 만든다. 지금 CLI의 진입점은 `-m clew`다 [확인] `clew/__main__.py:6`. ③ 위임은 `runtime.json`의 개발 트리 루트 키(V3-12)로 런처를 찾는다. 키가 검사를 통과하지 못하면 위임을 거부한다 (4.7절. R2-M-12 ⑤, de-8). ④ 위임할 때 넘기는 `CLEW_*` 변수의 목록을 정한다 | `apps/clew/`, `clew-cli.py` (신) |
| V4-03 | 커널 읽기: `region` 읽기, `settings_edit` 읽기, `profile_repo` 읽기(`git cat-file --batch` 1회, git 절대 경로, `GIT_*` 정리), `tokens`, `pack_store`의 표식 · 해시 함수 (ADR-31) | `crates/clew-kernel/` |
| V4-04 | 도메인 읽기 (V4a 몫): `clew-rules`(`rules` `render` `modes` 읽기), `clew-packs`(`skill_slice`, 저장소 읽기), `clew-agents` 나머지, `clew-observe` | `crates/clew-rules/`, `crates/clew-packs/`, `crates/clew-agents/`, `crates/clew-observe/` |
| V4-05 | 6개의 소유를 옮긴다. 명령 1개 = 커밋 1개. 절차는 4.12절이다. 닿지 않는 Python 모듈만 지운다 | `crates/clew-contracts/data/commands.json`, `apps/clew/`, `clew/__main__.py`, (삭) 닿지 않는 `clew/commands/*.py` (`결재:`) |
| V4-06 | ① `clew.exe`를 `~/.clew/bin/`에 놓고 PATH의 `clew`가 이것을 가리키게 한다. 놓는 것은 Python `install`이다 (4.7절). ② 반영 전에 PATH 값과 shim 파일을 스냅샷에 넣는다. ③ `clew-ui`가 `clew.exe`를 부른다. 지금은 `clew.cmd`를 부른다 [확인] `tools/clew-ui/src/toggler/mod.rs:26`. ④ 이름 충돌 탐지(`shadowing_clew_command`)를 `clew-install`의 조회 함수로 옮긴다 (R2-M-16). Python 함수는 `init`이 Python에 남는 동안 지우지 않는다 [확인] `clew/core/install.py:102`, 호출은 `clew/commands/init.py:300`. ⑤ 바탕화면의 옛 GUI `clew.exe`는 사용자 승인 뒤에 지운다 (D8, C3 M-01 · M-02). ⑥ 스킬 문서의 `clew.cmd` 문구를 고친다 (C3 D-12) | `clew/core/install.py`, `clew/core/shim.py`, `crates/clew-install/`, `tools/clew-ui/src/toggler/mod.rs`, `clew/adapters/claude/evolve/SKILL.md`, `clew/adapters/codex/evolve/SKILL.md`, `clew/adapters/antigravity/evolve/SKILL.md`, `clew/core/evolve_instructions.md` |

V4b — 쓰기를 겸하는 4개 (`doctor` `weekly` `pending` `probe`, 433줄)

| # | 작업 | 파일 |
|---|---|---|
| V4-07 | 4개의 사례를 녹화한다. `doctor --fix`, `weekly --deep`, `pending`의 정리 쓰기, `probe pack`은 사례를 따로 둔다 | `tests/conformance/cases/` |
| V4-08 | 커널 쓰기의 최소: `txn`, 잠금 안의 대기열 정리. `region` · `settings_edit` 쓰기는 V5다 | `crates/clew-kernel/` |
| V4-09 | 상위 도메인의 읽기 조각: `legacy` · `lifecycle` · `install`의 조회, `sync`의 계획 함수, 볼트 경로 찾기, `clew-queue` 읽기 · 정리, `clew-probe` | `crates/clew-install/`, `crates/clew-evolve/`, `crates/clew-rules/`, `crates/clew-vault/`, `crates/clew-queue/`, `crates/clew-probe/` |
| V4-10 | 4개의 소유를 옮긴다. `doctor --fix`는 `clew.exe sync`를 자식으로 실행한다. `weekly --deep`은 `clew.exe evolve --deep`을 자식으로 실행한다. 두 자식은 Python에 위임된다. `probe pack`의 `.py` 심볼은 4.13절을 따른다 (결정 D10). `weekly`의 안내 문구가 바뀐다 (`intended_change`, C3 D-12). `pending` · `doctor` 모듈은 다른 명령이 쓰므로 남는다 (4.12절) | `crates/clew-contracts/data/commands.json`, `apps/clew/`, `clew/__main__.py`, (삭) 닿지 않는 `clew/commands/*.py` (`결재:`) |

V4c — 기능 (이관 뒤, 다른 커밋)

| # | 작업 | 파일 | 통과 조건 | 닫는 항목 |
|---|---|---|---|---|
| V4-11 | `cost`가 링크 스킬과 `SessionStart` 출력을 센다 | `crates/clew-observe/`, `crates/clew-rules/`, `tests/conformance/cases/` | 링크 스킬 1개를 둔 임시 HOME 사례에서 `cost --detail`이 그 스킬을 센다. `SessionStart` 출력의 행이 나온다 | G5 |
| V4-12 | `cost --actual`: 세션 기록의 첫 `usage` 기준, 통제 가능 · 불가 분리 | `crates/clew-observe/` (`cost_actual`, 신), `tests/conformance/cases/` | 세션 기록 대역에서 첫 `usage`의 값과 같은 수를 낸다. 통제 가능과 불가를 따로 낸다 | G5 |
| V4-13 | `doctor` · `weekly`의 감사 항목 (4.9절). `.py` 검사가 꺼졌는지와 `clew` 이름 충돌을 함께 보인다 | `crates/clew-observe/` (`audit`, 신), `crates/clew-install/`, `tests/conformance/cases/` | 감사 항목마다 어긋난 대역 1개에서 경고가 나온다. 정상 대역에서는 경고가 0건이다 | SEC-06 · SEC-23 |
| V4-14 | `status --json`이 `schemas/snapshot.json`을 따른다. `modes.json`을 정본으로 뺀다 | `crates/clew-contracts/data/schemas/snapshot.json`, `crates/clew-contracts/data/modes.json`, `crates/clew-observe/`, `crates/clew-rules/` | ① `status --json`의 출력이 스키마 검증을 통과한다. ② `modes.json`과 `clew/core/modes.py`의 모드 정의가 같다는 대조 시험이 녹색이다. `mode`는 V5까지 Python이 소유한다 | G1 |
| V4-15 | 결정 D5: `scan_events` · `rank_lesson_hits`를 잇거나 지운다. V4를 시작하기 전에 판단 자료를 사용자 선택 질문으로 낸다: 이을 자리(호출 지점), 드는 줄 수, 최근 30일 신호 기록에서 그 기능이 다룰 사건의 수 | ① 이으면 판단 자료에 적은 호출 지점. ② 지우면 (수) `clew/core/transcript_scan.py` (`:45`), `clew/core/vault_search.py` (`:447`)와 그 시험. ③ 두 경우 모두 `tests/contract/py_structure_baseline.json` | ① 이으면 호출 지점의 사례 1개가 녹색이다. ② 지우면 두 함수의 정의와 호출이 0건이다. ③ 두 경우 모두 도달성 기준선의 미연결이 0건이다 | G6 |

- **완료 기준**
  - V4a: 6개의 사례 100%. Rust 소유 6 / 31. `clew status`의 웜 중앙값 50ms 미만. PATH의 `clew`가 `clew.exe` 1개로 풀린다 (`where clew`).
  - V4b: 4개의 사례 100%. Rust 소유 10 / 31. 자식 실행 사례 통과.
  - V4c: 작업마다 V4c 표의 통과 조건을 채운다 (R2-N-10). `cost`의 링크 스킬 누락 0. `verify` 녹색.
- **실환경 반영 (사용자 승인 뒤)**: V4-06. PATH가 바뀌면 승인 범위에 적는다. 옛 GUI 파일의 삭제는 따로 승인받는다.
- **되돌리기**: 명령별 커밋을 되돌린다. Python이 다시 소유한다. PATH와 shim은 V4-06의 스냅샷으로 되돌린다. 옛 GUI 파일의 삭제는 되돌릴 수 없다.
- **위험**: 출력 문구 · 정렬 · 줄바꿈의 미세한 차이 → 사례가 잡는다. `doctor`가 `sync`를 자식 프로세스로 부르는 경로 (4.3절) → 사례를 따로 둔다. Python 위임의 기동이 지금보다 한 단계 늘어난다 → 위임 명령의 지연을 재서 적는다. V4b가 쓰기 커널을 V5보다 먼저 쓴다 → V4-08의 범위를 원자 쓰기와 대기열 정리로 묶는다.
- **병렬**: 2 ~ 3명. V4-02 · V4-03을 먼저 끝낸다. 그 뒤 명령을 크레이트별로 나눈다. V4b는 V4a가 끝난 뒤에 시작한다. `commands.json`과 `apps/clew`의 진입부는 통합자 1명만 고친다.

| 작업 | 검증 | 승인 |
|---|---|---|
| V4-01, 07 | 리뷰어가 사례 목록을 확인한다. Python 구현에서 2회 녹색. 줄 적중률 80% 이상 (8장) | 커밋 |
| V4-02 ~ 04, 08, 09 | `cargo test --workspace --locked`. `cargo xtask layers` | 커밋 |
| V4-05, 10 | 명령마다 그 명령의 사례 100% (Rust 구현). `tools/verify.py`의 도달성 검사 | 커밋 (명령 1개 = 커밋 1개). (삭)은 `결재:` |
| V4-06 | `where clew`의 결과가 1개다. T3의 V4 칸 | 실환경 반영 승인. 옛 GUI 파일 삭제는 `결재:` |
| V4-11 ~ 15 | 단위 시험 + 사례 (`intended_change`). V4c 표의 통과 조건 | 커밋. V4-15는 결정 D5 뒤 |

### V5 — 설치 · 승인

- **목적**: 설정을 쓰는 명령 7개를 옮긴다. 승인 등급제를 넣는다. 훅의 기본 모드를 `deny`로 올린다. 슬롯 설치는 V8로 옮겼다 (결정 D19).
- **선행**: V4.
- 사용자 설정 파일을 쓰는 단계다. 위험이 가장 높다. 핵심 작업(V5-04 ~ 06, V5-09)은 한 사람이 순서대로 한다.
- **순서**: V5-01 → V5-02 · 03 → V5-14 → V5-04 → V5-05 → V5-09 → V5-08 · 11 → V5-13 → V5-10 → V5-06 → V5-17 → V5-12 → V5-16. 작업 번호는 2.1판의 것을 그대로 둔다. 2.3판은 V5-07을 V8로 옮겼고 V5-15를 뺐다. V5-16 · V5-17은 새 번호다.

| # | 작업 | 파일 |
|---|---|---|
| V5-01 | 명령 7개의 사례를 녹화한다. 3개 에이전트 × 설치 · 재설치 · 제거 · 손상된 설정 | `tests/conformance/cases/` |
| V5-02 | `clew-consent`: 등급 판정, `Approval`, 감사 기록 | `crates/clew-consent/` |
| V5-03 | `clew-platform`: 확인 창, OS 인증, 난수 코드 입력, 소유자 ACL | `crates/clew-platform/` |
| V5-04 | 쓰기 커널: `region` · `settings_edit` 쓰기. 속성 시험 + Python과의 차등 시험. `apps/clew-hook`의 `clippy.toml`에 `profile/` 커밋 함수와 설정 쓰기 함수의 호출 금지를 넣는다 (4.1절 규칙 8) | `crates/clew-kernel/`, `apps/clew-hook/clippy.toml` |
| V5-05 | 도메인 쓰기: `clew-rules::sync`, `clew-packs`(저장소 쓰기 · `modes_apply`), `clew-install` 전부 | `crates/clew-rules/`, `crates/clew-packs/`, `crates/clew-install/` |
| V5-06 | 명령 7개의 소유를 옮긴다. ① `lens`는 `mode`의 사용자 프리셋으로 합친다 (의도한 변경). ② `update`는 V5에서 개발 트리를 fast-forward한 뒤 `cargo xtask install`을 다시 돌리라고 안내한다. 반영은 하지 않는다 (의도한 변경) `(총괄 판단: 2.3판)`. 로컬 묶음의 검증 + 슬롯 설치는 V8-08에서 된다 (결정 D19). ③ 기존 `.clew-disabled-skills/`와 `lenses.json`은 백업한 뒤 새 형식으로 옮긴다 (C3 M-03) | `crates/clew-contracts/data/commands.json`, `apps/clew/`, `clew/__main__.py`, (삭) 닿지 않는 Python 모듈 (`결재:`) |
| V5-07 | (옮김) 슬롯 설치는 V8-08이다 (결정 D19, R2-M-10). V5 ~ V7은 V3-06 방식의 고정 진입점 설치를 유지한다 (4.7절) | — |
| V5-08 | `runtime.json`에 `install_mode` 키를 넣는다. ① 값은 V5 ~ V7에 `local`(로컬 빌드의 사본) · `dev`(개발 직결)다. `slot`은 V8-08에서 더한다. ② 개발 직결은 `cargo xtask install --dev`다. 등급 2다. `xtask`가 `clew-consent`의 승인 함수를 불러 `Approval`을 받는다 (4.7절, C4 F-07). `doctor`가 항상 경고한다. ③ 이 키가 `is_checkout()`의 추측(V3-08 ②)을 대신한다. ④ 값의 이름과 두 설치를 가르는 기준은 V5 spec에서 정한다 (4.7절) | `crates/clew-kernel/`, `crates/clew-install/`, `xtask/` (`clew-kernel` · `clew-consent` 의존 추가), `crates/clew-contracts/data/schemas/` |
| V5-09 | 무인 보호 약화를 막는다. ① `clew-rules::sync`의 반영 함수가 `Approval`을 받는다. V0-18의 `plan()` 검사를 그대로 옮긴다 (4.8절). ② 커밋 자리 5곳이 커밋 해시를 감사 기록에 적는다. 쓰기는 함수 1곳에 모은다. V5 ~ V6에 Python에 남는 커밋 경로(`approve` · `rollback` · `profile import` 등)는 `clew.exe`를 거쳐 그 함수를 부른다 (R2-M-17 ①). ③ 감사 기록에 없는 `profile/` 커밋(미승인 커밋)이 `rules/`를 건드렸으면 그 반영은 등급 2다. 도입할 때 초기 기준선을 1번 적는다 (4.8절, C4 F-02). ④ `profile.json`의 `safety_gate_mode` 하향은 등급 2다. 경로는 V5-17이 만든다. 환경 변수 `CLEW_SAFETY_MODE`는 V0-03부터 약한 값을 무시하므로 여기서 다루지 않는다 (C4 F-05). ⑤ 토글러의 켜기에서도 `--yes`를 뺀다. 끄기는 V0-17이 뺐다 [확인] `tools/clew-ui/src/toggler/mod.rs:71`. 켜기 · 끄기 사례를 둔다 (R2-M-17 ③). ⑥ 이 작업은 크레이트 수준의 거부 사례로 검증한다. 무인 경로 8개의 합격 판정은 V5-06 뒤에 한다 (R2-M-17 ②, 5.3절) | `crates/clew-rules/`, `crates/clew-consent/`, `apps/clew/`, `clew/core/approval.py`, `clew/core/rollback.py`, `clew/core/profile_repo.py`, `clew/commands/profile.py`, `tools/clew-ui/src/toggler/mod.rs`, `tools/clew-ui/tests/toggle.rs` |
| V5-10 | Orca 프로필을 `init` · `sync`의 자동 동기화 대상에 넣는다 (결정 D3) | `crates/clew-install/`, `crates/clew-agents/` |
| V5-11 | 백업을 `~/.clew/backup/`에 10개만 둔다. 흩어진 옛 백업의 정리는 따로 승인받는다 | `crates/clew-kernel/` |
| V5-12 | `clew-sh` 울타리를 차단으로 바꾼다. ① `--allow-write` 등록은 등급 2다 (`clew-install`). ② 결정 D1의 "사람 확인 뒤 1회 허용"을 넣는다. `clew` CLI가 등급 2 확인 뒤 `clew-consent`를 거쳐 1회 허용 표식을 쓴다. `clew-hook`이 표식을 읽고 지운다. `clew-sh`는 항상 거부한다 (4.8절, C3 D-08). 표식의 계약은 4.8절이다 (결정 D13). ③ 울타리 차단 전환의 자료는 V1-09의 기록이다. ④ 훅의 `deny` 전환은 V5-16으로 나눴다 (R2-N-10) | `tools/clew-sh/`, `apps/clew-hook/`, `apps/clew/`, `crates/clew-consent/`, `crates/clew-install/` |
| V5-13 | `cargo xtask install`을 만든다 `(총괄 판단: 2.3판)`. ① 로컬 빌드의 사본을 `~/.clew/bin/`에 놓는다. 이름 변경 순서는 4.7절이다. ② 해시와 `install_mode`를 `runtime.json`에 적는다. ③ 등록은 바꾸지 않는다. 등록은 `clew init`이 한다. ④ `cargo xtask dist`가 묶음의 최소 형태를 만든다: 실행 파일 4개 + `manifest.json` + SHA-256. 묶음을 설치하는 것은 V8-08이다. 릴리스 절차는 V8-04다 | `xtask/` |
| V5-14 | ① Python의 `confirm` · `confirm_human` · `ask_consent`를 `clew.exe`의 확인 하위 명령을 실행하는 얇은 함수로 바꾼다. 남은 Python 명령 14개가 같은 등급제를 쓴다 (4.12절, C3 D-01). ② 얇은 함수는 등급과 `--yes` 여부를 함께 넘긴다. 등급 2는 `--yes`를 거부한다. 무인 경로 ⑧(`uninstall --yes`)이 여기서 닫힌다. ③ 대화형 터미널의 `y`도 여기서 닫힌다 (4.8절). ④ 하위 명령의 이름과 프로토콜, 고칠 시험의 수는 V5 spec에서 정한다 | `clew/commands/init.py`, `apps/clew/`, (삭) 닿지 않게 되는 `clew/commands/confirm_window.py` (`결재:`) |
| V5-15 | (뺌) `evolve --rewrite` 앞의 사람 확인은 V0-27이 넣었다 (결정 D18). V6-02가 Rust로 옮길 때 `Approval`을 받게 한다 | — |
| V5-16 | (신) 훅의 기본 모드를 `deny`로 올린다 (`safety.json`의 `default_mode`. 결정 D15, 5.5절). ① `safety` 핸들러의 오류가 `deny`에서 차단 응답을 내는 분기를 넣는다 (V3-03의 `closed` 선언을 쓴다). ② 강제 오류 주입 사례를 둔다. `deny`에서는 차단이다. `warn`에서는 통과 + 기록이다 (R2-M-07 ③). ③ 선행은 V5-12(1회 허용 표식)와 V5-17(모드를 내리는 CLI 경로)이다. ④ 전환의 `결재:` 자료에 최소 관찰 기간 N 동안의 오탐 자료를 넣는다 (5.5절, R2-M-02 ④) | `crates/clew-contracts/data/policy/safety.json`, `apps/clew-hook/src/`, `tests/conformance/cases/`, `tests/e2e/` |
| V5-17 | (신) `safety_gate_mode`를 바꾸는 CLI 경로를 넣는다 `(총괄 판단: 2.3판)`. 지금은 그런 명령이 없다 (5.5절). ① 올림(`warn` → `deny`)은 등급 0이다. ② 내림과 `off`는 등급 2다. ③ 기존 명령의 하위 명령이나 옵션으로 둔다. 명령 수 31개는 그대로다. 자리와 이름은 V5 spec에서 정한다. ④ 값의 쓰기는 `profile.json` 커밋이다. 감사 기록에 적는다 (V5-09 ②) | `apps/clew/`, `crates/clew-kernel/` (`profile_repo`), `crates/clew-consent/` |

- **완료 기준**
  - 명령 7개의 사례 100%. Rust 소유 17 / 31.
  - T3 통과 (8장의 V5 칸. `cargo xtask install` → `init` → 훅 발동 → 다시 설치 → 제거 → 차이 0).
  - SEC-03의 무인 경로 8개가 모두 거부된다 (5.3절). 판정은 V5-06 뒤에 한다.
  - 토글러의 켜기 · 끄기 사례가 통과한다. 남은 Python 명령의 확인이 `clew.exe`를 거친다.
  - `deny`에서 `safety` 오류 주입 사례가 차단이다.
  - T4에서 `doctor` 문제 0건. 끝에 관문 B를 연다 (7.3절).
- **이 PC의 이주 절차 (사용자 승인 뒤)**: ① 에이전트 설정 6곳 스냅샷 ② `cargo xtask install` + 해시 확인 ③ 등록 전환 (`clew init`) ④ 감사 기록에 초기 기준선을 적는다 (등급 2. 4.8절, C4 F-02) ⑤ Codex 재신뢰가 필요한지 확인 (훅 문자열은 그대로여야 한다) ⑥ `doctor` ⑦ 에이전트 설정과 PATH에서 개발 트리 경로가 0건인지 검색 ⑧ `deny` 전환(V5-16)은 따로 `결재:`를 받는다. 자료는 오탐 자료다 (5.5절).
- **되돌리기**: 저장소를 이전 커밋으로 돌려 빌드한 뒤 `cargo xtask install`을 다시 돌린다. V3 ~ V7에는 버전 되돌리기가 없다 (4.7절). 설정은 스냅샷으로 되돌린다. 명령별 커밋 되돌리기. `lens` · `.clew-disabled-skills/`의 형식 이관은 V5-06의 백업에서 되돌린다. `deny` 전환(V5-16)은 `safety.json`의 기본 모드를 되돌리고 다시 설치한다. 그 전에는 V5-17의 내림(등급 2)으로 모드를 낮춘다.
- **위험**: 사용자 설정이 깨진다 (R-06) → 스냅샷, T3 선행, 차등 시험. OS 인증이 시험을 막는다 (R-07) → 임시 HOME 전용 무인 변수 (등급 0 · 1만. 4.8절). 승인 UX가 바뀐다 → `intended_change`와 결정 기록. `deny` 전환 뒤 오탐이 작업을 막는다 (R-27) → 1회 허용(V5-12)과 모드 내림(V5-17)을 먼저 넣는다.
- **병렬**: 핵심은 직렬. `clew-consent` · `clew-platform`(V5-02, 03)과 `clew-sh` 울타리(V5-12)는 따로 나눌 수 있다. V5-08 · 10 · 11 · 13은 핵심 사이에 한 사람이 한다. V5-16 · V5-17은 통합자가 한다.

| 작업 | 검증 | 승인 |
|---|---|---|
| V5-01 | 리뷰어가 사례 목록을 확인한다. Python 구현에서 2회 녹색. 줄 적중률 80% 이상 | 커밋 |
| V5-02, 03, 14 | `cargo test -p clew-consent -p clew-platform --locked`. 무인 거부 사례 (등급 2의 `--yes` 거부 포함). 확인 창과 OS 인증은 실제 앱에서 본다 (`E3`) | 커밋. (삭)은 `결재:` |
| V5-04, 05 | 속성 시험 + 차등 시험 (같은 입력에 Python과 Rust가 같은 바이트를 낸다) | 커밋 |
| V5-09 | ① 크레이트 수준의 거부 사례 (`Approval` 없는 반영, 미승인 커밋의 등급 2). ② 감사 기록 대조 사례 (커밋 자리 5곳). ③ 토글러 켜기 · 끄기 사례 (`cargo test --locked --manifest-path tools/clew-ui/Cargo.toml`) | 커밋 |
| V5-08, 11, 13 | T3의 V5 칸. 다시 설치 사례 (`bin/`에 옛 사본이 있는 상태) | 커밋 |
| V5-10 | 임시 HOME의 Orca 프로필 3곳 사례 | 커밋 |
| V5-06 | 명령마다 그 명령의 사례 100%. `tools/verify.py`의 도달성 검사. 끝난 뒤 SEC-03의 무인 경로 8개가 모두 거부되는지 본다 (T3) | 커밋 (명령 1개 = 커밋 1개). (삭)은 `결재:` |
| V5-17 | 올림은 확인 없이 된다. 내림은 무인 실행에서 거부된다 (사례) | 커밋 |
| V5-12 | 울타리 차단 사례. 1회 허용 표식 사례 (쓰기 → 읽기 → 지우기, 만료, 해시 불일치) | 커밋. `clew-sh.exe` 교체는 실환경 반영 승인 |
| V5-16 | 강제 오류 주입 사례 (`deny`에서 차단, `warn`에서 통과 + 기록). 모드 × 판정 표의 `deny` 칸 사례 (5.5절) | 커밋. `deny` 전환의 실환경 반영은 `결재:` (자료: 최소 관찰 기간 N 동안의 오탐 자료) |

### V6 — 나머지 도메인

- **목적**: 남은 명령 14개를 옮긴다. Python이 소유하는 명령이 0이 된다.
- **선행**: V5.
- **순서**: V6-09 → V6-01 → V6-02 ~ 07 → V6-08. V6-09는 번호가 뒤지만 맨 먼저 한다. 그 결과가 V6-05의 구현과 의존성을 정한다.

| # | 작업 | 파일 |
|---|---|---|
| V6-09 | (신. R2-M-11) 볼트 훑기 검색의 시간을 잰다. V6 spec의 첫 항목이다. ① 색인 없이 볼트 파일을 훑는 검색을 실제 볼트에서 잰다. ② 목표값은 V6 spec에서 정한다. 기준은 같은 볼트 · 같은 검색어의 지금 Python 구현 시간이다 `(총괄 판단: 2.3판)`. ③ 목표 안이면 색인과 SQLite 묶음을 뺀다. 밖이면 SQLite를 묶어 넣는다. ④ 측정값과 결정을 spec에 적는다 | V6 spec (코드 변경 없음) |
| V6-01 | 명령 14개의 사례를 녹화한다 | `tests/conformance/cases/` |
| V6-02 | `clew-evolve` 쓰기 + `clew-queue` 쓰기 → `approve` `edit` `reject` `later` `rollback` `evolve`. `evolve --rewrite`의 반영 함수가 `Approval`을 받는다. V0-27이 넣은 확인을 이어받는다 (결정 D18) | `crates/clew-evolve/`, `crates/clew-queue/`, `apps/clew/` |
| V6-03 | `clew-packs` 원격 설치: git 절대 경로, 40자 commit SHA, 파일 해시. 매니페스트 밖 팩은 `--commit` 필수 + 등급 2 → `packs` | `crates/clew-packs/` (`remote`) |
| V6-04 | `clew-mcp` → `mcp`. 외부 MCP 등록은 등급 2다 | `crates/clew-mcp/` |
| V6-05 | `clew-vault` → `vault`. 전문 검색의 구현은 V6-09의 결정을 따른다 (4.13절, R2-M-11). ① 훑기 검색이 목표 안이면 색인 없이 구현한다. ② 밖이면 SQLite를 묶어 넣는다 (FTS5 + trigram). 그때는 기존 색인 파일을 그대로 여는지 확인하고, 안 되면 다시 색인한다. ③ 두 경우 모두 1 ~ 2글자 검색의 사례를 둔다 (지금은 `LIKE` 경로다). 색인은 다시 만들 수 있는 캐시다 (C3 M-04) | `crates/clew-vault/` |
| V6-06 | `profile` `project` `proof` `relay` `shield`. 자리는 4.3절의 표다. `profile`은 `clew-packs`와 `clew-kernel`에, `project`는 `clew-agents`에 둔다. `proof` · `relay` · `shield`는 `apps/clew`의 명령 모듈이다. `shield`의 `.py` 검사는 4.13절을 따른다 (결정 D10) | `apps/clew/`, `crates/clew-packs/`, `crates/clew-agents/`, `crates/clew-kernel/` |
| V6-07 | `evolve --deep`의 외부 전송 동의를 등급 2로 넣는다 (의도한 변경) | `crates/clew-evolve/` |
| V6-08 | 소유표 31 / 31을 확인한다. `guard.py`와 차이 목록은 여기서 지우지 않는다. 개발 도구가 V7까지 `guard`를 쓴다 [확인] `tools/pre_commit.py:15`, `tools/verify.py:128-130`. V7-02에서 지운다 (R2-B-04) | `crates/clew-contracts/data/commands.json` (확인만) |

- **완료 기준**: 명령 14개의 사례 100%. Rust 소유 31 / 31. T3 통과. `verify` 녹색. V6-09의 측정값과 결정이 spec에 있다.
- **실환경 반영**: `cargo xtask install`로 다시 설치한다 (사용자 승인 뒤).
- **되돌리기**: 명령별 커밋을 되돌린다. 설치본은 저장소를 이전 커밋으로 돌려 빌드한 뒤 `cargo xtask install`을 다시 돌린다 (V5와 같다. 4.7절). 다시 만든 볼트 색인은 캐시다. 되돌리지 않는다.
- **위험**: Rust로 바꾸기 어려운 기능 (R-16). 새 의존성 (R-12). 팩 설치의 보안 검사가 옮기다 약해진다 → 기존 `test_packs`의 거부 사례 전부를 사례로 옮긴다.
- **병렬**: 3명. `evolve` · `queue`(V6-02), `packs` · `mcp`(V6-03, 04), `vault` · 나머지(V6-05, 06). 크레이트가 달라 파일이 겹치지 않는다. 소유를 옮기는 커밋(`crates/clew-contracts/data/commands.json`, `apps/clew`의 진입부)은 통합자가 한다 (7.5절). V6-09는 병렬을 시작하기 전에 끝낸다.

| 작업 | 검증 | 승인 |
|---|---|---|
| V6-09 | 측정 방법 · 볼트 크기 · 값 · 결정이 V6 spec에 있다. 리뷰어가 같은 명령으로 값을 다시 잰다 | spec 승인 |
| V6-01 | 리뷰어가 사례 목록을 확인한다. `test_packs`의 거부 사례가 모두 있는지 `test_map.json`으로 본다. 줄 적중률 80% 이상 | 커밋 |
| V6-02 ~ 07 | 명령마다 그 명령의 사례 100%. `cargo xtask layers`. 등급 2 경로의 무인 거부 사례 | 커밋 (명령 1개 = 커밋 1개) |
| V6-08 | 소유표 31 / 31. `tools/verify.py`의 도달성 검사 | 커밋 |

### V7 — Python 제거 · UI 통합

- **목적**: 제품 런타임에서 Python을 없앤다. UI가 같은 크레이트를 쓴다.
- **선행**: V6. 사용자가 실환경에서 V6 설치본을 써 본 뒤에 시작한다.
- **순서**: V7-01 → V7-03 → V7-02 → V7-06 → V7-07 → V7-08. V7-04 · 05는 이와 나란히 한다. V7-03을 V7-02보다 먼저 한다 (R2-B-04). 개발 도구가 `guard`를 쓰기 때문이다. V7-03과 V7-02는 연달아 한다. 그 사이에 Python을 고치지 않는다.

| # | 작업 | 파일 |
|---|---|---|
| V7-01 | 데이터 파일을 크레이트 안으로 옮긴다 (`git mv`): 어댑터 템플릿, 에이전트 정의, 규칙 조각. `include_str!`의 상대 경로를 같은 커밋에서 고친다 (4.2절). 대상 폴더 이름은 V7 spec에서 확정한다 | `clew/adapters/` → `crates/clew-agents/templates/`, `clew/agents/` → `crates/clew-install/` (`agent_defs`), `clew/core/fragments/` · `clew/core/fragments_compact/` · `clew/core/fragments_extra/` → `crates/clew-rules/fragments/` (이동. `결재:`) |
| V7-02 | Python을 지운다. ① `clew/`, `clew-cli.py`, `pyproject.toml`, Python 단위 시험을 지운다. `clew/core/guard.py`가 여기서 없어진다 (R2-B-04). ② 위임 코드, 소유표, `runtime.json`의 `python` 키를 지운다. 개발 트리 루트 키는 남긴다 (4.7절). ③ `guard` 쪽 대조 자료를 지운다: 차이 목록과 말뭉치 대조 시험 (R2-B-05). 말뭉치는 남긴다. ④ `guard`를 import하는 시험 3개를 처리한다 [확인] `tests/test_assay.py:15`, `tests/test_guard.py:10`, `tests/test_mcp.py:15`. `test_guard` · `test_mcp`는 지운다. `test_assay`는 팩 시험이라 남긴다. `:15`의 import와 `:427`의 `guard.scan()` 단언을 뺀다. 그 단언은 `clew-security`의 사례로 옮긴다 `(총괄 판단: 2.3판)`. `test_assay`에는 `clew.core`를 쓰는 시험이 하나 더 있다 [확인] `tests/test_assay.py:562-573`(`clew.core.cost`로 두 팩의 정적 토큰이 120 미만인지 본다). 이 시험도 뺀다. 같은 단언은 `clew cost`의 사례로 옮긴다 `(총괄 판단: 2.3판)` (C4 F-03). ⑤ 팩 스크립트와 그 시험은 남긴다 | (삭) `clew/`, `clew-cli.py`, `pyproject.toml`, `tests/test_guard.py`, `tests/test_mcp.py`와 그 밖의 Python 코어 단위 시험, `tests/contract/known_diffs.json`, `tests/test_contract_corpus.py`, `tests/conformance/test_map.json`, `crates/clew-contracts/data/commands.json`. (수) `tests/test_assay.py`, `apps/clew/` (위임 코드), `crates/clew-kernel/` (`runtime`) (`결재:`) |
| V7-03 | 개발 도구를 `xtask`로 옮긴다. ① `tools/verify.py` → `xtask verify`. `tools/pre_commit.py` → `xtask pre-commit`. ② 두 도구의 `guard` 호출을 `clew-security` 호출로 바꾼다 [확인] `tools/pre_commit.py:15`, `tools/verify.py:128-130`. ③ `verify.py`의 Python 구조 검사 2개(동결 · 도달성)는 옮기지 않는다. 기준선과 함께 없앤다 (4.12절). ④ `tools/fetch_gui.py`를 없앤다. ⑤ `tools/hooks/pre-commit` · `tools/hooks/pre-push`를 같은 커밋에서 `xtask` 호출로 바꾼다 (C3 D-12). ⑥ `xtask verify`는 남는 Python 시험(팩 스크립트)을 계속 돌린다 | `xtask/`, `tools/hooks/pre-commit`, `tools/hooks/pre-push`. (삭) `tools/verify.py`, `tools/pre_commit.py`, `tools/fetch_gui.py`, `tests/contract/py_structure_baseline.json` (`결재:`) |
| V7-04 | `clew-ui`의 스캐너 · 토글러를 도메인 크레이트 호출로 바꾼다. `mask.rs`의 비밀 접두어 판정을 `clew-security` 호출로 바꾼다 [확인] `tools/clew-ui/src/mask.rs:7-19`(접두어 11개가 따로 있다) (R2-N-07) | `tools/clew-ui/src/scanner/`, `tools/clew-ui/src/toggler/`, `tools/clew-ui/src/mask.rs` |
| V7-05 | 변이 IPC를 `Preview → Apply`로 바꾼다. 등급 2는 `clew-consent`를 쓴다 | `tools/clew-ui/src/` |
| V7-06 | 크레이트를 정리한다: `unsafe` 재검토, `layers.json` 최종 확인. 크레이트는 합치지 않는다 (결정 D16) | `crates/`, `tools/` |
| V7-07 | 사례의 기대값을 Rust 회귀 골든으로 굳힌다. `intended_change` 표시를 정리한다 | `tests/conformance/` |
| V7-08 | CI를 정리한다: 3개 OS 빌드 · 시험 · `deny` · `audit`. POSIX는 `--workspace --exclude clew-sh`다 | `.github/workflows/ci.yml` |

- **완료 기준**: 제품 런타임의 Python 0줄 (팩 스크립트 제외). Python이 없는 Windows 환경에서 T3 통과 (`E3`가 필요하다). `clew-ui --scan-json`과 `clew status --json`의 항목이 일치한다. `Preview → Apply` 2단계와 등급 2 승인 호출을 실제 앱에서 확인한다 (`E3`). `verify` 녹색.
- **실환경 반영**: `cargo xtask install`로 다시 설치한다 (사용자 승인 뒤).
- **되돌리기**: V7-02 · V7-03 커밋을 되돌린다. V7-01의 데이터 이동은 그 커밋을 되돌린다. 설치본은 저장소를 이전 커밋으로 돌려 빌드한 뒤 `cargo xtask install`을 다시 돌린다 (4.7절). 버전 되돌리기 명령은 V8-08에서 생긴다.
- **위험**: 대량 삭제 → `결재:`. UI 회귀 → 화면 검증 담당(Antigravity → Codex)이 확인한다. Python이 없는 환경을 이 PC에서 만들기 어렵다 → PATH에서 Python을 뺀 셸로 1차 확인하고 CI의 깨끗한 러너로 2차 확인한다.
- **병렬**: 2명. 제거 · 도구(V7-01 ~ 03, 07, 08)와 UI(V7-04, 05). V7-06은 두 쪽이 모두 끝난 뒤에 통합자가 한다. `crates/`와 `tools/`를 함께 건드리기 때문이다 (R2-N-10).

| 작업 | 검증 | 승인 |
|---|---|---|
| V7-01 | `cargo build --workspace`. 사례 전부 녹색 (경로만 바뀌었다) | `결재:` (이동) |
| V7-03 | `cargo xtask verify`와 `cargo xtask pre-commit --all`이 녹색이다. `tools/hooks/`의 두 훅이 `xtask`를 부르는지 커밋 1번으로 본다 | `결재:` (삭제) |
| V7-02 | PATH에서 Python을 뺀 셸에서 T3. CI의 깨끗한 러너에서 T3. `rg "clew.core" tests` 0건. `test_assay`가 녹색이다 | `결재:` (삭제) |
| V7-04, 05 | `clew-ui --scan-json`과 `clew status --json`의 대조. `mask.rs`에 접두어 목록이 없다. 실제 앱에서 `Preview → Apply`와 등급 2를 본다 (`E3`) | 커밋. 화면 검증 담당의 확인 |
| V7-06 ~ 08 | `cargo xtask layers`. `cargo xtask conformance` 전부. CI 3개 OS | 커밋 |

### V8 — 문서 · 공개본

- **목적**: 문서를 맞추고 공개본을 낸다. 공개 릴리스에 필요한 슬롯 설치를 만든다 (결정 D19).
- **선행**: V7.
- **순서**: V8-08 → V8-04 → V8-05 → V8-06. V8-01 ~ 03과 V8-07은 이와 나란히 한다.

| # | 작업 | 파일 | 승인 |
|---|---|---|---|
| V8-08 | (신. 결정 D19, R2-M-10) 슬롯 설치를 만든다. V8-04보다 먼저 한다. ① `~/.clew/app/<ver>/`, `manifest.json`(파일 해시), `current.txt`를 둔다. 이전 슬롯 1개를 보존한다. ② `clew update`가 로컬 묶음을 검증하고 설치한다. `clew update --rollback`이 이전 슬롯으로 돌린다. 교체 순서는 4.7절이다. ③ `install_mode`에 `slot`을 더한다. 공개 설치본에는 개발 트리 루트 키가 없다. ④ 팩(`packs/`)을 슬롯에 둘지 실행 파일에 내장할지 V8 spec에서 정한다. 어댑터 자산은 V7-01부터 실행 파일에 들어 있다. ⑤ 실행 중인 실행 파일을 Windows가 지우거나 덮지 못하는지 잰다 [미확인]. ⑥ T3 사례 2개를 둔다 (4.7절). ⑦ `doctor`가 `bin/`의 해시를 슬롯의 `manifest.json`과 대조한다 | `crates/clew-install/` (`slot`, `update`), `crates/clew-observe/` (`doctor`), `apps/clew/`, `tests/conformance/cases/` | 커밋. 실환경 반영은 `결재:` |
| V8-01 | `PLAN.md`를 이 문서로 바꾼다. v1은 `docs/archive/`로 옮긴다. 9장을 `docs/결정_기록.md`를 가리키는 줄로 줄인다 | `PLAN.md`, `PLAN_v2.md` (이동), `docs/archive/` (신) | 덮어쓰기 승인 |
| V8-02 | `README.md` · `README.ko.md`: 설치 절차, "Python 표준 라이브러리" 문구, 계층 표 | `README.md`, `README.ko.md` | 커밋 |
| V8-03 | `docs/결정_기록.md`를 마지막으로 대조한다. V0-25 뒤에 쌓인 결정이 모두 있는지 본다. 9장에 따로 남은 결정이 없는지 본다 | `docs/결정_기록.md` | 커밋 |
| V8-04 | 릴리스 절차: 태그 → 3개 OS 빌드 → 묶음 + SHA-256. 자산 이름은 결정 D8을 따른다. 묶음은 V5-13의 `xtask dist`가 만든다. 묶음의 설치는 V8-08의 슬롯 설치가 한다 | `.github/workflows/release.yml`, `xtask/` | 커밋. 태그 · 릴리스는 `결재:` |
| V8-05 | `install.cmd` · `install.sh`를 "묶음 내려받기 + 해시 대조 + 묶음 안 `clew`의 슬롯 설치(V8-08) + `clew init`"으로 바꾼다. 이름이 겹치는 옛 GUI 파일이나 `pipx` · `uv` 설치본이 남아 있으면 알린다. 삭제는 사용자가 한다 (C3 M-01 · M-02) | `install.cmd`, `install.sh` | 커밋 |
| V8-06 | 공개본 분기를 정리한다 (결정 D4). 로컬에만 있는 항목을 먼저 나열한다. 공개본에만 있는 커밋 26개(1.2절)의 처리 방식을 정한다: 병합, 다시 적용, 버림 가운데 하나다. 방식을 사용자 선택 질문으로 승인받은 뒤에 한다 | git 분기 (파일 변경 없음) | `결재:` 방식, `결재:` push |
| V8-07 | `collaboration.md` 두 벌을 정본 1곳 + 포인터로 정리한다 (저장소 밖) | 저장소 밖의 `collaboration.md` 2개 | `결재:` 전역 문서 |

V8-08의 설계 입력은 4건이다 (r2 검토, R2-M-10). 4.7절의 "업그레이드"에 반영했다.

- 확정점(`current.txt` 교체)을 파일 교체 뒤에 둔다 (zo-2).
- 옛 파일 이름에 버전을 붙인다: `<이름>.<옛 버전>.old` (de-9).
- V5 ~ V7의 복구 수단은 `cargo xtask install` 다시 돌리기다. 슬롯이 생기면 `clew update --rollback`이 대신한다 (co-7).
- 파일이 없는 구간은 Windows에만 있다. POSIX는 이름 변경 1번이다 (ic-5).

- **완료 기준**: `xtask pre-commit --all` 통과. 정본 문서 어긋남 0건. V8-08의 T3 사례 2개가 녹색이다. 슬롯 설치본에서 `doctor`가 녹색이다. 깨끗한 환경에서 설치 스크립트 → `init` → 훅 발동 → `update` → `update --rollback` → 제거가 된다 (`E3`가 필요하다).
- **실환경 반영**: 이 PC의 설치를 슬롯 설치로 바꾼다 (`install_mode`가 `local`에서 `slot`으로). 설정 6곳 스냅샷을 먼저 뜬다. 사용자 승인 뒤에 한다 (`결재:`).
- **되돌리기**: 문서는 커밋을 되돌린다. v1은 `docs/archive/`에 있다. 슬롯 설치본의 버전은 `clew update --rollback`으로 되돌린다. 슬롯 전환 자체는 `cargo xtask install`을 다시 돌려 되돌린다. 공개본 push와 릴리스는 되돌릴 수 없다.
- **위험**: 배포 방식이 바뀌어 기존 사용자가 끊긴다 (R-14). README가 말하던 제품 성격이 바뀐다 (R-15). 슬롯 교체 도중 꺼진다 (R-06). Windows가 실행 중인 파일을 잠근다 (R-19).
- **병렬**: 2명. 슬롯 · 릴리스(V8-08, 04, 05)와 문서(V8-01 ~ 03). V8-06 · V8-07은 총괄이 사용자와 한다.

| 작업 | 검증 | 승인 |
|---|---|---|
| V8-08 | T3 사례 2개 (4.7절). `doctor`의 해시 대조 사례 (맞음 · 어긋남). 깨끗한 환경에서 설치 → `update` → `update --rollback` (`E3`). Windows 잠금 실측값이 spec에 있다 | 커밋. 실환경 반영은 `결재:` |
| V8-01 ~ 03 | `xtask pre-commit --all`. 리뷰어가 정본 문서의 값(버전 · 명령 수 · 훅 핸들러 수 · 크레이트 수)을 대조한다 | V8-01은 덮어쓰기 승인. 나머지는 커밋 |
| V8-04, 05 | 태그 없이 릴리스 워크플로를 시험 실행한다 (묶음과 SHA-256 파일이 나온다). 설치 스크립트를 깨끗한 러너에서 돌린다. 해시가 틀린 묶음을 거부하는 사례 | 커밋. 태그 · 릴리스는 `결재:` |
| V8-06 | 로컬에만 있는 항목의 목록. 처리 방식의 사용자 선택 질문 | `결재:` 방식, `결재:` push |
| V8-07 | 두 문서가 정본 1곳 + 포인터 1곳이다 | `결재:` 전역 문서 |

### 단계별 되돌리기

관문에서 "중단"을 고르거나 단계가 실패하면 이 표로 되돌릴 범위를 정한다 (7.3절, 7.4절).

| 단계 | 되돌리는 대상 | 수단 | 되돌릴 수 없는 것 |
|---|---|---|---|
| V0 | 코드, 훅 명령 문자열, `clew-sh.exe` | 커밋 되돌리기, 설정 스냅샷, 보관한 이전 `clew-sh.exe` | Codex 훅 신뢰는 다시 해야 한다 |
| V1 | 새 크레이트, `xtask`, TS 생성물, `verify.py`의 `xtask` 호출, 교체한 `clew-sh.exe` (V1-09) | V1-05 · 06 · 07 · 09를 함께 되돌린다. 보관한 이전 `clew-sh.exe`를 되돌려 놓는다 | 없다 |
| V2 | 러너, 계약, 시계 주입, CI | 커밋 되돌리기 | 없다 |
| V3 | 훅 · MCP 등록, `~/.clew/bin/`, 워크스페이스 합류, Python 훅 삭제 | 설정 스냅샷 + Codex 재신뢰, V3-05 · V3-08 커밋 되돌리기 | `%LOCALAPPDATA%\clew\run\`으로 옮긴 상태 파일 (캐시다) |
| V4 | 명령 소유, PATH · shim | 명령별 커밋 되돌리기, PATH · shim 스냅샷 | 지운 옛 GUI 파일 |
| V5 | 명령 소유, `bin/`의 사본, 설정 6곳, `lens` 형식, 훅의 기본 모드 | 이전 커밋을 빌드해 `cargo xtask install`, 설정 스냅샷, V5-06의 백업. 기본 모드는 `safety.json`을 되돌리고 다시 설치한다 (V5-16) | 정리한 옛 백업 (V5-11). 감사 기록은 지우지 않는다 |
| V6 | 명령 소유, `bin/`의 사본 | 명령별 커밋 되돌리기, 이전 커밋을 빌드해 `cargo xtask install` | 다시 만든 볼트 색인 (캐시다) |
| V7 | Python 삭제, 데이터 이동, 개발 도구, UI | V7-01 · V7-02 · V7-03 커밋 되돌리기, 이전 커밋을 빌드해 `cargo xtask install` | 없다 |
| V8 | 문서, 슬롯 설치, 공개본 | 커밋 되돌리기, `docs/archive/`의 v1, `clew update --rollback`, 슬롯 전환은 `cargo xtask install` | 공개본 push, 릴리스 |

V3 ~ V7에는 버전 되돌리기 명령이 없다 (4.7절, 결정 D19). 설치본을 되돌리는 수단은 "저장소를 그 커밋으로 돌린다 → 빌드한다 → 설치를 다시 돌린다"다.

---

## 7. 진행 방식

### 7.1 단계 안의 흐름

1. `spec`을 쓴다: 목표, 비목표, 파일, 완료 기준, 검증.
2. (이관 단계) 사례를 녹화하고 리뷰어가 목록을 확인한다.
3. 실패하는 시험을 먼저 쓴다 (`anvil`). 고치기 전에 넣는 회귀 시험에는 예상 실패 표시를 단다 (8장).
4. 구현한다.
5. 구현자가 아닌 에이전트가 리뷰한다. 리뷰어는 고치지 않는다. 이관 커밋에서는 기능 변경이 섞였는지 본다 (P11).
6. 총괄이 `verify`와 `xtask conformance`를 직접 돌린다. 워커 보고만 믿지 않는다.
7. 사용자가 커밋을 승인한다. 승인 1회 = 행위 1개다.
8. `HANDOFF.md`를 갱신한다.

### 7.2 코딩 전에 할 일

- 2.1판의 EGM 검토 1회는 끝났다. 지적 133건을 실행 항목 36개로 묶었다. 2.2판은 그 결과와 결정 D13 ~ D16을 반영했다.
- 2.2판의 전체 재검토(2회차) 1회도 끝났다. 지적 102건을 실행 항목 43개로 묶었다 (Blocker 5 · Major 27 · Nit 11). 2.3판은 43개를 모두 본문에 반영했다 (결정 D20). 쟁점 4건은 결정 D17 ~ D20으로 닫았다.
- 2.3판에서 고친 줄은 작성자가 아닌 쪽(Carbon)이 1회 대조했다 (C4. 사용자 승인 뒤 실행). 전체 재검토는 다시 하지 않는다 (2회차 통합 보고서의 권고). C4를 받아 고친 줄(`(C4 F-nn)` 표시)은 다시 대조받지 않았다 (부록 A). 그 줄은 V0 spec을 쓸 때 코드와 맞춰 본다.
- 결정 D1 ~ D4 · D7 ~ D20은 확정됐다 (9.2절). D5는 V4 전까지 정한다.
- 계획 승인 뒤의 순서는 12장의 체크리스트다. 앞의 4개는 미커밋 변경 3개의 주인 확인, 브랜치, 포인터와 결정 이관(V0-24 · V0-25), 커버리지 표(V0-23)다.

### 7.3 결재 지점

| 행위 | 태그 | 언제 |
|---|---|---|
| 커밋 | `결재:` | 단계마다 (V4 ~ V6은 명령마다 묶어서 받을 수 있다) |
| 실환경 반영 (T4) | `결재:` | V0, V1 (`clew-sh.exe` 교체), V3, V4-06, V5, V6, V7, V8-08 (R2-M-20) |
| 훅의 `deny` 전환 | `결재:` | V5-16. V5의 다른 반영과 따로 받는다. 자료는 최소 관찰 기간 N 동안의 오탐 자료다 (5.5절) |
| `git push` | `결재:` | 커밋과 따로 |
| 태그 · 릴리스 | `결재:` | V8-04 |
| 공개본 push | `결재:` | V8-06 |
| 파일 삭제 | `결재:` | 6장의 작업표에 (삭)으로 적은 작업 전부. 옛 GUI 파일 (V4-06), 옛 백업 정리 (V5-11 · 5.7절). 총괄이 지울 목록을 먼저 보인다. 단계 끝에 묶어서 받을 수 있다 |
| 전역 문서 변경 | `결재:` | V8-07 |
| `PLAN.md` 덮어쓰기 | `결재:` | V8-01 |
| 관문 A · B | `결재:` | V3 끝, V5 끝 (아래) |

#### 관문 (결정 D14)

관문은 사용자가 "계속 / 중간 출구 / 중단"을 고르는 지점이다. 총괄이 판정 자료를 보고하고 사용자 선택 질문으로 묻는다. 사용자가 고르기 전에는 다음 단계의 브랜치를 만들지 않는다.

| 관문 | 때 | 판정 자료 | 중간 출구 |
|---|---|---|---|
| A | V3 끝 | ① `PreToolUse` 훅의 지연 (목표: 웜 중앙값 15ms 미만) ② 훅 사례 100% ③ T4에서 `doctor` 문제 0건 ④ `warn` 기록에서 낸 그때까지의 오탐률. 값만 보고한다 (정의는 5.5절, R2-M-02) ⑤ V0 ~ V3의 실측 비용 (기간, 커밋 수, 리뷰에서 되돌린 횟수) ⑥ 워크스페이스 빌드 시간 | **출구 A**: Python을 유지한다. `clew-hook` · `clew-sh` 경계만 Rust로 둔다 |
| B | V5 끝 | ① Rust 소유 17 / 31 ② SEC-03의 무인 경로 8개가 모두 거부된다 ③ `cargo xtask install`의 T3 통과: 설치 → `init` → 훅 발동 → 다시 설치 → 제거 → 차이 0 (R2-M-10) ④ 두 언어의 파일 계약 위반 수 ⑤ Python 위임이 더하는 지연 ⑥ V4 ~ V5의 실측 비용 ⑦ `deny` 전환(V5-16)의 상태: 전환했는지, 오탐 자료를 기다리는지 `(총괄 판단: 2.3판)` | **출구 B**: 남은 명령 14개를 Python 위임으로 둔다 |

- 숫자 기준이 있는 자료는 A의 ① ~ ③과 B의 ① ~ ③이다. 이것을 못 맞추면 "계속"을 권하지 않는다. 나머지는 총괄이 값만 보고한다. 판단은 사용자가 한다.
- **관문 A의 질문은 2개다.** 첫째는 "계속 / 출구 A / 중단"이다. 둘째는 `deny` 전환 전의 최소 관찰 기간 N이다. 총괄이 V3 spec에서 제안한 값을 첫 선택지로 낸다 (5.5절).
- **출구 A를 고르면 남는 일**: P12의 동결을 푼다. SEC-03 ⑥ · ⑦은 V0에서 이미 닫혔다 (V0-27 · V0-26, 결정 D18). 그래서 `clew-consent`를 따로 만드는 일은 없다 (R2-M-03). 남는 것은 ⑧(`uninstall --yes`)과 대화형 터미널의 `y`다. Python `confirm()` 쪽에서 닫는다. 훅의 `deny` 전환과 1회 허용 수단(V5-12 · V5-16 · V5-17)을 할지는 그때 다시 정한다. G7을 "미달"로 적는다. 계획 문서를 그 구조로 다시 쓴다.
- **출구 B를 고르면 남는 일**: Python 위임 경로와 `runtime.json`의 개발 트리 루트 키가 영구 구조가 된다. 공개 설치본(V8-08)에 Python 코드를 싣는 방법을 다시 설계한다. 명령 14개의 동결을 푼다. G7을 "미달"로 적는다. V7의 Python 삭제를 하지 않는다.
- "중단"을 고르면 그때까지의 커밋은 남긴다. 되돌릴 범위는 6장 끝의 표에서 고른다.

### 7.4 멈추는 기준

- 같은 문제에 3번 실패하면 멈추고 보고한다.
- `verify`가 적색이면 다음 묶음으로 가지 않는다. 고치기 전에 넣는 회귀 시험은 예상 실패 표시를 달아 `verify`를 녹색으로 둔다 (8장). 표시는 고치는 작업이 뗀다.
- 흑상자 불일치를 `intended_change`로 덮지 않는다. 결정 기록과 리뷰어 승인이 없으면 불일치는 실패다.
- **V1 중단 기준**: Rust 엔진이 V1의 말뭉치를 100% 맞추지 못하면 V2로 가지 않는다 (4.5절).
- **V3 중단 기준**: 네이티브 훅이 15ms 목표(웜 중앙값)나 훅 사례 100%를 못 맞추면 등록하지 않는다. 사용자에게 보고하고 관문 A를 앞당겨 연다. 선택지에 1판의 하이브리드 안(`PreToolUse`만 네이티브)과 출구 A가 있다.
- 다른 세션이 이관 중인 명령의 Python 코드를 고치면 멈춘다.

### 7.5 이관 중 규칙

- **동결**: Python이 소유한 명령에는 버그 수정과 보안 수정만 넣는다. 새 기능은 Rust 소유가 된 뒤에 넣는다. 확인 함수를 고치거나 부르는 일(V0-26 · V0-27 · V5-14)은 보안 수정이다.
- **한 명령 = 한 소유자**: CLI로 닿는 구현은 1개다. 소유가 바뀌는 커밋에서 Python 진입점의 그 명령을 뗀다. 닿지 않게 된 모듈은 같은 커밋에서 지운다. 다른 명령이 쓰는 모듈은 라이브러리로 남는다 (4.12절).
- **파일 소유**: 크레이트 1개 = 구현자 1명. 루트 `Cargo.toml` · `Cargo.lock`, `crates/clew-contracts/data/`의 `layers.json` · `commands.json`, `apps/clew`의 진입부는 통합자 1명만 고친다. 명령의 소유를 바꾸는 커밋도 통합자가 한다.
- **의존 추가**: 새 크레이트 의존은 spec에 적고 리뷰어가 본다. `deny.toml` 허용 목록을 같은 커밋에서 고친다.

---

## 8. 시험 전략

| 층 | 내용 | 합격선 | 도는 때 |
|---|---|---|---|
| T0 | 크레이트 계층 · 금지 의존, `unsafe` 위치, 금지 API, 생성물 차이 0, 공급망(`deny` · `audit` · `--locked`), 소유표 일관성, 닿지 않는 코드, Python 구조 동결, 개인정보 가드 | 위반 0 | 커밋마다 |
| T1 | 단위 시험. Rust `cargo test --workspace --locked` (POSIX는 `--exclude clew-sh`) + 남은 Python 단위 (V7에 팩 스크립트의 시험만 남는다) | 전부 통과 | 커밋마다 |
| T2 | 계약 시험. 말뭉치(Rust 100%, Python은 차이 목록), 파일 계약 골든(두 구현), 속성 · 차등 시험, 잠금 상호 운용 | 전부 통과 | 커밋마다 |
| TC | 흑상자 동등성. 옮긴 명령 · 이벤트는 Rust 구현으로, 나머지는 Python 구현으로 돈다 | 100% | 커밋마다 (바뀐 명령), 단계 끝 (전부) |
| T3 | 임시 HOME E2E: 설치 → `init` → 훅 발동 → 다시 설치 → 제거 → 차이 0. 업그레이드 · 되돌리기는 V8-08부터 넣는다 (결정 D19) | 3대 에이전트 + Orca 프로필 | 단계 끝 |
| T4 | 실환경 연기 시험 | `doctor` 문제 0건 | 사용자 승인 뒤 |

T0의 "닿지 않는 코드"와 "Python 구조 동결"은 검사 3개가 본다 (R2-M-09, G6).

| 검사 | 보는 것 | 자리 | 기간 |
|---|---|---|---|
| Python 동결 검사 | 역방향 간선 · 순환이 기준선보다 늘었는지 | `tools/verify.py`의 T0 | V2-08 ~ V7-03 |
| Python 도달성 검사 | 남은 진입점에서 닿지 않는 모듈이 기준선보다 늘었는지 | `tools/verify.py`의 T0 | V2-08 ~ V7-03 |
| Rust 미사용 코드 | 쓰지 않는 함수 · import | `cargo clippy -- -D warnings`. `xtask verify`의 T0가 부른다 | V1-01부터 |

T2의 Python 쪽 말뭉치 대조는 두 벌이 따로 끝난다 (R2-B-05). `safety_policy` 쪽은 V3-08까지다. `guard` 쪽은 V7-02까지다. 그 뒤에는 Rust 100%만 남는다.

이 표는 V5 뒤의 모양이다. 지금의 `tools/verify.py`는 같은 이름을 다른 뜻으로 쓴다. 아래 두 표가 그 차이와 단계별 유효 범위를 정한다.

#### 지금의 층과 새 층

| 층 | 지금 (`tools/verify.py`) [확인] `:108-143` | VER2에서 바뀌는 것 | 바꾸는 작업 |
|---|---|---|---|
| T0 | AST로 보는 import · 계층 경계 검사(`clew/core` 전체) + 개인정보 · 비밀값 가드(`pre_commit.py --all`) | `xtask`의 검사를 더한다 | V1-01 (clippy), V1-07 (`xtask` 호출), V2-06 (공급망), V2-08 (Python 동결 · 도달성 검사), V2-11 (소유표), V7-03 (`xtask verify`로 옮긴다. Python 검사 2개는 없앤다) |
| T1 | Python 전체 회귀 시험 (`tests/` 전수, 병렬) | Rust 단위 시험을 더한다 | V1 (새 크레이트), V3-05 (워크스페이스 전체) |
| T2 | `cargo test --manifest-path tools/clew-ui/Cargo.toml` (`--skip-rust`로 건너뛴다) | 계약 시험으로 바꾼다. 지금의 `cargo test`는 T1로 간다 | V0-14 (`clew-sh` 가드 시험을 더한다), V2-11 (재배치) |
| TC | 없다 | 새로 만든다 | V2-01 (러너), V2-07 (첫 사례) |
| T3 | 없다 | 새로 만든다 | V2-11 (하네스), V3 (첫 실행) |
| T4 | 없다. 사람이 `doctor`를 돌린다 | 절차로 적는다 | V2-11 |

#### 단계별 유효 범위

완료 기준의 "T0 ~ T2", "T3 통과"는 이 표의 그 단계 칸을 뜻한다.

| 단계 | T0 | T1 | T2 | TC | T3 | T4 |
|---|---|---|---|---|---|---|
| V0 | 지금의 T0 | 지금의 T1 | 지금의 T2 + `clew-sh` 가드 시험 | — | — | 손으로 `doctor` |
| V1 | + `xtask layers` · 생성물 차이 · clippy | + 새 크레이트 | V0과 같다. 말뭉치 판정은 T1 안에서 돈다 | — | — | `clew-sh.exe` 교체 뒤 손으로 `doctor` |
| V2 | + 공급망 · Python 동결 · 도달성 검사 · 소유표 | V1과 같다 | 새 T2 (계약 시험) | 훅 사례, Python 구현 | 하네스만 만든다 | — |
| V3 | 전부 | 워크스페이스 전체 | 전부. `safety_policy` 쪽 대조는 V3-08에서 끝난다 | 훅 사례, Rust 구현 | **훅 E2E 부분집합**: 설치 → 훅 발동 → 제거 → 차이 0. 비가드 핸들러의 panic 사례 (V3-03) | `doctor` 0건 |
| V4 | 전부 | 전부 | 전부 | + 명령 10개 | V3과 같다 + PATH 진입점 | `doctor` 0건 |
| V5 ~ V6 | 전부 | 전부 | 전부 | + 옮긴 명령 전부 | **전부**: `cargo xtask install` → `init` → 훅 발동 → 다시 설치 → 제거 → 차이 0. 무인 경로 8개의 거부 (V5-06 뒤). 강제 오류 주입 (V5-16) | `doctor` 0건 |
| V7 | 전부. Python 검사 2개는 V7-03에서 없어진다 | Rust 전부 + 팩 스크립트의 Python 시험 | 전부. `guard` 쪽 대조는 V7-02에서 끝난다 | 전부, Rust 구현 | V5와 같다. Python이 없는 환경에서 돈다 | `doctor` 0건 |
| V8 | 전부 | V7과 같다 | 전부 | 전부 | V7과 같다 + 슬롯 사례 2개 · 업그레이드 · 되돌리기 (V8-08) | `doctor` 0건 |

- SEC-03의 무인 경로 시험은 두 층에 있다. V0의 ① ~ ⑦은 T1의 Python 단위 시험이다 (V0-17 · 18 · 26 · 27). V5의 8개 경로 시험은 T3이다 (V5-06 뒤. 임시 HOME에서 무인으로 시도하고 거부를 확인한다). 등급 2의 성공 경로는 사람 확인이 필요해 흑상자 사례로 검증하지 못한다. 실환경에서 손으로 본다 (4.8절, R2-M-05).
- **Python 시험 933개는 옮기지 않는다.** 그 자리를 네 가지가 맡는다: 흑상자 사례(동작), 녹화 때의 줄 적중률(덮은 범위), Rust 단위 · 속성 시험(내부), 말뭉치(보안 판정).
- **줄 적중률의 하한은 80%다** (ADR-32). 대상은 옮기는 명령이 닿는 Python 모듈이다. 하한에 못 미치면 그 명령의 소유를 옮기지 않는다. 덮지 못한 줄은 사례를 더하거나 `meta.json`에 이유를 적는다. 재는 도구는 `coverage`다. 하위 프로세스까지 재려면 `COVERAGE_PROCESS_START`를 쓴다. `coverage`는 개발 · CI 전용 도구다. 제품의 의존이 아니다 (V2-13).
- 기존 시험 가운데 거부 · 경계 사례(팩 검증, 링크 거부, 손상된 설정)는 사례로 **반드시** 옮긴다. 리뷰어가 시험 파일과 대조한다. 대응은 `tests/conformance/test_map.json`에 적는다. `xtask`는 대응이 없는 시험 파일의 삭제를 막는다.
- **예상 실패 표시**: 고치기 전에 넣는 회귀 시험에는 표시를 단다 (Python `unittest.expectedFailure`, Rust `#[ignore]`). 넣을 때 한 번 돌려 실패를 확인한다. 고치는 작업이 표시를 뗀다. 단계 끝에는 표시가 0개다.
- **성능을 재는 방법**: 훅과 명령의 프로세스 자체를 잰다. 30회 이상 돌린다. 첫 회(콜드)와 나머지(웜)를 따로 적는다. 판정은 웜의 중앙값(p50)으로 한다. p95를 함께 적는다. 에이전트가 느끼는 지연은 다른 열에 적는다. 재는 스크립트는 V1-11에서 `xtask`에 넣는다.
- 말뭉치에는 정상 명령도 넣는다. 오탐률을 함께 보고한다.
- macOS · Linux는 이 PC에서 돌릴 수 없다. "CI 통과 = `E2`, 실기기 = 미확인"으로 보고한다.
- 린터 · 타입 검사 · 시험의 결과는 "실행함 / 없음 / 실행하지 못함"으로 보고한다.

---

## 9. 결정 표

1 사실 = 1 정본 원칙(3장 P1 · 11장)에 따라 VER2의 모든 설계 결정 · 사용자 결정 · 검토 처리 및 단계별 구현 결정은 단일 정본인 [`docs/결정_기록.md`](docs/결정_기록.md)의 **"VER2"** 절에 수록되어 있다 (`V0-25` 이관 · `V8-01` 축약 · `V8-03` 전수 대조 완료).

### 9.1 설계 결정

- `ADR-01 ~ ADR-32` 전문과 버린 대안·근거(및 `V3-09` 실측을 반영한 `ADR-13` 갱신): `docs/결정_기록.md`의 **"VER2-3. 설계 결정 ADR-01 ~ ADR-32"** 및 **"VER2-16"** 참조.

### 9.2 사용자 결정

- 사용자 결정 `D1 ~ D21` 전문과 영향·해석: `docs/결정_기록.md`의 **"VER2-2. 사용자 결정 D1 ~ D21"** 참조.
- 사용자 진행 지시(`VER2-1`), EGM 검토 1·2회 및 Carbon C4 대조(`VER2-4 ~ VER2-6`), V0 ~ V8 단계별 총괄·구현 확정 기록(`VER2-7 ~ VER2-22`): `docs/결정_기록.md`의 **"VER2"** 절 참조.
- 우선순위: `docs/결정_기록.md` > `PLAN.md` > 코드 · `ROADMAP.md` · `HANDOFF.md`. 새 결정은 이 문서가 아니라 `docs/결정_기록.md`에만 기록한다.

---

## 10. 위험 등록부

| ID | 위험 | 가능성 | 영향 | 완화 |
|---|---|---|---|---|
| R-01 | 이관 중 두 언어가 같은 파일을 다르게 읽고 쓴다 | 중간 | 높음 | 4.12절의 이중 커널 규칙. 파일 계약 골든. 잠금 상호 운용 시험. 형식 변경 금지 |
| R-02 | Python 시험 933개가 없어져 회귀를 놓친다 | 중간 | 높음 | 사례 녹화 + 줄 적중률 하한 80% (4.12절) + 시험 ↔ 사례 매핑 파일 (`xtask`가 매핑 없는 시험의 삭제를 막는다) + 리뷰어의 시험 파일 대조. 거부 · 경계 사례는 반드시 옮긴다 |
| R-03 | 네이티브 훅이 Python 훅과 다르게 판정한다 | 중간 | 높음 | 훅 사례 100%. 미달이면 등록하지 않는다 (7.4절) |
| R-04 | 훅 명령이 바뀌어 Codex 훅 신뢰가 풀린 채 지나간다 | 중간 | 중간 | 바꾸는 때를 V0 · V3로 한정. 이주 절차에 재신뢰 단계를 넣는다 |
| R-05 | 가드 강화로 정상 명령이 막혀 작업이 멈춘다 | 중간 | 중간 | 말뭉치의 정상 명령으로 오탐을 잰다. 기록 모드로 먼저 넣는다 |
| R-06 | 실환경 이주 중 에이전트 설정이 깨진다 | 낮음 | 높음 | 스냅샷, T3 선행, 속성 · 차등 시험. V3 ~ V7의 되돌리기는 이전 커밋의 빌드를 다시 설치하는 것이다 (4.7절). `clew update --rollback`은 V8-08부터다 (D19) |
| R-07 | OS 인증이 자동화 흐름과 시험을 막는다 | 중간 | 낮음 | 임시 HOME 전용 무인 변수. 이 변수는 등급 0 · 1에만 듣는다. 등급 0 · 1은 인증이 없다. 등급 2의 성공 경로는 실환경에서 손으로 본다 (4.8절, R2-M-05) |
| R-08 | macOS · Linux를 이 PC에서 확인할 수 없다 | 높음 | 중간 | CI에서 빌드 · 사례를 돈다. 실기기는 "미확인"으로 적는다 |
| R-09 | SEC-03이 V5까지 다 닫히지 않는다 (1판보다 늦다) | 낮음 | 높음 | V0-17 · V0-18 · V0-26 · V0-27이 무인 경로 ① ~ ⑦을 V0에서 막는다 (D17, D18). ⑧(`uninstall --yes`)과 대화형 터미널의 `y`는 V5-14가 닫는다. 그때까지 이 둘은 남는다. 위협 모델은 "에이전트의 실수와 단발 오동작"이다 (D13) |
| R-10 | 이관이 중간에 멈춰 두 언어가 굳는다 | 중간 | 중간 | 단계마다 일관된 상태로 끝난다. V3 뒤는 1판의 하이브리드와 같은 모양이다. 소유표와 `doctor`가 남은 양을 보여 준다. 관문 A · B에 중간 출구가 있다 (7.3절) |
| R-11 | 공개본 분기가 더 벌어진다 | 높음 | 낮음 | VER2 동안 공개본에 push하지 않는다. V8에서 한 번에 정리한다 |
| R-12 | 새 의존 크레이트가 공급망 위험을 들여온다 (창 · 인증 · 전문 검색) | 중간 | 중간 | 표준 라이브러리 우선. `deny` · `audit`. 의존 추가는 리뷰 항목 |
| R-13 | `clew.exe` 이름이 GUI 자산과 겹친다 | 중간 | 낮음 | 결정 D8(GUI는 `clew-ui.exe`). PATH의 `clew`는 지금 `clew.cmd` 1개로 풀린다 [확인] `Get-Command clew -All` (1건). 바탕화면의 옛 GUI `clew.exe`는 V4-06에서 승인 뒤 지운다. 충돌 탐지를 `doctor`에 둔다 (V4-13) |
| R-14 | 배포 방식이 바뀌어 `pipx` 사용자가 끊긴다 | 중간 | 중간 | V8에서 이주 안내를 쓴다. VER2 전에는 공개 릴리스가 없다 |
| R-15 | "Python 표준 라이브러리만 쓴다"는 제품 성격이 바뀐다 | 높음 | 낮음 | README를 V8에서 다시 쓴다. "런타임 의존 0"으로 바꿔 말한다 |
| R-16 | Rust에 그대로 없는 기능이 있다 (`.py` 검사, 탐색 정규식, FTS5 trigram, 확인 창) | 높음 | 중간 | 4.13절에서 대체를 정했다. `.py` 검사는 결정 D10이다. 전문 검색의 색인을 둘지는 V6-09의 측정 뒤에 정한다. 동작이 달라지면 `intended_change`로 적는다 |
| R-17 | 서명 없는 실행 파일을 백신 · SmartScreen이 막는다 | 중간 | 중간 | 범위 밖. SHA-256을 공개한다. V8에서 다시 본다 |
| R-18 | 이관하면서 "고치고 싶은 것"이 섞인다 | 높음 | 중간 | P11. 리뷰 항목에 "사례 기대값이 바뀌었는가"를 넣는다 |
| R-19 | 실행 중인 실행 파일이 잠겨 교체가 실패한다 | 높음 | 낮음 | 이름을 바꿔 치운 뒤 새 파일을 놓는다 (4.7절). 에이전트 재시작을 절차에 적는다. 슬롯 설치는 옛 이름에 버전을 붙인다 (V8-08). Windows의 잠금 동작(덮어쓰기 오류 32 · 삭제 오류 5 · `.old` 이름 변경 성공)은 V8-08에서 실측 확인했다 [확인] (`E2`) |
| R-20 | 다른 세션이 이관 중인 `clew/`를 고친다 | 중간 | 중간 | 7.5절의 동결 규칙. 단계 시작 전에 알린다 |
| R-21 | 계획이 커서 중간에 흐지부지된다 | 중간 | 중간 | 단계마다 독립 가치가 있다. V0 = 상 등급 8건 모두에 1차 조치. V3 = 훅 지연 해소. V5 = 승인 등급제 |
| R-22 | 총괄의 Rust 종착 설계에 숙의에서 걸러졌을 오류가 있다 | 중간 | 높음 | Carbon의 교차 반박(C3: 결함 13건, 누락 6건)과 EGM 검토 1회(지적 133건 → 실행 항목 36개)를 2.2판에 반영했다. EGM 재검토 1회(지적 102건 → 실행 항목 43개)를 2.3판에 반영했다. 2.3판에서 고친 줄은 Carbon의 대조 1회(C4: 새 결함 8건, 모순 2건, 틀린 인용 5건)를 거쳤다. EGM 검토는 다시 받지 않았다. C4를 받아 고친 줄은 아무도 다시 대조하지 않았다 (부록 A). 관문 A · B에서 다시 판정한다. V1 · V2는 종착 구조와 무관하게 쓸모가 있다 (정본, 엔진, 공급망 게이트) |
| R-23 | V0-18 · V0-26의 사람 확인이 자동 흐름을 막는다 (`mode` 전환 뒤의 자동 반영, `update` 뒤의 반영, 파이프로 `y`를 넣는 무인 스크립트) | 중간 | 낮음 | 사용자가 정했다 (D17, D18). 바뀔 것이 없으면 지금과 같다. 바뀔 것이 있는데 사람 확인이 없으면 반영하지 않고 `clew sync`를 1줄로 알린다. 최초 설치와 임시 HOME은 예외다. 임시 HOME 밖의 무인 사용자는 이 PC에 없다 [1차 점검] |
| R-24 | 워크스페이스 합류로 `clew-sh`의 출력이 바뀐다 (피처 합침, JSON 키 순서) | 중간 | 중간 | 피처를 `[workspace.dependencies]` 한 곳에서 정한다. 합류 전후의 출력과 시험 307개를 대조한다 (V3-05) |
| R-25 | 같은 계정의 에이전트가 1회 허용 표식을 위조한다 | 낮음 | 높음 | 수용한 위험이다 (D13). 표식은 마찰 수단이다. 반영 길목에는 표식이 없다 (D17). 보호를 낮추는 변경(등급 2)은 OS 인증이 막는다. 감사 기록에 남긴다. 5.6절에 적었다 |
| R-26 | 크레이트 16개의 빌드 · 관리 부담이 크다. 내용이 적은 크레이트가 생긴다 | 높음 | 낮음 | 사용자가 정했다 (D16). 공통 의존은 `[workspace.dependencies]` 한 곳에 둔다. `xtask layers`가 간선을 자동으로 본다. 빌드 시간을 단계 끝마다 적는다 |
| R-27 | V3 ~ V5의 `warn` 단계에서 훅이 파괴 명령을 통과시킨다 | 중간 | 중간 | 사용자가 정했다 (D15). `clew-sh`는 V0부터 최소 규칙 3개를 거부한다 (V0-09). 훅은 경고와 기록을 남긴다 (5.5절). V5-16에서 `deny`로 올린다. 관문 A는 그때까지의 오탐 값을 보고한다. 전환의 `결재:`는 최소 관찰 기간 N 동안의 오탐 자료로 판정한다 |
| R-28 | 문서가 크다. V4 이후의 세부가 구현 중에 바뀐다 | 높음 | 낮음 | 사용자가 정했다 (D14). V4 이후의 작업표는 단계 spec에서 파일 단위로 다시 푼다. 관문 A · B에서 남은 단계를 다시 확인한다 |
| R-29 | `runtime.json`의 Python 경로나 개발 트리 루트를 바꾸면 다음 `clew` 실행 때 임의 스크립트가 돈다 | 낮음 | 높음 | 이 두 키는 설치만 적는다. 다른 키는 다른 곳도 쓴다 (V3-12, 4.7절의 키 표). 위임 전에 개발 트리 루트 키를 검사한다 (4.7절). `doctor`가 기록한 경로를 다시 대조한다. 같은 계정의 직접 편집은 잔여 위험이다 (5.6절). V7에서 Python 위임과 `python` 키가 없어진다 |

### 10.1 위험별 대응 작업

완화책마다 그것을 실행하는 작업을 적는다. 작업이 없는 위험은 "수용한 위험"이다.

| ID | 대응 작업 | 비고 |
|---|---|---|
| R-01 | V2-03, V2-04, V2-05 | 4.12절의 이중 커널 규칙 |
| R-02 | V2-07, V2-13, 단계별 첫 녹화 (V4-01 · V4-07 · V5-01 · V6-01) | 하한에 못 미치면 소유를 옮기지 않는다 |
| R-03 | V2-07, V3-02, 관문 A | 7.4절의 V3 중단 기준 |
| R-04 | V0-10, V3-06, V3 · V5의 이주 절차 | 재신뢰 안내는 12장 13번 |
| R-05 | V1-03, V1-09, V3-11 | V3-11은 `warn`으로 켠다 (D15) |
| R-06 | V5-04, V5-13, V8-08, T3 | 버전 되돌리기 명령은 V8부터다 (D19) |
| R-07 | V5-02, V5-03 | 무인 변수는 임시 HOME에서만, 등급 0 · 1에만 듣는다 |
| R-08 | V2-12, V3-10, V7-08 | 실기기 확인은 수용한 위험이다 |
| R-09 | V0-17, V0-18, V0-26, V0-27, V5-14 | ⑧과 대화형 터미널의 `y`는 V5까지 남는다 |
| R-10 | 관문 A · B (7.3절) | 중간 출구 2개 |
| R-11 | V8-06 | VER2 동안 공개본에 push하지 않는다 |
| R-12 | V2-06 | 의존 추가는 리뷰 항목이다 (7.5절) |
| R-13 | V4-06, V4-13 | 결정 D8 |
| R-14 | V8-05 | — |
| R-15 | V8-02 | — |
| R-16 | V3-02, V4-10, V6-09, V6-05, V6-06 | 4.13절. V6-05는 V6-09의 결정을 따른다 |
| R-17 | 없음 | 수용한 위험. V8에서 다시 본다 |
| R-18 | 7.1절의 리뷰 절차 | P11. 리뷰 항목 1줄이다 |
| R-19 | V3-06, V5-13, V8-08, V1 · V3 · V5의 반영 절차 | 4.7절의 이름 변경 순서 |
| R-20 | V2-08 | 7.5절의 동결 규칙 |
| R-21 | 관문 A · B | 단계마다 독립 가치가 있다 |
| R-22 | EGM 검토 2회 (끝남), Carbon의 고친 줄 대조 C4 (끝남), 관문 A · B | C4를 받아 고친 줄은 다시 대조받지 않았다. V0 spec을 쓸 때 코드와 맞춰 본다 (7.2절) |
| R-23 | V0-18, V0-26 | 사용자가 수용했다 (D17, D18) |
| R-24 | V3-05 | — |
| R-25 | V5-02, V5-12 | 수용한 위험. 감사 기록으로 탐지한다 |
| R-26 | V1-01, V1-07 | 사용자가 수용했다 (D16) |
| R-27 | V0-09, V3-11, V5-12, V5-17, V5-16 | 사용자가 수용했다 (D15) |
| R-28 | 단계별 spec, 관문 A · B | 사용자가 수용했다 (D14) |
| R-29 | V3-12 | 직접 편집은 수용한 위험이다 |

---

## 11. 문서 정리

| 정본 | 담는 것 | 조치 |
|---|---|---|
| `PLAN.md` | 설계와 단계 | V8에서 이 문서로 교체. v1은 `docs/archive/` |
| `ROADMAP.md` | 단계의 상태 | V0에서 현행화, 단계마다 갱신 |
| `HANDOFF.md` | 지금 위치와 다음 일 | 단계 끝마다 갱신 |
| `docs/결정_기록.md` | 결정과 이유, `intended_change`의 근거 | 계획 승인 직후 V0-25에서 9.1 · 9.2를 옮긴다. 그 뒤의 새 결정은 이 파일에만 쓴다 |
| `docs/함정_기록.md` | 겪은 함정 | 없다. V0에서 만든다 |
| `README.md` · `README.ko.md` | 사용자 안내 | V8에서 설치 절차와 계층 표 교체 |
| `crates/clew-contracts/data/commands.json` | 명령의 소유자 | 이관 중의 정본. V7에서 지운다 |
| `tests/conformance/test_map.json` | 기존 Python 시험 → 흑상자 사례의 대응 | V2-13에서 만든다. V7-02에서 지운다 |
| `tests/contract/py_structure_baseline.json` | Python 구조의 기준선 (동결 · 도달성. P12) | V2-08에서 만든다. V7-03에서 지운다 |

한 사실은 한 곳에만 쓴다. 다른 문서는 그 줄을 가리킨다.

---

## 12. V0 착수 체크리스트

승인이 나면 이 순서로 시작한다.

1. 다른 세션의 미커밋 변경 3개의 주인을 확인한다. 주인이 처리할 때까지 그 파일은 건드리지 않고 V0 브랜치에 넣지 않는다. V0가 같은 파일을 고쳐야 하면 주인의 처리를 기다린다.
   - **결과** (2026-12-23, 사용자 결정): 그대로 두고 V0에서 뺀다.
2. 브랜치 `v2/V0-seal`을 판다.
   - **결과** (2026-12-23, 사용자 결정): 별도 worktree로 만들었다. 기준은 `abb7bf7`이다. 변경은 없다.
3. `PLAN.md`(v1)에 포인터 1줄을 넣는다 (V0-24). 9.1 · 9.2와 EGM 실행 항목(1차 36개 + 2차 43개), C4의 지적(새 결함 8건 · 모순 2건)의 처리 결과를 `docs/결정_기록.md`에 옮긴다 (V0-25).
4. 커버리지 표를 만든다 (V0-23). 표의 결과로 V0의 `clew-sh` 작업 범위를 확정한다.
   - **결과** `(V0-23)`: `clew-sh` 작업 10개(V0-04 ~ 09, V0-19 ~ 22)를 그대로 둔다. 빠진 발견 1건을 SEC-25로 더하고 V0-28을 더했다. SEC-17은 당기지 않는다. 표는 `research/56_VER2/보고/보안_커버리지.md`에 있다.
5. V0의 `spec`을 쓴다. 파일 범위는 6장 V0 표다. 아래 8개를 spec에서 확정한다 (R2-M-18). 그 뒤의 4개는 4번의 결과로 더했다 `(V0-23)`.
   - **결과** `(V0 spec)`: 썼다 (`research/56_VER2/spec/V0_spec.md`). 아래 12개의 결과는 spec 6장에 있다. 2.3판과 다른 점 32개는 spec 9장에, 남은 [미확인] 6개는 spec 10장에 있다. Carbon이 1회 대조했다 (C5, 처리 표는 spec 부록 B). 사용자가 2026-12-23에 합의했다. 다른 점은 6장 V0에 옮겼다. 아래 줄은 2.3판의 문구 그대로다.
   - V0-04의 검사 함수 자리
   - V0-20의 링크 명령 목록
   - 임시 HOME의 판정 방법 (4.8절. OS 조회의 호출 방법은 [미확인]이다)
   - V0-26으로 깨지는 시험의 수와 파일, `CLEW_NO_WINDOW`의 처리
   - V0-08의 TS 시험이 이 PC에서 통과하는지 (명령은 팩의 README에 있다)
   - V0-17 · V0-18 뒤 토글러 화면의 처리
   - V0-18의 `init` 안의 거부의 종료 코드와 `doctor --fix` 확인 화면의 내용 (C4 F-01, F-04)
   - V0-15가 덮지 않는 작업의 검증 방법
   - V0-28의 넣는 줄의 자리와 시험 방법. 변수 상속이 자식 프로세스(`clew edit`의 편집기, `evolve --deep`의 CLI, `proof`의 검증 명령)에 주는 영향 `(V0-23)`
   - V0-13의 방법. Python 3.11의 `shutil.which`가 그 변수를 따르는지는 [미확인]이다. 그래서 찾은 경로가 현재 폴더 아래가 아닌지 직접 본다 `(V0-23)`
   - V0-27 뒤에 `clew-ui`의 압축 반영은 확인 창이 2번 뜬다 (`evolve --rewrite`와 `approve`). 그 처리 `(V0-23)`
   - 저장소 경로에 `&()^|<>`가 있을 때 훅 명령이 도는지. `check_repo_path()`는 이 글자를 거부하지 않는다 [확인] `clew/core/install.py:268-277`. 깨지면 V0-10이 거부 글자에 넣는다 `(V0-23)`
6. `clew-sh` 전체 시험 시간을 잰다 (V0-14의 범위를 정한다). 빌드는 다른 `--target-dir`에서 한다.
   - **결과** (2026-12-23, 이 PC, E2): 307개가 모두 통과했다. `cargo test` 전체가 6.2초와 3.8초다 (2회). 그 가운데 시험이 3.3초다. 가드 시험 13개만 돌리면 0.3초다. 처음 빌드는 68.5초, `clew-sh`만 다시 빌드하면 21.7초, 파일 1개를 고친 뒤의 빌드는 4.7 ~ 4.9초다. 빌드 산출물은 1.7GB다. 그래서 V0-14는 전체 시험을 넣는다. `cargo fmt --check`와 `cargo clippy -- -D warnings`도 지금 통과한다.
7. V0-01을 먼저 고친다. 총괄이 `py -3 tools/verify.py`를 돌려 녹색을 확인한다 (R2-M-19). 지금은 T1이 1건 실패한다. 이 걸음 전에는 8번의 "녹색 유지"를 판정할 수 없다.
8. 우회 회귀 시험 14종을 **예상 실패 표시**로 먼저 넣는다. 넣을 때 한 번 돌려 실패를 확인한다. `verify`는 녹색을 유지한다 (7.4절).
9. Python 묶음과 Rust 묶음을 워커 2명에게 나눈다. Python 묶음 안의 순서는 V0-26 → V0-17 · V0-18 · V0-27이다 (6장 V0의 병렬 줄). 리뷰어는 구현자가 아닌 에이전트로 정한다.
10. 교차 리뷰를 한다. 치명 · 중대 지적 가운데 풀리지 않은 것이 0건이어야 한다.
11. 총괄이 `py -3 tools/verify.py`를 직접 돌려 종료 코드 0을 확인한다. 예상 실패 표시가 0개인지 확인한다.
12. 사용자에게 커밋 승인을 받는다.
13. 사용자에게 실환경 반영(V0-10, `clew-sh` 교체) 승인을 따로 받는다. 반영 뒤 Codex의 `/hooks` 재신뢰를 안내한다. V0-18 뒤에는 바뀔 것이 있을 때 `clew sync`의 확인 창이 1회 뜬다는 것도 안내한다.
14. `HANDOFF.md`를 갱신한다.

위협 모델은 "에이전트의 실수와 단발 오동작"이다 (D13, 5.1절). V0의 작업은 이 범위로 판정한다.

---

## 부록 A. 확인 상태

| 구분 | 항목 |
|---|---|
| 코드로 확인 (E1) | 5.3의 [확인] 표시 항목, 4.3의 모듈 · 명령 줄 수(`wc -l`, 합 13,483), 벽시계 호출 18개 파일, 워크플로에 공급망 검사 없음, `release.yml`의 3개 OS 행렬과 SHA-256, 두 Rust 앱의 의존 목록 · release 프로필, `unsafe` 119건, `confirm_human`의 동작, 토글러의 `--yes`. C3 대조분: 명령 모듈 사이의 import(확인 함수 14개 · `pending` 6개), 순수 조회 6개의 쓰기 호출 0건, 탐색 정규식 6개 파일 16줄과 역참조 1줄, `sync_all` 호출 5곳, `profile/` 커밋 자리 (당시 4곳으로 셌다. 지금은 5곳이다. 아래 2.3판 대조분), 규칙을 HEAD에서 읽는 줄, SEC-21 4종의 코드 위치, SEC-17의 변이 요청 7종, V0-17의 제품 호출자 1곳, `token_gate` · `safety_policy`의 디스크 쓰기 0건, 두 OS의 잠금 방식, clew가 Orca 프로필에서 제거만 하는 것, PATH의 `clew` 1개와 옛 GUI 파일, `clew-sh` 시험 307개(2.3판은 308개로 셌다. `tools/clew-sh/src/shell/exec.rs:4927`의 주석 1줄을 함께 셌다), `docs/U1_결과.md:49`의 Codex 훅 실행 셸. EGM 검토 대조분: `tools/verify.py:108-143`(T0 ~ T2의 내용), `clew/commands/evolve.py:28-44`(`--rewrite`에 확인 없음), `clew/commands/rollback.py`(옵션 없음), `clew/core/adapters.py` 인용 7곳, `clew/core/modes.py:12` · `clew/core/pack_store.py:13-14` · `clew/core/project_rules.py:20-21` · `clew/core/sync.py:11-19`의 import, `clew/core/settings_edit.py:119-131`, `clew/core/install.py:57`(`runtime.json`의 Python 경로), `tools/clew-sh/src/web.rs:162-186`, `shell/exec.rs:928, 4242`, `main.rs:49-87`, `runner_win.rs:1191`, 두 `Cargo.toml`의 `rust-version = "1.88"`, `release.yml:43`(`stable`), TS 가드의 파괴 명령 규칙 0건, `safety_policy`를 쓰는 시험 파일 2개, 5줄 별칭 5개의 이름. 2.2판 편집 대조분: 훅 파일의 자리(`clew/core/hooks/`의 5개), `clew/core/hooks/token_gate.py:251-289`(`ask` 출력 경로 없음), `clew/core/safety_policy.py:8-58`(모드 3개 · 기본 `warn` · 16KB 초과는 통과), `tools/clew-ui/src/ui/bridge.rs:178-275`(토글의 미리보기 · 변이 요청 7종), `clew/core/evolve_deep.py:49-72`, `clew/core/hooks/session_length.py:35-37`, `clew/core/paths.py:11, 136`(Orca 프로필 홈), `clew/__main__.py:6-10`(명령 31개), `clew/core/adapters.py:10-14, 35-50`과 `clew/core/hook.py:94-110`(훅 핸들러 9개), `.github/workflows/ci.yml:59`(`clippy -- -D warnings`), 기존 Rust 자산 4개의 자리(`atomic_fs.rs` · `clew_guard.rs` · `shell/fence.rs` · `fs_safe.rs`). 2.3판 편집 대조분: 커밋 자리 5곳(`clew/commands/profile.py:140`, `clew/core/approval.py:103`, `clew/core/profile_repo.py:88, 189`, `clew/core/rollback.py:46`), `sync_all()` 직접 호출 5곳(`clew/commands/init.py:269`, `clew/commands/sync.py:54`, `clew/core/approval.py:116`, `clew/core/install.py:378`, `clew/core/modes.py:306`), `clew/core/sync.py:120-132, 156-177`, `clew/core/rollback.py:35-54`, `clew/commands/doctor.py:147-154, 226-229`, `clew/commands/update.py:12-19, 60, 67`, `clew/commands/init.py:16-22, 29-44, 261, 267-269`, `clew/commands/confirm_window.py:21-33`, `confirm(` 호출 9곳과 `confirm_human(` 호출 자리(4.8절 표), `clew/commands/evolve.py:37-41`, `tests/test_evolve.py:194, 215, 250, 264`(CLI의 `--rewrite`를 거치는 시험이 없다), `tools/clew-ui/src/toggler/mod.rs:70-71`, `tools/clew-ui/tests/toggle.rs:266`, `--without`을 쓰는 Python 시험 파일 4개 14곳, `ExecCtx` 생성 9곳(`rg` 11줄에서 정의와 `impl`을 뺐다), `clew/core/runtime.py:9-20`, `clew/core/install.py:57, 102, 254, 370-384, 478, 513, 514`, `clew/core/adapters.py:72-74`(`is_checkout()`), `clew/core/safety_policy.py:11-25`, `tools/verify.py:20-48, 128-130, 139`, `tools/pre_commit.py:15`, `guard`를 import하는 시험 3개(`tests/test_assay.py:15, 427`, `tests/test_guard.py:10`, `tests/test_mcp.py:15`), `tools/clew-ui/src/mask.rs:7-19`(접두어 11개), `rg -n "^from clew\.commands" clew/commands`(21줄. V4a의 6개 파일은 없다), V4a 6개 파일의 쓰기 호출 0건, `clew/commands/uninstall.py:27`, `clew/core/weekly_audit.py:79`, `docs/결정_기록.md:100`, `tests/test_phase4_automation.py:64-68`, `tests/test_packaging.py:80`, `tests/test_adapters.py:66, 78, 107`, `tests/test_settings_edit.py:62, 67, 73, 90, 101`, `tools/clew-sh/src/clew_guard.rs:412-446`, `tools/clew-sh/src/runner_win.rs:473, 613`, 임시 HOME을 판정하는 Python 코드가 없는 것(`rg` 10줄이 모두 다른 용도다), 아직 없는 파일 4개(`tests/test_contract_corpus.py`, `tests/contract/`, `xtask/`, `clew-cli.py`). C4 대조분 (Carbon이 지적했고 총괄이 다시 읽었다): `clew/core/paths.py:101-102`와 `clew/core/signal_store.py:1`(신호 저장소), `runtime.json`을 쓰는 6곳(`clew/core/install.py:57, 254, 485-516`, `clew/core/sync.py:64-72`, `clew/core/extras.py:128-135, 138-160`), `clew/core/install.py:374-385`(`profile.json` 커밋 → 반영 → 훅 · 선택 기능 쓰기의 순서), `clew/core/modes.py:304-308`(반영 실패를 경고로 바꾸는 처리), `clew/core/adapters.py:10-14, 36-46`(등록 표로 센 훅 9회), `clew/core/adapters.py:64-65, 68-69, 77-86, 116-117`과 `clew/core/render.py:8-11, 61-67`과 `clew/core/agent_defs.py:13`(자산을 찾는 자리), `fd . clew/adapters --type f`(10개), `~/.clew/profile/profile.json`의 `extras`(9개), `tests/test_assay.py:562-573`(`clew.core.cost`를 쓰는 시험), `tests/test_guard_rules_copy.py:16-18`(규칙 파일 3개), 두 팩 README의 TS 시험 명령(`packs/agent-guard/README.md:23`, `packs/claude-plugins/clew-band/README.md:45, 63`), TS 가드 폴더 전체의 파괴 명령 규칙 0건(`rg -i`, 시험 파일 제외), `Get-Command clew -All`(1건), 저장소에 `meta.json`이 없는 것(`fd meta.json` 0건). V0-23 대조분 (승인 뒤에 총괄이 읽었다): Python의 이름 호출 9곳(`git` 7곳은 5.3절 SEC-25의 인용, `clew/commands/edit.py:28, 33`의 `notepad`, `clew/core/adapters.py:100`의 `py`), `shutil.which` 5곳(`clew/core/adapters.py:100`, `clew/core/doctor.py:60`, `clew/core/evolve_deep.py:51, 69`, `clew/core/mcp.py:477`), 진입점(`clew/hook.py`, `clew/__main__.py:13-22`, `clew-hook.py:4-6`), 팩 올리기의 확인 창(`clew/commands/packs.py:104, 127, 207`), `clew/commands/approve.py:24`와 `clew/commands/reject.py:22`의 `confirm_human`, 확인이 없는 `clew/commands/mode.py` · `clew/commands/later.py` · `clew/commands/evolve.py:42-44`, `clew/core/install.py:268-277`(거부 글자), TS 가드의 비밀 이름에 `.claude.json` · `.npmrc` · `.netrc` · `auth.json`이 없는 것(`packs/agent-guard/src/secret-rules.ts`) |
| 실행으로 확인 (E2) | `clew cost --detail`, `clew doctor`, `clew weekly`, `tools/verify.py`(T1 실패 1건), import 그래프(간선 340개 중 역방향 7건. 2.2판에서 크레이트 배치 기준으로 다시 세어 9건이다. 4.3절), 훅 빈 동작 43 ~ 57ms, `cargo` · `rustc` 1.100.1. V0-23 실험 (E3, 이 PC, Python 3.12.10): 환경 변수 `NoDefaultCurrentDirectoryInExePath`를 뺀 자식 Python이 현재 폴더의 가짜 `git.exe`를 실행했다. 자식이 시작할 때 그 변수를 넣으면 진짜 git이 돈다. 이 세션의 도구 프로세스에는 그 변수가 있다. 사용자 범위와 시스템 범위에는 없다 |
| Carbon 실측, Fable 미확인 | 저장소의 Rust 비율 약 85%, `cmd /c` 훅 69ms, `verify_gate` 126ms, `clew.cmd status` 349ms, `doctor` 761ms, 네이티브 12.06ms, `--scan-json` 78 ~ 84ms, 백업 39개, 평문 MCP 헤더, SEC-21 4종의 재현, Orca가 프로필로 설정을 복사한다는 것, 턴당 clew 훅 프로세스 9회 (도구 5회 기준. 총괄이 등록 표로 다시 세어도 9회다. 0.1절). Carbon이 센 "V0-17 조합을 쓰는 시험 파일 5개"는 2.3판에서 Fable이 다시 셌다: Python 시험 파일 4개 14곳과 `tools/clew-ui/tests/toggle.rs:266`이다 (E1 행) |
| 미확인 | DLL 탐색 링커 설정, Python · Rust 잠금의 교차 실행, OS 인증 수단의 실제 호출, Antigravity의 훅 실행 셸, 래퍼 없는 훅 명령의 실제 발동, 크레이트별 `clippy.toml`의 실제 빌드, Claude `SessionStart` 실제 입력의 `source`, Orca 프로필에 훅이 들어가는 경로, 묶어 넣은 SQLite가 기존 색인을 여는지, 피처를 합친 뒤의 `clew-sh` 출력, 3개 에이전트가 훅의 비정상 종료(0이 아닌 종료 코드 · 시간 초과)를 처리하는 방식, 3개 에이전트의 `ask` 응답 지원, 녹화한 사례의 줄 적중률, `trycmd` · `snapbox`의 적합성, 검토자가 든 `runner_win.rs` · `session.rs`의 프로세스 생성 줄 번호. 2.3판에서 더한 것: V0-26으로 깨지는 시험의 수 (후보 16개 [1차 점검]), 임시 HOME 판정의 OS 조회 방법과 Python `tempfile`의 동작, TS 가드 시험이 이 PC에서 통과하는지 (명령은 E1 행), 실제 설정 파일의 훅 엔트리 수 (V2-07), V3-08의 시험 파일별 처리 (지움 · 고침), 보호 팩을 `packs`로 지우는 경우의 등급, 실행 중인 실행 파일을 Windows가 지우거나 덮지 못하는지, 볼트 훑기 검색의 시간과 목표값 (V6-09), 최소 관찰 기간 N의 값 (V3 spec, 관문 A), 지금의 `tools/pre_commit.py`가 대조하는 값 (V7-03 spec). V0-23에서 더한 것: Python 3.11의 `shutil.which`가 현재 폴더를 늘 앞에 두는지 (V0 spec), 그 환경 변수를 넣는 쪽이 Claude Code인지 Orca인지와 Codex · Antigravity의 훅 환경에 그 변수가 있는지 (V1-10), V0-28의 변수 상속이 `clew edit`의 편집기 호출을 바꾸는지 (V0 spec), 저장소 경로의 `&()^\|<>`가 훅 명령을 깨는지 (V0 spec), 사용자 프로필 아래 폴더의 실제 ACL (V3-04), `Grep`의 폴더 검색이 비밀 파일의 줄을 내는지 (V1 spec), Rust `std::process::Command`가 현재 폴더를 찾지 않는지 (V2 spec. 계획은 이것에 기대지 않는다). V0 spec이 답한 것 `(V0 spec)`. 위의 목록에 있어도 닫혔다: V0-26으로 깨지는 시험의 수, 임시 HOME 판정의 OS 조회 방법과 Python `tempfile`의 동작, TS 가드 시험의 통과, 저장소 경로의 특수 글자, V0-28의 변수 상속 (spec 6장). V0의 남은 [미확인] 6개는 spec 10장에 있다 |
| 교차 반박과 EGM 검토 2회를 거침 | `(총괄 판단)`으로 표시한 Rust 종착 설계: 4.1 ~ 4.3, 4.12, 4.13, 6장 V1 ~ V8의 작업 나눔, ADR-17 ~ 27. Carbon이 C3에서 반박했다. EGM 검토 1회가 지적 133건을 냈다. 총괄이 실행 항목 36개로 묶어 2.2판에 반영했다 (`egm_review/2026-12-22_PLAN_v2/`). EGM 재검토가 2.2판 전체에 지적 102건(Blocker 11 · Major 55 · Nit 36)을 냈다. 총괄이 실행 항목 43개로 묶어 2.3판에 반영했다 (`egm_review/2026-12-22_PLAN_v2_r2/`). 2.2판에서 새로 쓴 항목(아래 행의 2.2판 목록)은 재검토 1회를 거쳤다. 숙의 합의는 아니다 |
| 2.3판에서 고쳤고 Carbon의 대조 1회(C4)를 거침 | 결정 D17 ~ D20의 반영과 실행 항목 43개의 반영 전부다 (아래 대조표). EGM 검토는 다시 받지 않았다. Carbon이 고친 줄을 대조표와 코드에 맞춰 봤다 (`research/56_VER2/보고/C4_carbon_2.3판_대조.md`). 숙의 합의는 아니다. `(총괄 판단: 2.3판)`으로 표시한 자리가 여기에 든다. 큰 것은 아래와 같다. ① 반영 길목의 `plan()` 검사와 예외 2개 (4.8절, V0-18). ② 새 작업 V0-26 · V0-27 · V5-16 · V5-17 · V6-09 · V8-08과 자리표 V5-07 · V5-15. ③ 단계별 설치 상태 표, `runtime.json`의 키 표, `install_mode`의 값, Python 위임의 끝(V7)과 개발 트리 루트 키의 구간(V3 ~ V7) (4.7절). ④ 감사 기록과 미승인 커밋, V5 전의 확인 수단 표, 임시 HOME의 판정 규칙 (4.8절). ⑤ 모드 × 판정 표, `warn` 기록과 오탐률, 최소 관찰 기간 N, `safety_gate_mode`를 바꾸는 CLI 경로 (5.5절, V5-17). ⑥ 공격자별 막는 범위 (5.1절). ⑦ 핸들러별 오류 정책 (4.6절). ⑧ 관문 A의 질문 2개, 관문 B의 ③ · ⑦, 결재 표의 V1 · `deny` 전환 행 (7.3절). ⑨ ADR 표시 규칙 표와 D17 ~ D20의 "총괄이 읽은 방식" (9장). ⑩ V5 · V7 · V8의 순서 줄 (6장). ⑪ V1의 `clew-sh.exe` 실환경 반영 (6장 V1). ⑫ 12장의 걸음 14개. ⑬ V0-27의 정정: CLI의 `--rewrite`를 거치는 시험이 없다 |
| C4를 받아 고쳤고 다시 대조받지 않음 | 총괄이 C4의 지적을 코드와 문서에서 재현한 뒤 고쳤다. 채택하지 않은 지적은 없다. 고친 뒤에는 아무도 다시 대조하지 않았다. ① `init` 안의 거부: 반영의 거부를 잡아 안내로 바꾸고 나머지 설치를 끝낸다 (V0-18, C4 F-01). ② 감사 기록의 초기 기준선 (4.8절, V5-09 ③, V5의 이주 절차 ④, C4 F-02). ③ `test_assay`의 `clew.core.cost` 시험의 처리 (V7-02 ④, C4 F-03). ④ `doctor --fix`가 사람 확인을 반영에 넘긴다 (V0-18, 4.8절의 표, C4 F-04). ⑤ V5-09 ④의 대상을 `profile.json`의 `safety_gate_mode`로 고쳤다 (C4 F-05). ⑥ `.py` 검사의 실행 옵션을 `-I`로 맞췄다 (4.1절, C4 F-06). ⑦ `xtask install --dev`의 승인은 `clew-consent`의 함수가 만든다 (4.1절 도식, 4.7절, V5-08, C4 F-07). ⑧ 이 PC의 선택 훅 구성을 `[확인]`으로 적고 표시를 맞췄다 (0.1절, 6장 V0, C4 F-08). ⑨ 결정 D19의 정리: 개발 트리 루트 키로 찾는 것은 Python 위임과 팩(`packs/`)뿐이다. 어댑터 자산 · 에이전트 정의 · 규칙 조각은 실행 파일에 넣는다 (4.7절, V8-08 ④, 부록 B). ⑩ SEC-03의 ① · ⑦ 문구를 결정 D17 · D18과 맞췄다 (5.3절). ⑪ 틀린 인용 5건의 정정 (E1 행의 C4 대조분)과 부분 반영 5건의 정정 (아래 대조표의 해당 행). ⑫ 총괄이 근거를 확인하다 찾은 것 (C4 · EGM의 지적이 아니다): TS 가드에 `edit-rules.ts`와 `clew-sh.ts`가 있다. 사실만 적었고 처리는 V1 spec으로 미뤘다 (0.1절, 4.4절) |
| 2.2판에서 고쳤고 EGM 재검토 1회를 거침 | 관문 A · B (7.3절), 안전 기본값 표 (5.5절), 1회 허용 표식의 계약 (4.8절), `pack_store` · `project_rules` · `hook_entry`의 자리 이동 (4.1 ~ 4.3절), 새 작업 V0-23 ~ 25 · V1-12 · V2-11 ~ 13 · V3-12 (2.2판의 V5-15는 2.3판에서 뺐다. D18), 줄 적중률 하한 80%, ADR-28 ~ 32, 위험 R-25 ~ R-29, 제품 정의 (0.1절), 훅의 커널 쓰기 함수 호출 금지 (4.1절 규칙 8, V5-04), 기존 Rust 자산의 승격 (4.10절), 단계별 안전 기본값 표와 훅 무응답의 처리 (5.5절), 잔여 위험의 새 행 6개 (5.6절), SEC-13 · SEC-17의 사실 정정 (5.3절), G6의 지표 (2.3절), 머리말의 표기 규칙 |
| EGM 검토에서 기각 · 보류 | 기각: 그림자 모드(훅을 두 번 돌려 지연이 는다), Python 선변경(P12와 충돌), "크레이트 16개는 과하다"(D16). 보류였던 것: SEC-17을 앞 단계로 당기는 안. 승인 뒤에 V0-23의 커버리지 표로 판단했다. 당기지 않는다 `(V0-23)` (5.3절, `research/56_VER2/보고/보안_커버리지.md` 5절) |
| 승인 뒤에 더했고 아무도 검토하지 않음 | `(V0-23)` 표시 줄이다. 총괄이 커버리지 표를 만들면서 더했다. ① SEC-25와 V0-28 (5.1절 T-B 행, 5.3절, 6장 V0). ② SEC-17을 당기지 않는다는 판단 (5.3절). ③ 잔여 위험의 새 행 2개 (5.6절). ④ V0 spec에서 확정할 항목 4개 (12장 5번). ⑤ 머리의 상태 줄과 표기 규칙. 목록은 0장의 "승인 뒤에 달라진 것"에 있다. 근거는 `research/56_VER2/보고/보안_커버리지.md`다 |
| V0 spec (승인 뒤, Carbon 1회 대조, 사용자 합의) | `(V0 spec)` 표시 줄이 가리키는 문서다 (`research/56_VER2/spec/V0_spec.md`). 총괄이 썼다. Carbon이 1회 대조했다 (C5). C5를 받아 고친 줄과 D-26 ~ D-32는 아무도 다시 대조하지 않았다. 사용자가 이를 알고 2026-12-23에 합의했다. 2.3판과 다른 점 32개(spec 9장)를 6장 V0의 작업표와 파일 칸에 옮겼다. 옮긴 줄은 아무도 대조하지 않았다. 실험 7개는 임시 폴더에서 했다 (spec 부록 A). 조사 2건은 서브에이전트가 했고 총괄이 줄 자리만 확인했다 |
| EGM 재검토에서 기각 · 축소 | 기각 4건: ① 표식을 `plan()` 바이트의 해시로 두는 안 (de-3. 바뀌는 것이 있으면 해시가 늘 달라진다. 지적은 R2-B-01에 묶었다). ② V3 ~ V4에 표식 발급 하위 명령을 두는 안 (ic-1. V5에 버릴 코드다. 남은 부분은 R2-N-10). ③ 훅이 `profile.json`의 하향 값을 표식 없이 따르지 않게 하는 안 (de-7. 문서 수정은 R2-M-06). ④ `clew-sh`의 허용 폐포를 넓히는 안 (de-4의 1안. ADR-31이 약해진다. 2안을 R2-B-03으로 받았다). 축소 수용 3건: ① ic-3은 통과해야 할 치환 명령을 V1 말뭉치에 넣는 것만 받았다. 재귀 판정은 V1-12에서 정한다. ② zo-6은 작업표를 줄이지 않는다 (D14 · D20). ③ co-9는 낱말 정의만 받았다. 명령 31개의 설명 표는 넣지 않았다 |

### EGM 재검토 실행 항목 43개의 반영 자리

- 항목의 정의는 `egm_review/2026-12-22_PLAN_v2_r2/consolidated_review_report.md`의 4 ~ 6절에 있다.
- 이 표는 2.3판이 항목마다 고친 자리를 적는다 (결정 D20). 본문에 항목 번호를 적지 않은 자리는 "(번호 없음)"으로 적었다.
- 이 대조는 작성자(총괄)가 먼저 했다. 그 뒤 Carbon이 고친 줄을 다시 대조했다 (C4). 결과는 반영됨 38 · 부분 반영 5 · 미반영 0이다. 틀린 인용 5건, 결정 D17 ~ D20과의 모순 2건, 새 결함 8건도 나왔다. 총괄이 모두 재현하고 고쳤다. 부분 반영 5건은 해당 행에 지금 상태를 적었다.

| 항목 | 고친 것 | 반영한 자리 |
|---|---|---|
| R2-B-01 | 반영 길목을 `plan()` 방식으로 다시 썼다 (결정 D17). 표식 파일과 커밋 길목 목록을 뺐다. 호출자 5곳과 `rollback` · `doctor --fix` · `update`의 처리를 적었다 | 4.8절 "반영 길목의 검사", V0-18, 5.3절 SEC-03, 2.3절 지표 "무인으로 보호를 낮추는 경로", ADR-25, 9.2절 D17 |
| R2-B-02 | `--without`은 `--yes`를 무시하고 `confirm_human`을 쓴다. 토글러의 끄기에서 `--yes`를 뺀다. 파이프 `y`의 거부 시험과 닫힌 stdin의 창 시험을 넣었다 | V0-17과 "V0-17의 범위", 5.3절 SEC-03 ⑦, V3-11 |
| R2-B-03 | `clew-sh`가 자기 `atomic_fs.rs`를 유지한다. "두 벌 금지"의 예외로 적었다. 옮기는 작업은 V2-05 하나다 | 4.1절 규칙, 4.10절, V2-05, ADR-31 |
| R2-B-04 | `guard.py`의 삭제를 V7-02로 옮겼다. `tools/pre_commit.py`를 V7-03에서 먼저 옮긴다. `guard`를 import하는 시험 3개의 처리를 적었다 | 4.5절, 5.4절, V6-08, V7의 순서 줄, V7-02 |
| R2-B-05 | V3-08이 계약 시험의 `safety_policy` 쪽을 뗀다. `guard` 쪽은 V7-02까지 남는다 | V3-08, V7-02, 8장의 T2 풀이 |
| R2-M-01 | 모드 × 판정 표를 하나로 모았다. "`block`도 모드가 처리한다"를 적었다. 다른 절은 이 표를 가리킨다 | 5.5절 "모드 × 판정", 4.5절 |
| R2-M-02 | `warn` 기록의 자리 · 필드 · 쓰는 작업을 적었다. 오탐률을 정의했다. 관문 A의 ④는 값만 보고한다. 최소 관찰 기간 N을 넣었다. `deny` 전환의 `결재:` 자료에 오탐 자료를 넣었다 | 5.5절 "`warn` 기록과 오탐률", V2-03, V3-11, V5-16, 7.3절 (결재 표, 관문 A) |
| R2-M-03 | SEC-03 ⑥ · ⑦을 V0에서 닫는다 (결정 D18). V5-15를 뺐다. 출구 A에서 `clew-consent` 조건을 뺐다. V0-26으로 깨지는 시험 파일은 V0 spec에서 세어 작업표에 적었다 `(V0 spec)` | V0-26, V0-27, V5-15 자리표, 7.3절 "출구 A를 고르면 남는 일", 2.3절 지표, 5.3절 SEC-03 |
| R2-M-04 | `confirm(` 호출 9곳을 등급에 대응시켰다. 무인 경로에 ⑧ `uninstall --yes`를 더했다. 경로마다 닫는 작업을 적었다 | 4.8절 "V5 전의 확인 수단", 5.3절 SEC-03, 2.3절 지표, V5-14 |
| R2-M-05 | 임시 HOME의 판정 규칙을 고쳤다. OS 조회로 정한다. 실제 계정 홈은 임시가 아니다. 시험용 무인 승인은 등급 2를 뺀다 | 4.8절 "임시 HOME", V0-18의 예외, 8장, R-07, 12장 5번 |
| R2-M-06 | SEC-10을 두 행으로 나눴다. `profile.json`을 직접 고치는 것은 잔여 위험으로 적었다 | 5.3절 SEC-10 ① · ②, 5.6절 |
| R2-M-07 | 차단 대상을 "`safety` 핸들러의 오류와 셸 도구의 입력 해석 실패"로 좁혔다. 핸들러마다 `closed` · `open`을 적었다. 강제 오류 주입 사례와 비가드 핸들러의 panic 사례를 넣었다 | 4.6절 "핸들러별 오류 정책", 5.5절, V3-03, V3의 완료 기준과 검증 표, V5-16 |
| R2-M-08 | 통과해야 할 명령 치환 사례를 V1 말뭉치에 넣었다. 판정 방식은 V1-12에서 정한다 | 4.5절, V1-03, V1-12 |
| R2-M-09 | 동결 검사와 도달성 검사를 `tools/verify.py`의 AST 검사 2개로 넣었다. `xtask py-reach`를 뺐다. 도는 층과 시작 단계를 적었다. 미연결 2건은 기준선에 넣는다 | 4.2절, 4.12절, V2-08, 8장의 T0 풀이, 2.3절 지표, 11장 (기준선 파일) |
| R2-M-10 | 슬롯 설치를 V8로 옮겼다 (결정 D19). V5 ~ V7은 고정 진입점 설치와 개발 트리 위임을 유지한다. 관문 B의 ③과 되돌리기를 고쳤다. 지적 4건은 V8-08의 설계 입력이다 | 4.7절 (단계별 설치 상태, 업그레이드), V5-07 자리표, V5-13, V8-08, 7.3절 관문 B, "단계별 되돌리기", 2.3절 지표 |
| R2-M-11 | 볼트 훑기 검색의 시간을 먼저 잰다. SQLite 묶음은 "측정 뒤 결정"이다 | 4.13절, V6-09, V6-05 |
| R2-M-12 | `runtime.json`의 키 표를 넣었다. 키마다 쓰는 곳을 적었다. 모르는 키를 보존하는 읽고-고치고-쓰기 규칙을 적었다. 개발 트리 루트 키는 V4 spec의 입력이다 | 4.7절 "`runtime.json`의 키", V3-12, V4-02, R-29 |
| R2-M-13 | V3-06이 옛 · 새 등록 형태를 모두 인식한다. V3-08에 `is_checkout()`의 새 판정과 시험 파일 목록을 적었다 | V3-06, V3-08, "V3-08의 파일" |
| R2-M-14 | V0 작업표의 인용과 시험을 고쳤다. V0-01의 시험 함수 이름, V0-03의 시험과 새 기대값, V0-10의 인용 3개 파일, V0-19의 자리와 검사 범위다. C4가 V0-10의 시험 줄 2건을 지적했고 고쳤다 (`tests/test_packaging.py:80`, `tests/test_settings_edit.py:62, 67, 73, 90, 101`) | V0-01, V0-03, V0-10, V0-19 (번호 없음) |
| R2-M-15 | `ExecCtx`를 만드는 파일을 파일 칸에 더했다 | V0-22, V1-09 |
| R2-M-16 | 파일 칸에 `clew/core/install.py`와 대상 크레이트 경로를 더했다 | V4-06 |
| R2-M-17 | ① Python에 남는 커밋 경로가 감사 기록을 남긴다. ② 경로 8개의 합격 판정을 V5-06 뒤로 옮겼다. ③ 토글러의 `--yes` 제거와 켜기 · 끄기 사례를 넣었다. ④ 감사 기록의 대조 기준을 적었다 | V5-09, V5의 순서 줄과 검증 표, 4.8절 "감사 기록과 미승인 커밋" |
| R2-M-18 | V0의 열린 항목을 spec 확정 목록에 적었다. V4c 작업표에 파일 열을 넣었다 | 12장 5번, V4c 작업표 |
| R2-M-19 | "V0-01을 먼저 고치고 `verify`가 녹색임을 확인한다"를 넣었다 | 12장 7번 |
| R2-M-20 | 결재 표를 고쳤다. 태그 · 릴리스는 V8-04, 공개본 push는 V8-06이다. V1의 `clew-sh.exe` 교체를 실환경 반영으로 적었다. V7-02의 파일 칸을 (삭) · (수)로 나눴다 | 7.3절 결재 표, V1 "실환경 반영", "단계별 되돌리기"의 V1, V7-02 |
| R2-M-21 | 6장 작업표의 파일 칸을 저장소 루트부터 적었다. 이름만 적은 칸과 개수만 적은 칸을 없앴다. C4가 지적한 V3-04 · V3-05 · V7-08의 칸을 고쳤다. V0-26의 칸은 V0 spec에서 세어 채웠다 `(V0 spec)`. 남은 것은 1칸이다: V2-02의 18개 파일(목록은 표 아래에 있다) | 머리말의 표기 규칙, 6장 머리, V0 ~ V8 작업표 |
| R2-M-22 | 화살표 `A ← B`의 뜻을 "A가 B를 쓴다"로 맞췄다 | 머리말의 표기 규칙 (번호 없음) |
| R2-M-23 | 표식의 종류를 한 번 정의했다. 반영 길목의 표식 이름 4개를 없앴다. "훅 골든"을 "훅 사례"로 통일했다 | 0.1절의 표식 표 (번호 없음), 문서 전체 |
| R2-M-24 | 표시 규칙을 세 가지로 나눴다. 사용자 결정에서 온 ADR에 `(사용자 결정 Dn)`을 달았다 | 9.1절, 머리말의 표기 규칙 |
| R2-M-25 | `[확인]`에 파일과 줄 또는 명령을 적었다. 적지 못한 것은 `[1차 점검]`으로 낮췄다. C4가 근거 없는 `[확인]` 5곳을 지적했고 고쳤다 (1.2절의 훅 빈 동작, 4.4절의 TS 가드, ADR-15, ADR-23, R-13) | 5.3절, 1.2절, 0.1절, 4.4절, 6장, 9.1절, 10장, 머리말의 표기 규칙 |
| R2-M-26 | V7 뒤에 남는 Python 실행을 "`.py` 검사"로 정의했다 | 4.13절, 2.3절, 4.9절, 부록 B |
| R2-M-27 | 2차 검토의 반영 범위를 적었다. 사용자가 "전부 반영"을 골랐다 (결정 D20). 그래서 43개를 본문에 모두 넣었다. 형식 초안과 절차를 단계 spec으로 옮긴다는 줄 1개만 남겼다 | 6장 머리, 9.2절 D20 |
| R2-N-01 | 틀린 참조와 숫자를 고쳤다. 훅 명령 문자열의 변경 횟수, 역방향 간선의 수와 제목, `--impl`의 이름 3개, V1의 되돌리기 등이다 | 4.1절, 4.3절, 4.12절, "단계별 되돌리기"의 V1, V2-08 · V4-02의 파일 칸 |
| R2-N-02 | 4.2절의 모듈 이름을 4.3절 이관표와 맞췄다. `clew-mcp ← agents`는 새 의존이라고 적었다. 소제목을 `####`로 통일했다 | 4.1절, 4.2절, 4.3절 |
| R2-N-03 | 표기 규칙을 지켰다. `[미확인]`의 확인 시점, 명령 없는 `[확인]`, `[실행으로 확인]`, `(신규)`를 고쳤다. 긴 칸을 ① ② ③으로 나눴다 | 머리말의 표기 규칙, 1.1절, 2.3절, 6장 (번호 없음) |
| R2-N-04 | "신호" · "제안" · "대기열"을 정의했다. "B′ 결정"과 "카드"를 풀어 적었다. 훅 프로세스 9회의 내역을 적었다 | 0.1절 (핵심 낱말, 훅 프로세스 표), 9.2절 D3 (번호 없음) |
| R2-N-05 | 공격자 T-B ~ T-E마다 막는 범위를 적었다. UI · CLI 집계와 정본 문서 지표의 재는 방법을 고쳤다 | 5.1절 "공격자별 막는 범위", 2.3절 지표 |
| R2-N-06 | 구조화 매처의 근거를 "`argv` 판정이 정규식보다 정확하다"로 바꿨다 | 4.5절 |
| R2-N-07 | `mask.rs`의 접두어 판정을 `clew-security` 호출로 바꾸는 항목을 넣었다 | V7-04 |
| R2-N-08 | `clew-platform::process`를 만드는 작업을 더했다 | V3-01 |
| R2-N-09 | V0-05에 `resolve_all_executables`를 넣었다. TS 가드 2개의 경로와 Python 시험 명령을 적었다. TS 시험 명령은 팩의 README에서 찾아 적었다 (C4). 이 PC에서 통과한다 [확인] (E2, spec 부록 A의 실험 C) | V0-05, V0-08, 12장 5번 |
| R2-N-10 | V8에 검증 · 승인 표를 넣었다. V3 · V7의 병렬 줄에 남은 번호를 넣었다. V4c의 통과 조건을 적었다. V5-12에서 `deny` 전환을 V5-16으로 나눴다 | V4c, V5-12, V5-16, V3 · V7의 병렬 줄, V8의 검증 표 |
| R2-N-11 | 훅 파일이 사라진 것을 알아채는 자리를 하나 더 뒀다. 세부는 V3 spec에서 정한다 | 4.6절, V3-12 |

## 부록 B. 용어

신호 · 제안 · 대기열 · 반영 · 사용자 선택 질문 · 감사 기록의 뜻은 0.1절에 있다. 이 표에는 다시 적지 않는다.

| 용어 | 뜻 |
|---|---|
| 정본 | 어떤 사실을 적는 단 하나의 자리 |
| 종착 | 이관이 끝났을 때의 구조. 제품 런타임이 Rust 한 언어다 |
| 소유표 | 명령마다 어느 언어가 처리하는지 적은 표 (`crates/clew-contracts/data/commands.json`) |
| 위임 | `clew.exe`가 아직 옮기지 않은 명령을 Python 프로세스로 넘기는 일 |
| 흑상자 사례 | 임시 HOME에서 명령을 실행해 종료 코드 · 출력 · 파일 상태를 기대값과 비교하는 시험 한 건 |
| 이중 커널 | 이관 중에 Rust와 Python이 같은 파일을 함께 읽고 쓰는 상태 |
| 동결 | Python 구조를 더 나빠지지 않게만 막고 고치지 않는 것 |
| 슬롯 | `~/.clew/app/<ver>/` 아래 한 버전의 설치 폴더. V8-08이 만든다 (결정 D19). V3 ~ V7에는 없다 |
| 고정 진입점 | 버전이 바뀌어도 경로가 같은 `~/.clew/bin/`의 실행 파일 |
| 말뭉치 | 명령과 기대 판정을 짝지은 시험 자료 |
| 등급 2 | 보호를 낮추거나 신뢰를 넓히는 변경 |
| 관리 구간 | 전역 규칙 파일에서 clew가 쓰는 `BEGIN CLEW ~ END CLEW` 사이 |
| 공개본 · 개발본 | 공개본은 공개 저장소(원격)의 분기다. 개발본은 이 PC의 `main`이다. 둘은 갈라져 있다 (1.2절, 결정 D4) |
| Phase 3 | v1 계획의 3단계다 (커밋 `1190fc5`). 오프라인 기록 훑기, 중복 제거, 볼트 교훈 순위를 넣었다 |
| v1 · 1판 · 2판 · 2.1판 · 2.2판 · 2.3판 | v1 = 지금의 `PLAN.md`. 1판 = 이 문서의 첫 초안 (하이브리드). 2판 = Rust 종착 (D7). 2.1판 = Carbon의 교차 반박(C3) 반영. 2.2판 = EGM 검토 1회와 D13 ~ D16 반영. 2.3판 = EGM 재검토 1회와 D17 ~ D20 반영 |
| 무인 경로 | 사람 확인 없이 보호를 낮추거나 규칙을 반영하는 실행 경로. SEC-03에 8개가 있다 (5.3절) |
| 반영 길목 | 규칙을 에이전트 설정에 쓰는 함수 `sync_all()` 1곳. 직접 호출은 5곳이다 (4.8절) |
| 커밋 자리 | clew가 `profile/`에 커밋하는 코드 5곳 (4.8절) |
| 임시 HOME | 시험이 홈 폴더로 넘기는 폴더. OS의 임시 폴더 아래에 있다. 임시 폴더의 위치는 환경 변수가 아니라 OS 조회로 정한다. 실제 계정 홈과 같은 폴더는 임시 HOME이 아니다. "격리 시험 HOME"과 같은 말이다 (4.8절) |
| 사람 확인 | 에이전트가 대신 답할 수 없게 받는 확인. V0 ~ V4는 `confirm_human`이다. 대화형 터미널이면 `y`를 받고, 아니면 확인 창을 띄운다. V5부터 등급 1은 확인 창, 등급 2는 OS 인증이다. macOS · Linux의 등급 2는 난수 코드 입력이다 (4.8절) |
| 미승인 커밋 | `profile/`의 `git log`에 있고 감사 기록에 없는 커밋. V5부터 쓰는 낱말이다 (4.8절) |
| 관문 | 단계 끝에서 사용자가 "계속 / 중간 출구 / 중단"을 고르는 지점. V3 끝(관문 A)과 V5 끝(관문 B) 2곳이다 (7.3절) |
| 중간 출구 | 관문에서 멈출 때 남는 일관된 상태. A = Python 유지 + `clew-hook` · `clew-sh`만 Rust. B = 명령 14개의 Python 위임 유지 |
| 1회 허용 표식 | 사람이 등급 2 확인을 한 뒤 `clew` CLI가 쓰는 파일. 명령 1개에 묶인다. `clew-hook`이 한 번 읽고 지운다. 마찰 수단이며 위조 방지가 아니다 (D13, 4.8절). V5-12에서 생긴다 |
| 예상 실패 표시 | 아직 고치지 않은 결함의 시험에 붙이는 표시. Python은 `unittest.expectedFailure`, Rust는 `#[ignore]`다. 고치는 작업이 표시를 뗀다 (7.4절) |
| 모드 × 판정 | 규칙의 판정(`allow` · `warn` · `ask` · `block`)을 모드(`off` · `warn` · `deny`)에 따라 훅의 동작으로 바꾸는 표 (5.5절) |
| `warn` 기록 | `safety` 핸들러가 `warn` · `ask` · `block` 판정을 낼 때마다 남기는 줄. V3-11부터 쓴다 (5.5절) |
| 오탐률 | `warn` 기록의 판정 가운데 사용자가 "정상 명령"으로 분류한 것의 비율 (5.5절) |
| 최소 관찰 기간 N | `deny` 전환(V5-16)의 판정 자료를 모으는 기간. V3 spec이 제안하고 관문 A에서 사용자가 정한다 (5.5절, 7.3절) |
| 훅 사례 | 훅의 입력과 기대 응답 · 파일 상태를 짝지은 흑상자 사례. V2-07이 녹화한다 |
| `.py` 검사 | `.py` 파일의 구문 검사와 심볼 추출을 묶은 낱말. 사용자 PC의 Python을 빌려 쓴다 (결정 D10, 4.13절) |
| 설치 방식 | `runtime.json`의 `install_mode` 값. V5 ~ V7은 `local`(로컬 빌드의 사본) · `dev`(개발 직결)다. V8에서 `slot`을 더한다 (4.7절) |
| 개발 트리 루트 키 | `runtime.json`에 적는 저장소 루트의 절대 경로. Python 위임과 팩(`packs/`)의 위치에 쓴다. V3 ~ V7에 있다. V8의 공개 설치본에는 없다 (4.7절) |
