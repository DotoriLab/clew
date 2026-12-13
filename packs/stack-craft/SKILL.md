---
name: stack-craft
description: Python·Rust·TypeScript/React·C/C++·Go·Java(Spring)·C#(.NET)·Vue/Next.js 메이저 언어의 코딩 패턴, 타입 설계, 빌드·타입 오류 전담 수리를 통합 수행한다.
---

# 멀티스택 정밀 구현 · 빌드 수리 (`stack-craft`)

메이저 프로그래밍 언어(Python · Rust · TS/React/Vue/Next.js · C/C++ · Go · Java/Spring · C#/.NET) 작업에서 관용 패턴, 견고한 타입 경계, 최소 변경 빌드 복구를 수행한다.

## 1. 빌드 · 타입 오류 전담 수리 절차
1. **원문 오류 수집**: 컴파일러/체커(`cargo check`, `tsc --noEmit`, `py -3 -m py_compile`, `go vet`, `mvn/gradle compile`, `dotnet build`, `cmake --build`)를 먼저 돌려 첫 번째 근본 오류부터 잡는다.
2. **최소 diff 원칙**: 에러를 숨기는 우회(`any`, `# type: ignore`, `unwrap()`, `#[allow(warnings)]`)를 금지하고, 타입·소유권·임포트 불일치의 원인을 고친다.
3. **재검증**: 수정 후 빌드 + 린터 + 관련 단위 테스트를 실행해 종료 코드 0을 확인한다.

## 2. 스택별 핵심 체크포인트
- **Python**: 표준 라이브러리 우선, 모든 파일 I/O `encoding="utf-8"`, 예외 삼킴(`except Exception: pass`) 금지, 모듈·함수 단일 책임, `Path`와 원자적 쓰기 활용.
- **Rust**: `unwrap()`/`expect()`는 테스트 외 금지(`Result` 전파), 불필요한 `clone()` 최소화, `cargo clippy --all-targets -- -D warnings` 0건, 경로·링크 안전 검사 유지.
- **TypeScript / React / Vue / Next.js**: `strict` 기준, `any`·비안전 단언(`as`) 최소화, 이펙트·컴포저블 클린업 및 SSR/CSR 경계 확인, 불필요한 리렌더·상태 중복 제거.
- **C / C++**: 버퍼 경계·정수 오버플로·초기화 누락·메모리/핸들 수명(RAII) 확인, 컴파일러 경고(`-Wall -Wextra`) 0건.
- **Go**: 명시적 에러 반환·래핑(`%w`), `context.Context` 전파 및 고루틴 누수 차단, 작은 인터페이스 설계.
- **Java (Spring) / C# (.NET)**: 생성자 주입·불변 DTO, `null`/옵셔널 경계 명시, 트랜잭션 범위 최소화, 비동기 `async/await` 데드락(`.Result`/`.Wait()` 금지) 점검.

## 3. 타입 설계 점검
- 잘못된 상태를 타입 수준에서 표현 불가능하게(판별 유니온/`enum`/newtype) 만들었는가?
- 외부 경계(JSON·CLI·IPC)에서 검증한 뒤 내부에서는 정규화된 타입만 흐르는가?
