"""시험 공통: 임시 HOME 격리. 실제 HOME · 에이전트 설정 · %LOCALAPPDATA%에 쓰지 않게 한다."""

import os
import unittest
from pathlib import Path
from unittest import mock


def isolate_home(case: unittest.TestCase, home: Path, local: Path) -> None:
    """환경 변수를 임시 폴더로 바꾼다. 시험이 끝나면 patch.dict가 원래 값을 되살린다."""
    env = mock.patch.dict(os.environ, {
        "HOME": str(home), "USERPROFILE": str(home),
        "XDG_CONFIG_HOME": str(home), "XDG_DATA_HOME": str(local), "LOCALAPPDATA": str(local),
        "APPDATA": str(home / "AppData" / "Roaming"),  # 실제 Orca 프로필을 읽거나 쓰지 않게 한다.
        "CLEW_NO_WINDOW": "1",  # 시험이 진짜 확인 창을 띄우지 않게 한다 (하위 프로세스도 물려받는다).
    })
    env.start()
    case.addCleanup(env.stop)
    # 시험을 돌리는 세션의 값이 남으면 실제 Orca 프로필 · Codex 설정을 읽고 쓴다.
    for name in ("CLAUDE_CONFIG_DIR", "CODEX_HOME"):
        os.environ.pop(name, None)
    assert Path.home() == home, "임시 HOME이 아니면 시험을 멈춘다"
