# token-gate 구현 교차 검토 보고 (neon)

- 검토 대상: `clew/core/token_gate.py`, `clew/core/adapters.py`, `clew/core/hook.py`, `tests/test_token_gate.py`, `tests/test_extras.py`, `docs/토큰_소모_분석/clew_토큰절약_설계.md`
- 실행 시험 방식: `python -` 표준입력 파이프로 `token_gate.main(agent, raw, io.StringIO())` 직접 호출 (홈 설정 파일 미접근, 파일 미수정)
- 발견 요약: 총 **8건** (높음 3건 · 중간 3건 · 낮음 2건)

---

## 발견 목록

### 1. [높음] `worker-start`에서 `--spec`이 400자를 넘거나 `--model`이 두 번 나오면 Fable 차단 우회
- **근거**: `clew/core/token_gate.py:29`, `clew/core/token_gate.py:84`
- **내용**: `_WORKER_MODEL`이 `worker-start\b[\s\S]{0,400}?--model...`로 거리를 400자로 제한해, 실제 오케스트레이션에서 흔한 긴 `--spec` 뒤에 `--model claude-fable-5-2`가 오면 통과한다. 또한 `decide()`가 `search()` 1회만 호출하므로, `--spec` 안에 `--model sonnet`이 먼저 적혀 있거나 한 줄에 `worker-start --model sonnet && worker-start --model fable`을 이어 쓰면 첫 번째 `--model sonnet`만 검사하고 통과한다.
- **고치는 방법**: 400자 거리 제한을 없애고 명령 내 모든 `worker-start` 호출과 `--model` 인자를 `shlex` 토큰 또는 `finditer`로 전부 순회 검사한다.

### 2. [높음] Antigravity · Codex `PreToolUse` 입출력 사양 미검증 및 `adapters.py` matcher와 `_SPAWN_TOOLS` 불일치
- **근거**: `clew/core/adapters.py:38-40, 42`, `clew/core/token_gate.py:18, 42-57, 94-102`, `docs/토큰_소모_분석/clew_토큰절약_설계.md:23-27, 51, 55`
- **내용**: 설계 문서가 Antigravity · Codex의 `PreToolUse` 거부 응답 형식을 "미확인"으로 명시했는데도 구현은 Antigravity에 `{"decision": "deny", "reason": ...}`, Codex에 Claude의 `hookSpecificOutput`을 그대로 출력하며 실제 에이전트 검증 근거가 없다. 코드 내부에서도 `token_gate.py:18`은 `_SPAWN_TOOLS = ("Agent", "Task", "spawn_agent")`를 두었으나 `adapters.py:39` Codex matcher는 `"Agent|Bash"`(`spawn_agent` 누락), `adapters.py:38` Claude matcher는 `"Agent|Bash|PowerShell"`(`Task` 누락)로 어긋나 해당 도구 호출은 훅 자체가 기동되지 않는다.
- **고치는 방법**: Antigravity · Codex의 실제 `PreToolUse` 입력/거부 스키마를 검증해 반영하고, `adapters.py` matcher에 `spawn_agent`(Codex)와 `Task`(Claude) 및 실제 셸 도구 이름을 맞춘다.

### 3. [높음] `_SLEEP` 정규식이 따옴표 · 주석 · heredoc을 구분하지 못해 정상 명령을 대량 오탐 차단
- **근거**: `clew/core/token_gate.py:20-28`
- **내용**: 주석은 "따옴표 안의 글(커밋 메시지 · echo)은 건드리지 않는다"고 적었으나, 실제로는 인용 부호·주석·heredoc을 인식하지 않고 문자열 전역에서 `[;&|\n(]` 또는 `\b(then|do|else)\b` 뒤의 `sleep`/`Start-Sleep`을 찾는다. `git commit -m "fix timeout (sleep 60)"`, 여러 줄 커밋 메시지, `do/then/else`가 들어간 문장, `rg "(sleep 60|sleep 120)"`, `cat << 'EOF' ... sleep 60` 등 실측 18건의 정상 명령이 차단됐다.
- **고치는 방법**: 따옴표 문자열 · `#` 주석 · heredoc 본문을 건너뛰는 경량 셸 토크나이저로 명령 위치 토큰만 검사한다.

### 4. [중간] `_SLEEP` 정규식 우회 다수 (래퍼 명령 · PowerShell `sleep` 별칭/콜론/축약 · GNU 다중 인자 · 누적 sleep)
- **근거**: `clew/core/token_gate.py:22-28`, `clew/core/token_gate.py:65-76`
- **내용**: `bash -lc "sleep 60"`, `timeout 120 sleep 60`, `time/env/nohup/FOO=1 sleep 60`, `/bin/sleep 60`, `{ sleep 60; }`, `` `sleep 60` ``, `! sleep 60`이 모두 통과한다. Windows PowerShell의 `sleep -Seconds 60`(`sleep`은 `Start-Sleep` 별칭), `Start-Sleep -Seconds:60`, `Start-Sleep -Sec 60`, `Start-Sleep -m 40000`, `timeout /t 60`과 GNU `sleep 20 20`, `sleep .5m`, `sleep +60`, `sleep -- 60`, `sleep infinity`, `sleep 1e2`, 그리고 단일 명령 내 연속 대기 `sleep 20 && sleep 20`(합계 40초, 현재는 `max`만 계산)도 통과한다.
- **고치는 방법**: 명령 접두 경로 · 래퍼(`timeout`/`env`/`time`/`{`) · PowerShell 별칭/콜론/축약 옵션 · `infinity` 및 단일 명령 내 누적 sleep 초 합산을 지원한다.

### 5. [중간] `_WORKER_MODEL` 오탐 (커밋 메시지 · `echo` · `grep` · `--spec` 내 텍스트 · 모델 부분문자열)
- **근거**: `clew/core/token_gate.py:29, 60-62, 84`
- **내용**: `_WORKER_MODEL`이 명령 위치나 따옴표를 보지 않아 `git commit -m "test worker-start --model fable"`, `echo "orca orchestration worker-start --model fable"`, `grep "worker-start --model fable" tests/test_token_gate.py`가 모두 차단된다. `worker-start --spec 'avoid --model fable' --model sonnet`처럼 지시문 안에 `--model fable`이 있어도 실제 모델이 `sonnet`인데 차단되며, `_denied_model`이 단순 부분문자열(`name in lowered`) 비교라 `affable-1` 같은 무관한 이름도 차단한다.
- **고치는 방법**: 셸 토큰 분리로 실제 `worker-start` 호출의 `--model` 플래그 값만 추출하고, 거부 모델은 구분자 경계(`(^|[-_./:])fable($|[-_./:])`)로 판정한다.

### 6. [중간] `Start-Sleep -Milliseconds` 초대형 숫자 입력 시 `main()`에서 처리되지 않은 `OverflowError` / `ValueError` 발생
- **근거**: `clew/core/token_gate.py:74`, `clew/core/token_gate.py:107-112`
- **내용**: `decide(call)`이 `main()`의 `try ... except` 바깥에 있고 74줄이 `int(match["ms"]) / 1000`을 수행해, 자릿수가 312자리 이상이면 `OverflowError`, 4301자리 이상이면 `ValueError`로 `token_gate.main()`이 예외 종료한다(`float(...)`를 쓰는 `sleep`/`Start-Sleep -Seconds`는 `inf`로 안전함).
- **고치는 방법**: `int(match["ms"]) / 1000`을 `float(match["ms"]) / 1000`으로 바꾸고 `main()`의 `decide` 호출까지 예외 방어로 감싼다.

### 7. [낮음] `_WORKER_MODEL` 대소문자/콜론 미지원 및 Antigravity 배경 실행·하위 에이전트 미반영
- **근거**: `clew/core/token_gate.py:29, 42-48`
- **내용**: `_WORKER_MODEL`에 `re.IGNORECASE`가 없어 `--MODEL fable`, `WORKER-START --model fable`이 통과하고, 문자셋 `[\w./\-]+`에 `:`가 없어 `anthropic:claude-fable-5-2`도 통과한다. 또한 Antigravity `parse()`는 `background=False`로 고정돼 `IsDaemon=True` 같은 배경 실행에도 `sleep`을 막으며, `run_command` 외의 도구(`invoke_subagent`, `swarm`)는 검사하지 않는다.
- **고치는 방법**: `_WORKER_MODEL`에 `re.IGNORECASE`와 `:`를 허용하고, Antigravity의 배경 실행 필드와 하위 에이전트 도구 스키마 확인 후 `parse()`에 반영한다.

### 8. [낮음] 거부 안내 문구가 Claude 전용 · `parse()`의 `command` 도구명 미확인 · UTF-8 BOM 미처리 · 주석 불일치
- **근거**: `clew/core/token_gate.py:49-57, 82, 85, 89`, `clew/core/hook.py:83`, `clew/core/adapters.py:28`
- **내용**: 거부 메시지가 Antigravity/Codex에도 `"sonnet이나 haiku"`, `"run_in_background"`, `"Monitor"` 등 Claude 전용 이름을 안내하며, Antigravity에서는 `background=False` 고정이라 안내된 우회법 자체가 불가능하다. `parse()`는 `model`에만 `_SPAWN_TOOLS`를 확인하고 `command`에는 `tool_name`을 확인하지 않는다. `hook.py:83`은 `utf-8`로 디코딩해 BOM(`\ufeff`)이 붙은 stdin이 `json.loads`에서 실패해 관문을 건너뛰며, `adapters.py:28` 주석("앞 둘은 훅, 뒤 둘은 파일")은 `token-gate-*` 3개 추가 후 갱신되지 않았다.
- **고치는 방법**: 에이전트별 거부 안내 문구를 분리하고, `command`도 셸 도구명일 때만 읽으며, `hook.py:83`은 `utf-8-sig`로 디코딩하고 `adapters.py:28` 주석을 갱신한다.

---

## 1. sleep 정규식 검토 (실행 결과)

모든 표는 `token_gate.main("claude", json.dumps({"tool_name": "Bash", "tool_input": {"command": cmd}}), io.StringIO())` 실행 결과다.

### 1-1. 기본 · 경계 동작 확인 (23건)

| 입력 | 기대 | 실제 |
|---|---|---|
| `sleep 5` | 통과 | 통과 |
| `sleep 0.5` | 통과 | 통과 |
| `sleep 29.9` | 통과 | 통과 |
| `sleep 30` | 거부 | 거부 (30초) |
| `sleep 0.5m` | 거부 | 거부 (30초) |
| `sleep 1m` | 거부 | 거부 (60초) |
| `sleep 1h` | 거부 | 거부 (3600초) |
| `sleep 1d` | 거부 | 거부 (86400초) |
| `Start-Sleep 45` | 거부 | 거부 (45초) |
| `Start-Sleep -s 30` | 거부 | 거부 (30초) |
| `Start-Sleep -Milliseconds 29999` | 통과 | 통과 |
| `Start-Sleep -Milliseconds 30000` | 거부 | 거부 (30초) |
| `Start-Sleep -Milliseconds 40000` | 거부 | 거부 (40초) |
| `Start-Sleep -ms 40000` | 거부 | 거부 (40초) |
| `echo a; sleep 60` | 거부 | 거부 (60초) |
| `echo a \| sleep 60` | 거부 | 거부 (60초) |
| `echo a\nsleep 60` | 거부 | 거부 (60초) |
| `if true; then sleep 60; fi` | 거부 | 거부 (60초) |
| `if false; then echo a; else sleep 60; fi` | 거부 | 거부 (60초) |
| `(sleep 60)` | 거부 | 거부 (60초) |
| `sleep 5 && sleep 60` | 거부 | 거부 (60초) |
| `sleep 60 && sleep 5` | 거부 | 거부 (60초) |
| `sleep $N` | 통과 (정적 분석 한계) | 통과 |

### 1-2. 우회 사례: 거부해야 하는데 통과 (28건 시도, 28건 통과)

| 입력 | 기대 | 실제 | 비고 |
|---|---|---|---|
| `bash -lc "sleep 60"` | 거부 | 통과 | 코드 주석에 명시된 단축 구현 |
| `sh -c 'sleep 60'` | 거부 | 통과 | 따옴표로 감싼 셸 명령 |
| `pwsh -Command "Start-Sleep 45"` | 거부 | 통과 | PowerShell 감싼 명령 |
| `timeout 120 sleep 60` | 거부 | 통과 | 래퍼 명령 뒤 `sleep` |
| `time sleep 60` | 거부 | 통과 | 예약어 `time` 뒤 `sleep` |
| `env sleep 60` | 거부 | 통과 | `env` 래퍼 |
| `FOO=1 sleep 60` | 거부 | 통과 | 환경변수 할당 접두 |
| `nohup sleep 60` | 거부 | 통과 | `nohup` 래퍼 |
| `/bin/sleep 60` | 거부 | 통과 | 절대 경로 호출 |
| `{ sleep 60; }` | 거부 | 통과 | `{`가 구분자 목록에 없음 |
| `` `sleep 60` `` | 거부 | 통과 | 백틱 명령 치환 |
| `! sleep 60` | 거부 | 통과 | 부정 연산자 `!` 뒤 |
| `sleep 20 20` | 거부 | 통과 | GNU `sleep` 다중 인자 합산(40초) |
| `sleep 20 && sleep 20` | 거부 | 통과 | 단일 호출 누적 40초(`max`만 검사) |
| `sleep .5m` | 거부 | 통과 | 앞자리 0 없는 소수(30초) |
| `sleep +60` | 거부 | 통과 | GNU `sleep` 양수 부호 |
| `sleep -- 60` | 거부 | 통과 | `--` 옵션 종결자 |
| `sleep infinity` | 거부 | 통과 | GNU `sleep` 무한 대기 |
| `sleep 1e2` | 거부 | 통과 | 지수 표기(100초) |
| `sleep -Seconds 60` | 거부 | 통과 | PowerShell `sleep` 별칭 + 옵션 |
| `sleep -Milliseconds 40000` | 거부 | 통과 | PowerShell `sleep` 별칭 + `-Milliseconds` |
| `Start-Sleep -Seconds:60` | 거부 | 통과 | PowerShell 콜론 구문 |
| `Start-Sleep -Sec 60` | 거부 | 통과 | PowerShell 파라미터 축약 |
| `Start-Sleep -m 40000` | 거부 | 통과 | PowerShell `-Milliseconds` 축약 |
| `Start-Sleep -Milliseconds:40000` | 거부 | 통과 | PowerShell 콜론 구문 |
| `timeout /t 60` | 거부 | 통과 | Windows `timeout.exe` |
| `[Threading.Thread]::Sleep(60000)` | 거부 | 통과 | PowerShell .NET 호출 |
| `python -c "import time; time.sleep(60)"` | 거부 | 통과 | 언어 런타임 경유 |

### 1-3. 오탐 사례: 통과해야 하는데 거부 (21건 시도, 18건 오탐 차단)

| 입력 | 기대 | 실제 | 오탐 원인 |
|---|---|---|---|
| `echo sleep 60` | 통과 | 통과 | 정상 통과 |
| `grep "sleep 60" f` | 통과 | 통과 | 정상 통과 |
| `git commit -m "sleep 60"` | 통과 | 통과 | 정상 통과 |
| `git commit -m "fix timeout (sleep 60)"` | 통과 | **거부 (60초)** | 따옴표 안 `(` 뒤 `sleep 60` |
| `git commit -m "fix bug\nsleep 60 removed"` | 통과 | **거부 (60초)** | 따옴표 안 줄바꿈 뒤 `sleep 60` |
| `git commit -m "do sleep 60 check in test"` | 통과 | **거부 (60초)** | 따옴표 안 영단어 `do` 뒤 |
| `echo "if slow then sleep 60 is rejected"` | 통과 | **거부 (60초)** | 따옴표 안 영단어 `then` 뒤 |
| `echo "or else sleep 60 fails"` | 통과 | **거부 (60초)** | 따옴표 안 영단어 `else` 뒤 |
| `echo "foo; sleep 60"` | 통과 | **거부 (60초)** | 따옴표 안 `;` 뒤 |
| `echo "foo && sleep 60"` | 통과 | **거부 (60초)** | 따옴표 안 `&` 뒤 |
| `echo "(sleep 60)"` | 통과 | **거부 (60초)** | 따옴표 안 `(` 뒤 |
| `grep -rn "foo \| sleep 60" tests/` | 통과 | **거부 (60초)** | 따옴표 안 `\|` 뒤 |
| `rg "(sleep 60\|sleep 120)" src/` | 통과 | **거부 (120초)** | 정규식 패턴 안 `(` / `\|` 뒤 |
| `git commit -m "fix (Start-Sleep 60)"` | 통과 | **거부 (60초)** | 따옴표 안 `(` 뒤 `Start-Sleep` |
| `git commit -m "Docs:\nSleep 30s policy documented"` | 통과 | **거부 (30초)** | `re.IGNORECASE` + 줄바꿈 뒤 `Sleep 30s` |
| `cat << 'EOF' > notes.md\nsleep 60\nEOF` | 통과 | **거부 (60초)** | heredoc 본문 줄 시작 |
| `cat << 'EOF' > test.ps1\nStart-Sleep 45\nEOF` | 통과 | **거부 (45초)** | heredoc 본문 줄 시작 |
| `echo ok # (sleep 60)` | 통과 | **거부 (60초)** | 셸 주석 안 `(` 뒤 |
| `echo ok #; sleep 60` | 통과 | **거부 (60초)** | 셸 주석 안 `;` 뒤 |
| `# do sleep 60 later\necho ok` | 통과 | **거부 (60초)** | 셸 주석 안 `do` 뒤 |
| `python -c "assert decide('a; sleep 60')"` | 통과 | **거부 (60초)** | 테스트 코드 문자열 안 `;` 뒤 |

---

## 2. 모델 판정 검토 (실행 결과)

### 2-1. `worker-start` 명령 변형 및 우회 (16건)

| 에이전트 | 입력 명령 | 기대 | 실제 | 비고 |
|---|---|---|---|---|
| claude | `orca orchestration worker-start --model claude-fable-5-2` | 거부 | 거부 | 정상 차단 |
| claude | `orca orchestration worker-start --model=fable` | 거부 | 거부 | 정상 차단 |
| claude | `orca orchestration worker-start --model "fable"` | 거부 | 거부 | 정상 차단 |
| claude | `orca orchestration worker-start --model 'FABLE'` | 거부 | 거부 | 대소문자 정상 차단 |
| claude | `orca orchestration worker-start --model=CLAUDE-FABLE-5-2` | 거부 | 거부 | 정상 차단 |
| claude | `orca orchestration worker-start --model='Claude-Fable-5-2'` | 거부 | 거부 | 정상 차단 |
| antigravity | `orca orchestration worker-start --model=claude-fable-5-2` | 거부 | 거부 | `run_command` 정상 차단 |
| claude | `orca orchestration worker-start --spec '<410자>' --model claude-fable-5-2` | 거부 | **통과** | **우회**: 400자 상한 초과 |
| claude | `orca orchestration worker-start --spec 'do not use --model sonnet' --model claude-fable-5-2` | 거부 | **통과** | **우회**: 앞 `--model` 1회만 검사 |
| claude | `orca orchestration worker-start --model sonnet && orca orchestration worker-start --model fable` | 거부 | **통과** | **우회**: `search()`가 첫 매칭만 검사 |
| claude | `orca orchestration worker-start --MODEL claude-fable-5-2` | 거부 | **통과** | **우회**: `re.IGNORECASE` 없음 |
| claude | `orca orchestration WORKER-START --model claude-fable-5-2` | 거부 | **통과** | **우회**: `re.IGNORECASE` 없음 |
| claude | `orca orchestration worker-start --model "cl""aude-fable"` | 거부 | **통과** | **우회**: 셸 인용 분할 |
| claude | `orca orchestration worker-start --model anthropic:claude-fable-5-2` | 거부 | **통과** | **우회**: 문자셋에 `:` 누락 |
| claude | `MODEL=claude-fable-5-2; orca orchestration worker-start --model $MODEL` | 거부 | 통과 | 정적 분석 한계 |
| claude | `claude --model claude-fable-5-2` | 참고 | 통과 | `worker-start` 외 직접 CLI 실행 |

### 2-2. `fable` 문자열 오탐 확인 (12건)

| 에이전트 | 입력 | 기대 | 실제 | 비고 |
|---|---|---|---|---|
| claude | `Bash`: `cat fable.txt` | 통과 | 통과 | 정상 통과 |
| claude | `Bash`: `ls -la fable.txt` | 통과 | 통과 | 정상 통과 |
| claude | `Bash`: `orca orchestration worker-start --spec 'read fable.txt' --model sonnet` | 통과 | 통과 | 정상 통과 |
| claude | `Bash`: `orca orchestration worker-start --spec 'read fable.txt'` | 통과 | 통과 | 정상 통과 |
| claude | `Bash`: `git commit -m "test worker-start --model fable"` | 통과 | **거부** | **오탐**: 커밋 메시지 차단 |
| claude | `Bash`: `echo "orca orchestration worker-start --model fable"` | 통과 | **거부** | **오탐**: 출력 문자열 차단 |
| claude | `Bash`: `grep "worker-start --model fable" tests/test_token_gate.py` | 통과 | **거부** | **오탐**: 코드 검색 차단 |
| claude | `Bash`: `orca orchestration worker-start --spec 'avoid --model fable' --model sonnet` | 통과 | **거부** | **오탐**: `--spec` 내 문구에 걸림 |
| claude | `Bash`: `orca orchestration worker-start --model affable-1` | 통과 | **거부** | **오탐**: 부분문자열 `"fable" in "affable-1"` |
| claude | `Agent`: `{"prompt": "read fable.txt"}` | 통과 | 통과 | 정상 통과 |
| claude | `Read`: `{"file_path": "fable.txt"}` | 통과 | 통과 | 정상 통과 |
| claude | `Write`: `{"file_path": "fable.txt", "model": "fable"}` | 통과 | 통과 | `_SPAWN_TOOLS` 외 도구 무시 |

### 2-3. 에이전트 생성 도구 호출 (`Agent` / `Task` / `spawn_agent` / Antigravity) (10건)

| 에이전트 | 입력 (`tool_name` / `toolCall`) | 기대 | 실제 (`token_gate.main`) | 설치 시 훅 도달 여부 (`adapters.py`) |
|---|---|---|---|---|
| claude | `Agent`, `model="claude-fable-5-2"` | 거부 | 거부 | 도달 (`Agent\|Bash\|PowerShell`) |
| claude | `Agent`, `model="FABLE"` | 거부 | 거부 | 도달 |
| claude | `Task`, `model="fable"` | 거부 | 거부 | **미도달**: Claude matcher에 `Task` 누락 |
| codex | `spawn_agent`, `model="claude-fable-5-2"` | 거부 | 거부 | **미도달**: Codex matcher `"Agent\|Bash"`에 `spawn_agent` 누락 |
| codex | `Agent`, `model="fable"` | 거부 | 거부 | 도달 (단, Codex 실제 도구명 미확인) |
| antigravity | `invoke_subagent`, `Model="fable"` | 참고 | 통과 | 미도달 (`run_command`만 등록) |
| antigravity | `swarm`, `action="add", model="fable"` | 참고 | 통과 | 미도달 (`run_command`만 등록) |
| claude | `Agent`, `model="sonnet"` | 통과 | 통과 | 도달 |
| claude | `Agent`, `model=""` | 통과 | 통과 | 도달 |
| claude | `Agent`, `model="affable"` | 통과 | **거부** | **오탐**: 부분문자열 비교 |

---

## 3. 에이전트별 입출력 형식 검토

실제 `token_gate.main()` 출력 확인값:
- **Claude / Codex**: `{"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "..."}}`
- **Antigravity**: `{"decision": "deny", "reason": "..."}`

에이전트별 사양 적합성 판단 (읽은 파일과 설계 문서 근거 기준):

| 에이전트 | 입력 스키마 적합성 | 출력 스키마 적합성 | 근거 및 판단 |
|---|---|---|---|
| **Claude** | 확인하지 못함 (설계 문서에 `PreToolUse`·`Agent`·`model`·`worker-start`만 기재, 전체 JSON 스키마 없음) | 확인하지 못함 (`test_extras.py:281`은 `SessionStart`의 `hookSpecificOutput`만 확인, `PreToolUse`의 `permissionDecision: "deny"` 실동작은 설계 문서 51줄 기준 따로 확인 필요) | 코드 내 구조는 일관되나, 읽은 파일 범위만으로 Claude Code 런타임 사양 일치 여부는 최종 확정 불가 |
| **Codex** | **확인하지 못함** (Codex `PreToolUse` 입력 키가 `tool_name`/`tool_input`인지, 도구명이 `Agent`/`Bash`/`spawn_agent`인지 근거 없음) | **확인하지 못함** (`clew_토큰절약_설계.md:26, 55`에 "거부 응답 형식 미확인", `adapters.py:42`도 `"미검증"`) | 미확인 상태에서 Claude 형식(`hookSpecificOutput`)을 가정해 구현됨. 게다가 `adapters.py:39` matcher(`"Agent\|Bash"`)와 `token_gate.py:18`(`spawn_agent`)이 코드 내부에서 불일치 |
| **Antigravity** | **확인하지 못함** (`toolCall.name == "run_command"` / `toolCall.args.CommandLine` 스키마가 설계 문서에 없음) | **확인하지 못함** (`clew_토큰절약_설계.md:26, 55`에 "거부 응답 형식 미확인") | 미확인 상태에서 `{"decision": "deny", "reason": ...}`을 구현. 거부 사유 문구에 Claude 전용 `run_in_background`·`Monitor`가 노출되는 문제도 있음 |

추가로 설계 문서(`clew_토큰절약_설계.md:43`)는 정책값을 설정 파일에 두기로 했으나, 현재 `token_gate.py:13-15`는 상수(`DENY_MODELS`, `SLEEP_DENY_SECONDS`)로 고정돼 있다(코드 주석 `# shortcut:`으로 기록됨).

---

## 4. 실패 안전 검토

실행 시험 결과(25건):
- **안전하게 통과(무출력 · 무예외)**: 빈 문자열 `""`, 공백 `"   "`, 깨진 JSON `"{not json"`, 비딕셔너리 JSON(`[]`, `null`, `123`, `"hello"`), 중첩 5000단 `"[" * 5000`, 빈 객체 `{}`, 필드 누락(`tool_input` 없음, `toolCall` 없음, `args` 없음), 잘못된 타입(`command: 123`, `model: ["fable"]`, `tool_input: None`, `args: None`, `CommandLine: 123`).
- **예외 발생 확인 (결함 #6)**:
  - `Start-Sleep -Milliseconds 1<0×312개>` → `OverflowError: integer division result too large for a float`
  - `Start-Sleep -Milliseconds 1<0×4301개>` → `ValueError: Exceeds the limit (4300 digits) for integer string conversion`
  - `sleep 9<9×399개>`와 `Start-Sleep 9<9×399개>`는 `float()`가 `inf`를 반환해 예외 없이 `"inf초 sleep은 막는다"`로 거부한다.
- **기타 실패 안전 관찰**:
  - `hook.py:80-82`: stdin이 5초(`EXTRA_STDIN_SECONDS`) 안에 안 오거나 1 MiB(`MAX_STDIN`)를 넘으면 무출력 종료(도구 호출 미차단).
  - `hook.py:83`: `data.decode("utf-8", "replace")`로 잘못된 바이트는 예외 없이 치환되나, UTF-8 BOM(`\ufeff{...}`)이 붙은 입력은 `json.loads`가 실패해 조용히 통과한다(실측 확인).
  - `run_in_background`: `"true"`(문자열)는 `is True`가 `False`라 거부됨(불리언 `True`만 통과).
  - **정상 명령 차단 경로**: 위 1-3(18건)과 2-2(5건)에서 확인했듯, 따옴표·주석·heredoc 내부의 `sleep`/`worker-start --model` 문자열이 들어간 정상 `git commit`, `echo`, `grep`, `rg`, `cat << 'EOF'` 명령이 차단된다.

---

## 5. 설치 경로 검토 (`adapters.py` · `hook.py`)

- **에이전트별 단독 켜기/끄기**:
  - `adapters.py:29-30, 38-40`이 `token-gate-claude`, `token-gate-codex`, `token-gate-antigravity`를 별도 `ExtraHook`으로 분리했다.
  - `hook.py:55, 70-72, 78, 114`는 `argv[1] == "token_gate"`이고 `argv[0] in paths.AGENTS`일 때 `_extra_name(agent, kind)` → `f"token-gate-{agent}"`이 `profile.json`의 `extras`에 있는지 매번 읽어 확인한다. 따라서 에이전트 하나만 켜면 다른 에이전트 훅은 stdin도 읽지 않고 즉시 종료한다. `--without`으로 끄면 열린 세션에도 즉시 반영된다.
  - `tests/test_token_gate.py:110-120`(`test_each_agent_toggles_independently`)과 `139-145`(`test_denies_only_for_the_enabled_agent`)가 이 경로를 검증한다.
- **에이전트 미설치 시 건너뛰기**:
  - `tests/test_token_gate.py:122-125`에서 `.codex`가 없을 때 `clew init --with token-gate-codex`가 `"건너뜀"`을 출력하고 `.codex` 폴더를 만들지 않음을 확인하는 테스트가 존재한다.
  - 다만 실제 설치·건너뛰기 구현 본체(`clew/commands/init.py`, `clew/core/install.py`, `clew/core/doctor.py`, `clew/core/paths.py`)는 지시서 읽기 범위 밖이라 코드를 직접 확인하지 못했다.
- **설치 표 관련 누락/불일치**:
  - `adapters.py:38-39`의 matcher가 `Task`(Claude)와 `spawn_agent`(Codex)를 빠뜨려 `token_gate.py:18`과 어긋난다(발견 #2).
  - `adapters.py:28` 주석이 예전 상태("앞 둘은 훅, 뒤 둘은 파일")로 남아 있다(발견 #8).
  - `adapters.py:33` `DEFAULT_EXTRAS = ("codex-rules",)`이므로 `token-gate-*`는 명시적으로 `--with`를 줄 때만 켜진다(설계 의도에 부합).

---

## 6. `tests/test_token_gate.py` 시험 빈틈 (제안 7건)

1. **`worker-start` 긴 `--spec`(>400자) 및 복수 `--model` / 복수 `worker-start`**: 현재 테스트(`test_worker_start_model_flag`)는 짧은 단일 명령만 검증해 400자 초과 우회와 `--model sonnet && worker-start --model fable` 우회를 놓친다.
2. **인용문·주석·heredoc 안의 구분자/키워드 오탐 회귀 테스트**: `test_text_that_only_mentions_sleep_passes`에 `git commit -m "fix (sleep 60)"`, `echo "a; sleep 60"`, `git commit -m "do sleep 60"`, `cat << 'EOF'\nsleep 60\nEOF`, `git commit -m "worker-start --model fable"`을 추가해야 한다.
3. **`sleep` 경계값과 복수 `sleep` 순서**: `sleep 29.9` / `sleep 0.5m` / `Start-Sleep 30` / `Start-Sleep -Milliseconds 29999` / `30000` / `sleep 60 && sleep 5`(최댓값 유지 확인) / `sleep 20 && sleep 20`(누적 정책 확인)이 빠져 있다.
4. **초대형 `-Milliseconds` 숫자 입력 실패 안전 테스트**: `Start-Sleep -Milliseconds <315자리>`와 `<4305자리>`를 `test_bad_input_never_blocks_or_raises`에 넣어 `OverflowError`/`ValueError` 회귀를 막아야 한다.
5. **`Task` · `spawn_agent` 도구 및 `adapters.py` matcher 정합성 테스트**: 현재 `ModelGate`는 `Agent`만 시험하고 `Task`, `spawn_agent`는 전혀 시험하지 않아 `adapters.py` matcher 누락을 놓쳤다. `AdapterTableTest`에서 `_SPAWN_TOOLS`가 해당 에이전트 matcher에 포함되는지 대조할 수 있다.
6. **잘못된 필드 타입 입력 테스트**: `{"tool_name": "Bash", "tool_input": {"command": 123}}`, `{"tool_name": "Agent", "tool_input": {"model": ["fable"]}}`, `{"toolCall": {"name": "run_command", "args": None}}`, `{"toolCall": {"name": "run_command", "args": {"CommandLine": 123}}}`가 빠져 있다.
7. **설치·제거·중복·Codex 서브프로세스 검증**: `Install`에 Antigravity 미설치 시 건너뛰기, `"token-gate"` 마커가 있는 사용자 훅 중복 건너뛰기, `uninstall` 시 3개 에이전트 `PreToolUse` 제거가 빠져 있고, `Subprocess`에도 `token-gate-codex`가 켜졌을 때의 거부 출력 검증이 빠져 있다.

---

## 요약 칸

### 확인한 것
- `clew/core/token_gate.py`, `clew/core/adapters.py`, `clew/core/hook.py`, `tests/test_token_gate.py`, `tests/test_extras.py`, `docs/토큰_소모_분석/clew_토큰절약_설계.md` 전체를 읽었다.
- `token_gate.main(agent, raw, io.StringIO())`를 직접 호출해 sleep(72건), 모델 판정(38건), 에이전트별 거부 JSON 출력(3건), 실패 안전(28건)을 실측했다.
- 총 8건(높음 3 · 중간 3 · 낮음 2)의 결함·우회·오탐·불일치를 확인하고 `파일:줄` 근거와 1줄 수정안을 기록했다.

### 확인하지 못한 것
- Claude · Codex · Antigravity 실제 런타임에서 `PreToolUse` 입력 JSON 스키마와 거부 JSON(`hookSpecificOutput`, `decision: deny`)이 실제로 도구 호출을 차단하는지 여부(설계 문서에도 Antigravity · Codex는 미확인으로 표기됨).
- 읽기 제한 범위 밖 파일(`clew/commands/init.py`, `clew/core/install.py`, `clew/core/doctor.py`, `clew/core/paths.py`, `clew-hook.py`)의 실제 구현 세부 동작(미설치 에이전트 건너뛰기 구현체, `doctor` 출력, `clew-hook.py` 예외 삼킴 등).
- `unittest` 스위트 실행 여부(임시 HOME/서브프로세스 실행은 지시서의 `main(agent, raw, out)` 파이프 시험 제한을 지켜 생략함).

### 바꾼 파일
- `docs/토큰_소모_분석/보고/neon.md` (신규 작성 1건; 기존 코드 · 테스트 · 설정 파일 수정 없음)

### 막힌 점
- 없음. 지시서 범위 내에서 모든 검토와 실측 시험을 완료했다.
