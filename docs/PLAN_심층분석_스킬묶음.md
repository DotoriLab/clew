# PLAN — 심층 분석 스킬 묶음 (assay + stem)

- 판: 2 (2026-12-12, EGM 통합 검토 Blocker 10 · Major 12 · Nit 6 및 후속 결재 4건 반영). 상태: 결재 완료(1판 구현 착수 가능, 17절).
- 배경: `clew`는 Python 3.11 이상 · 외부 의존성 0개로 동작하는 멀티 에이전트 스킬 하네스다.
- 출처 표기: `[R1-n]` = `research/55_심층분석/보고/R1_neon_출처기반.md`의 출처 n번, `[R2-Sn]` = `R2_fable_검증방법.md`의 S n번, `[E4-Pn]` = `E4_Pn_*.md` 숙의 n번, `[D1]` = `D1_carbon_초안.md`, `[X3n]` · `[X3c]` = `X3_neon_D1검토.md` · `X3_carbon_D2검토.md`, `[결정 n]` = `docs/결정_기록.md:n`, `파일:줄` = 저장소 코드.
- 약어: `E` = 증거 레코드(`evidence.jsonl`), `C` = 계산 검사 레코드(`checks.jsonl`), `RW` = Retraction Watch, `CoVe` = Chain-of-Verification(초안 작성 문맥과 분리된 독립 세션에서 주장을 재질의 · 검증하는 절차), `COU` = Context of Use(사용 맥락).
- 출처가 없는 문장은 "(판단)", 확인하지 못한 문장은 "미확인"으로 쓴다.

## 0. 요약

1. 2팩 로컬 스킬 묶음으로 만든다: `packs/assay/`(코어: 출처 · 장부 · 게이트 · 집계 · 렌더) + `packs/stem/`(공학 · 물리 · 수학 검사). 팩끼리 매니페스트 의존을 두지 않고 파일로 발견한다 [E4-P5].
2. 1판 범위는 `Crossref · OpenAlex · arXiv · RW CSV` 4개 출처와 `stem` Tier 0/1로 좁힌다. `Lean · astropy · INSPIRE · ADS · DOAJ · S2 · diff_claims.py · weights.json 숫자 점수화`는 단계 5 이후(2판)로 보류한다 [결정 238].
3. 확정 문장(`confirmed`)은 결정론 검증기(CLI 게이트 7개)만 낸다. 모델 판단은 경보와 보조 의견으로만 쓴다 [E4-P4][E4-P6].
4. H6 출처 결속은 `fetch_log` 대조 + 정규화 `verbatim_quote ⊂ raw` 본문 대조를 필수로 한다. T3 `confirmed` 승격 시에는 캐시 없는 표본 재조회(`--reverify`)를 필수로 한다 [결정 240].
5. 1판 집계는 비대칭 사전식 순서와 출처 자격 · 등급 이름으로만 상태를 정한다. 숫자 가중치 보정은 2판에서 골드셋 30 ~ 50편으로 수행한다 [X3n][결정 238].
6. 검증을 마치지 못하면 `미확인`, 이질 에이전트 검토가 없는 T3는 `미확정`으로 낸다. 검증을 줄여 확정 문장을 내지 않는다.
7. clew 본체와 `assay`의 외부 의존성은 0개다(stdlib + `urllib.request`). `stem`은 Tier 0(`si_dim.py`, stdlib)과 Tier 1(`tier1.py`, Pint · SymPy 필수, 미설치 시 `exit 2`)을 제공한다 [결정 236].
8. `__pycache__` 오염을 근본 차단하기 위해 `clew/core/packs.py`의 `_source_files`와 `_is_pristine`이 `__pycache__`를 무시하도록 수정하고, 모든 스크립트 첫 줄에 `sys.dont_write_bytecode = True`를 둔다 [결정 239].

## 1. 문제 정의 · 목표 · 비목표 · 사용자 결정

### 1.1 문제 정의

LLM 에이전트가 공학 · 물리 · 수학 설계를 검토하거나 보고서를 쓸 때 다음 4가지 실패가 반복된다.

1. **출처 환각 · 오인용**: 존재하지 않는 논문 DOI를 지어내거나, 실재 DOI에 다른 논문의 수치 · 인용문을 붙이거나, 철회된 논문을 근거로 쓴다 [R1-2][E4-P4].
2. **계산 · 단위 오류**: 차원 · 단위(°C/K, rad/s vs Hz) · 대수 가정(`positive=True`)을 빠뜨린 채 정성 설명만으로 확정 문장을 낸다 [E4-P3].
3. **자기 교정의 한계**: 같은 대화 문맥에서 모델이 스스로 검토하면 외부 피드백 없는 자기 교정은 정확도를 높이지 못한다 [R2-S7][R2-S12].
4. **에이전트 간 불일치**: `clew`가 지원하는 3개 에이전트(claude · codex · antigravity)는 훅과 하위 에이전트 지원 범위가 달라, 훅에만 의존하면 검증 결과가 갈린다 (`clew/core/adapters.py:45-48`).

이 설계는 출처 수집 · 장부 · 하드 게이트 · 집계 · 렌더링을 결정론 CLI로 분리해 3개 에이전트 모두에서 동일한 검증 계약을 강제한다.

### 1.2 목표 (측정 가능한 형태)

| ID | 목표 | 측정 |
|---|---|---|
| G1 | 공학 · 물리 · 수학 주장을 결정론으로 검토한다 | `stem` 검사기(Tier 0/1)가 차원 · 단위 · 기호 결과를 `C` 기록으로 낸다 |
| G2 | 교차검증된 실제 논문만 근거로 쓴다 | H6(출처 결속 + `verbatim_quote ⊂ raw`) + H7(출처 자격) 통과 E만 `confirmed`에 쓴다 |
| G3 | 환각 판단을 내지 않는다 | 근거 없는 확정 문장 0건 (15절 시험 F1 ~ F10 · H4/H5 F 픽스처 전부 차단) |
| G4 | 분야를 늘릴 수 있다 | 분야 팩 1개 추가 시 코어 파일 변경 0줄 |
| G5 | 토큰을 아낀다 | `clew cost --detail` 정적 근사치 2팩 합 120 토큰 미만 (미보정) [E4-P5] |
| G6 | 3 에이전트(claude · codex · antigravity)를 지원한다 | 매니페스트 `agents` 3개 + 17절 단계 4 수동 시험 통과 |

### 1.3 비목표

- 논문 전문 요약 · 문헌 리뷰 작성을 하지 않는다 [E4-P2].
- PDF 전문 파싱을 1판에서 하지 않는다(stdlib 전용 제약; 9절).
- 유료 지표(JCR · SJR)로 점수를 내지 않는다. API가 미확인이다 (18.3절).
- 모델 투표만으로 확정하지 않는다 [R2-S12].
- 환각률 0%를 "포기"한다고 쓰지 않는다. 대신 확정하지 못한 것을 `미확인`으로 낸다 [X3c].
- 공개 저장소 배포 · 원격 팩 내려받기는 이 판의 범위가 아니다 (판단).

### 1.4 사용자 결정 반영표

| 결정 | 원문 위치 | 반영 위치 |
|---|---|---|
| 형태 = clew 로컬 팩 스킬 묶음 | [결정 227] | 2절 |
| 프리프린트도 쓰되 신뢰도 · 학회 수준으로 참고 가중치 차등 | [결정 228] | 6.2절 |
| 모델 다양성을 키우고 높은 모델에 조금 더 가중치 | [결정 229] | 8.2절 · 6.3절(2판 보정) |
| Fable(초기 조사에 참여했던 상위 모델 후보) 제외 | [결정 230] | 14절 (모델 목록에 넣지 않는다) |
| Codex 훅 4개(Codex 작업자 시작 시 표시되는 기본 훅) 신뢰 | [결정 231] | 14절 (게이트 판정은 CLI 유지) |
| 팩 이름 = `assay` + `stem` | [결정 232] | 2.2절 |
| 보정 순서 = 순서 제약 → 골드셋 → 오류 주입 | [결정 233] | 6.3절 |
| 환경 변수 접두어 = `CLEW_` (1판은 OpenAlex · mailto 사용, IEEE 제거) | [결정 234][결정 238] | 9.1절 |
| Pint · SymPy 필수(`stem` 요구 사항), Lean 선택(2판 보류) | [결정 236][결정 238] | 2.2절 · 17절 단계 3 |
| 1판 범위 축소 (`Crossref · OpenAlex · arXiv · RW CSV` + Tier 0/1) | [결정 238] | 0절 · 9절 · 16절 |
| 코어 수정 허용 (`_source_files` · `_is_pristine`에서 `__pycache__` 제외) | [결정 239] | 17절 단계 1 |
| T3 `confirmed` 시 `--reverify` 필수, T1/T2는 위협 모델 명시 후 선택 | [결정 240] | 4.1절 H6 |

## 2. 종단 흐름 · 계층 · 모듈 설계

### 2.1 종단 흐름 및 계층

종단 파이프라인:
`프로젝트 문서/설계 → [모델] 주장 추출(claims.jsonl 초안) → [L0 collect.py] 배치 수집(raw + fetch_log) → [L0 retraction.py / sanitize.py] 철회 대조 · 정화 → [L1 ledger.py] 장부 정규화 · 기록 → [분야 stem] Tier 0/1 계산 검사(checks.jsonl) → [L2 gate.py] 하드 게이트 H1~H7 검증 → [L3 aggregate.py] 사전식 집계(aggregated_claims.jsonl) → [L4 render.py] 보고 블록 생성 → [모델/folio] 수정안 작성 · 보고서 조판`

| 계층 | 책임 | 호출 주체 | 위치 |
|---|---|---|---|
| L0 수집 | API 배치 호출 · raw 저장 · `fetch_log` 기록 | 모델이 CLI 1회 실행 | `assay/scripts/collect.py` |
| L0 보조 | RW CSV + OpenAlex + Crossref 철회 대조 · 외부 텍스트 정화 | `collect.py` 또는 CLI 실행 | `assay/scripts/retraction.py`, `sanitize.py` |
| L1 장부 | `evidence.jsonl` · `claims.jsonl` · `checks.jsonl` 원자적 읽기 · 쓰기 | 모델이 CLI 실행 | `assay/scripts/ledger.py` |
| 분야 | 차원 · 단위 · 기호 검사 → `checks.jsonl` 기록 | 모델 또는 `assay` 실행 절차가 `assay_domain.json`의 `checkers` 호출 | `stem/scripts/si_dim.py`, `tier1.py` |
| L2 게이트 | 결정론 하드 게이트 H1~H7 검사 (`evidence` + `claims` + `checks` + `fetch_log`) | 모델 · `ship` 오라클이 CLI 실행 | `assay/scripts/gate.py` |
| L3 집계 | 비대칭 사전식 순서 · 출력 상태 결정 (`aggregated_claims.jsonl`) | 모델이 CLI 실행 | `assay/scripts/aggregate.py` |
| L4 렌더 | `aggregated_claims.jsonl` → 결정론 보고 블록 | 모델 · `folio`가 CLI 실행 | `assay/scripts/render.py` |
| 절차 | 주장 추출 · 격리 CoVe · 경보 A1~A6 · 수정안 작성 순서 | 에이전트 모델 | `*/SKILL.md` |

- 계산 함수는 값만 돌려주고, 출력 · 파일 쓰기는 CLI 진입점만 한다 (전역 규칙).
- L2 · L3 · L4는 네트워크를 쓰지 않는다. 네트워크는 L0(`collect.py`, `retraction.py`, `--reverify`)에만 있다 (판단).

### 2.2 2팩 트리 (1판 기준)

wheel은 `manifest.json`, `*/SKILL.md`, `*/LICENSE*`, `*/NOTICE*`, `*/assets/**`, `*/examples/**`, `*/references/**`, `*/scripts/**`만 담는다 (`pyproject.toml:40-49`).

```text
clew/core/packs.py               # [Modify] _source_files · _is_pristine에서 __pycache__ 제외
packs/manifest.json              # [Modify] assay · stem 로컬 팩 2개 등록
packs/assay/                     # [Create]
  SKILL.md                       # 절차 · 경보 판정 · 출력 상태 (description은 짧게)
  references/
    schema_evidence.json         # 증거 스키마 (5.1절)
    schema_claim.json            # 주장 스키마 (5.2절)
    schema_check.json            # 검사 스키마 (5.3절)
    risk_rules.json              # H4 claim_type 정규식 · H5 한·영 안전어/단위 패턴
    sources.md                   # 1판 API 목록 · 호스트 화이트리스트 · 속도 제한 · RW CSV URL
  scripts/
    collect.py                   # 배치 수집 · raw · fetch_log · --reverify
    retraction.py                # RW CSV + OpenAlex + Crossref 철회 대조
    sanitize.py                  # 외부 텍스트 정화 (줄바꿈/탭 보존)
    ledger.py                    # 장부 읽기 · 쓰기 · 원자적 교체
    gate.py                      # 하드 게이트 H1~H7 (스키마 검사 단일화)
    aggregate.py                 # 비대칭 사전식 집계
    render.py                    # 결정론 보고 블록 생성
  examples/                      # 최소 오프라인 샘플 1세트
packs/stem/                      # [Create]
  SKILL.md
  references/
    assay_domain.json            # 분야 선언 (2.3절)
  scripts/
    si_dim.py                    # Tier 0: stdlib 차원 · 다점 반례 (항상 독립 실행)
    tier1.py                     # Tier 1: Pint · SymPy (필수, 미설치 시 안내 + exit 2)
tests/
  test_assay.py                  # [Create] assay 단위 · 게이트 · 결정론 시험
  test_stem.py                   # [Create] stem Tier 0/1 · exit 2 설치 시험
  test_packs.py                  # [Modify] __pycache__ 무시 시험 + 로컬 팩 목록 갱신
  fixtures/assay/                # [Create] 오프라인 F/B 픽스처 (wheel 미포함)
```

- 2판 보류 파일(1판에 만들지 않는다): `packs/assay/references/weights.json`, `packs/assay/scripts/diff_claims.py`, `packs/stem/scripts/tier2_lean.py`, `astropy` 연동 [결정 238].
- 시험 러너는 `unittest`다 (`HANDOFF.md:28`). pytest는 쓰지 않는다 [X3c].
- 설치는 `clew packs install assay`와 `clew packs install stem`으로 각각 실행한다 (`clew/commands/packs.py:132-133`). `clew sync`는 팩을 설치하지 않는다 (`clew/commands/sync.py:1`).

### 2.3 분야 팩 추가 방법

1. `packs/<분야>/references/assay_domain.json`을 작성한다. 최소 구조 예시:
   ```json
   {
     "domain_id": "stem",
     "schema_version": "1",
     "claim_types": {
       "equation_identity": "(=|==|\\\\equiv)",
       "unit_conversion": "\\b[0-9]+(\\.[0-9]+)?\\s*(V|A|W|N|Pa|K|°C|Hz|rad/s|m|kg|s)\\b"
     },
     "checkers": [
       {"tier": 0, "script": "scripts/si_dim.py", "required": true},
       {"tier": 1, "script": "scripts/tier1.py", "required": true}
     ],
     "risk_words": ["전압", "전류", "하중", "온도", "voltage", "current", "thermal", "load", "buckling"]
   }
   ```
2. `packs/manifest.json`에 `source: "local"` 항목을 더한다. 이름은 `[a-z0-9][a-z0-9-]{0,39}`를 따른다 (`clew/core/packs.py:24`).
3. `assay` 스크립트는 `--domain-dir`(기본: 형제 스킬 폴더 → 저장소 `packs/`)에서 `assay_domain.json`을 찾는다 [E4-P5].
4. `assay`는 설치된 팩 ID와 `schema_version`을 확인하고, 맞지 않으면 그 분야를 쓰지 않는다 [E4-P6].
5. 분야 팩은 검사를 더할 수만 있고 코어 게이트를 빼거나 약하게 하지 못한다. 분야 팩이 없는 분야의 주장은 `미확인(NO_DOMAIN_PACK)`이다 [E4-P6].

### 2.4 CLI 인터페이스 계약 (1판 전체 스크립트)

모든 스크립트는 첫 줄에 `import sys; sys.dont_write_bytecode = True`를 두고, 종료 코드 `0` = 정상, `1` = 게이트/검사 실패 또는 입력 오류, `2` = 필수 런타임 의존성 누락(`tier1.py` 전용)을 따른다.

| 스크립트 | Usage (주요 인자 · 플래그) | stdout 형식 | 종료 코드 |
|---|---|---|---|
| `collect.py` | `collect.py --input <queries.jsonl> --out-dir <evidence_dir> [--reverify] [--online] [--max-calls N]` | 1줄 JSON 요약 (`{fetched, cached, errors, budget_exceeded}`) | `0` 성공 / `1` 인자 · 보안 위반 · 예산 초과 |
| `retraction.py` | `retraction.py --evidence <evidence.jsonl> --out <evidence.jsonl> [--rw-csv <path>] [--offline]` | 1줄 JSON 요약 (`{checked, retracted, concern, correction}`) | `0` 성공 / `1` 형식 오류 |
| `sanitize.py` | `sanitize.py --in <file> --out <file>` | 정화된 바이트 · 치환 건수 1줄 JSON | `0` 성공 / `1` I/O 오류 |
| `ledger.py` | `ledger.py {append-evidence\|append-claim\|append-check} --dir <evidence_dir> --record <json_or_stdin>` | 기록된 ID 1줄 JSON | `0` 성공 / `1` 형식 오류 |
| `gate.py` | `gate.py --evidence <evidence.jsonl> --claims <claims.jsonl> --checks <checks.jsonl> --fetch-log <fetch_log.jsonl> --raw-dir <raw/> [--domain-dir <dir>] [--reverify-log <path>]` | JSON 객체 `{passed: bool, violations: [{claim_id, gate, code, detail}], warnings: [...]}` | `0` 전체 통과 / `1` 1건 이상 하드 게이트 위반 |
| `aggregate.py` | `aggregate.py --evidence <evidence.jsonl> --claims <claims.jsonl> --checks <checks.jsonl> --gate-result <gate.json> --out <aggregated_claims.jsonl>` | 상태별 건수 1줄 JSON | `0` 성공 / `1` 입력 불일치 |
| `render.py` | `render.py --aggregated <aggregated_claims.jsonl> --evidence <evidence.jsonl> --checks <checks.jsonl> [--format md]` | 결정론 마크다운 보고 블록 | `0` 성공 / `1` 입력 오류 |
| `si_dim.py` | `si_dim.py --expr <str> --units <json> [--samples N]` | `C` 레코드 1줄 JSON (`tier: 0`) | `0` pass/`sanity_checked` / `1` fail · 파싱 오류 |
| `tier1.py` | `tier1.py --mode {unit\|sympy} --input <json> [--timeout 5]` | `C` 레코드 1줄 JSON (`tier: 1`) | `0` pass / `1` fail · 허용 외 AST / `2` Pint · SymPy 미설치 |

## 3. 모듈 계약표 (5열)

`packs/blueprint/SKILL.md:63`의 4열 계약(입력 · 출력 · 불변식 · 검증 오라클)에 모듈명 열을 더한 5열 표다.

| 모듈 | 입력 | 출력 | 불변식 | 검증 오라클 |
|---|---|---|---|---|
| `collect.py` | 질의 JSONL(DOI · arXiv ID · 검색어 배치 1회) | `raw/<해시>.json`, `fetch_log.jsonl` | 호스트 화이트리스트만 호출; 로그 · 캐시 이름에 키 0건 | `test_assay.CollectLog*` (`guard.scan()` 0건) |
| `retraction.py` | `evidence.jsonl`, RW CSV 캐시 | 갱신된 `retraction_status` + `update_notices` | 최신 공지 우선; 시각 결측 시 보수적 병합(`retracted > concern > correction > clear`) [E4-P1] | 철회 → 복원, 복원 → 철회 픽스처 쌍 |
| `sanitize.py` | 외부 초록 · 전문 텍스트 | 제어 문자 제거 텍스트(줄바꿈 · 탭 보존) | 초록 속 지시문은 데이터로만 격리 | `F4` 주입 문구 / `B3` 비영어 초록 |
| `ledger.py` | JSON 레코드 + 대상 장부 경로 | append-only 또는 원자적 교체된 JSONL | 임시 파일 + `fsync` + `os.replace`로 부분 쓰기 0건 | 동시/반복 쓰기 무결성 시험 |
| `gate.py` | `evidence` + `claims` + `checks` + `fetch_log` + `raw/` | `exit 0/1` + 위반 사유 JSON | 결정론(동일 입력 → 동일 해시); 스키마 검사 단일 진입점 | 동일 입력 2회 실행 해시 대조 + H1~H7 F/B 시험 |
| `aggregate.py` | 게이트 통과 레코드 | `aggregated_claims.jsonl` | C-fail을 어떤 근거 · 의견도 뒤집지 못한다 | 7절 비대칭 사전식 순서 전수 시험 |
| `render.py` | `aggregated_claims.jsonl` + 장부 | 마크다운 보고 블록 | 보고 문구는 장부에서만 생성(모델 자유 서술 차단) [X3n] | 골든 파일 바이트 일치 시험 |
| `si_dim.py` | 식 문자열 · 변수 단위 | `C` 기록(`pass`/`fail`/`sanity_checked`) | Tier 0 통과는 최대 `sanity_checked` | `F8` `E=2*m*c^2` 거짓 통과 픽스처 [X3n] |
| `tier1.py` | 단위 식 또는 SymPy 검증 JSON | `C` 기록(`pass`/`fail`) | `sympify()` 금지(`parse_expr` + AST 화이트리스트); 미설치 시 `exit 2` | `F9/B9`, `F10/B10`, AST RCE 차단 시험, `exit 2` 시험 |

## 4. 불변식

### 4.1 하드 게이트 (결정론만, 위반 시 `exit 1`)

| ID | 게이트 | 결정론 판정 규칙 | 근거 |
|---|---|---|---|
| H1 | 스키마 | 5절 필수 칸 · 타입 · 열거형 일치(stdlib 자체 검증기; `ledger.py`와 중복하지 않고 H1 한 곳에서 강제). `assumptions` · `validity_regime` · `rel_tol`이 비어 있으면 `confirmed` 차단 | [E4-P2][E4-P4] |
| H2 | 철회 차단 | `retraction_status`가 `retracted` · `pulled`인 E를 쓰는 주장은 실패(`rejected`) | [R1-2][E4-P1] |
| H3 | 숫자 결속 | E로 뒷받침하는 숫자 · 단위가 정규화(TeX 기호 · 합자 · 하이픈 줄바꿈 제거)된 `verbatim_quote` 또는 `C` 기록 안에 `rel_tol`/`abs_tol` 이내로 존재 | [E4-P4] |
| H4 | `claim_type` | `references/risk_rules.json`의 정규식 · AST 규칙이 `claim_type`(`numeric_measurement`, `equation_identity`, `unit_conversion`, `existence`, `qualitative_mechanism`)을 결정(모델 임의 지정 금지) | [X3n] |
| H5 | 위험 등급 하한 | `references/risk_rules.json`의 단위 패턴 + 한·영 안전어 사전으로 T1~T3 하한을 코드가 결정. 모델은 올리기만 한다 | [E4-P4] |
| H6 | 출처 결속 | ① E의 `raw_sha256`과 `fetch_refs`가 `fetch_log.jsonl`에 일치, ② DOI 보유 시 `raw DOI = 장부 DOI`(무DOI는 정규화 URL + `fetch_log` 해시), ③ **정규화 `verbatim_quote` ⊂ 정규화 `raw` 본문**, ④ 전문 raw 없으면 `fulltext` 금지, ⑤ **T3 `confirmed` 승격 시 `--reverify` 캐시 없는 재조회 기록 필수**(오프라인 시 `OFFLINE_CACHE_MISS`) | [E4-P4][결정 240] |
| H7 | 출처 자격 | 6.1절 자격 검사를 통과하지 못한 E 및 `validity_regime` 불일치(T3) 주장은 `confirmed` 차단 | [E4-P4][X3c] |

- **H6 위협 모델**: H6의 `fetch_log` · `raw` 대조는 모델의 실수 환각(지어낸 DOI, 다른 논문 인용문 붙이기)을 막는다. 동일 셸 권한을 가진 모델의 적대적 파일 위조는 캐시 없는 독립 재조회(`--reverify`)로만 막으며, 1판에서는 T3 `confirmed` 승격 시 필수로 강제하고 T1/T2는 선택으로 둔다 [결정 240].

### 4.2 경보 (`exit 0` + 표시, 확정 판정에 쓰지 않는다)

| ID | 경보 | 이유 |
|---|---|---|
| A1 | 격리 CoVe(별도 세션 함의 판정) 불일치 | 모델 판단이다. 비결정론이다 [E4-P4][R2-S7] |
| A2 | 인용문 관련성 낮음 | 모델 판단이다 [X3n] |
| A3 | 같은 대화 안의 CoVe | 격리 세션(`session_id` 분리)으로 인정하지 않는다 [E4-P4] |
| A4 | 반대 근거 질의 결과 있음 | 사람 확인이 필요하다 [E4-P4] |
| A5 | 보고 문장 중 `[판단]` 접두 문장에 E/C ID 없음 · 숫자 포함 | 판단 세탁 방지. 본문 `[판단]` 표기는 모델 해석 문장 앞에 붙이는 규약이며, 숫자가 들어가면 H3 대상으로 올린다 [E4-P4] |
| A6 | 선택 검사기 건너뜀(예: 2판 Tier 2 `no_lean`) | 필수인 Tier 1(Pint · SymPy)은 건너뛰지 않고 `exit 2`로 중단한다 [결정 236] |

## 5. 장부 · 주장 · 검사 · 수집 로그 스키마

1판은 외부 의존성 0개이므로 `jsonschema` 대신 `references/schema_*.json`(필수 키, 타입, 열거형, 최소 길이 정의)을 읽는 stdlib 검증기를 `gate.py`에 둔다.

### 5.1 증거 장부 `evidence/evidence.jsonl` (1줄 1레코드)

| 칸 | 형식 | 비고 |
|---|---|---|
| `evidence_id` | `E-<번호>` | 고유 식별자 |
| `identifiers` | `{doi, arxiv_id, arxiv_version, openalex_id, url}` | DOI 정규화: `doi.org` 접두 제거, 소문자, URL 디코드 [E4-P1]. 무DOI 논문은 정규화 `url` 필수 |
| `title` | 문자열 | raw에서 복사 |
| `year` | 정수 | raw에서 복사 |
| `venue` | 문자열 | raw에서 복사 |
| `venue_type` | `journal` / `conference` / `preprint` / `other` | 출처 유형 구분 |
| `authors` | 문자열 목록 | 정규화 성명 또는 ORCID(독립 저자군 판정용) |
| `existence_status` | `verified` / `not_found` / `unknown` | API 실존 여부 |
| `checked_apis` | 문자열 목록 | 조회한 API 이름 |
| `raw_sha256` | hex 문자열 | H6 대조 대상 |
| `fetch_refs` | 문자열 목록 | `fetch_log.jsonl` 줄 ID 목록 (H6) [E4-P4] |
| `retraction_status` | `clear` / `retracted` / `pulled` / `correction` / `concern` / `reinstated` / `unknown_no_doi` | [R1-2][E4-P1] |
| `retraction_checked_at` | ISO 8601 문자열 | 사후 재점검 시각 |
| `update_notices` | 객체 목록 | 같은 공지는 1건으로 센다 [E4-P6] |
| `peer_review_tier` | `direct_verified` / `venue_inferred` / `preprint_or_unverified` | [D1] |
| `read_scope` | `fulltext` / `abstract` / `metadata_only` | 전문 raw 없으면 `fulltext` 불가 |
| `verbatim_quote` | 문자열 | 정화 후 저장(9절). H6에서 `raw` 부분문자열 검사 |
| `location_anchor` | 문자열 | 절 · 식 · 쪽 · 줄 위치 |
| `stance` | `supports` / `refutes` / `neutral` | 상반 근거(`CONFLICT_UNRESOLVED`) 결정론 판정용 |
| `linked_claims` | 문자열 목록 | 연결된 `claim_id` 목록 |
| `version_links` | 객체 목록 | 프리프린트 ↔ 출판판 ↔ 리뷰 연결 [E4-P1][E4-P6] |

### 5.2 주장 `evidence/claims.jsonl`

| 칸 | 필수 | 비고 |
|---|---|---|
| `claim_id` | 예 | `CL-<번호>` |
| `text` | 예 | 검증 대상 주장 문장 |
| `claim_type` | 예 | H4가 결정 (`numeric_measurement` 등) |
| `risk_tier` | 예 | `T1` / `T2` / `T3` (8.1절) |
| `assumptions` | 예 | 비면 `confirmed` 불가 [E4-P2] |
| `validity_regime` | 예 | 사용 맥락(COU) · 적용 범위 [R2-S17][E4-P2] |
| `regime_mismatch` | 아니오 (기본 `false`) | `true`이면 T3 `confirmed` 차단 (H7) |
| `rel_tol` | 예 | 상대 허용 오차 [E4-P2] |
| `abs_tol` | 아니오 | 절대 허용 오차 |
| `evidence_ids` | 예 (빈 목록 허용) | `E` ID 목록 |
| `check_ids` | 예 (빈 목록 허용) | `C` ID 목록 (둘 다 비면 `미확인`) |
| `reviews` | 아니오 (T3는 필수) | `[{reviewer_agent, model_family, session_id, verdict}]` — 격리 CoVe(A3) 및 T3 이질 세션 검증용 |

### 5.3 검사 기록 `evidence/checks.jsonl`

| 칸 | 필수 | 비고 |
|---|---|---|
| `check_id` | 예 | `C-<번호>` |
| `claim_id` | 예 | 연결 주장 ID |
| `tier` | 예 | `0` (`si_dim.py`) 또는 `1` (`tier1.py`); `2`는 2판 예약 |
| `tool` | 예 | 도구명 + 판본 (예: `si_dim/1.0`, `pint/0.24`, `sympy/1.13`) |
| `input` | 예 | 검사 입력 식 · 단위 · 가정 |
| `result` | 예 | `pass` / `fail` / `sanity_checked` |
| `counterexample` | 아니오 | `fail` 시 반례 문자열 |

### 5.4 수집 로그 `evidence/fetch_log.jsonl`

| 칸 | 필수 | 비고 |
|---|---|---|
| `fetch_id` | 예 | `F-<번호>` |
| `sanitized_url` | 예 | 키 · 연락처를 `<redacted>`로 치환한 URL |
| `http_status` | 예 | 정수 HTTP 상태 코드 |
| `fetched_at` | 예 | ISO 8601 UTC 시각 |
| `raw_sha256` | 예 | 저장된 `raw/<해시>.json`의 SHA-256 |
| `reverified` | 예 (기본 `false`) | `--reverify` 캐시 없는 재조회 여부 (T3 필수) |

### 5.5 JSONL 갱신 · 원자성 규약

- 입력 장부(`evidence.jsonl`, `claims.jsonl`, `checks.jsonl`, `fetch_log.jsonl`)는 `ledger.py` / `collect.py`만 쓴다.
- `aggregate.py`는 입력 장부를 덮어쓰지 않고 파생 산출물 `evidence/aggregated_claims.jsonl`에 상태(`status`, `unverified_reason`, `evidence_tier`)를 기록한다.
- 파일 교체는 `clew/core/atomic.py` 패턴(같은 디렉터리 임시 파일 → `fsync` → `os.replace`)과 `clew/core/lock.py` 패턴을 적용해 Windows 환경의 부분 쓰기 · 동시 쓰기 손상을 막는다.

## 6. 출처 자격 · 등급 규칙 · 보정 로드맵

### 6.1 출처 자격 (모든 판정보다 먼저, H7)

1. `existence_status = verified`가 아니면 자격 없음.
2. `retraction_status`가 `retracted` · `pulled`이면 자격 없음 (H2). `reinstated`는 복원 근거 공지가 확인되면 자격 복구, `concern`은 T3 `confirmed` 차단 + 경보.
3. `metadata_only`는 존재 주장(`claim_type = existence`)에만 쓴다. 내용 주장에는 자격 없음 [E4-P4][E4-P6].
4. `unknown_no_doi`는 무DOI 학회 논문(B1)으로 H6(URL + 해시)을 통과하면 T1/T2 `supported`까지만 허용하며 T3 `confirmed` 근거로 쓰지 않는다.
5. 프리프린트(`preprint_or_unverified`) 단독은 T3 주장의 `confirmed` 근거가 되지 못한다 [E4-P4].
6. **독립 출처 판정**: 같은 철회 공지, 저자 목록(`authors`)의 1명 이상 교집합(정규화 성+이니셜 또는 ORCID 일치), 또는 `version_links`로 묶인 프리프린트와 출판판은 독립 출처 2편으로 세지 않는다 [E4-P6].

### 6.2 DORA 원칙과 프리프린트 차등 (1판 서열 규칙)

- **DORA 원칙과의 조화**: DORA(저널 단위 영향력 지표 JCR/SJR로 개별 논문의 타당성을 재단하지 말라는 권고)에 따라 유료 저널 순위 · DOAJ · ICORE 슬러그는 쓰지 않는다 [X3c][R1-18]. 대신 사용자 결정 [결정 228]은 개별 논문의 **심사 검증 여부(`peer_review_tier`) · 출판판 연결 여부(`version_links`) · 전문/재계산 여부**로 참고 등급을 차등하는 방식으로 반영한다.
- **1판 등급 서열 (숫자 점수 없음 [결정 238])**:
  1. `direct_verified` (출판사/학회 직접 확인 심사 논문)
  2. `venue_inferred` (학술지 · 학회 메타데이터 추정)
  3. `preprint_or_unverified` (프리프린트 — `version_links`에 채택 학회/출판판 메타데이터가 있으면 상위 참고, 단독 프리프린트는 최하위 참고)

### 6.3 2판 수치 가중치 보정 로드맵 (단계 5 이후 보류)

1판에서는 `weights.json` 숫자 점수와 절대 임계(`0.60`)를 쓰지 않는다 [결정 238]. 2판에서 도입할 GRADE식 보정 절차는 다음 순서를 따른다 [결정 233]:

1. 순서 제약 시험: 철회 < 프리프린트 < 초록만 본 심사 논문 < 전문 + 재계산 심사 논문 [E4-P4].
2. 골드셋 30 ~ 50편(평가자는 단계 5 전 결정)을 사람이 등급 매겨 Spearman 상관과 프리프린트 오승격 0건을 확인한다 [X3n].
3. 모델 가중치(`1.25 / 1.00 / 0.00`, 동점 해소 전용)는 오류 주입 30건으로 로그 오즈비 상한 ≤ 1.5:1을 검증한다 [X3n].
4. `weights.json`에 `calibrated: true`를 기록하고 판 번호를 올린 뒤에만 수치 등급 경계(`0.80 / 0.60 / 0.40 / 0.20`)를 활성화한다.

## 7. 집계 규칙과 출력 상태

### 7.1 비대칭 사전식 순서 (앞 단계가 뒤 단계를 이긴다)

1. **C-fail** (Tier 0/1 어디서든) 또는 **H2 철회** → 즉시 `rejected`. 어떤 출처 · 모델 의견도 뒤집지 못한다 [E4-P3].
2. **상반 근거 충돌**: 자격 통과 E에 `stance = supports`와 `refutes`가 함께 있으면 → `미확인(CONFLICT_UNRESOLVED)`.
3. **Tier 1 C-pass + 자격 있는 E** (T1/T2: 1편 이상, T3: 독립 E 2편 이상 + `--reverify` + 이질 에이전트 검토 1회 + H1~H7 통과) → `confirmed`.
4. **Tier 1 C-pass 단독 (`E = 0`)** (순수 수학 · 단위 유도, T1/T2만, H1~H5 통과) → `verified_computation`. (T3는 독립 E 2편이 필수이므로 `미확정` 또는 `미확인`.)
5. **자격 있는 E만 있음 (`C = 0` 또는 Tier 0만)**:
   - `direct_verified` 또는 `venue_inferred` 포함 → `supported` (최고 등급 표시)
   - `preprint_or_unverified`만 있음 → `tentative_preprint` (T3는 `confirmed` 불가)
6. **Tier 0 통과만 (`E = 0`)** → `sanity_checked` (반례 없음; E를 뒤집지 못한다) [E4-P3][X3n].
7. **다중 E 결합 규칙 (1판)**: 상반 `stance`가 없으면 자격 통과 E 중 가장 높은 `peer_review_tier`를 대표 등급으로 채택한다.

### 7.2 출력 상태 (전체 조합 표)

| 상태 | 조건 | 보고 문구 |
|---|---|---|
| `confirmed` | 7.1의 3단계 + 하드 게이트 H1~H7 통과 + 필수 칸 채움 | 확정 문장 + `[E-id, C-id]` |
| `verified_computation` | 7.1의 4단계 (T1/T2에서 Tier 1 C-pass 단독, `E = 0`) | "계산 검증됨 (`C-id`, 문헌 근거 없음)" |
| `supported` | 7.1의 5단계 (`direct_verified` 또는 `venue_inferred` E 보유) | "근거 있음 (`peer_review_tier`, `E-id`)" |
| `tentative_preprint` | 7.1의 5단계 (`preprint_or_unverified` 단독) | "참고 근거(프리프린트, `E-id`)" |
| `sanity_checked` | 7.1의 6단계 (Tier 0 통과만) | "반례 없음 (`C-id`)" |
| `rejected` | C-fail 또는 H2 철회 | "기각: 사유" |
| `미확정` (`provisional_single_model`) | T3에서 이질 에이전트 2차 검토 또는 `--reverify` 미완료 | "미확정: 단일 모델 / 재조회 미완료" |
| `미확인` | 근거 0 · 상반 근거 · 예산 초과 · 분야 팩 없음 · 게이트 판정 불가 | "미확인: 사유 코드" |

- 예산을 넘으면 `미확인(BUDGET_EXCEEDED)`이다. 검증을 줄여 확정 문장을 내지 않는다.

### 7.3 미확인 사유 코드

`NO_LITERATURE`(검색 0건), `PAYWALL_METADATA_ONLY`, `BOT_BLOCKED`, `OFFLINE_CACHE_MISS`, `CONFLICT_UNRESOLVED`, `NO_DOMAIN_PACK`(판단), `BUDGET_EXCEEDED`(판단) [D1][E4-P4].

## 8. 위험 등급 · 멀티 에이전트 교차검증 · 단독 세션 모드

### 8.1 위험 등급 (T1 ~ T3 단일 체계)

| 등급 | 하한 판정 (코드, `references/risk_rules.json`) | 요구 |
|---|---|---|
| T1 | 기본값 | 자격 E 1편 또는 Tier 1 C 1건 |
| T2 | 숫자 + 단위 패턴 일치 (`V`, `A`, `W`, `N`, `Pa`, `K`, `°C`, `Hz`, `rad/s`, `m`, `kg`, `s` 등) | H3 숫자 결속 + C 1건 권장 |
| T3 | 한·영 안전어(`전압`, `전류`, `하중`, `온도`, `과전류`, `열폭주`, `절연파괴`, `voltage`, `current`, `thermal`, `load`, `buckling` 등) | 이질 에이전트 세션 2차 격리 검토 + Tier 1 C + 독립 E 2편 + `--reverify` [R2-S13][R2-S17] |

- 하한은 `gate.py`가 결정론으로 정한다. 모델은 올리기만 한다 [E4-P4].
- V&V 40의 위험 = 모델 영향 × 결정 결과를 따른다 [R2-S17]. NASA-STD-7009B를 참고한다 [R2-S18].
- `wire` 관련 파일 경로 기반 T3 트리거는 연동 방식이 미확인이므로 1판에서 제외하고 2판으로 보류한다 (18.3절).

### 8.2 멀티 에이전트 교차검증 (T3) 및 단독 세션 모드

- **이질 모델 구현 방식**: `clew/core/agent_defs.py:26-28`에서 `review`와 `design`은 같은 모델(Claude `opus`, Antigravity `pro`, Codex `high`)을 가리키므로 단일 에이전트 내부에서는 이질 모델 2개를 만들 수 없다. 따라서 T3 이질 교차검증은 **`maestro` 오케스트레이션으로 서로 다른 에이전트 계열(예: Claude ↔ Codex 또는 Antigravity ↔ Codex)의 격리 세션 1회를 호출**해 수행한다.
- **교차검증 프로토콜**: ① 1차 세션이 장부와 주장을 독립 작성 → ② 2차 이질 세션이 초안 추론 없이 장부 · 주장만 받아 독립 판정(최대 1라운드, 무한 토론 금지 [R2-S12]) → ③ 양쪽 결과를 `claims.jsonl`의 `reviews` 배열(`reviewer_agent`, `model_family`, `session_id`, `verdict`)에 기록 → ④ 불일치 시 `미확인(CONFLICT_UNRESOLVED)` 또는 사람 확인(A1).
- **단독 세션 모드**:
  1. 단일 에이전트로 수집 · 주장 작성을 한다.
  2. 격리 CoVe를 1회 돈다(`session_id`가 같은 대화 안의 CoVe는 A3 경보로 격리 불인정) [R2-S7][E4-P4].
  3. CLI 게이트(`gate.py`)를 실행한다.
  4. 이질 2차 세션이 없는 T3 주장은 `미확정`까지만 낸다. (Antigravity 기본 단독 세션에서 T3를 `confirmed`로 올리려면 `maestro` 또는 수동 2차 이질 세션으로 `reviews`를 추가해야 한다.)

## 9. 외부 수집 · 보안 · 텍스트 정화

### 9.1 1판 API 범위 및 환경 변수

- **1판 지원 출처 (4개 [결정 238])**: `Crossref`, `OpenAlex`, `arXiv`, `Retraction Watch CSV`.
- **환경 변수 (1판)**: `CLEW_OPENALEX_KEY`(선택), `CLEW_ACADEMIC_MAILTO`(Crossref/OpenAlex polite pool 연락처). `CLEW_ADS_TOKEN`, `CLEW_S2_KEY`는 2판 예약. 본문 미사용이었던 `CLEW_IEEE_KEY`는 제거한다 [결정 238].
- 키는 OS 환경 변수로만 읽는다. `.env`는 `clew_guard`가 차단한다 (`tools/clew-sh/src/clew_guard.rs:52-54`) [X3c].
- 세부 API 속도 제한 숫자(arXiv 3초 1회, Crossref 5 req/s, OpenAlex 무키 10 / 키 30 req/s, 429 `Retry-After` 준수)는 `packs/assay/references/sources.md`에 둔다.
- **RW CSV 캐시 정책**: Crossref 공식 GitLab CC0 배포원에서 내려받아 `local_dir() / "cache" / "assay" / "retraction_watch.csv"`에 보관하며 갱신 주기(TTL)는 7일이다. 오프라인 · 만료 상태면 최신성 경고를 내고 기존 캐시로 보수적 판정한다.

### 9.2 `fulltext` 획득 경로 (stdlib 전용 제약)

- 1판은 Python stdlib(`urllib.request`)만 쓰므로 PDF 파싱을 지원하지 않는다.
- 1판 `fulltext`는 OA 텍스트 소스(arXiv LaTeX/HTML, JATS XML/HTML)로 한정한다. 전문 파싱이 불가하거나 유료 장벽이면 `abstract`로 강등하거나 `PAYWALL_METADATA_ONLY`로 기록한다.

### 9.3 실행 보안 계약

- **`collect.py` 네트워크 방어**: `urllib.request`만 사용(`curl.exe` 금지 [X3n]). 허용 호스트 화이트리스트(`api.crossref.org`, `api.openalex.org`, `export.arxiv.org`, `arxiv.org`, `gitlab.com`) 외 요청 차단(SSRF 방어), TLS 검증 필수, 교차 호스트 리다이렉트 거부, 연결/읽기 타임아웃 15초, 일반 응답 최대 10 MiB(RW CSV 100 MiB). 키 · 연락처는 인자 · 로그 · 캐시 이름 · 오류 문구에서 `<redacted>`로 치환한다 [E4-P4][E4-P6].
- **`tier1.py` 코드 주입(RCE) 방어**: `sympy.sympify()` 직접 호출을 금지한다. 제한된 AST 화이트리스트 검증 후 `parse_expr(..., evaluate=False, local_dict=ALLOWED_SYMBOLS)`만 허용하고, 서브프로세스 타임아웃(5초)을 강제한다.
- **`sanitize.py` 외부 텍스트 정화**: `clew/core/packs.py:486-488`의 `_printable`은 `\n` · `\t`까지 `?`로 치환해 `verbatim_quote`를 훼손하고 내부 private 함수이므로 재사용하지 않는다. 대신 줄바꿈(`\n`) · 탭(`\t`)을 보존하면서 제어 문자와 비인쇄 문자를 제거하는 자체 정화 함수를 구현하고, 초록 속 지시문은 데이터로만 격리한다 [E4-P4].

## 10. 검토한 대안 (Alternatives Considered)

| 설계 축 | 채택안 | 기각한 대안 | 기각 사유 (트레이드오프) |
|---|---|---|---|
| 팩 구조 | 2팩 분리 (`assay` + `stem`, 파일 발견) | 1팩 통합 / 매니페스트 `depends_on` | 1팩은 타 분야 확장 시 코어 수정 발생(G4 위반); `clew/core/packs.py:63-89`에 `depends_on` 칸이 없어 코어 스키마 변경 부담이 크다 |
| 장부 저장소 | JSONL + 원자적 교체(`atomic.py` 패턴) | SQLite DB | JSONL은 git diff · 사람 열람 · 부분 검사에 유리하고, 프로젝트당 수십~수백 건 규모에서 SQLite 마이그레이션 복잡도가 불필요하다 |
| 게이트 집행 | 결정론 CLI (`gate.py`) | 에이전트 Stop 훅 전용 | codex · antigravity에는 `verify-gate` 훅이 없어(`clew/core/adapters.py:45`) 훅 전용은 3 에이전트 일관성을 깨뜨린다 |
| 1판 집계 방식 | 자격 + 사전식 순서 + 등급 이름 | 미보정 숫자 가중치 즉시 적용 | 보정 전 숫자 임계(`0.60`)는 근거 없는 절댓값 판정을 낳는다. 1판은 서열로 단순화하고 2판에서 골드셋 보정 뒤 수치화한다 |
| HTTP 클라이언트 | Python stdlib `urllib.request` | `requests` / `httpx` / `curl.exe` | clew 본체 외부 의존성 0개(`pyproject.toml:12`) 유지; `curl.exe`는 Windows 이식성 · 키 노출 위험이 있다 |
| `__pycache__` 방어 | `clew/core/packs.py` 코어 수정 + `sys.dont_write_bytecode` | `python -B` 실행 규약만 유지 | `_source_files`도 `__pycache__`를 빼지 않아 `-B` 누락 1회로 설치 · `_is_pristine`이 깨진다 |
| `stem` 의존성 | Tier 0 stdlib + Tier 1(Pint · SymPy) 필수(`exit 2`) | Tier 1 선택(건너뛰기) | 단위 · 기호 검증을 조용히 건너뛰면 G1 계약이 무너진다. clew 본체는 무의존 유지하고 `stem`만 격리 venv로 분리한다 |

## 11. 위험과 완화 (Risks & Mitigations)

| 위험 | 영향 | 완화책 |
|---|---|---|
| 모델이 `raw`와 `fetch_log.jsonl`을 함께 위조 (H6 우회) | 가짜 출처가 `confirmed` 승격 | T3 `confirmed` 시 `--reverify` 필수화(B-01), `verbatim_quote ⊂ raw` 대조(B-02), 위협 모델 명시 |
| `sympy.sympify()`를 통한 임의 코드 실행(RCE) | 악성 수식 문자열로 호스트 코드 실행 | `sympify()` 금지, AST 화이트리스트 + `parse_expr(..., evaluate=False)` + 5초 타임아웃 |
| `collect.py` SSRF · 대용량 응답 OOM | 내부망 요청 · 메모리 폭주 | 허용 호스트 화이트리스트, 교차 호스트 리다이렉트 거부, 15초 타임아웃, 최대 바이트 상한 |
| `__pycache__` 생성으로 `_is_pristine` 실패 | 설치/제거 시 팩 폴더가 백업으로 이동 | `clew/core/packs.py`의 `_source_files` · `_is_pristine` 수정 + `sys.dont_write_bytecode = True` |
| Antigravity 단독 세션에서 T3 영구 `미확정` | T3 주장을 단독으로 확정 불가 | 의도된 안전 제약으로 문서화 + `maestro` 타 에이전트 교차검증 경로 제공 |
| 외부 학술 API 응답 스키마 드리프트 | `collect.py` 파싱 실패 | `--online` 스모크 시험을 기본 오프라인 시험과 분리 운영 |
| `tests/fixtures/assay/` 더미 키가 `guard.scan()`에 차단 | `tools/pre_commit.py --all` 실패 | RFC 예약 도메인(`example.invalid`) 및 런타임 문자열 조립 규약 적용 |

## 12. 토큰 · 예산 측정 계획

| 구분 | 무엇 | 측정 | 목표 |
|---|---|---|---|
| 상시 비용 | 매 턴 들어가는 `SKILL.md` frontmatter `description` | `clew cost --detail` 정적 근사치 계측(`clew/core/cost.py:23-26`, `272-295`) | 2팩 합 120 토큰 미만 (미보정) [E4-P5] |
| 실행 비용 | 한 번 검증의 입출력 토큰 · API/호출 수 | 시범 실행 10회 이상의 P90 실측 | 시범 뒤 숫자 확정 |

- **결정론 프록시 예산 (`BUDGET_EXCEEDED` 감지)**: CLI는 LLM 실시간 토큰을 직접 읽지 못하므로, `collect.py --max-calls`(1판 기본값: T1 10회, T2 20회, T3 40회)와 최대 검사/검토 호출 수 상한을 CLI가 직접 카운트해 초과 시 `BUDGET_EXCEEDED`를 기록한다.
- 다건 조회는 배치 CLI 1회로 묶고, 원문 JSON은 디스크에 두며 stdout은 1줄 요약만 낸다 [E4-P5].
- 가중 비용의 47.9%가 Cache Read다 (`clew/core/token_gate.py:6`). 그래서 `SKILL.md` 본문을 짧게 두고 세부는 `references/`에서 필요할 때 읽는다 (판단).

## 13. 기존 스킬 연결

`packs/manifest.json`의 기존 7개 스킬 및 협업 · 셸 스킬과의 경계다.

| 스킬 | 연결 | 방향 |
|---|---|---|
| `spec` | 검증 범위 · 위험 등급(T1~T3)을 스펙 완료 기준에 쓴다 | spec → assay |
| `blueprint` | 3절 계약표를 BLUEPRINT 계약 형식에 맞춘다 (`packs/blueprint/SKILL.md:63`) | 형식 공유 |
| `anvil` | 게이트 시험을 실패 시험 먼저 → 최소 수정 순서로 만든다 | 구현 절차 |
| `ship` | `docs/BLUEPRINT.md`의 오라클 명령을 실행한다 (`packs/ship/SKILL.md:19`). `gate.py`를 오라클로 등록한다 | ship → assay CLI |
| `folio` | `render.py`의 결정론 출력만 보고서에 넣는다 [E4-P6] | assay → folio |
| `recall` | 과거 볼트 지식은 참고만 한다. E로 쓰지 않는다 (판단) | recall → 참고 |
| `handoff` | 장부 경로 · 미확인 목록을 인계 문서에 남긴다 | assay → handoff |
| `maestro` | T3 이질 에이전트 2차 격리 검토를 오케스트레이션한다 (`packs/maestro/SKILL.md`) | maestro ↔ assay |
| `graphify` | 연결 안 함 (코드 지식 그래프 전용; 학술 출처 장부와 별개) | 비연결 |
| `clew-sh` | 비인증 정적 웹 조회는 `clew-sh fetch`(`tools/clew-sh/src/web.rs:30`), 인증 · 배치 · `fetch_log` 결속은 `collect.py` | 역할 분리 |

- `wire` 스킬 연동은 1판 보류(18.3절).

## 14. 세 에이전트 흡수 및 스크립트 호출 계약

| 항목 | claude | codex | antigravity | 근거 |
|---|---|---|---|---|
| 스킬 폴더 | `.claude/skills` | `.agents/skills` | `.gemini/config/skills` | `clew/core/adapters.py:55-59` |
| 편집 도구 | Edit / Write | `apply_patch` | `replace_file_content` / `write_to_file` | `clew/core/agent_defs.py:38-42` |
| 하위 에이전트 도구 | `Agent` · `Task` | `spawn_agent` | (목록에 없음) | `clew/core/token_gate.py:18` |
| verify-gate 훅 | Stop 훅 있음 | 없음 | 없음 | `clew/core/adapters.py:45` |
| 훅 검증 상태 | 검증됨 | 미검증 | 검증됨 | `clew/core/adapters.py:48` |

- **스크립트 호출 계약**: `packs/*/scripts/**`를 담는 첫 로컬 팩이다. 각 `SKILL.md`는 자기 설치 폴더 기준 상대 경로(`scripts/<name>.py`)로 스크립트를 안내하고, `assay`는 시스템 `python`(`python -B`), `stem`의 `tier1.py`는 `CLEW_STEM_PYTHON` 환경 변수(미설정 시 `python`)로 실행한다.
- 게이트는 훅이 아니라 CLI다. 그래서 훅이 없는 에이전트에서도 같은 결과를 낸다 (판단).
- Antigravity는 읽기가 많은 조사를 하위 에이전트로 나누지 않으므로(`clew/adapters/antigravity/10_antigravity.md:6`) 단독 세션 모드를 기본으로 두고, T3 확정은 `maestro` 타 에이전트 교차검증으로 넘긴다.
- 하위 에이전트끼리 같은 장부 파일을 쓰지 않는다 (`clew/adapters/antigravity/10_antigravity.md:5`). 장부 쓰기는 `collect.py` · `ledger.py` CLI만 한다.
- Fable은 모델 목록에서 제외하고 [결정 230], Codex 훅 4개는 신뢰하되 게이트 판정은 CLI에 둔다 [결정 231].

## 15. 시험 계획

- 러너: `python -B -m unittest discover -s tests` (`HANDOFF.md:28` + `-B`).
- 기존 테스트 인프라 재사용: 홈 · 환경 격리는 `tests/home.py:isolate_home()`, 오프라인 소켓 차단은 `tests/test_packs.py:PackHome` 패턴, 키 · 연락처 유출 0건 오라클은 `clew/core/guard.py:scan()`을 재사용한다. 오프라인 픽스처의 더미 이메일은 RFC 예약 도메인(`example.invalid`)을, 더미 키는 런타임 문자열 조립으로 작성해 `tools/pre_commit.py --all`과 충돌하지 않게 한다.
- 경계마다 거짓 통과(F) · 거짓 차단(B)을 쌍으로 둔다 [X3n][E4-P4].

| 경계 | 거짓 통과 픽스처 (F, 막아야 한다) | 거짓 차단 픽스처 (B, 통과해야 한다) | 단계 |
|---|---|---|---|
| H1 스키마 | F7 `retraction_status` 누락 → 비철회로 보지 않는다 [E4-P6] | B7 선택 칸만 빔 | 단계 1 |
| H2 철회 | F5 복원 후 다시 철회 | B4 정정 1건 / B5 철회 후 복원 | 단계 1·2 |
| H4 `claim_type` | F13 수식 주장을 `existence`로 과소 지정 | B13 일반 정성 문장 `qualitative_mechanism` | 단계 1 |
| H5 위험 등급 | F14 `12V`/`열폭주` 안전 주장을 T1로 과소 지정 | B14 비안전 비유 문장("온도 차이 비유") 과차단 방지 | 단계 1 |
| H6 출처 결속 | F1 실재 DOI + 다른 논문 인용문(`verbatim_quote ⊄ raw`) / F2 `fetch_log` 없는 raw | B1 무DOI 학회 논문(URL + 해시 + 경고) | 단계 2 |
| H3 숫자 결속 | F3 원문 3.2 vs 주장 3.4 | B2 TeX · 합자 · 하이픈 줄바꿈 차이 | 단계 2 |
| sanitize | F4 초록 속 주입 문구 | B3 비영어 초록 · 줄바꿈 보존 | 단계 2 |
| H7 출처 자격 | F6 프리프린트 단독 T3 | B6 프리프린트 + 출판판 묶음 | 단계 2 |
| stem Tier 0 | F8 `E=2*m*c^2` (`sanity_checked`까지만) | B8 무차원 계수 있는 식 | 단계 3 |
| stem 단위 | F9 °C/K 아핀 혼동, rad/s vs Hz, SI/CGS 혼용 [E4-P3] | B9 같은 단위 다른 접두어 | 단계 3 |
| stem SymPy | F10 가정 없는 `sqrt(x**2)==x` + AST RCE 주입 문자열 | B10 `positive=True` 가정 명시 | 단계 3 |

- 결정론 시험: 같은 입력으로 `gate.py` · `aggregate.py` · `render.py`를 2회 돌려 출력 해시가 같은지 검증한다.
- `--online` 드리프트 스모크는 기본 오프라인 시험과 나눈다 [X3n].
- 설치 시험: Pint · SymPy가 없는 환경에서 `tier1.py`가 설치 안내와 함께 `exit 2`로 중단하고 `si_dim.py`(Tier 0)는 정상 동작하는지 검증한다. Pint · SymPy가 설치된 격리 venv(`CLEW_STEM_PYTHON`)에서 `F9/B9`, `F10/B10` 통과를 검증한다.
- 커밋 전 검사는 `tools/pre_commit.py --all`이다 (`tests/test_guard.py:301`) [X3n].

## 16. 보완 기능 및 1판/2판 범위 구분

| 기능 | 1판 분류 | 근거 · 이유 |
|---|---|---|
| 출처 결속 (`fetch_log` + `verbatim_quote ⊂ raw`) | 필수 | H6. 환각 · 오인용 차단 [E4-P4] |
| `--reverify` 캐시 없는 표본 재조회 | T3 필수 / T1·T2 선택 | 적대적 `fetch_log` 위조 방어 [결정 240] |
| 외부 텍스트 정화 (`sanitize.py`) | 필수 | 주입 방어 + 줄바꿈 보존 [E4-P4] |
| 배치 조회 + RW CSV 캐시 | 필수 | 토큰 · 속도 제한 [E4-P5][R1-2] |
| 철회 스냅샷 · 사후 재점검 | 필수 | `retraction_checked_at` 기준 재조회 (판단) |
| 출처 독립성 차감 | 필수 | 6.1절 독립 출처 판정 [E4-P6] |
| arXiv 출판판 역조회 | 필수 | 프리프린트 ↔ 출판판 연결 [X3c][E4-P1] |
| 반대 근거 질의 1개 | 선택 | A4 [E4-P4] |
| 승인된 출력 해시 묶기 | 선택 | [E4-P6] |
| 증분 재검증 (`diff_claims.py`, F12/B12) | **2판 보류** | 단계 5 실측 뒤 도입 [결정 238] |
| `weights.json` 숫자 가중치 보정 | **2판 보류** | 골드셋 30~50편 보정 뒤 활성화 [결정 238] |
| Lean Tier 2 (`tier2_lean.py`, F11/B11) · `astropy` | **2판 보류** | 1판 범위 축소 [결정 238] |
| INSPIRE · ADS · DOAJ · S2 · IEEE API | **2판 보류** | 1판 4개 출처 집중 [결정 238] |
| `wire` 파일 기반 T3 트리거 | **2판 보류** | 파일 단위 연결 방식 미확인 |
| 참조 필드 인용 그래프 · JCR · SJR · KCI · DBLP | **보류** | 커버리지 · API 미확인 |

## 17. 구현 단계 (1판 + 2판 로드맵)

| 단계 | 작업 및 파일 경계 (`Create` / `Modify`) | 완료 기준 · 체크포인트 명령 |
|---|---|---|
| 0 (완료) | 결재 1~5 + EGM 후속 결재 4건 (`docs/결정_기록.md:232-240`) | 완료 (잔여: 2판 골드셋 평가자만 단계 5 전 결정) |
| 1 | **[Modify]** `clew/core/packs.py` (`_source_files` · `_is_pristine`에서 `__pycache__` 제외), `tests/test_packs.py` / **[Create]** `packs/assay/references/schema_*.json`, `risk_rules.json`, `packs/assay/scripts/ledger.py`, `gate.py`(H1 · H2 · H4 · H5), `tests/test_assay.py`, `tests/fixtures/assay/` | `F5 · F7 · F13 · F14 · B4 · B5 · B7 · B13 · B14` 통과, `gate.py` 2회 실행 결정론 해시 일치, `python -B -m unittest tests.test_packs tests.test_assay` + `tools/pre_commit.py --all` 통과 |
| 2 | **[Create]** `packs/assay/scripts/collect.py`, `retraction.py`, `sanitize.py`, `packs/assay/references/sources.md`, `packs/assay/examples/` / **[Modify]** `gate.py`(H3 · H6 · H7 추가), `tests/test_assay.py`, `tests/fixtures/assay/` | `F1 ~ F4 · F6 · B1 ~ B3 · B6` 오프라인 시험 통과(`PackHome` 소켓 차단 + `isolate_home`), `CollectLog*`(`guard.scan()` 0건) 통과, `tools/pre_commit.py --all` 통과 |
| 3 | **[Create]** `packs/stem/references/assay_domain.json`, `packs/stem/scripts/si_dim.py`(Tier 0), `tier1.py`(Tier 1, Pint · SymPy 필수), `tests/test_stem.py` | 기본 Python에서 `F8/B8` 통과 + `tier1.py` 미설치 `exit 2` 통과; 격리 venv(`CLEW_STEM_PYTHON`, clew 본체 무변경)에서 `F9/B9 · F10/B10` + AST RCE 차단 통과 |
| 4 | **[Create]** `packs/assay/scripts/aggregate.py`, `render.py`, `packs/assay/SKILL.md`, `packs/stem/SKILL.md` / **[Modify]** `packs/manifest.json`, `tests/test_packs.py`, `tests/test_assay.py` | 7절 사전식 전수 시험 · `aggregate`/`render` 결정론 · 골든 파일 통과; `clew packs install assay` · `clew packs install stem` 실행; `clew cost --detail` 2팩 합 120 토큰 미만 확인; 3 에이전트별 `SKILL.md` → `gate.py` 수동 실행 1회 기록 |
| 5 | 시범 실행 10회(공학 · 물리 · 수학 주장 혼합) + 예산 확정 + 2판 보정 준비 | `research/55_심층분석/시범_결과.md`에 P90 실행 비용 · API 호출 수 · CoVe 배수 기록, 예산 숫자 결재, 2판 골드셋 목록 초안 · 평가자 확정 |
| 2판 (보류) | 골드셋 30~50편 보정 → `weights.json`(`calibrated: true`) → `diff_claims.py`(F12/B12) → Lean Tier 2(F11/B11) · 추가 API 순차 확장 | 각 항목별 별도 스펙 및 결재 후 착수 |

실행 규약 (모든 단계):
- 모든 스크립트 첫 줄에 `import sys; sys.dont_write_bytecode = True`를 두고, 코어 `clew/core/packs.py`에서도 `__pycache__`를 무시한다 [결정 239].
- 캐시는 `clew/core/paths.py:local_dir() / "cache" / "assay"`(Windows `%LOCALAPPDATA%/clew/cache/assay`, `Path.home()`/`LOCALAPPDATA` 동적 조회로 `isolate_home()` 격리 호환), 결과는 `<project>/evidence/`에 둔다. 팩 폴더 안에 쓰지 않는다 [E4-P5].
- 팩 크기는 파일 500개 · 5 MiB 이하다 (`clew/core/packs.py:21-22`).
- Python 하한은 3.11이다 (`pyproject.toml:11`). clew 본체 의존성은 0개를 유지한다 (`pyproject.toml:12`).

## 18. 근거 목록 · 미확인 목록

### 18.1 외부 근거

| 표기 | 내용 |
|---|---|
| [R1-1] | Crossref retrieve-metadata (공개 풀 속도 제한) |
| [R1-2] | Crossref · Retraction Watch 데이터 (CSV 열 `OriginalPaperDOI` · `RetractionDOI` · `RetractionNature` · `Reason`, 평일 갱신, CC0) |
| [R1-5] · [R1-6] | OpenAlex 속도 제한 · work 객체 |
| [R1-10] | arXiv 이용 약관 (3초 1회) |
| [R1-18] | DOAJ API (서열 지표 아님) |
| [R2-S7] | CoVe 55.9 → 71.4 (분리 63.7 → 71.4) |
| [R2-S12] | 자기일관성 85.3 vs 토론 83.2, 외부 피드백 없는 자기 교정 효과 없음 |
| [R2-S13] | 이질 모델이 개선 요인 |
| [R2-S15] | GRADE (2판 보정 참고) |
| [R2-S17] · [R2-S18] | ASME V&V 40 위험 정의 · NASA-STD-7009B |
| [R2-S21] ~ [R2-S22] | Pint · SymPy |

### 18.2 저장소 근거 (직접 열어 확인함)

`pyproject.toml:11`, `:12`, `:40-49` / `clew/core/packs.py:21-22`, `:24`, `:63-89`, `:271-299`, `:329-336`, `:382-402`, `:439-446`, `:486-488`, `:512` / `clew/commands/packs.py:132-133` / `clew/commands/sync.py:1` / `clew/commands/cost.py:34-87` / `clew/core/cost.py:23-26`, `:272-295` / `clew/core/paths.py:23-85` / `clew/core/datastore.py:16-40` / `clew/core/guard.py:12-68` / `clew/core/atomic.py:1-120` / `clew/core/lock.py:1-61` / `clew/core/token_gate.py:6`, `:18` / `clew/core/agent_defs.py:26-28`, `:38-42` / `clew/core/adapters.py:45`, `:48`, `:55-59` / `clew/adapters/antigravity/10_antigravity.md:5`, `:6` / `tools/clew-sh/src/clew_guard.rs:52-54` / `tools/clew-sh/src/web.rs:30` / `tests/home.py:10-23` / `tests/test_packs.py:21-35`, `:67-76` / `tests/test_guard.py:301` / `HANDOFF.md:28` / `packs/ship/SKILL.md:19` / `packs/blueprint/SKILL.md:63` / `packs/maestro/SKILL.md:3`, `:13` / `docs/결정_기록.md:227-240`.

### 18.3 미확인 목록

- CoVe의 호출 배수 [R2-S7] (단계 5 시범에서 실측).
- ASME V&V 20 본문 (유료) [R2-S16].
- SymPy 라이선스 정확한 이름 [R2-S22].
- DBLP · SJR · JCR API · ICORE CSV 내보내기 · Unpaywall 문서 · KCI API (2판 이후 보류).
- ICORE 라이선스, jufo · norway 세부 슬러그 [X3n][X3c].
- OpenAlex 참조 필드의 커버리지 [E4-P1].
- 3 에이전트에서 스킬 · CLI 실제 동작, codex 훅 동작 (`clew/core/adapters.py:48`) — 단계 4 수동 시험 대상.
- `wire` 스킬과의 파일 단위 연결 방식 (2판 보류).
- 2팩 상시 비용 120 토큰 목표의 실측값 — 단계 4 `clew cost --detail` 측정 대상.
