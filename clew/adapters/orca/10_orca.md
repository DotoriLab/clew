## Orca 자동 컴팩트
- `[협업]` 표식 없이도 적용한다. 세션 길이 경고가 뜨면 `/compact`를 부탁하지 않고, 일 단위를 끝낸 뒤 직접 한다.
  1. `/handoff compact`로 `HANDOFF.compact.md`를 갱신한다.
  2. `orca agent list`로 자기 세션 ID를 확인한다.
  3. 턴의 마지막에 `orca agent send orca_session_id:<자기 ID> "/compact"`를 실행한다.
- Claude Code Orca 채팅에서 검증했다. 그 밖(Antigravity · Codex · 터미널 등)은 `HANDOFF.md`를 쓰고 새 세션을 안내한다.
- 직전 턴에 압축했거나 이번 턴에 이미 보냈으면 다시 보내지 않는다.

## Orca 협업
- 첫 입력이 `"[협업]"`으로 시작한 세션만 총괄 세션이다(단어 "협업" 단독 · 대화 중간 표식 제외). 총괄 운영 · 워커 송신 · 모델 확인 · 종료 절차는 `maestro` 스킬을 읽고 따른다.
