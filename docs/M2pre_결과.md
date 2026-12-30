# M2 착수 전 실측 결과

- 날짜: 2026-12-05. 실행 코드: 5113.
- 절차: `docs/M2pre_절차.md`. 양식: PLAN "M2 착수 전 항목" (결과 파일 양식).
- 원복: 모든 행에서 `m0a_hooks.py verify` diff 0건. 끝에 수동 백업과 바이트 비교 일치 (`~/.claude/settings.json`, `~/.gemini/config/hooks.json`).
- 원본 기록: `m0/a/out/m2pre.probe.claude.jsonl`, `m0/a/out/m2pre.probe.antigravity.jsonl` (칸 이름 · 숫자 · marker만 있다. 프롬프트 원문 없음).

## 행별 결과

| 행 | 실행 시각 | 출력 형식 | 화면에 보임 | 모델 컨텍스트에 들어감 | 원복 `diff` 결과 | 비고 |
|---|---|---|---|---|---|---|
| 1 | 17:07 | Claude `UserPromptSubmit` 평문 | 예 | 예 (모델이 고유 줄을 적음) | 0건 | 훅 1,075 · 1,574ms |
| 2 | 17:11 | Claude `UserPromptSubmit` JSON `systemMessage` | 예 | 예 (모델이 고유 줄을 적음) | 0건 | 행 1이 보였으므로 원래 건너뛸 행. 참고 자료로 남김. 훅 1,310 · 126ms |
| 3 | 17:20 | Antigravity `PreInvocation` JSON | 아니오 | 아니오 (모델 답 "없음") | 0건 | 훅 발동 2회 (1,274 · 640ms) |
| 4 | 17:23 | Antigravity `PreInvocation` 평문 | 아니오 | 아니오 (모델 답 "없음") | 0건 | 훅 발동 2회 (232 · 202ms) |
| 5 | 17:25 ~ 17:32 | Claude 평문 (`none` · `plain` · `long` · `none`) | — | 예 | 0건 | 아래 토큰 표 |
| 6 | 17:42 | Claude `SessionStart` 평문 | 아니오 | 예 (모델이 고유 줄을 적음) | 0건 | 훅 발동 확인 (166ms) |

## 행 5 토큰

값: `input_tokens + cache_creation_input_tokens + cache_read_input_tokens`. 본 대화 assistant 첫 응답에서 읽었다 (`m0/a/m2pre_tokens.py`).

| 세션 | 훅 출력 | 합계 | A1과 차이 |
|---|---|---|---|
| 5A1 | 없음 | 57,595 | — |
| 5B | 평문 20바이트 | 57,625 | +30 |
| 5C | 평문 6,020바이트 | 61,624 | +4,029 |
| 5A2 | 없음 | 57,595 | 0 (잡음 폭 0) |

marker 횟수 (transcript 안): 5B 4회, 5C 4회.

## 에이전트별 결정

- Claude: 훅 알림 사용 (평문 · JSON 둘 다 보인다). 훅 출력은 모델 컨텍스트에 들어간다. 그래서 PLAN 행 5 규칙대로 문구를 더 줄이고 빈도를 낮춘다. 짧은 한 줄은 턴마다 약 30토큰이다.
- Antigravity: 폴백 (평문 · JSON 모두 화면과 모델에 가지 않는다).
- `SessionStart`: 발동하고 모델에 들어가지만 화면에는 보이지 않는다. 알림 설계 2항 표에는 "발동 · 화면 안 보임"으로 적는다. 화면 알림 용도로는 쓰지 않는다.

## 발견

1. **Orca가 `~/.claude/settings.json`의 훅을 Orca 프로필 `settings.json`(`CLAUDE_CONFIG_DIR`)으로 복사한다.** 프로필 폴더에 `.wisp-m0a.*` 백업 파일도 따라 생겼다. `~/.claude`에서 훅을 지운 것은 프로필에 반영되지 않았다. 실측 중 총괄이 프로필에서 실측 훅 그룹을 3번 직접 지웠다 (백업 `settings.json.wisp-m2pre-fix.<시각>`). 복사가 일어나는 시점은 확인하지 못했다. 영향: wisp `init` · 제거가 `~/.claude`만 고치면 Orca 채팅에 훅이 남는다. M2 설치기 재검토 항목이다 (설계 판단은 네온과 같이, 별도 세션).
2. 실측 중 Orca 채팅들도 짧은 고유 줄을 받았다 (17:26 ~ 17:31). 기록에서 Orca 채팅 줄은 `CLAUDE_AGENT_SDK_VERSION` 환경 이름으로 구별된다. 측정값(사용자 터미널 세션)에는 영향이 없다.
3. 훅 실행 시간이 행 1 ~ 3에서 640 ~ 1,574ms였다. M0a(90 ~ 185ms)보다 길다. 원인은 확인하지 못했다.
