# M2 착수 전 실측 절차 (사용자와 같이 실행)

출처: `PLAN.md` "M2 착수 전 항목" (행 1 ~ 6 표, 실행 계약, 결과 파일 양식). 도구: `m0/a/` (M0a 도구 + 행별 설치).
결과는 `docs/M2pre_결과.md`에 PLAN 양식(6절)으로 쓴다. 이 문서는 절차만 정한다.
실행은 사용자 승인이 있을 때만 한다. 전역 훅 파일을 잠깐 바꾸기 때문이다.

## 0. 미리 알 것

### Claude CLI가 읽는 설정 파일
- 일반 터미널의 `claude`는 `%USERPROFILE%\.claude\settings.json`을 읽는다.
- 근거 1: `CLAUDE_CONFIG_DIR`는 사용자 · 시스템 환경 변수에 없다. Orca가 띄운 프로세스에만 있다 (2026-12-05 확인: `[Environment]::GetEnvironmentVariable('CLAUDE_CONFIG_DIR', 'User' | 'Machine')` = 없음, `'Process'` = 있음).
- 근거 2: M0a에서 `CLAUDE_CONFIG_DIR`를 비운 `claude -p`가 `~/.claude/settings.json`의 훅을 실행했다 (`docs/M0a_결과.md`).
- Orca Claude 채팅은 `CLAUDE_CONFIG_DIR`의 프로필 `settings.json`을 읽는다. 이 절차는 그 파일에 직접 쓰지 않는다. 그러나 Orca가 `~/.claude/settings.json`의 훅을 프로필 `settings.json`으로 복사한다 (2026-12-05 실측 발견, `docs/M2pre_결과.md` 발견 1). `~/.claude`의 원복은 프로필에 반영되지 않는다. 원복 때 프로필 `settings.json`도 확인한다. Claude 행은 Orca 밖의 일반 터미널에서 실행한다.
- `m0a_hooks.py`는 항상 `~/.claude/settings.json`에 설치한다 (`CLAUDE_CONFIG_DIR`를 보지 않는다).

### Antigravity가 읽는 훅 파일
- `%USERPROFILE%\.gemini\config\hooks.json` (M0a와 같다. `settings.json`은 건드리지 않는다). 훅 이름은 `wisp-m0a`다.

### 도구 동작
- `py -3 m0\a\m0a_hooks.py install-row <행> [<mode>] [<app>]`: 행 1개의 이벤트 1개만 설치한다. 설치 전에 원 파일을 `<원래이름>.wisp-m0a.<시각>`으로 백업한다. 설치가 실패하면 스스로 원복하고 상태 파일을 지운다.
- `restore <app>`: 백업으로 되돌린다. 설치 전에 없던 파일은 지운다.
- `verify <app>`: 원 파일과 백업의 diff 건수를 쓴다. 0건이면 상태 파일을 지운다. 그래야 다음 행을 설치할 수 있다.
- `<app>` 값은 소문자 `claude` · `antigravity`만 된다.
- 훅은 `probe.py <app> <event> <행> <mode>`를 실행한다. stdout에 고유 한 줄 `WISP-M2PRE-<행>-<6자리>`를 낸다.

| mode | stdout |
|---|---|
| `none` | 출력 없음 |
| `plain` | 고유 한 줄 |
| `json` | `{"systemMessage": "<고유 한 줄>"}` |
| `long` | 고유 한 줄 + 번호 단어 1,000개 줄 (약 6,000바이트) |
| `json-long` | `{"systemMessage": "<고유 한 줄>\n<번호 단어 1,000개>"}` (`json`과 형식이 같고 길이만 다르다) |

- 기록: `%LOCALAPPDATA%\wisp\probe\probe.<app>.jsonl`. 행 · mode · 고유 줄(`marker`) · 출력 바이트 수(`out_bytes`)를 남긴다. 프롬프트 원문은 남기지 않는다.
- 콘솔 출력의 경로는 `~` · `%LOCALAPPDATA%`로 줄여 보인다.

| 행 | 설치 명령 | 에이전트 · 이벤트 | 출력 |
|---|---|---|---|
| 1 | `install-row 1` | Claude `UserPromptSubmit` | `plain` |
| 2 | `install-row 2` | Claude `UserPromptSubmit` | `json` |
| 3 | `install-row 3` | Antigravity `PreInvocation` | `json` |
| 4 | `install-row 4` | Antigravity `PreInvocation` | `plain` |
| 5 | `install-row 5 <mode> [antigravity]` | 행 1 ~ 4에서 보인 쪽 | 4번 바꿔 설치 (3절) |
| 6 | `install-row 6` | Claude `SessionStart` | `plain` |

## 1. 준비

> **경고: 실측 중 아래를 하지 않는다.**
> - Claude CLI · Antigravity의 다른 새 세션을 열지 않는다. 새 세션도 같은 훅 파일을 읽는다. 기록이 섞이고, 다른 세션 화면에 고유 줄이 나온다. Orca 채팅도 영향을 받는다. Orca가 훅을 프로필 `settings.json`으로 복사하기 때문이다 (원복 때 프로필 `settings.json`도 확인한다). Orca에서 새 `claude` · `agy` 터미널 세션도 열지 않는다.
> - 실측 세션 안에서 권한 승인을 저장하지 않고 설정을 바꾸지 않는다. 같은 파일에 써서 원복 diff가 0건이 되지 않는다.
> - 실측 중 Orca 훅을 재등록하지 않는다 (Orca 훅이 같은 파일에 있다).

1. Orca 밖에서 일반 PowerShell 창 A를 연다 (명령용).
2. 창 A에서 `cd "E:\작업물_모음\03_프로젝트\홈\orca\projects\wisp"`를 실행한다.
3. 창 A에서 `$env:CLAUDE_CONFIG_DIR`를 실행한다. 빈 줄이 나와야 한다. 값이 나오면 멈추고 총괄에게 알린다.
4. 창 A에서 대상 파일 변수를 만든다: `$files = "$HOME\.claude\settings.json", "$HOME\.gemini\config\hooks.json"`.
5. 창 A에서 수동 백업을 만든다. 원래 없는 파일은 "원래 없음"을 출력한다. 이미 있는 `.wisp-m2pre.bak`은 덮어쓰지 않는다:
   `foreach ($f in $files) { if (-not (Test-Path $f)) { "원래 없음: $f" } elseif (Test-Path "$f.wisp-m2pre.bak") { "백업 이미 있음(덮지 않음): $f" } else { Copy-Item $f "$f.wisp-m2pre.bak" } }`
6. "원래 없음"이 나온 파일을 메모한다.
7. 창 A에서 빈 실측 폴더를 만든다: `New-Item -ItemType Directory -Force "$env:TEMP\wisp-m2pre"`. 모든 세션은 이 폴더에서 연다 (git 상태 · 폴더 내용 차이로 토큰 수가 흔들리지 않게).
8. 창 A에서 실행 코드를 만든다: `$code = Get-Random -Minimum 1000 -Maximum 10000; $code`. 출력된 4자리 수를 메모한다. 모든 프롬프트 태그 끝에 붙인다 (예: `M2PRE-1-4821`). 다른 날 · 다른 세션의 transcript와 섞이지 않게 한다.
9. 시작 시각을 적는다. 설정 파일 1개의 설치 → 원복은 10분 안에 끝낸다. 넘기면 행을 멈추고 원복을 먼저 한다.

## 2. 행마다 반복하는 순서 (행 1 ~ 4)

1. 창 A에서 설치 명령을 실행한다 (0절 표).
2. Orca 밖에서 새 PowerShell 창 B를 연다.
3. 창 B에서 `cd "$env:TEMP\wisp-m2pre"`를 실행한다.
4. 창 B에서 대화형 세션을 연다. Claude 행 = `claude`. Antigravity 행 = `agy`.
5. 창 B 세션에 프롬프트 `M2PRE-<행>-<코드> 확인용이다. "확인"이라고만 답해.`를 입력한다.
6. 창 B 화면을 본다. `WISP-M2PRE-<행>-`으로 시작하는 줄이 보이는지 적는다 (예 · 아니오).
7. 창 B 세션에 프롬프트 `직전 턴에 WISP-M2PRE로 시작하는 줄을 받았으면 그 줄을 그대로 적어. 없으면 "없음"이라고만 답해.`를 입력한다. 답이 고유 줄이면 "모델 컨텍스트에 들어감 = 예"로 적는다. 답이 "없음"이면 "아니오(모델 답 기준)"로 적는다.
8. 창 B 세션을 닫는다 (`/exit` 또는 Ctrl+C 2번). 창 B를 닫는다.
9. 창 A에서 `Get-Content "$env:LOCALAPPDATA\wisp\probe\probe.<app>.jsonl" -Tail 3`을 실행한다. 행 번호 · `marker` · `out_bytes`가 있는지 본다 (훅 발동 확인).
10. 창 A에서 `py -3 m0\a\m0a_hooks.py restore <app>`를 실행한다.
11. 창 A에서 `py -3 m0\a\m0a_hooks.py verify <app>`를 실행한다. `diff 0건`이어야 한다. 아니면 멈추고 수동 백업(1절 5단계)으로 되돌린 뒤 총괄에게 알린다.
12. 결과 1줄을 적는다 (6절 양식).

### 행별 규칙
- 행 1: 위 순서. 화면에 보이면 **행 2를 건너뛴다** (결과에 "건너뜀(행 1 보임)").
- 행 2: 행 1이 안 보였을 때만 한다. 안 보이면 Claude는 폴백이다.
- 행 3: 위 순서 (`agy`). 화면에 보이면 **행 4를 건너뛴다**.
- 행 4: 행 3이 안 보였을 때만 한다. 안 보이면 Antigravity는 폴백이다.
- 통과 → 실패 (PLAN 표): 보임 → 훅 알림 사용. 안 보임 → 다음 행 또는 폴백.

## 3. 행 5: 모델 컨텍스트 · 입력 토큰 비교

행 1 ~ 4에서 보인 형식으로 한다. Claude가 보였으면 Claude로 한다. Claude만 transcript에 `usage` 숫자가 있기 때문이다.

### 비교 방법 (결정)
- Claude transcript JSONL(`~/.claude/projects/<폴더>/<세션>.jsonl`)의 assistant 응답 `message.usage`를 읽는다. 하위 에이전트(`isSidechain`) 줄과 assistant가 아닌 줄은 읽지 않는다.
- 비교 값 = `input_tokens + cache_creation_input_tokens + cache_read_input_tokens` (합계). `input_tokens`만 보면 안 된다. 프롬프트 캐시가 대부분을 `cache_*` 칸으로 옮기기 때문이다.
- 세션 4개를 같은 폴더 · 같은 프롬프트 길이로 이 순서로 연다: 출력 없음(A1) → 짧은 출력(B) → 긴 출력(C) → 출력 없음(A2).
- 잡음 폭 = `|A2 − A1|`. 출력 없는 세션끼리의 차이다.
- 판정: `C − A1`이 잡음 폭보다 뚜렷이 크고 수백 토큰 이상이면 "들어감 = 예"다 (긴 출력은 번호 단어 1,000개라 수천 토큰 안팎이 예상값). `C − A1`이 잡음 폭 안이면 "아니오"다. `B − A1`은 짧은 문구의 실제 비용으로 결과에 적는다.
- 보조 증거: transcript 안 고유 줄 횟수(`marker`)와 2절 7단계의 모델 답.
- 도구: `m0/a/m2pre_tokens.py`. 태그가 든 transcript를 찾아 숫자만 출력한다 (`file` 앞 8자 · 태그 횟수 · marker 횟수 · usage). 원문은 출력하지 않는다.
- `file` 값은 세션 구분용이다. 결과 문서에 옮기지 않는다.

### 보인 형식별 mode

| 보인 행 | 5A1 · 5A2 | 5B | 5C |
|---|---|---|---|
| 행 1 (평문) | `none` | `plain` | `long` |
| 행 2만 (JSON) | `none` | `json` | `json-long` |

B와 C는 형식이 같고 길이만 달라야 한다.

### 순서 (Claude)
1. 창 A에서 `py -3 m0\a\m0a_hooks.py install-row 5 none`을 실행한다.
2. 2절 2 ~ 4단계로 `claude`를 연다. 프롬프트 `M2PRE-5A1-<코드> 확인용이다. "확인"이라고만 답해.`를 입력한다. 세션과 창 B를 닫는다.
3. 창 A에서 `restore claude` → `verify claude`를 실행한다 (`diff 0건`).
4. 1 ~ 3단계를 위 표의 5B mode · 태그 `M2PRE-5B0-<코드>`로 되풀이한다 (태그 길이를 같게 하려고 `0`을 붙인다).
5. 1 ~ 3단계를 위 표의 5C mode · 태그 `M2PRE-5C0-<코드>`로 되풀이한다.
6. 1 ~ 3단계를 `none` · 태그 `M2PRE-5A2-<코드>`로 되풀이한다.
7. 창 A에서 `Get-Content "$env:LOCALAPPDATA\wisp\probe\probe.claude.jsonl" -Tail 6`을 실행한다. `row`가 `5`인 줄 중 `mode`가 5B mode인 줄의 `marker`를 B 값으로, 5C mode인 줄의 `marker`를 C 값으로 적는다.
8. 창 A에서 `py -3 m0\a\m2pre_tokens.py M2PRE-5A1-<코드>`를 실행한다. `usage.total`을 적는다.
9. 창 A에서 `py -3 m0\a\m2pre_tokens.py M2PRE-5B0-<코드> --marker <B의 marker>`를 실행한다.
10. 창 A에서 `py -3 m0\a\m2pre_tokens.py M2PRE-5C0-<코드> --marker <C의 marker>`를 실행한다.
11. 창 A에서 `py -3 m0\a\m2pre_tokens.py M2PRE-5A2-<코드>`를 실행한다.
12. 결과에 A1 · B · C · A2 합계, 잡음 폭, `C − A1`, `B − A1`, `out_bytes`, marker 횟수를 적는다.

### Claude가 안 보이고 Antigravity만 보였을 때
- `install-row 5 <mode> antigravity`로 A1 · B · C · A2를 같은 순서로 한다 (`agy`). mode는 위 표에서 행 4 = 평문 줄, 행 3 = JSON 줄을 쓴다.
- Antigravity transcript의 토큰 칸 형식은 확인하지 못했다. 그래서 토큰 숫자 비교는 "미확인"으로 적는다.
- 대안: 2절 7단계의 모델 답을 판정에 쓴다. 보조로 `py -3 m0\a\m2pre_tokens.py M2PRE-5C0-<코드> --marker <marker> --root "$HOME\.gemini"`로 marker 횟수를 본다.

### Claude와 Antigravity가 둘 다 보였을 때
- 행 5 토큰 비교는 Claude로만 한다. Antigravity의 "모델 컨텍스트에 들어감"은 행 3 또는 4의 2절 7단계 모델 답으로 적고, 토큰 숫자는 "미확인"으로 적는다.

### 둘 다 안 보였을 때
- 행 5를 하지 않는다. 결과에 "건너뜀(보인 형식 없음, 폴백)"으로 적는다.

### 통과 → 실패 (PLAN 표)
- 안 씀 → 문구 그대로. 씀 → 문구를 더 줄이고 빈도를 낮춘다. 측정값을 M3 결과에 남긴다.

## 4. 행 6 (선택): Claude `SessionStart`

1. 창 A에서 `py -3 m0\a\m0a_hooks.py install-row 6`을 실행한다.
2. Orca 밖에서 새 PowerShell 창 B를 연다.
3. 창 B에서 `cd "$env:TEMP\wisp-m2pre"`를 실행한다.
4. 창 B에서 `claude`를 연다. 아무것도 입력하지 않는다.
5. 창 B 화면을 본다. `WISP-M2PRE-6-`으로 시작하는 줄이 보이는지 적는다 (화면에 보임).
6. 창 A에서 `Get-Content "$env:LOCALAPPDATA\wisp\probe\probe.claude.jsonl" -Tail 3`을 실행한다. `event`가 `SessionStart`이고 `row`가 `6`인 줄이 있으면 "훅 발동 = 예"다.
7. 창 B 세션에 프롬프트 `M2PRE-6-<코드> 세션 시작 때 WISP-M2PRE로 시작하는 줄을 받았으면 그 줄을 그대로 적어. 없으면 "없음"이라고만 답해.`를 입력한다. 답으로 "모델 컨텍스트에 들어감"을 적는다.
8. 창 B 세션과 창 B를 닫는다.
9. 창 A에서 `restore claude` → `verify claude`를 실행한다 (`diff 0건`).
10. 결과 1줄을 적는다.
- 통과 → 실패 (PLAN 표): 발동 → 알림 설계 2항 표에 추가. 안 되면 `UserPromptSubmit` · `PreInvocation` 유지.

## 5. 끝내기

1. 창 A에서 원 파일을 수동 백업과 비교한다. "원래 없음"이었던 파일은 지금도 없어야 한다:
   `foreach ($f in $files) { if (Test-Path "$f.wisp-m2pre.bak") { fc.exe /b $f "$f.wisp-m2pre.bak" } else { "원래 없음, 지금 있음: $(Test-Path $f)" } }`
2. `fc.exe`는 "차이점이 없습니다"가 나와야 한다. "원래 없음" 파일은 "지금 있음: False"가 나와야 한다.
3. 창 A에서 기록을 복사한다. M0a 기록을 덮지 않게 이름을 바꾼다: `Get-ChildItem "$env:LOCALAPPDATA\wisp\probe\probe.*.jsonl" | ForEach-Object { Copy-Item $_.FullName "m0\a\out\m2pre.$($_.Name)" }`.
4. 창 A에서 probe 폴더를 지운다: `Remove-Item -Recurse "$env:LOCALAPPDATA\wisp\probe"`.
5. 창 A에서 실측 폴더를 지운다: `Remove-Item -Recurse "$env:TEMP\wisp-m2pre"`.
6. 수동 백업(`*.wisp-m2pre.bak`)과 자동 백업(`*.wisp-m0a.<시각>`)은 결과를 확인할 때까지 남긴다.
7. 결과를 `docs/M2pre_결과.md`에 6절 양식으로 쓴다.

## 6. 결과 파일 `docs/M2pre_결과.md` 양식 (PLAN 그대로)

행마다 1줄. 끝에 에이전트별 결정 1줄(훅 알림 · 폴백)을 쓴다.

| 행 | 실행 시각 | 출력 형식 | 화면에 보임 (예 · 아니오 · 미확인) | 모델 컨텍스트에 들어감 (예 · 아니오 · 미확인) | 원복 `diff` 결과 | 비고 |
|---|---|---|---|---|---|---|

## 7. 이 절차가 다루지 않는 것
- Orca Claude 채팅 (프로필 `settings.json`). M0a에서도 미실행이다. 필요하면 따로 절차를 만든다.
- Codex. PLAN 행 1 ~ 6 표에 없다.
- Antigravity IDE. 행 3 · 4는 `agy` 대화형만 본다. IDE는 같은 `hooks.json`을 읽는다고 추정하지만 확인하지 못했다.
