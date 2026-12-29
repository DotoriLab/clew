## Orca 자동 컴팩트
- `[협업]` 무관. 세션 길이 경고 시 일 단위를 끝내고 `/handoff compact` 후, Claude Code Orca 채팅이면 `orca agent list`로 자기 ID를 확인해 턴 끝에 `orca agent send orca_session_id:<자기 ID> "/compact"`를 직접 실행한다(그 밖은 `HANDOFF.md` + 새 세션 안내, 연속 압축 금지).

## Orca 협업
- 첫 입력이 `"[협업]"`으로 시작한 세션만 총괄 세션이다(단어 "협업" 단독 · 대화 중간 표식 제외). 총괄 운영 · 워커 송신 · 모델 확인 · 종료 절차는 `maestro` 스킬을 읽고 따른다. 표식이 없어도 위임 전 `maestro` 읽기는 적용한다.
