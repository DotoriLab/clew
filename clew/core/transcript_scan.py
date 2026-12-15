"""오프라인 반복 정정·루프 카운트 스캐너 및 단어쌍 Jaccard(0.6) 중복 병합기.

원문·인용문·파일 경로를 절대 저장하거나 반환하지 않고 익명 카운트만 집계한다. 순수 stdlib.
"""

import re
from dataclasses import dataclass

_TOKEN_RE = re.compile(r"[a-z0-9가-힣]+", re.I)
_CORRECTION_RE = re.compile(
    r"(?:그거\s*아니|아니라|틀렸|다시\s*해|하지\s*마|빼라고|왜\s*안|깨진다|안\s*사라지|"
    r"\bnot\s+that\b|\bwrong\b|\bdon'?t\s+do\b|\bundo\b)",
    re.I,
)
# 일반 전역 제약 문구("push 하지 마" 등)는 오탐 방지를 위해 제외한다.
_POLICY_NOISE_RE = re.compile(r"\b(?:git\s+push|commit|force\s+push|rm\s+-rf)\b", re.I)


@dataclass(frozen=True)
class LoopSummary:
    user_correction: int
    fail_then_succeed: int
    refetch_loop: int


def _word_pairs(text: str) -> set[tuple[str, str]]:
    words = _TOKEN_RE.findall(text.lower())
    if len(words) < 2:
        return {(w, w) for w in words}
    return {(words[i], words[i + 1]) for i in range(len(words) - 1)}


def word_pair_jaccard(a: str, b: str) -> float:
    """정규화된 순서 단어쌍의 Jaccard 유사도(0.0~1.0)."""
    sa, sb = _word_pairs(a), _word_pairs(b)
    if not sa or not sb:
        return 0.0
    return len(sa & sb) / len(sa | sb)


def is_near_duplicate(a: str, b: str, threshold: float = 0.6) -> bool:
    return a.strip().lower() == b.strip().lower() or word_pair_jaccard(a, b) >= threshold


def scan_events(events: list[dict]) -> LoopSummary:
    """구조화 이벤트 목록에서 원문을 저장하지 않고 반복 정정·실패후성공·재조회 루프 횟수만 센다."""
    corrections = 0
    fail_then_ok = 0
    refetch_loops = 0

    prev_failed = False
    read_counts: dict[str, int] = {}

    for ev in events:
        if not isinstance(ev, dict):
            continue
        kind = str(ev.get("kind", ""))
        if kind == "user_prompt":
            text = str(ev.get("text", ""))
            if _CORRECTION_RE.search(text) and not _POLICY_NOISE_RE.search(text):
                corrections += 1
        elif kind == "tool_result":
            ok = bool(ev.get("ok", True))
            if not ok:
                prev_failed = True
            elif prev_failed:
                fail_then_ok += 1
                prev_failed = False
            tool = str(ev.get("tool", ""))
            target_hash = str(ev.get("target_hash", ""))
            if tool in ("read_file", "Read") and target_hash:
                read_counts[target_hash] = read_counts.get(target_hash, 0) + 1

    refetch_loops = sum(1 for count in read_counts.values() if count >= 3)
    return LoopSummary(
        user_correction=corrections,
        fail_then_succeed=fail_then_ok,
        refetch_loop=refetch_loops,
    )
