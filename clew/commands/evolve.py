"""`clew evolve --prepare | --submit <파일> | --auto | --deep`: 규칙 진화 보조·자동·심화 제안 명령."""

import argparse
import json
import sys
from pathlib import Path

from clew.commands.pending import prune_signals, start
from clew.core import evolve, evolve_deep, lock, pending
from clew.core.paths import AGENTS
from clew.core.profile_repo import GitError


def run(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="clew evolve")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--prepare", action="store_true", help="지시문과 입력을 출력한다")
    mode.add_argument("--submit", metavar="파일", help="pending/inbox/의 제출 파일을 저장한다")
    mode.add_argument("--auto", action="store_true", help="최근 14일 로컬 신호에서 규칙 제안을 자동 생성한다")
    mode.add_argument("--deep", action="store_true", help="로컬 경량 에이전트로 14일 신호·현재 규칙을 심화 교차 분석한다")
    mode.add_argument("--review", metavar="ID", help="대기 제안 1건을 제3자 경량 에이전트로 리뷰해 JSON으로 출력한다")
    mode.add_argument("--rewrite", metavar="ID", help="대기 제안의 본문을 압축 본문으로 교체한다(--text 필요)")
    parser.add_argument("--text", help="--rewrite에 쓸 새 규칙 본문")
    parser.add_argument("--agent", choices=AGENTS)
    args = parser.parse_args(argv)
    if not (args.auto or args.deep or args.review or args.rewrite) and not args.agent:
        parser.error("--prepare / --submit에는 --agent가 필요하다.")
    if args.rewrite and not args.text:
        parser.error("--rewrite에는 --text가 필요하다.")
    if not start():
        return 1
    prune_signals()
    try:
        if args.review:
            pending.cleanup()
            print(json.dumps(evolve_deep.review_proposal(args.review), ensure_ascii=False))
        elif args.rewrite:
            with lock.held():
                pending.cleanup()
                updated = evolve_deep.rewrite_pending_text(args.rewrite, args.text)
                print(f"갱신: {updated['id']} {updated['summary']}")
        elif args.deep:
            agents = [args.agent] if args.agent else None
            print("\n".join(evolve_deep.deep_propose(agents=agents)))
        elif args.auto:
            with lock.held():
                pending.cleanup()
                agents = [args.agent] if args.agent else None
                print("\n".join(evolve.auto_propose(agents=agents)))
        else:
            pending.cleanup()
            if args.prepare:
                print(evolve.prepare(args.agent))
            else:
                print("\n".join(evolve.submit(Path(args.submit), args.agent)))
    except lock.Busy as error:
        print(error, file=sys.stderr)
        return 1
    except (OSError, ValueError, RuntimeError, GitError) as error:
        print(f"evolve 실패: {error}", file=sys.stderr)
        return 1
    return 0
