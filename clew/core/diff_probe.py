"""0-토큰 결정론적 git diff 사전 위험 센서(`clew probe diff`). 비밀 탐지는 `guard.scan`에 위임한다."""

import re
import subprocess
from dataclasses import dataclass, field
from pathlib import Path

from clew.core.guard import scan as guard_scan

_MAX_DIFF_BYTES = 512 * 1024
_LARGE_DELETE_LINES = 100
_HUNK = re.compile(r"@@ -\S+ \+(\d+)")
_SKIP_RE = re.compile(r"@(?:unittest|pytest\.mark)\.skip|\bpytest\.skip\s*\(")
_ASSERT_RE = re.compile(r"\bassert(?:Equal|True|False|In|NotIn|Raises|Less|Greater)?\b")
_EXCEPT_RE = re.compile(r"^\s*except(?:\s+Exception)?\s*:\s*(?:#.*)?$")
_PASS_RE = re.compile(r"^\s*pass\s*(?:#.*)?$")


@dataclass
class DiffReport:
    tier: str
    files: int
    added: int
    deleted: int
    secrets: list[str] = field(default_factory=list)
    test_weakening: list[str] = field(default_factory=list)
    swallowed_errors: list[str] = field(default_factory=list)
    large_deletions: list[str] = field(default_factory=list)
    truncated: bool = False


def analyze_diff(diff_text: str, *, truncated: bool = False) -> DiffReport:
    """통합 diff 문자열을 순수 계산으로 분석해 위험 등급(T0/T1/T2)과 발견 목록을 돌려준다."""
    cur_file = ""
    line_no = 0
    in_hunk = False
    prev_added_except = False

    files_seen: set[str] = set()
    total_add = 0
    total_del = 0
    del_per_file: dict[str, int] = {}
    assert_delta: dict[str, int] = {}

    secrets: list[str] = []
    weakening: list[str] = []
    swallowed: list[str] = []

    for raw in diff_text.splitlines():
        if raw.startswith("diff --git "):
            in_hunk = False
            prev_added_except = False
            continue
        if raw.startswith("+++ b/"):
            cur_file = raw[6:].rstrip("\t")
            files_seen.add(cur_file)
            continue
        if raw.startswith("@@"):
            m = _HUNK.match(raw)
            line_no = int(m.group(1)) if m else 1
            in_hunk = True
            prev_added_except = False
            continue
        if not in_hunk:
            continue

        is_test = cur_file.startswith("tests/") or "/tests/" in cur_file or Path(cur_file).name.startswith("test_")
        if raw.startswith("+") and not raw.startswith("+++"):
            content = raw[1:]
            total_add += 1
            for kind in guard_scan(content):
                secrets.append(f"{cur_file}:{line_no}: {kind}")
            if is_test and _SKIP_RE.search(content):
                weakening.append(f"{cur_file}:{line_no}: 테스트 skip 추가")
            if is_test and _ASSERT_RE.search(content):
                assert_delta[cur_file] = assert_delta.get(cur_file, 0) + 1
            if prev_added_except and _PASS_RE.match(content):
                swallowed.append(f"{cur_file}:{line_no}: 광범위 except: pass")
            prev_added_except = bool(_EXCEPT_RE.match(content))
            line_no += 1
        elif raw.startswith("-") and not raw.startswith("---"):
            content = raw[1:]
            total_del += 1
            del_per_file[cur_file] = del_per_file.get(cur_file, 0) + 1
            if is_test and _ASSERT_RE.search(content):
                assert_delta[cur_file] = assert_delta.get(cur_file, 0) - 1
            prev_added_except = False
        else:
            prev_added_except = False
            line_no += 1

    for path, delta in sorted(assert_delta.items()):
        if delta < 0:
            weakening.append(f"{path}: assertion 순감소 ({delta})")

    large_dels = [f"{p}: -{n}줄" for p, n in sorted(del_per_file.items()) if n >= _LARGE_DELETE_LINES]

    if secrets or weakening:
        tier = "T2"
    elif swallowed or large_dels or truncated:
        tier = "T1"
    else:
        tier = "T0"

    return DiffReport(
        tier=tier,
        files=len(files_seen),
        added=total_add,
        deleted=total_del,
        secrets=secrets,
        test_weakening=weakening,
        swallowed_errors=swallowed,
        large_deletions=large_dels,
        truncated=truncated,
    )


def run_git_diff(cwd: Path, *, staged: bool = False, base: str | None = None) -> tuple[str, bool]:
    cmd = ["git", "-c", "core.quotepath=false", "diff", "--no-ext-diff", "--no-textconv", "-U1"]
    if staged:
        cmd.append("--cached")
    elif base:
        cmd.append(f"{base}...HEAD")
    done = subprocess.run(
        cmd,
        cwd=str(cwd),
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=30,
    )
    if done.returncode != 0:
        err = done.stderr.decode("utf-8", "replace").strip()
        raise RuntimeError(err or f"git diff 실패 (exit {done.returncode})")
    raw = done.stdout
    truncated = len(raw) > _MAX_DIFF_BYTES
    text = raw[:_MAX_DIFF_BYTES].decode("utf-8", "replace")
    return text, truncated


def format_report(rep: DiffReport) -> str:
    if rep.tier == "T0":
        return (
            f"PASS (T0) · 파일 {rep.files}개 (+{rep.added} / -{rep.deleted})\n"
            f"- 비밀값·테스트 훼손·광범위 except:pass·대량 삭제 없음\n"
            f"- 출하 진행 가능"
        )
    lines = [f"주의 ({rep.tier}) · 파일 {rep.files}개 (+{rep.added} / -{rep.deleted})"]
    if rep.truncated:
        lines.append("- [불완전] diff가 512KB를 넘어 앞부분만 검사했다")
    for label, bucket in (
        ("비밀값/개인정보", rep.secrets),
        ("테스트 훼손", rep.test_weakening),
        ("오류 삼킴", rep.swallowed_errors),
        ("대량 삭제", rep.large_deletions),
    ):
        for item in bucket[:10]:
            lines.append(f"- [{label}] {item}")
        if len(bucket) > 10:
            lines.append(f"- [{label}] 외 {len(bucket) - 10}건")
    return "\n".join(lines)
