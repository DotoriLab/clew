"""Orca 3대 에이전트 공통 세션 제목 통일 포매터: `[<프로젝트>] <역할> <YY-MM-DD>` (<=44자). 순수 stdlib."""

import re
from datetime import datetime
from pathlib import Path

MAX_LEN = 44
_TAG_CLEAN = re.compile(r"[^A-Za-z0-9가-힣_-]+")


def normalize_tag(raw: str) -> str:
    cleaned = _TAG_CLEAN.sub("-", raw.strip()).strip("-")
    return (cleaned or "work")[:14]


def detect_project_tag(cwd: Path | None = None) -> str:
    cur = (cwd or Path.cwd()).resolve()
    for parent in (cur, *cur.parents):
        if (parent / ".git").exists():
            return normalize_tag(parent.name)
    return normalize_tag(cur.name)


def build_title(role: str, *, project: str | None = None, date_str: str | None = None, cwd: Path | None = None) -> str:
    """`[<태그>] <역할> <YY-MM-DD>` 형식으로 44자 이내 통일 제목을 만든다."""
    tag = normalize_tag(project) if project else detect_project_tag(cwd)
    day = date_str or datetime.now().strftime("%y-%m-%d")
    role_clean = " ".join(role.strip().split())
    if not role_clean:
        raise ValueError("역할 문구가 비어 있다")
    prefix = f"[{tag}] "
    suffix = f" {day}"
    budget = max(4, MAX_LEN - len(prefix) - len(suffix))
    if len(role_clean) > budget:
        role_clean = role_clean[: budget - 1].rstrip() + "…"
    return f"{prefix}{role_clean}{suffix}"
