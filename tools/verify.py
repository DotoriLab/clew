"""원커맨드 3단 검증 러너 (`T0` 정적·import 경계 + 개인정보 가드 → `T1` Python 회귀 → `T2` Rust 시험)."""

import argparse
import ast
from concurrent.futures import ThreadPoolExecutor, as_completed
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STDLIB = set(sys.stdlib_module_names)
CORE_DIR = ROOT / "clew" / "core"
TESTS_DIR = ROOT / "tests"
_RAN_RE = re.compile(r"Ran (\d+) tests?")


def check_stdlib_boundaries() -> list[str]:
    """`clew/core/` 전체에서 서드파티 import · `core→commands` 역방향 import · `print()` 호출을 AST로 금지한다."""
    errors: list[str] = []
    for path in sorted(CORE_DIR.rglob("*.py")):
        if not path.is_file() or "__pycache__" in path.parts:
            continue
        tree = ast.parse(path.read_text(encoding="utf-8-sig"), filename=str(path))
        rel = path.relative_to(ROOT).as_posix()
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    top = alias.name.split(".")[0]
                    if top not in STDLIB and top != "clew":
                        errors.append(f"{rel}:{node.lineno}: 비표준 import 금지 `{top}`")
                    if alias.name.startswith("clew.commands"):
                        errors.append(f"{rel}:{node.lineno}: 역방향 import 금지 `{alias.name}`")
            elif isinstance(node, ast.ImportFrom) and node.module:
                top = node.module.split(".")[0]
                if top not in STDLIB and top != "clew":
                    errors.append(f"{rel}:{node.lineno}: 비표준 import 금지 `{top}`")
                if node.module.startswith("clew.commands"):
                    errors.append(f"{rel}:{node.lineno}: 역방향 import 금지 `{node.module}`")
            elif (
                isinstance(node, ast.Call)
                and isinstance(node.func, ast.Name)
                and node.func.id == "print"
            ):
                errors.append(f"{rel}:{node.lineno}: core 모듈 내 `print()` 호출 금지")
    return errors


def _base_env() -> dict[str, str]:
    env = os.environ.copy()
    env["CLEW_NO_WINDOW"] = "1"
    return env


def _run(cmd: list[str]) -> int:
    return subprocess.run(cmd, cwd=str(ROOT), stdin=subprocess.DEVNULL, env=_base_env()).returncode


def _run_test_file(path: Path) -> tuple[str, int, str, str]:
    rel = path.relative_to(ROOT).as_posix()
    proc = subprocess.run(
        [sys.executable, "-B", "-m", "unittest", rel, "-q"],
        cwd=str(ROOT),
        stdin=subprocess.DEVNULL,
        env=_base_env(),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return rel, proc.returncode, proc.stdout, proc.stderr


def _run_python_tests_parallel(jobs: int) -> int:
    files = sorted(TESTS_DIR.glob("test_*.py"))
    if not files:
        print("  FAIL: tests/test_*.py 없음", file=sys.stderr)
        return 1
    workers = max(1, min(jobs, len(files)))
    started = time.monotonic()
    total_tests = 0
    failures: list[tuple[str, str, str]] = []
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = [pool.submit(_run_test_file, path) for path in files]
        for fut in as_completed(futures):
            rel, rc, out, err = fut.result()
            m = _RAN_RE.search(err)
            if m:
                total_tests += int(m.group(1))
            if rc != 0:
                failures.append((rel, out, err))
    elapsed = time.monotonic() - started
    if failures:
        for rel, out, err in sorted(failures):
            print(f"\n=== FAIL: {rel} ===", file=sys.stderr)
            if out.strip():
                print(out.rstrip(), file=sys.stderr)
            if err.strip():
                print(err.rstrip(), file=sys.stderr)
        print(f"  FAIL ({len(failures)}/{len(files)} 파일 실패, {elapsed:.1f}s)", file=sys.stderr)
        return 1
    print(f"  OK ({len(files)} 파일 · {total_tests} tests, {workers} workers, {elapsed:.1f}s)")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="tools/verify.py")
    parser.add_argument("--skip-rust", action="store_true", help="T2 Rust cargo test를 건너뛴다")
    parser.add_argument(
        "-j",
        "--jobs",
        type=int,
        default=min(os.cpu_count() or 4, 8),
        help="T1 Python 시험 병렬 워커 수 (기본: min(CPU, 8))",
    )
    args = parser.parse_args(argv)

    print("[T0] AST import · 계층 경계 검사 (clew/core 전체)...")
    boundary_errors = check_stdlib_boundaries()
    if boundary_errors:
        for line in boundary_errors:
            print(f"  FAIL: {line}", file=sys.stderr)
        return 1
    print("  OK (비표준/역방향 import · print 0건)")

    print("[T0] 개인정보·비밀값 가드 (`pre_commit.py --all`)...")
    if _run([sys.executable, "tools/pre_commit.py", "--all"]) != 0:
        return 1
    print("  OK")

    print("[T1] Python 전체 회귀 시험 (tests/ 전수 병렬)...")
    if _run_python_tests_parallel(args.jobs) != 0:
        return 1

    if not args.skip_rust:
        print("[T2] Rust clew-ui 시험...")
        if _run(["cargo", "test", "--manifest-path", "tools/clew-ui/Cargo.toml", "--quiet"]) != 0:
            return 1

    print("ALL VERIFY GATES PASSED (T0/T1/T2)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
