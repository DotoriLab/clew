## 고속 셸 (clew-sh MCP)
- 셸 · 탐색 · 로그 · 웹 조회는 `clew-sh` MCP(`run` · `run_batch` · `session`)를 우선 쓰고, 독립 명령 2개+는 `run_batch`로 병렬 실행한다. 내장 `rg` · `fd` · `outline` · `slice` · `awk` · `jq` · `fetch`를 우선 쓰며(`python -c` 반복 금지), 파싱 오류·미지원 플래그 시 기본 셸로 폴백한다(비밀 파일 읽기 금지).
