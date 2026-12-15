"""원커맨드 3단 검증 러너 (`T0` 정적·import 경계 + 개인정보 가드 → `T1` Python 회귀 → `T2` Rust 시험)."""

import argparse
import ast
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STDLIB = set(sys.stdlib_module_names)
PURE_TARGETS = (
    "clew/core/hooks",
    "clew/core/safety_policy.py",
    "clew/core/diff_probe.py",
    "clew/core/symbol_pack.py",
    "clew/core/txn.py",
    "clew/core/transcript_scan.py",
    "clew/core/ui_probe_js.py",
    "clew/core/weekly_audit.py",
    "clew/core/title_fmt.py",
)


def check_stdlib_boundaries() -> list[str]:
    """훅·순수 코어 모듈이 외부 서드파티 패키지를 import하지 않는지 AST로 강제한다."""
    errors: list[str] = []
    for rel in PURE_TARGETS:
        target = ROOT / rel
        files = sorted(target.rglob("*.py")) if target.is_dir() else [target]
        for path in files:
            if not path.is_file():
                continue
            tree = ast.parse(path.read_text(encoding="utf-8-sig"), filename=str(path))
            for node in ast.walk(tree):
                if isinstance(node, ast.Import):
                    mods = [alias.name.split(".")[0] for alias in node.names]
                elif isinstance(node, ast.ImportFrom) and node.module:
                    mods = [node.module.split(".")[0]]
                else:
                    continue
                for mod in mods:
                    if mod not in STDLIB and mod != "clew":
                        errors.append(f"{path.relative_to(ROOT)}:{node.lineno}: 비표준 import 금지 `{mod}`")
    return errors


def _run(cmd: list[str]) -> int:
    return subprocess.run(cmd, cwd=str(ROOT), stdin=subprocess.DEVNULL).returncode


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="tools/verify.py")
    parser.add_argument("--skip-rust", action="store_true", help="T2 Rust cargo test를 건너뛴다")
    args = parser.parse_args(argv)

    print("[T0] AST import 경계 검사...")
    boundary_errors = check_stdlib_boundaries()
    if boundary_errors:
        for line in boundary_errors:
            print(f"  FAIL: {line}", file=sys.stderr)
        return 1
    print("  OK (비표준 import 0건)")

    print("[T0] 개인정보·비밀값 가드 (`pre_commit.py --all`)...")
    if _run([sys.executable, "tools/pre_commit.py", "--all"]) != 0:
        return 1
    print("  OK")

    print("[T1] Python 핵심 회귀 시험...")
    suites = [
        "tests/test_phase1_atoms.py",
        "tests/test_phase2_probes.py",
        "tests/test_phase3_atoms.py",
        "tests/test_phase4_automation.py",
        "tests/test_modes.py",
        "tests/test_evolve.py",
        "tests/test_signal.py",
        "tests/test_token_gate.py",
    ]
    if _run([sys.executable, "-B", "-m", "unittest", *suites, "-q"]) != 0:
        return 1

    if not args.skip_rust:
        print("[T2] Rust clew-ui 시험...")
        if _run(["cargo", "test", "--manifest-path", "tools/clew-ui/Cargo.toml", "--quiet"]) != 0:
            return 1

    print("ALL VERIFY GATES PASSED (T0/T1/T2)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
