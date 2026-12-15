"""주간 읽기 전용 위생 점검(`clew weekly`): 볼트 고아·노후 노트 + 대기 제안 + 턴당 토큰 요약. 순수 stdlib."""

import os
import re
import time
from dataclasses import dataclass
from pathlib import Path

from clew.core import cost, pending, vault_search

_WIKILINK_RE = re.compile(r"\[\[([^\]|#]+)")
_IGNORE_DIRS = {".git", ".obsidian", ".trash", "node_modules", "__pycache__"}


@dataclass(frozen=True)
class VaultHygiene:
    vault_path: str
    total_notes: int
    stale_notes: list[str]
    orphan_notes: list[str]


def scan_vault_hygiene(vault: Path, *, stale_days: int = 60, now_ts: float | None = None) -> VaultHygiene:
    """볼트 마크다운을 읽기 전용으로 훑어 60일+ 노후 노트와 인링크 0 고아 노트를 집계한다."""
    now = time.time() if now_ts is None else now_ts
    cutoff = now - stale_days * 86_400

    notes: list[tuple[str, str, float]] = []
    linked_targets: set[str] = set()

    for root, dirs, files in os.walk(vault):
        dirs[:] = [d for d in dirs if d not in _IGNORE_DIRS and not d.startswith(".")]
        for fname in files:
            if not fname.endswith(".md"):
                continue
            path = Path(root, fname)
            if path.is_symlink():
                continue
            try:
                st = path.stat()
                text = path.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            rel = path.relative_to(vault).as_posix()
            stem = path.stem.lower()
            notes.append((rel, stem, st.st_mtime))
            for m in _WIKILINK_RE.finditer(text):
                target = Path(m.group(1).strip()).stem.lower()
                if target:
                    linked_targets.add(target)

    stale = sorted(rel for rel, _, mtime in notes if mtime < cutoff)
    orphans = sorted(
        rel for rel, stem, _ in notes
        if stem not in linked_targets and stem not in ("index", "readme", "agents", "handoff")
    )
    return VaultHygiene(
        vault_path=str(vault),
        total_notes=len(notes),
        stale_notes=stale,
        orphan_notes=orphans,
    )


def format_weekly_digest(*, stale_days: int = 60) -> str:
    """읽기 전용 주간 위생 리포트를 한국어 요약으로 만든다."""
    lines = ["=== clew 주간 위생 점검 (읽기 전용 · 자동 수정 없음) ==="]
    try:
        rows = cost.turn_costs()
        avg = round(sum(r["file_tokens"] for r in rows) / max(1, len(rows)))
        lines.append(f"- 전역 규칙 평균: 약 {avg} tok/턴 (에이전트 {len(rows)}개)")
    except Exception as err:  # noqa: BLE001
        lines.append(f"- 토큰 집계 건너뜀: {err}")

    q_count = pending.count_queue()
    lines.append(f"- 진화 대기열: {q_count}건 (`clew pending` 또는 clew-ui 대시보드에서 확인)")

    try:
        vault = vault_search.resolve_vault()
        hyg = scan_vault_hygiene(vault, stale_days=stale_days)
        lines.append(
            f"- 볼트 위생: 전체 {hyg.total_notes}개 · {stale_days}일+ 노후 {len(hyg.stale_notes)}개 · "
            f"고아(인링크 0) {len(hyg.orphan_notes)}개"
        )
        if hyg.stale_notes:
            lines.append(f"  노후 상위 5개: {', '.join(hyg.stale_notes[:5])}")
        if hyg.orphan_notes:
            lines.append(f"  고아 상위 5개: {', '.join(hyg.orphan_notes[:5])}")
    except ValueError:
        lines.append("- 볼트 위생: `orca.vault` 미설정으로 건너뜀")
    return "\n".join(lines)


def schedule_hint() -> str:
    """OS별 주간 크론/작업 스케줄러 등록 명령 안내(직접 등록하지 않고 사람 승인용 명령만 출력)."""
    if os.name == "nt":
        return (
            'Windows 작업 스케줄러 등록 예시 (매주 일요일 22:00):\n'
            '  schtasks /Create /SC WEEKLY /D SUN /ST 22:00 /TN "clew-weekly-audit" '
            '/TR "py -3 -m clew weekly --deep"'
        )
    return (
        "crontab 등록 예시 (매주 일요일 22:00):\n"
        "  0 22 * * 0 python3 -m clew weekly --deep >> ~/.clew/weekly.log 2>&1"
    )
