---
name: evolve
description: Create clew rule evolution proposals ONLY when the user explicitly enters /evolve; never invoke otherwise.
disable-model-invocation: true
---
<!-- clew-skill -->
1. 셸에서 `clew evolve --prepare --agent claude`를 실행한다. `clew`를 찾지 못하면 Windows는 `%USERPROFILE%/.clew/bin/clew.exe`, macOS · Linux는 `~/.clew/bin/clew`로 실행한다.
2. 출력된 지시를 그대로 따른다. 명령이 실패하면 출력과 "`clew doctor`를 실행한다"를 사용자에게 보이고 끝낸다.

# 사용자 개인 메모
