---
name: infra-ops
description: Docker, Kubernetes, Terraform(IaC), GitHub Actions CI/CD, 배포·관측성 패턴을 통합 안내한다. 인프라·배포·파이프라인 작업 시 사용한다.
---

# 인프라 · 배포 · CI/CD 통합 (`infra-ops`)

컨테이너, 오케스트레이션, 코드형 인프라(IaC), 자동 배포 파이프라인의 안전성과 재현성을 점검한다.

## 1. 컨테이너 · Kubernetes
- 멀티스테이지 빌드, 고정 베이스 이미지 태그(digest 또는 minor 핀), 비루트 실행, 읽기 전용 루트 파일시스템 우선.
- 파드마다 `requests`/`limits`, `liveness`/`readiness` 프로브, 롤링 업데이트 `maxUnavailable` 및 롤백 경로 명시.

## 2. Terraform (IaC) · 원격 상태
- `terraform plan` 출력을 적용(`apply`) 전에 반드시 확인하고, 파괴적 변경(`destroy`/`replace`)은 사람 승인 후 실행한다.
- 원격 상태 잠금(state lock)과 환경별(dev/stage/prod) 상태 분리를 유지하며, 비밀값은 상태 파일·변수 파일에 평문 저장하지 않는다.

## 3. CI/CD · GitHub Ops
- 액션 버전은 메이저 태그보다 커밋 SHA 고정을 우선하고, `permissions`는 최소 권한으로 선언한다.
- PR 단계에서 린트·타입·단위 테스트·비밀값 스캔을 병렬 실행하고, 릴리스 태그/배포는 승인 게이트를 둔다.
