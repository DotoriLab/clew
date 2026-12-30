# `fastsh` 심층 분석 및 `clew-sh` 양방향 최적화 보고서

> 정식 2단 흑백 학술 PDF 버전: [clew_sh_분석_보고서.pdf](file:///E:/작업물_모음/03_프로젝트/홈/orca/projects/wisp/docs/clew_sh_분석_보고서.pdf)

## 1. 요약 (Executive Summary)
- **대상 오픈소스**: [`QwinkleTee/fastsh`](https://github.com/QwinkleTee/fastsh) v1.4.3 (MIT, Rust 단일 바이너리 Windows MCP 서버).
- **핵심 전략**: 원본을 `clew`(실타래)에 단순 편입하지 않고, **엔진(`clew-sh`)과 하네스(`clew`) 양쪽을 상호 최적화**하여 실행 속도 · 토큰 효율 · 엔진 내장 보안을 동시 극대화.
- **실측 핵심 성과 (Windows 11 실PC, `wisp` 저장소 기준)**:
  - 단일 명령 실행: PowerShell 5.1 `744.77 ms` → `clew-sh` MCP **`0.265 ms` (2,810×)**
  - 마이크로 20회 배치: `14,895.4 ms` → `clew-sh` MCP **`2.10 ms` (7,093×)**
  - `wisp` 저장소 6종 분석: `4,778.62 ms` → `clew-sh` **`124.55 ms` (38.4×)**
  - 고아 파이프 스톨(자식 4초 대기): `4,360.4 ms` → `clew-sh` **`232.4 ms` (18.8×, 멈춤 0)**
  - 보안·토큰 가드: 원본 `fastsh` **4/4 우회(유출)** vs `clew-sh` **4/4 원천 차단 (`0.302 ms`, 기존 Python 훅 `117.45 ms` 대비 389×)**
  - 다이어트: 소스 `-10,902 LOC (-13.9%)`, 릴리스 빌드 `-37.4% (11m 01s → 6m 54s)`, 바이너리 `-781.8 KB (-4.8%)`
  - 토큰 절감: 매 턴 고정 오버헤드 **원본 대비 -33.5% (-672 tok/턴)**, 6종 탐색 작업당 Cache Read **-65~83% 절감**.

## 2. 원본 `fastsh` 대비 개조판 `clew-sh` 변경점
1. **제거 (공격면·중복 제거)**: `src/install.rs`(7,392줄), `src/ui.rs`·`ui.html`(로컬 HTTP 서버), `src/update.rs`(자가 교체), `hook` 서브커맨드, 22-에이전트 레지스트리 제거 → 90줄 경량 `agents.rs`로 대체.
2. **이식 (엔진 내장 가드)**: `tools/clew-sh/src/clew_guard.rs` 신설 — `secret-guard`(비밀 파일 읽기 원천 차단) + `token-gate`(30초 이상 전면 `sleep` 차단)를 엔진 경로 해석(`ExecCtx::resolve_path`) 및 명령 진입점에 직접 결합.
3. **프라이버시·토큰 최적화**: `metrics.jsonl` 기본 OFF(`CLEW_SH_METRICS=1` opt-in), MCP 3개 도구 스키마·지시문 23.5% 압축(`5,669 B → 4,337 B`).
4. **`clew` 전역 통합**: 표준 카탈로그 `docs/core/clew-sh.mcp.json` + 선택 기능 `clew init --with clew-sh` (`clew/core/fragments_extra/clew_sh.md`, 5줄 747 B ≈ 249 tok).

## 3. 실PC 전역 적용 방법 (사용자 승인 후 실행)
```powershell
# 1) 3대 에이전트(Claude · Codex · Antigravity) 설정 조각 확인
clew mcp print docs\core\clew-sh.mcp.json

# 2) 로컬 사본(<CLEW_SH_EXE>에 빌드된 exe 경로 기입)으로 공식 CLI 적용
clew mcp apply clew-sh.local.mcp.json --agent claude
clew mcp apply clew-sh.local.mcp.json --agent codex

# 3) 전역 관리 구간에 초압축 규칙 5줄 반영
clew init --with clew-sh
```
