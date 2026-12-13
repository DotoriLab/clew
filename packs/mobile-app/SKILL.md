---
name: mobile-app
description: Kotlin/Android, Swift/SwiftUI(iOS), Flutter/Dart, React Native 크로스플랫폼 모바일 앱 설계·구현·성능·빌드 수리를 통합 안내한다. 모바일 앱 작업 시 사용한다.
---

# 모바일 앱 통합 가이드 (`mobile-app`)

Android · iOS · Flutter · React Native 앱의 아키텍처, 생명주기, 성능, 플랫폼 빌드 이슈를 점검한다.

## 플랫폼별 핵심 체크포인트
- **Kotlin / Android**: 단방향 상태 흐름(MVI/MVVM), `Coroutine`/`Flow` 스코프 수명(`viewModelScope`·`repeatOnLifecycle`), Compose 불필요한 리컴포지션 차단, 권한·백그라운드 제약 대응.
- **Swift / SwiftUI (iOS)**: Swift Concurrency(`@MainActor`, `Sendable`, Actor 격리), `@Observable`/상태 소유권 명확화, 메모리 순환 참조(`[weak self]`) 점검.
- **Flutter / Dart**: `const` 위젯·키 관리, 상태 관리 경계 분리, Isolate로 무거운 연산 분리, 플랫폼 채널 에러 처리.
- **React Native**: 네이티브 브리지/JSI 호출 최소화, 리스트 가상화(`FlashList`), iOS/Android 권한·딥링크·빌드 설정(Gradle/CocoaPods) 양쪽 동시 확인.

## 공통 출하 점검
- 오프라인·네트워크 끊김·저사양 기기·다크모드·접근성 글꼴 크기 확대 동작 확인.
- 릴리스 서명 키·API 키가 앱 번들/리포지토리에 하드코딩되지 않았는지 검증.
