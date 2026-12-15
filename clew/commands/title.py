"""`clew title`: Orca 3대 에이전트 세션 제목을 `[<프로젝트>] <역할> <YY-MM-DD>` 규격으로 생성한다."""

import argparse
import sys

from clew.core import title_fmt


def run(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="clew title")
    parser.add_argument("role", nargs="+", help="2~4단어 세션 역할 (예: 토큰 최적화 및 대시보드 점검)")
    parser.add_argument("--project", metavar="태그", help="프로젝트 태그 직접 지정 (미지정 시 git 루트 자동 감지)")
    parser.add_argument("--date", metavar="YY-MM-DD", help="날짜 지정 (기본 오늘)")
    args = parser.parse_args(argv)
    try:
        print(title_fmt.build_title(" ".join(args.role), project=args.project, date_str=args.date))
    except ValueError as error:
        print(f"title 생성 실패: {error}", file=sys.stderr)
        return 1
    return 0
