"""PreToolUse 안전 경고 정책(순수 함수 · 0 I/O · stdlib 전용). `token_gate.py`와 단일 프로세스로 실행."""

import json
import os
import re
from pathlib import Path

VALID_MODES = ("warn", "deny", "off")


def resolve_mode(profile_path: Path | None = None) -> str:
    """안전 가드 모드(`warn` 기본 · `deny` 차단 · `off` 끔). 환경변수 `CLEW_SAFETY_MODE`가 우선한다."""
    env = os.environ.get("CLEW_SAFETY_MODE", "").strip().lower()
    if env in VALID_MODES:
        return env
    path = profile_path or (Path.home() / ".clew" / "profile" / "profile.json")
    try:
        if path.is_file():
            data = json.loads(path.read_text(encoding="utf-8-sig"))
            val = str(data.get("safety_gate_mode", "warn")).strip().lower()
            if val in VALID_MODES:
                return val
    except (OSError, ValueError):
        pass
    return "warn"

_DESTRUCTIVE_RULES: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("강제 Git 리셋(git reset --hard)", re.compile(r"\bgit\s+reset\s+--hard\b", re.I)),
    ("강제 Git 푸시(git push --force/-f)", re.compile(r"\bgit\s+push\b[^\n;&|]*(?:\s--force\b|\s-f\b)", re.I)),
    ("미추적 파일 일괄 삭제(git clean -f)", re.compile(r"\bgit\s+clean\b[^\n;&|]*-[a-z]*f", re.I)),
    (
        "위험 재귀 삭제(rm -rf)",
        re.compile(r"\brm\s+-(?:[a-z]*r[a-z]*f|[a-z]*f[a-z]*r)[a-z]*\s+(?:/(?:\s|$)|~(?:/|\s|$)|\$HOME\b|\.\.?(?:/|\s|$)|\*)", re.I),
    ),
    (
        "PowerShell 강제 재귀 삭제(Remove-Item -Recurse -Force)",
        re.compile(
            r"\b(?:Remove-Item|ri|rm|del)\b[^\n;&|]*(?:-Recurse\b[^\n;&|]*-Force\b|-Force\b[^\n;&|]*-Recurse\b)",
            re.I,
        ),
    ),
)

_SECRET_READ_RE = re.compile(
    r"(?:\b(?:cat|type|head|tail|more|less|bat|Get-Content|gc)\b[^\n;&|]*|\bopen\s*\([^\n;&|]*)"
    r"(?:(?:^|[\s/\\'\"(])\.env(?:\.[a-z0-9_-]+)?(?=$|[\s'\"/)])|\.credentials\.json\b|id_rsa\b|\.pem\b)",
    re.I,
)

# 문서·검색·출력 명령의 문자열 인자는 단일 세그먼트에 한해 오탐하지 않는다.
_SAFE_PREFIX_RE = re.compile(r"^\s*(?:echo|printf|Write-Output|rg|grep|Select-String)\b", re.I)
_CHAIN_SPLIT_RE = re.compile(r"(?:&&|\|\||[;|\n])")


def warn_command(command: str) -> str | None:
    """파괴적 셸 명령이나 비밀 파일 직접 읽기를 탐지하면 1줄 경고 문구를, 안전하면 None을 돌려준다."""
    if not command or len(command) > 16_384:
        return None
    for raw_seg in _CHAIN_SPLIT_RE.split(command):
        seg = raw_seg.strip()
        if not seg or _SAFE_PREFIX_RE.match(seg):
            continue
        for label, pattern in _DESTRUCTIVE_RULES:
            if pattern.search(seg):
                return f"안전 경고(초기 경고 모드): {label} 감지 — 실행 전 사용자 명시 승인을 확인한다."
        if _SECRET_READ_RE.search(seg):
            return "안전 경고(초기 경고 모드): 비밀 파일(.env/키/자격증명) 직접 읽기 감지 — 비밀값 노출을 금지한다."
    return None
