"""온디맨드 스킬 마크다운 섹션 슬라이서: 통째 로드 대신 목차(--toc)와 필요한 절(--section)만 꺼낸다."""

import re
from dataclasses import dataclass
from pathlib import Path

from clew.core import cost
from clew.core.paths import skills_pool_dir

_HEADING = re.compile(r"^(#{1,3})\s+(.+?)\s*$")


@dataclass(frozen=True)
class Section:
    level: int
    title: str
    start_line: int
    end_line: int
    body: str
    tokens: int


def parse_sections(text: str) -> list[Section]:
    lines = text.splitlines()
    anchors: list[tuple[int, int, str]] = []
    in_fence = False
    for idx, line in enumerate(lines):
        stripped = line.lstrip()
        if stripped.startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        match = _HEADING.match(line)
        if match:
            anchors.append((idx, len(match.group(1)), match.group(2)))
    if not anchors:
        body = text.strip()
        return [Section(1, "(전체)", 1, max(1, len(lines)), body, cost.estimate_tokens(body))] if body else []

    sections: list[Section] = []
    for pos, (start, level, title) in enumerate(anchors):
        end = len(lines)
        for next_start, next_level, _ in anchors[pos + 1 :]:
            if next_level <= level:
                end = next_start
                break
        body = "\n".join(lines[start:end]).rstrip()
        sections.append(
            Section(
                level=level,
                title=title,
                start_line=start + 1,
                end_line=end,
                body=body,
                tokens=cost.estimate_tokens(body),
            )
        )
    return sections


def resolve_skill_file(name: str, pool: Path | None = None) -> Path:
    if not name or "/" in name or "\\" in name or ".." in name:
        raise ValueError(f"잘못된 스킬 이름: {name}")
    root = pool if pool is not None else skills_pool_dir()
    candidate = root / name / "SKILL.md"
    if candidate.is_file():
        return candidate
    raise FileNotFoundError(f"공용 풀에서 스킬을 찾지 못했다: {name} ({candidate})")


def format_toc(name: str, text: str) -> str:
    sections = parse_sections(text)
    total = cost.estimate_tokens(text)
    out = [f"{name}/SKILL.md (전체 약 {total} tok · 섹션 {len(sections)}개)"]
    for sec in sections:
        indent = "  " * (sec.level - 1)
        out.append(f"{indent}- L{sec.start_line}-L{sec.end_line} (~{sec.tokens} tok) {sec.title}")
    return "\n".join(out)


def extract_sections(text: str, query: str) -> list[Section]:
    needle = query.strip().lower()
    if not needle:
        return []
    return [sec for sec in parse_sections(text) if needle in sec.title.lower()]
