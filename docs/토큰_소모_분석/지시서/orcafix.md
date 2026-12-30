# 지시서 — orcafix: 모델 명시 3건 + B1 빈 실행 비율 측정

## Target
1. 모델이 비어 있는 Claude 자동 실행 2개와 봇 대화 1개에 Sonnet을 명시한다. 이유: 모델이 비면 Orca 전역값(`nativeChatSessionOptions.claude.model`, 지금 `claude-opus-5-5`)으로 풀려 Opus가 된다. 사용자가 승인했다.
2. B1 자동 실행(`bot-2`, 낮 15분 · 밤 1시간)의 최근 7일 "빈 실행" 비율을 읽기 전용으로 잰다. B1 설정은 바꾸지 않는다.

## Change
### A. 모델 명시 (쓰기, 정확히 3곳)
- 자동 실행 "M1 비서냥!!" (`40 22 * * *`): 모델 `claude-sonnet-5-5`, effort `medium`.
- 자동 실행 "세컨드 브레인 일일 정리 (/harvest)": 같은 값.
- secretary 봇 폴더(`~/.orca/bots/secretary`)의 "Home" 대화(생성 11-23, 모델 opus/medium): 가능하면 `claude-sonnet-5-5` / `medium`으로 바꾼다.
- 방법: `orca automations --help`, `orca automations edit --help` 등으로 편집 명령을 찾는다. **바꾸기 전에** 3곳의 현재 설정(모델 · effort · 에이전트 · 주기 · runsIn · reuseSession · 사용 여부)을 `docs/토큰_소모_분석/보고/변경전_설정.json`에 쓴다 (지시문 본문과 비밀값은 쓰지 않는다. 필드 이름과 값만).
- 자동 실행 외의 값(주기, 지시문, 사용 여부, 에이전트)은 바꾸지 않는다. 바꾼 뒤 `orca automations list --json`으로 3곳의 모델이 반영됐는지 다시 읽어 확인한다.
- "Home" 대화의 모델을 바꾸는 공식 CLI · 명령이 없으면 **바꾸지 않는다.** 데이터베이스 파일(`agent-session-domain.db` 등)을 직접 쓰지 않는다. 그 경우 보고서에 "대화 모델은 사용자가 화면에서 바꿔야 한다"와 방법을 쓴다.

### B. B1 빈 실행 비율 (읽기 전용)
- 자료: `%APPDATA%\orca\agent-session-domain.db`의 `agent_session_records`(조회 전용 `mode=ro`), `%APPDATA%\orca\orca-claude-usage.json`(턴 · 캐시 쓰기 · 출력), `docs/토큰_소모_분석/데이터/claude_usage_by_project.json`. 이전 보고 `docs/토큰_소모_분석/보고/fable.md`의 3.3절 · 4절 후보 2에 B1(bot-2 폴더, Sonnet, 12-07 이후 943턴, 캐시 쓰기 11.74M, run 159개)의 계산 방식이 있다. 같은 방식을 쓴다.
- B1의 run 세션 하나하나를 구한다 (bot-2 폴더, 자동 실행 이름이 "B1 일 처리 · 검토 · 학습PC (낮|밤)"). 최근 7일.
- 구할 것: ① run 개수 (낮 · 밤 따로) ② run당 턴 수와 캐시 쓰기의 분포 (최소 · 중앙 · 90분위 · 최대) ③ "빈 실행"의 정의를 먼저 세운다. 예: 턴 수가 가장 작은 군집 (보통 2~3턴) 또는 최종 출력이 `NO_REPLY`인 것. 기록에서 최종 메시지를 읽을 수 있으면 그것을 쓰고, 못 읽으면 턴 수로 정의하고 그 한계를 쓴다 ④ 빈 실행의 개수 · 비율, 빈 실행이 쓴 캐시 쓰기 합계와 B1 전체 대비 몫, 빈 실행이 Claude 전체 캐시 쓰기에서 차지하는 몫 ⑤ 낮 주기를 30분으로 늘렸을 때 줄어드는 캐시 쓰기의 추정치 (계산식과 "추정" 표시).
- 시간대별로 일 처리 시간대(낮)와 밤을 나눠 빈 실행 비율을 낸다.

## Constraints
- 샌드박스 권한을 스스로 올리지 않는다. push · 태그 · 릴리스 · 커밋을 하지 않는다.
- 쓰기는 A의 3곳 + 보고서 2개(`보고/orcafix.md`, `보고/변경전_설정.json`)뿐이다. B1 · bot-7 · bot-2 · NOVA · 자정 보고 등 다른 자동 실행은 건드리지 않는다. 삭제 · 비활성화 명령은 쓰지 않는다.
- 데이터베이스 파일은 직접 쓰지 않는다 (조회 전용으로만 연다).
- `~/.orca/bots/*/.orca/bot-tools.json`에 인증 값이 평문으로 있다. 읽지 않는다. 보고서에 값을 쓰지 않는다.
- 보고는 한국어로 쓴다.

## Ownership
쓰기: Orca 자동 실행 2개의 모델 칸, (가능하면) secretary Home 대화 모델, `docs/토큰_소모_분석/보고/orcafix.md`, `docs/토큰_소모_분석/보고/변경전_설정.json`.

## Acceptance
- A: 3곳의 변경 전 값이 `변경전_설정.json`에 있고, 변경 뒤 `orca automations list --json`에서 M1 · /harvest의 모델이 `claude-sonnet-5-5`로 읽힌다. 주기 · 사용 여부 등 다른 칸이 변경 전과 같음을 비교해서 쓴다.
- A의 Home 대화는 "바꿨다 / 못 바꿨다 + 사용자가 할 일" 중 하나로 분명히 쓴다.
- B: 위 ①~⑤ 숫자가 모두 계산식과 함께 있다. 빈 실행 정의를 명시했다.
- 되돌리는 방법을 한 줄로 쓴다 (`변경전_설정.json` 값으로 편집).

## Report format
`docs/토큰_소모_분석/보고/orcafix.md` 맨 끝에 4칸: **확인한 것 / 확인하지 못한 것 / 바꾼 파일 · 설정 / 막힌 점**. `worker_done` 답은 5줄 이내.

## Model / effort
claude-sonnet-5-5, medium. 이유: 명령 조회 · 설정 편집 · 집계 계산이라 설계 판단이 없다.

## Refs
- `docs/토큰_소모_분석/보고/fable.md` (1.1~1.3절 모델 해석 경로, 3.3절 · 4절 B1 수치)
- `docs/토큰_소모_분석/데이터/automations.json`
