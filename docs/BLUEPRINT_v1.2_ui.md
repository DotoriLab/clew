# 아키텍처 청사진 계약 — clew v1.2 통합 관리 앱 (`tools/clew-ui`)

- **상태**: 확정 (2026-12-11, 사용자 승인)
- **범위**: `tools/clew-ui/` (Rust 네이티브 단일 바이너리, Python `clew/`와 물리 격리)
- **후속 실행**: `spec` → `anvil` (Stage 1+2 코어 스캐너/토글러 → Stage 3 `tao`/`wry` WebView2 네이티브 창 · 릴리즈 빌드)

## 1. 4대 지배력 진단
- **F1 폭발 반경 · 타이밍**: High — 실사용 `.claude.json`(279KB) · `settings.json` · `config.toml` · `hooks.json`을 토글하므로 파손·비밀값 유출 시 에이전트 세션 전체 장애.
- **F2 변화 축**: 혼합 — 에이전트 3종(Claude · Codex · Antigravity) × 자산 6종(clew 선택 기능 · 커스텀 훅 · 스킬 · 플러그인 · MCP · 프라이버시) × 형식 4종(JSON · TOML · 폴더 · 프로필).
- **F3 데이터 흐름 · 결정론**: Medium — 스캔은 순수 읽기 전용으로 결정론적이며, 토글은 영구 삭제 없이 100% 가역 전환(`OFF ↔ ON`)이어야 함.
- **F4 병렬 소유권 · 협업**: High — `tools/clew-ui/` 독립 크레이트로 격리해 Python `clew/` 무의존 불변식과 `tools/clew-sh/` 작업 충돌을 차단.

## 2. 선택된 분해 축 (기각 대안과 이유)
- **주축**: 입출력 경계 분리 (`model` · `scanner` · `toggler` · `ui` 4모듈) + 순수 Rust 단일 바이너리(`tao`/`wry` Windows 내장 WebView2 + `toml_edit`, HTML/CSS/로고 `include_bytes!` 내장).
- **2차 강제 경계**: 관측(`scanner`: 국소 격리·우아한 저하) ↔ 변경(`toggler`: Fail-Closed 안전 · 백업 · 원자 교체) 분리, 비밀값 마스킹 경계, WebView IPC 로컬 전용(외부 네트워크 차단).
- **기각 대안과 이유**: `eframe`/`egui`는 한국어 폰트 힌팅·그림자·여백 표현에 한계가 있고, Tauri v2는 Node/npm 빌드 체인이 추가되어 복잡도가 커짐.

## 3. 집행 계약표 (단위당 렌즈 2~3개)

| 범위 | 원칙 | 코드 · 구조 불변식 (1줄) | 명시적 비목표 | 검증 오라클 (정적 / 실행) |
|---|---|---|---|---|
| `tools/clew-ui/` 전체 | 최소주의 · 로컬 우선 | Python `clew/`는 `clew-ui`에 의존하지 않으며, 상주 데몬 · 외부 네트워크 호출 없이 단일 `.exe`로 실행·종료한다. | 웹 원격 접속, 백그라운드 트레이 상주, 원격 팩 스토어. | `cargo build --release --manifest-path tools/clew-ui/Cargo.toml` 단일 `.exe` 생성; `reqwest`/소켓 의존성 0개. |
| `scanner` (관측) | 국소 격리 · 비밀값 마스킹 | 디스크 쓰기 호출 0건; 개별 파일 누락·파싱 오류는 경고 항목으로 격리하고 MCP `env`/`headers` 값은 `***`로 마스킹하며 링크 탈출은 건너뛴다. | 비밀값 평문 보기·복사·편집 기능. | `scanner.rs` 내 `fs::write`/`remove_` grep 0건; 비밀값 픽스처(`sk-proj-...`, `Bearer ...`) 스캔 시 출력 문자열 원문 0건(`cargo test`). |
| `toggler` (변경) | Fail-Closed · 가역 토글 | 파싱·백업·링크 검사 실패 시 즉시 중단해 원본을 건드리지 않으며, 사용자 자산은 삭제 없이 스태시(`~/.clew/ui-disabled/`)·폴더 격리·불리언으로만 전환한다. | 사용자 파일 영구 삭제, 스킬·MCP 본문 코드 편집기. | 격리 HOME에서 스킬·플러그인·MCP(JSON/TOML)·커스텀 훅 `OFF→ON` 왕복 후 원본 일치 + `toml_edit` 주석 보존 테스트(`cargo test`). |
| `clew` SSOT 경계 | 단일 진실 원천 위임 | `clew` 관리 항목(선택 훅·기능·수집)은 `clew` CLI 호출로 변경하고, 출처 분류(`clew 관리` vs `사용자 추가`)는 `.clew-pack.json` · `clew-hook` 표식으로 결정한다. | Python `clew` 규칙 엔진/해시 검증의 Rust 재구현. | `clew 관리` vs `사용자 추가` 분류 단위 테스트 및 `clew` CLI 인자 생성 단위 테스트(`cargo test`). |
| `ui` (표시) | 넓은 관측 · 좁은 실행 | 조회·검색·필터는 즉시 반영하되 모든 토글은 변경 대상 경로·동작 1줄 확인 후 실행한다. | 확인 없는 원클릭 일괄 비활성화. | 상태 전환 모델 단위 테스트(`confirm_pending` 없이 토글 미실행) + 릴리즈 실행 확인. |

## 4. 재검토 조건
새 에이전트(4번째 이상) 추가, `tools/clew-ui/src/` 총 2,500줄 초과, 원격 동기화·편집기 요구 추가 시 계약을 다시 연다.
