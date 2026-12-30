# clew 토큰 절약 팩 설계 (착수 전, 2026-12-09)

근거: [report.pdf](report.pdf). 이 문서는 구현을 시작하기 전의 결정과 조사 결과다. 코드는 아직 없다.

## 결정 (사용자 답 원문)

| 질문 | 답 |
|---|---|
| 요청 | "해당 보고서를 바탕으로 wisp아니 이제 clew구나 하네스한테 토큰 절약하게 만들어. 방금도 클로드만 하고 안티는 안하더라" |
| 범위 | Claude · Antigravity · Codex 모두 (위 요청에서 도출) |
| G1 컨텍스트 상한 | "200k (추천)" (기본값은 1M 모델 약 400K) |
| G2 모델 관문 | "기본값 Sonnet + Fable 차단 (추천)" |
| G3 대기 관문 | "30초 이상 sleep만 거부 (추천)" |
| 위치 | "wisp 팩으로 추가" (개인 훅이 아니라 clew 팩) |
| 시작 시점 | "이름 변경이 끝난 뒤 시작" (`wisp→clew` 변경이 진행 중) |

## 왜 세 에이전트 모두인가

총괄의 기본 에이전트는 Antigravity다 (2026-12-06 결정). 워커 시작(`orca orchestration worker-start --model …`)은 총괄 세션에서 실행된다. Claude 훅만 걸면 Antigravity 총괄이 연 워커의 모델은 막히지 않는다.

## 에이전트별 수단 (2026-12-09 확인)

| 관문 | Claude | Antigravity | Codex |
|---|---|---|---|
| G1 컨텍스트 상한 | `settings.json`의 `autoCompactWindow` = 200000 (공식 문서 확인) | `~/.gemini/config/config.json`에 해당 키 없음. **수단 미확인** | **수단 미확인** (`config.toml` 키 조사 필요) |
| G2 모델 | `PreToolUse`로 `Agent`의 `model`과 셸 명령의 `worker-start --model`을 검사. 환경변수 `CLAUDE_CODE_SUBAGENT_MODEL=sonnet` | `~/.gemini/config/hooks.json`에 `PreToolUse` 이벤트가 있다. **거부 응답 형식 미확인** | `~/.codex/hooks.json`에 `PreToolUse`가 있다. **거부 응답 형식 미확인** |
| G3 대기 | 위와 같은 `PreToolUse`에서 `sleep N`(N ≥ 30) 거부 | 같음 | 같음 |

- Claude 훅은 메인 세션의 모델을 바꿀 수 없다. 하위 에이전트와 워커만 막는다.
- Antigravity 대화 기록에는 토큰 수가 없다. 소모는 측정하지 못했다. 7일: 세션 426개, 단계 19,824개, 중앙값 30단계, 300단계 이상 8개, 최대 862단계.
- Codex 사용량은 Claude의 약 1/70이다 (1차 조사).

## 실측 근거 (Claude, 7일)

- 모델 미지정 하위 에이전트 215 / 334건. 워커 시작: Sonnet 640, Opus 127, Fable 4.
- `sleep` 명령 1,080건과 `Monitor` 634건 = 전체 도구 호출 89,053건의 1.9%.
- 가중 비용: Cache Read 47.9%, Cache Write 35.3%, Output 16.7%.

## 구조 (제안)

1. 순수 판정 함수 `decide(agent, tool, tool_input, policy) -> allow | deny(reason)`. 입출력과 파일을 쓰지 않는다. Python (`clew/core/token_gate.py`).
2. 에이전트별 어댑터: 각 에이전트의 훅 입력을 판정 함수의 입력으로 바꾸고, 결과를 그 에이전트의 거부 형식으로 바꾼다. `clew/core/hook.py`의 `_run_extra`가 확장 지점이다.
3. 정책값은 설정 파일에 둔다 (모델 이름을 코드에 박지 않는다): `deny_models`, `default_subagent_model`, `sleep_deny_seconds`.
4. `clew init`이 각 에이전트의 훅 파일과 G1 설정을 등록한다. `clew uninstall`이 되돌린다.
5. 7일 뒤 `build_report.py`로 다시 재서 비교한다.

## 완료 기준

- 판정 함수 시험: 거부와 통과의 경계 입력(모델 이름 대소문자, `sleep 29`와 `sleep 30`, 감싼 셸 명령).
- 어댑터마다 예시 입력을 훅에 직접 넣어 출력 형식을 확인한다.
- 실제 에이전트에서 거부가 먹히는지는 따로 확인한다. 확인하지 못하면 "미확인"으로 쓴다.

## 열린 항목

- Antigravity · Codex의 컨텍스트 상한 수단, 두 에이전트의 거부 응답 형식.
- Orca 봇의 모델 지정 위치 (`bot.json`에는 모델 칸이 없다).
- 기록: 위 결정을 `docs/결정_기록.md`에 옮긴다 (이름 변경이 끝난 뒤).

## 배정 (제안)

구현은 Sonnet 5.5 medium. 끝나면 `/ponytail-review`(high). 설계는 Antigravity 네온과 같이 한다는 전역 규칙이 있으나 Antigravity가 사용 한도에 걸려 있다. 대체 에이전트는 사용자 허락이 필요하다.
