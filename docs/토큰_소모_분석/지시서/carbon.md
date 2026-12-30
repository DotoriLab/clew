# 지시서 — carbon: Antigravity 토큰 누수 분해 (읽기 전용)

## Target
Antigravity 주간 한도가 초기화 직후 7~8% 소모됐다. 어디서 소모됐는지 데이터로 분해한다. 수정은 하지 않는다.

## Change
없음. 보고서 파일 1개만 쓴다: `E:\작업물_모음\03_프로젝트\홈\orca\projects\wisp\docs\토큰_소모_분석\보고\carbon.md`

## Constraints
- 읽기 전용이다. 위 보고서 파일 외에는 아무것도 만들거나 고치지 않는다.
- 샌드박스 권한을 스스로 올리지 않는다.
- push · 태그 · 릴리스 · 비밀값 기록 · 화면 캡처를 하지 않는다.
- 보고서는 한국어로 쓴다. 코드 · 파일명 · 명령은 원문 그대로 둔다.
- 비용 대용값 `proxyM`은 토큰 수가 아니다. "누적 글자 수/4의 합(백만)"이다. 분류 사이 비교에만 쓴다. 절대 토큰 수로 말하지 않는다.
- 추측은 "추정"이라고 쓴다. 근거 없는 퍼센트를 쓰지 않는다.

## Ownership
쓰기: `docs/토큰_소모_분석/보고/carbon.md` 1개. 나머지는 읽기만 한다.

## 읽을 파일 (이 범위만)
- `docs/토큰_소모_분석/데이터/agy_sessions.json` — 최근 7일 Antigravity 세션 514개. 항목: id, where(cli/orca), steps, userInputs, proxyM, kb, start, end, coordinator, taskId, firstHead, firstTail, hourlyKstSteps(KST 시간별 모델 단계 수).
- `docs/토큰_소모_분석/데이터/automations.json` — Orca 자동 실행 11개(이름, 모델, 주기).
- 필요하면 원본 transcript: `~/.gemini/antigravity-cli/brain/<id>/.system_generated/logs/transcript.jsonl`, `%APPDATA%\orca\agy-sessions\*\brain\<id>\.system_generated\logs\transcript.jsonl`. 한 세션당 필요한 부분만 읽는다.

## 해야 할 분석
1. **상위 비용 세션 20개**: id, where, steps, proxyM, 시작 · 끝, 첫 지시문 머리말 요약, 사용자 입력 횟수. 합계가 전체의 몇 %인지.
2. **자동 실행(automation) 몫**: `firstHead`/`firstTail`로 automation 실행을 식별한다(주기 반복되는 같은 지시문, 시간별 단계 수 패턴, `automations.json`의 이름과 대조). automation별 실행 횟수, 실행당 평균 steps · proxyM, 7일 합계. 특히 NOVA 매시간, 자정 보고 3개, 18:00 벗.
3. **Orca 워커 지시 세션**(coordinator/taskId가 있는 것): 몇 개인가, 어느 coordinator가 보냈나, 같은 taskId가 여러 번 나오는가(재시도 · 중복), 세션당 steps 분포. 중복 · 재시도로 낭비된 proxyM 합.
4. **길어지는 세션**: id 앞 6자가 `3b4250`, `cbac73`, `ba396f`로 시작하는 세션을 찾아, 시간별(hourlyKstSteps)로 단계가 어떻게 쌓였는지, 사용자 입력 대비 모델 단계 비율, 마지막 활동 시각을 쓴다. 지금도 살아 있는지(끝 시각이 최근 2시간 안인지)도 쓴다.
5. **원인 순위**: 위 1~4를 근거로, 소모 원인을 큰 순서로 5개 이내로 쓴다. 각 원인에 근거 숫자 1개와 "확실 / 추정" 표시를 붙인다.
6. **예방안**: 원인마다 1줄. 가능한 것은 "자동 설정으로 막는 방법"과 "사람이 습관으로 막는 방법"을 구분한다.

## Acceptance
- 보고서 파일이 존재하고 위 6개 절이 있다.
- 숫자는 모두 데이터 파일에서 계산한 값이다. 계산에 쓴 방법을 한 줄로 쓴다.
- 3번에서 같은 taskId 중복을 실제로 셌다(없으면 "없음"이라고 쓴다).

## Report format
보고서 맨 끝에 다음 4칸을 쓴다: **확인한 것 / 확인하지 못한 것 / 바꾼 파일 / 막힌 점**. `worker_done`의 답에는 이 4칸 요약 5줄 이내를 쓴다.

## Model / effort
`gemini-4-carbon-high` (Antigravity). 이유: 큰 JSON을 분류 · 집계하는 일이라 속도와 문맥 길이가 필요하다.

## Refs
- 비용 대용값 방식: `docs/토큰_소모_분석/도구/build_dataset.js` 상단 주석.
