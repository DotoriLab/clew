"""`clew probe diff | pack`: 0-토큰 사전 위험·심볼 누락 검증 CLI."""

import argparse
import json
import sys
from pathlib import Path

from clew.core import diff_probe, symbol_pack, ui_probe_js


def run(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="clew probe")
    sub = parser.add_subparsers(dest="action", required=True)

    diff_p = sub.add_parser("diff", help="git diff의 비밀값·테스트 훼손·except:pass·대량 삭제를 0-토큰 검사")
    diff_p.add_argument("--staged", action="store_true", help="staged 변경만 검사")
    diff_p.add_argument("--base", metavar="REF", help="기준 브랜치/커밋 대비 HEAD 검사")
    diff_p.add_argument("--cwd", default=".", help="대상 저장소 경로")

    pack_p = sub.add_parser("pack", help="Python AST 심볼 체크리스트 생성 또는 누락 검증")
    pack_p.add_argument("paths", nargs="*", help="대상 파일 또는 폴더")
    pack_p.add_argument("--out", metavar="JSON", help="스냅샷 JSON 저장 경로")
    pack_p.add_argument("--verify", metavar="JSON", help="저장된 스냅샷 대비 누락 심볼 검증")

    ui_p = sub.add_parser("ui", help="0-토큰 DOM 물리 결함 검사 JS 정본 출력(Orca·DevTools 즉시 실행)")
    ui_p.add_argument("--print-js", action="store_true", help="브라우저 평가용 순수 JS 페이로드를 출력")

    args = parser.parse_args(argv)
    if args.action == "ui":
        print(ui_probe_js.UI_PROBE_JS)
        return 0
    if args.action == "diff":
        try:
            raw, truncated = diff_probe.run_git_diff(Path(args.cwd), staged=args.staged, base=args.base)
        except (OSError, RuntimeError) as error:
            print(f"probe diff 실패: {error}", file=sys.stderr)
            return 1
        rep = diff_probe.analyze_diff(raw, truncated=truncated)
        print(diff_probe.format_report(rep))
        return 1 if rep.tier == "T2" else 0

    if args.verify:
        try:
            snap = json.loads(Path(args.verify).read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as error:
            print(f"스냅샷 읽기 실패: {error}", file=sys.stderr)
            return 1
        missing = symbol_pack.verify_pack(snap)
        if missing:
            print(f"심볼 누락 {len(missing)}건:")
            for line in missing:
                print(f"- {line}")
            return 1
        print("PASS · 스냅샷 심볼 누락 없음")
        return 0

    if not args.paths:
        pack_p.error("대상 경로 또는 --verify <json>이 필요하다.")
    snap = symbol_pack.pack_paths([Path(p) for p in args.paths])
    encoded = json.dumps(snap, ensure_ascii=False, indent=2) + "\n"
    if args.out:
        Path(args.out).write_text(encoded, encoding="utf-8")
        total = sum(len(v) for v in snap["files"].values())
        print(f"저장: {args.out} (파일 {len(snap['files'])}개 · 심볼 {total}개)")
    else:
        print(encoded, end="")
    return 0
